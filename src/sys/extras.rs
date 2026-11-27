//! Background services for the launcher's extra modes:
//!
//! * thumbnails (reaction images, home-page folders and programs) from the
//!   shell, which also covers GIFs and videos and uses Windows' thumbnail cache;
//! * the reaction-image folder listing (`:r`);
//! * Windows clipboard history (`:c`, the same history as Win + V);
//! * Jisho dictionary lookups and DeepL translations (`:j`).
//!
//! Each runs on its own thread so a slow disk or network never stalls the UI.

use super::Update;
use gpui::RenderImage;
use std::collections::VecDeque;
use std::os::windows::process::CommandExt;
use std::sync::Arc;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Interface};

/// Pixel size thumbnails are made at (the gallery's columns are ~170 px wide).
const THUMB_PX: i32 = 192;
const CLIP_MAX: usize = 60;
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif", "mp4", "webm", "mov"];

#[derive(Clone, Debug)]
pub struct Reaction {
    pub path: String,
    /// File name without extension.
    pub name: String,
    /// Sub folder below the reaction folder ("" for the top level).
    pub folder: String,
    pub ext: String,
    /// Width / height, read from the file header (1 if unknown, e.g. videos),
    /// so the gallery can lay out before any thumbnail is loaded.
    pub aspect: f32,
}

#[derive(Clone)]
pub struct ClipEntry {
    pub id: String,
    pub text: Option<String>,
    pub image: Option<Arc<RenderImage>>,
    /// Unix seconds.
    pub time: i64,
}

#[derive(Clone, Debug)]
pub struct Translation {
    pub text: String,
    /// Detected source language and the target ("JA", "EN-US", …).
    pub from: String,
    pub to: String,
    /// The Japanese side's words and their hiragana readings (for romaji).
    pub words: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct Word {
    pub word: String,
    pub reading: String,
    pub meanings: Vec<String>,
    pub common: bool,
    pub jlpt: Option<String>,
}

pub enum ThumbReq {
    Thumbs(Vec<String>),
    ListReactions(String),
}

pub enum ClipReq {
    Load,
    Use(String),
    Delete(String),
}

pub struct Services {
    pub thumbs: flume::Sender<ThumbReq>,
    pub clip: flume::Sender<ClipReq>,
    /// (query, DeepL key or "").
    pub jisho: flume::Sender<(String, String)>,
}

pub fn spawn(updates: flume::Sender<Update>) -> Services {
    Services { thumbs: spawn_thumbs(updates.clone()), clip: spawn_clip(updates.clone()), jisho: spawn_jisho(updates) }
}

// ------------------------------------------------------------ thumbnails

fn spawn_thumbs(updates: flume::Sender<Update>) -> flume::Sender<ThumbReq> {
    let (tx, rx) = flume::unbounded::<ThumbReq>();
    std::thread::Builder::new()
        .name("caelum-thumbs".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            // newest requests first: what's on screen now beats what was scrolled past
            let mut queue: VecDeque<String> = VecDeque::new();
            // image sizes by path, kept while the file is unchanged
            let mut sizes: std::collections::HashMap<String, (std::time::SystemTime, f32)> = Default::default();
            loop {
                let req = if queue.is_empty() {
                    match rx.recv() {
                        Ok(r) => Some(r),
                        Err(_) => break,
                    }
                } else {
                    rx.try_recv().ok()
                };
                match req {
                    Some(ThumbReq::Thumbs(paths)) => {
                        for p in paths.into_iter().rev() {
                            queue.push_front(p);
                        }
                        continue;
                    }
                    Some(ThumbReq::ListReactions(dir)) => {
                        if updates.send(Update::Reactions(list_reactions(&dir, &mut sizes))).is_err() {
                            break;
                        }
                        continue;
                    }
                    None => {}
                }
                let mut batch = Vec::new();
                while batch.len() < 6 {
                    let Some(p) = queue.pop_front() else { break };
                    if let Some(img) = thumbnail(&p) {
                        batch.push((p, img));
                    }
                }
                if !batch.is_empty() && updates.send(Update::Thumbs(batch)).is_err() {
                    break;
                }
            }
        })
        .expect("spawn thumbs thread");
    tx
}

/// The shell's thumbnail of a file (its icon for programs and folders
/// without previewable content).
pub fn thumbnail(path: &str) -> Option<Arc<RenderImage>> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let size = windows::Win32::Foundation::SIZE { cx: THUMB_PX, cy: THUMB_PX };
        let hbm = factory.GetImage(size, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK).ok()?;
        let res = super::icons::bitmap_bgra(hbm).and_then(|(w, h, px)| super::icons::render_image(w, h, px, None));
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(hbm.into());
        res
    }
}

/// Width / height of an image from its header (GIF read by hand; the image
/// crate is built without GIF support).
fn aspect_of(path: &std::path::Path, ext: &str) -> Option<f32> {
    let (w, h) = if ext == "gif" {
        use std::io::Read;
        let mut head = [0u8; 10];
        std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
        (u16::from_le_bytes([head[6], head[7]]) as u32, u16::from_le_bytes([head[8], head[9]]) as u32)
    } else {
        image::image_dimensions(path).ok()?
    };
    (w > 0 && h > 0).then(|| w as f32 / h as f32)
}

type SizeCache = std::collections::HashMap<String, (std::time::SystemTime, f32)>;

fn list_reactions(dir: &str, sizes: &mut SizeCache) -> Vec<Reaction> {
    fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<Reaction>, sizes: &mut SizeCache) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out, sizes);
                continue;
            }
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !IMAGE_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let folder = p
                .parent()
                .and_then(|f| f.strip_prefix(root).ok())
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            let path = p.to_string_lossy().into_owned();
            let modified = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            let aspect = match sizes.get(&path) {
                Some((t, a)) if *t == modified => *a,
                _ => {
                    let a = aspect_of(&p, &ext).unwrap_or(1.0);
                    sizes.insert(path.clone(), (modified, a));
                    a
                }
            };
            out.push(Reaction {
                name: p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                path,
                folder,
                ext,
                aspect,
            });
        }
    }
    let root = std::path::PathBuf::from(dir);
    let mut out = Vec::new();
    walk(&root, &root, &mut out, sizes);
    out.sort_by(|a, b| (a.folder.to_lowercase(), a.name.to_lowercase()).cmp(&(b.folder.to_lowercase(), b.name.to_lowercase())));
    out
}

// ------------------------------------------------------------ clipboard history

fn spawn_clip(updates: flume::Sender<Update>) -> flume::Sender<ClipReq> {
    use windows::ApplicationModel::DataTransfer::{Clipboard, ClipboardHistoryItem};
    let (tx, rx) = flume::unbounded::<ClipReq>();
    std::thread::Builder::new()
        .name("caelum-cliphist".into())
        .spawn(move || {
            // The clipboard is a single-threaded WinRT class: from an MTA
            // thread every call fails with 0x8000001D ("activating a
            // single-threaded class from MTA is not supported").
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let mut items: Vec<(String, ClipboardHistoryItem)> = Vec::new();
            while let Ok(req) = rx.recv() {
                let find = |items: &[(String, ClipboardHistoryItem)], id: &str| items.iter().find(|(i, _)| i == id).map(|(_, it)| it.clone());
                match req {
                    ClipReq::Load => {
                        let res = load_history();
                        let entries = res.map(|list| {
                            items = list.iter().map(|(e, it)| (e.id.clone(), it.clone())).collect();
                            list.into_iter().map(|(e, _)| e).collect()
                        });
                        if updates.send(Update::ClipHistory(entries)).is_err() {
                            break;
                        }
                    }
                    ClipReq::Use(id) => {
                        if let Some(it) = find(&items, &id) {
                            let _ = Clipboard::SetHistoryItemAsContent(&it);
                        }
                    }
                    ClipReq::Delete(id) => {
                        if let Some(it) = find(&items, &id) {
                            let _ = Clipboard::DeleteItemFromHistory(&it);
                        }
                        let res = load_history();
                        let entries = res.map(|list| {
                            items = list.iter().map(|(e, it)| (e.id.clone(), it.clone())).collect();
                            list.into_iter().map(|(e, _)| e).collect()
                        });
                        if updates.send(Update::ClipHistory(entries)).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .expect("spawn clipboard thread");
    tx
}

fn load_history() -> Result<Vec<(ClipEntry, windows::ApplicationModel::DataTransfer::ClipboardHistoryItem)>, String> {
    use windows::ApplicationModel::DataTransfer::{Clipboard, ClipboardHistoryItemsResultStatus, StandardDataFormats};
    const OFF: &str = "Clipboard history is off. Turn it on with Win + V.";
    match Clipboard::IsHistoryEnabled() {
        Ok(true) => {}
        Ok(false) => return Err(OFF.into()),
        Err(e) => return Err(format!("Couldn't read the clipboard history ({})", e.message())),
    }
    let res = Clipboard::GetHistoryItemsAsync().and_then(|op| op.get()).map_err(|e| e.message().to_string())?;
    match res.Status() {
        Ok(ClipboardHistoryItemsResultStatus::Success) => {}
        Ok(ClipboardHistoryItemsResultStatus::ClipboardHistoryDisabled) => return Err(OFF.into()),
        _ => return Err("Couldn't read the clipboard history.".into()),
    }
    let items = res.Items().map_err(|e| e.message().to_string())?;
    let mut out = Vec::new();
    for item in items.into_iter().take(CLIP_MAX) {
        let Ok(content) = item.Content() else { continue };
        let id = item.Id().map(|s| s.to_string()).unwrap_or_default();
        let time = item.Timestamp().map(|t| t.UniversalTime / 10_000_000 - 11_644_473_600).unwrap_or(0);
        let has = |f: windows::core::Result<HSTRING>| f.and_then(|f| content.Contains(&f)).unwrap_or(false);
        let text = if has(StandardDataFormats::Text()) {
            content.GetTextAsync().and_then(|op| op.get()).ok().map(|s| s.to_string())
        } else {
            None
        };
        let image = if has(StandardDataFormats::Bitmap()) { clip_bitmap(&content) } else { None };
        if text.is_none() && image.is_none() {
            continue;
        }
        out.push((ClipEntry { id, text, image, time }, item));
    }
    Ok(out)
}

fn clip_bitmap(content: &windows::ApplicationModel::DataTransfer::DataPackageView) -> Option<Arc<RenderImage>> {
    use windows::Storage::Streams::DataReader;
    let stream = content.GetBitmapAsync().ok()?.get().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.thumbnail(THUMB_PX as u32, THUMB_PX as u32).to_rgba8();
    let (w, h) = img.dimensions();
    let mut bgra = img.into_raw();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    super::icons::render_image(w, h, bgra, None)
}

// ------------------------------------------------------------ jisho

fn spawn_jisho(updates: flume::Sender<Update>) -> flume::Sender<(String, String)> {
    let (tx, rx) = flume::unbounded::<(String, String)>();
    std::thread::Builder::new()
        .name("caelum-jisho".into())
        .spawn(move || {
            // the IME's reading lookup (romaji) is single-threaded COM
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            while let Ok(mut req) = rx.recv() {
                // wait for typing to settle, then answer only the newest query
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(220));
                    let mut newer = false;
                    while let Ok(n) = rx.try_recv() {
                        req = n;
                        newer = true;
                    }
                    if !newer {
                        break;
                    }
                }
                let (q, key) = req;
                // the translation first: it's the quicker answer
                if !key.trim().is_empty() && updates.send(Update::Translation(q.clone(), translate(&q, key.trim()))).is_err() {
                    break;
                }
                let words = lookup(&q);
                if updates.send(Update::Jisho(q, words)).is_err() {
                    break;
                }
            }
        })
        .expect("spawn jisho thread");
    tx
}

/// Has Japanese script (kana or kanji).
pub fn is_japanese(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xFF66..=0xFF9F))
}

/// DeepL: Japanese → English, anything else → Japanese. Free keys (ending
/// in `:fx`) use the free endpoint.
fn translate(q: &str, key: &str) -> Result<Translation, String> {
    use std::io::Write;
    let q = q.trim();
    let target = if is_japanese(q) { "EN-US" } else { "JA" };
    let host = if key.ends_with(":fx") { "api-free.deepl.com" } else { "api.deepl.com" };
    let body = serde_json::json!({ "text": [q], "target_lang": target }).to_string();
    let mut child = std::process::Command::new("curl.exe")
        .args(["-s", "--max-time", "8", "-w", "\n%{http_code}", "-X", "POST"])
        .arg(format!("https://{host}/v2/translate"))
        .args(["-H", &format!("Authorization: DeepL-Auth-Key {key}"), "-H", "Content-Type: application/json", "--data-binary", "@-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
        .map_err(|_| "Couldn't start curl.exe".to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(body.as_bytes());
    }
    let out = child.wait_with_output().map_err(|_| "Couldn't reach DeepL".to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (json, code) = text.rsplit_once('\n').unwrap_or(("", text.as_ref()));
    match code.trim() {
        "200" => {}
        "403" => return Err("DeepL didn't accept the key (deepl_key in config.toml)".into()),
        "456" => return Err("DeepL's free quota is used up for this month".into()),
        "429" => return Err("Too many requests to DeepL, try again in a moment".into()),
        "000" | "" => return Err("Couldn't reach DeepL".into()),
        c => return Err(format!("DeepL error {c}")),
    }
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "DeepL sent something unexpected".to_string())?;
    let t = &v["translations"][0];
    let text = t["text"].as_str().unwrap_or_default().to_string();
    let japanese = if target == "JA" { text.as_str() } else { q };
    Ok(Translation {
        // the IME's analyzer sometimes comes back empty on a cold start: one retry
        words: super::jreading::words(japanese)
            .filter(|w| !w.is_empty())
            .or_else(|| {
                std::thread::sleep(std::time::Duration::from_millis(120));
                super::jreading::words(japanese)
            })
            .unwrap_or_default(),
        text,
        from: t["detected_source_language"].as_str().unwrap_or("?").to_string(),
        to: target.to_string(),
    })
}

pub fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn lookup(q: &str) -> Vec<Word> {
    if q.trim().is_empty() {
        return Vec::new();
    }
    let url = format!("https://jisho.org/api/v1/search/words?keyword={}", url_encode(q.trim()));
    let Ok(out) = std::process::Command::new("curl.exe")
        .args(["-s", "--max-time", "8", &url])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
    else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else { return Vec::new() };
    let Some(data) = json["data"].as_array() else { return Vec::new() };
    data.iter()
        .take(20)
        .filter_map(|d| {
            let jp = &d["japanese"][0];
            let reading = jp["reading"].as_str().unwrap_or_default().to_string();
            let word = jp["word"].as_str().map(str::to_string).unwrap_or_else(|| reading.clone());
            if word.is_empty() {
                return None;
            }
            let meanings = d["senses"]
                .as_array()
                .map(|senses| {
                    senses
                        .iter()
                        .take(3)
                        .filter_map(|s| s["english_definitions"].as_array())
                        .map(|defs| defs.iter().filter_map(|x| x.as_str()).take(3).collect::<Vec<_>>().join(", "))
                        .collect()
                })
                .unwrap_or_default();
            Some(Word {
                word,
                reading,
                meanings,
                common: d["is_common"].as_bool().unwrap_or(false),
                jlpt: d["jlpt"][0].as_str().map(|s| s.replace("jlpt-", "").to_uppercase()),
            })
        })
        .collect()
}

// ------------------------------------------------------------ copy a file

/// Put a file on the clipboard the way Explorer does (paste it into Discord,
/// a chat or a folder), plus the picture itself for apps that only take
/// images. GIFs and videos go as files only, so they keep moving.
pub fn copy_file(path: &str, owner: isize) -> bool {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    unsafe fn global(bytes: &[u8]) -> Option<HGLOBAL> {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(h);
            Some(h)
        }
    }

    // CF_HDROP: a DROPFILES header followed by the double-0-terminated path list
    let mut drop = Vec::new();
    let header = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        pt: Default::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    drop.extend_from_slice(unsafe { std::slice::from_raw_parts(&header as *const _ as *const u8, size_of::<DROPFILES>()) });
    for u in path.encode_utf16().chain([0, 0]) {
        drop.extend_from_slice(&u.to_le_bytes());
    }

    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let still = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp");
    let dib = still.then(|| dib_of(path)).flatten();
    let png = (ext == "png").then(|| std::fs::read(path).ok()).flatten();

    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(Some(HWND(owner as _))).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !opened {
            return false;
        }
        let _ = EmptyClipboard();
        let mut ok = false;
        if let Some(h) = global(&drop) {
            ok |= SetClipboardData(15 /* CF_HDROP */, Some(HANDLE(h.0))).is_ok();
        }
        // paste as a copy, not a move
        let effect = RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect"));
        if let Some(h) = global(&1u32.to_le_bytes()) {
            let _ = SetClipboardData(effect, Some(HANDLE(h.0)));
        }
        if let Some(h) = dib.as_deref().and_then(|d| global(d)) {
            let _ = SetClipboardData(8 /* CF_DIB */, Some(HANDLE(h.0)));
        }
        if let Some(h) = png.as_deref().and_then(|d| global(d)) {
            let fmt = RegisterClipboardFormatW(windows::core::w!("PNG"));
            let _ = SetClipboardData(fmt, Some(HANDLE(h.0)));
        }
        let _ = CloseClipboard();
        ok
    }
}

/// A 32-bit bottom-up DIB (BITMAPINFOHEADER + pixels) of an image file.
fn dib_of(path: &str) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: w * h * 4,
        ..Default::default()
    };
    let mut out = Vec::with_capacity(size_of::<BITMAPINFOHEADER>() + (w * h * 4) as usize);
    out.extend_from_slice(unsafe { std::slice::from_raw_parts(&header as *const _ as *const u8, size_of::<BITMAPINFOHEADER>()) });
    for row in img.rows().rev() {
        for p in row {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    Some(out)
}

// ------------------------------------------------------------ small launches

/// Start a program, app (`shell:AppsFolder\…`) or file elevated.
pub fn run_as_admin(target: &str) {
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    unsafe {
        ShellExecuteW(None, w!("runas"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// The "Open with" dialog for a file.
pub fn open_with(path: &str) {
    let _ = std::process::Command::new("rundll32.exe").raw_arg(format!("shell32.dll,OpenAs_RunDLL {path}")).spawn();
}

/// Windows Terminal in a folder (plain cmd if it's missing).
pub fn terminal(dir: &str) {
    if std::process::Command::new("wt.exe").args(["-d", dir]).spawn().is_err() {
        let _ = std::process::Command::new("cmd.exe").args(["/K", "cd", "/d", dir]).creation_flags(0x0000_0010).spawn();
    }
}


#[cfg(test)]
mod tests {
    /// Reaches DeepL: `cargo test --release --bin caelum deepl -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn deepl_rejects_a_fake_key() {
        let r = super::translate("こんにちは", "not-a-real-key:fx");
        println!("{r:?}");
        assert!(matches!(r, Err(e) if e.contains("accept the key")));
    }

    /// Uses the key from config.toml: `cargo test --release --bin caelum deepl_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn deepl_real_with_readings() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let key = crate::config::Config::load().deepl_key;
        for q in ["今日はいい天気ですね", "I want to drink coffee"] {
            match super::translate(q, &key) {
                Ok(t) => println!("{q} -> {} ({} -> {}) words={:?}", t.text, t.from, t.to, t.words),
                Err(e) => println!("{q} -> error {e}"),
            }
        }
    }
}
