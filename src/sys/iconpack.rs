//! Icon theme for caelum's own taskbar (pinned + open apps only — the apps'
//! real icons elsewhere in Windows are never touched).
//!
//! Looks in `%USERPROFILE%\.config\caelum\icons\`:
//! 1. `<app>.svg` / `<app>.png` — your own overrides (by exe name);
//! 2. `papirus\Papirus\64x64\apps\` — the Papirus icon theme (GPL-3.0),
//!    matched by exe name, app name and a few Windows aliases.
//!
//! Papirus uses symlinks; git on Windows checks those out as tiny text files
//! containing the target's file name, which we follow.

use super::icons;
use gpui::RenderImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const SIZE: u32 = 64;
static ENABLED: AtomicBool = AtomicBool::new(true);
static MONO: AtomicBool = AtomicBool::new(true);
/// Color the monochrome icons are drawn in (the bar's text color).
const MONO_RGB: (u8, u8, u8) = (0xe4, 0xe1, 0xee);
static CACHE: Mutex<Option<HashMap<String, Option<Arc<RenderImage>>>>> = Mutex::new(None);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Prefer Papirus' monochrome (symbolic / tray) icons where they exist.
pub fn set_mono(on: bool) {
    MONO.store(on, Ordering::Relaxed);
}

fn icons_dir() -> PathBuf {
    crate::config::dir().join("icons")
}

fn papirus_dir() -> PathBuf {
    icons_dir().join("papirus").join("Papirus").join("64x64").join("apps")
}

/// Papirus' single-color icons: symbolic app icons and tray / panel icons.
fn mono_paths(c: &str) -> Vec<PathBuf> {
    let base = icons_dir().join("papirus").join("Papirus").join("22x22");
    let sym = base.join("symbolic").join("apps");
    let panel = base.join("panel");
    vec![
        sym.join(format!("{c}-symbolic.svg")),
        panel.join(format!("{c}-panel.svg")),
        panel.join(format!("{c}-tray.svg")),
        panel.join(format!("{c}_tray_mono.svg")),
        panel.join(format!("{c}-tray-connected.svg")),
        panel.join(format!("{c}-indicator.svg")),
        panel.join(format!("{c}.svg")),
    ]
}

/// Windows executable → Papirus icon name, where they differ.
fn alias(stem: &str) -> Option<&'static str> {
    Some(match stem {
        "code" | "code - insiders" => "visual-studio-code",
        "msedge" => "microsoft-edge",
        "explorer" => "system-file-manager",
        "chrome" => "google-chrome",
        "obs64" | "obs32" => "obs",
        "zen" => "zen-browser",
        "whatsapp.root" | "whatsapp" => "whatsapp",
        "windowsterminal" | "wt" | "cmd" | "powershell" | "pwsh" | "conhost" => "utilities-terminal",
        "notepad" | "notepad++" => "accessories-text-editor",
        "calculatorapp" | "calc" => "gnome-calculator",
        "7zfm" | "7zg" => "ark",
        "ms-teams" | "teams" => "teams-for-linux",
        "pythonw" | "python3" => "python",
        "spotify" => "spotify-client",
        "vlc" => "vlc",
        "taskmgr" => "gnome-system-monitor",
        "systemsettings" => "preferences-system",
        "photos" | "microsoft.photos" => "org.gnome.eog",
        "mspaint" => "kolourpaint",
        "steamwebhelper" => "steam",
        _ => return None,
    })
}

fn candidates(exe: &str, name: &str) -> Vec<String> {
    let stem = Path::new(exe).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = name.to_lowercase();
    let mut c: Vec<String> = Vec::new();
    let mut push = |s: String| {
        if !s.is_empty() && !c.contains(&s) {
            c.push(s);
        }
    };
    if let Some(a) = alias(&stem) {
        push(a.into());
    }
    push(stem.clone());
    if let Some(first) = stem.split('.').next() {
        push(first.into());
    }
    if let Some(a) = alias(&name) {
        push(a.into());
    }
    push(name.replace(' ', "-"));
    push(name.replace(' ', ""));
    if let Some(first) = name.split_whitespace().next() {
        push(first.into());
    }
    c
}

/// Follow Papirus' git-on-Windows "symlink" text files.
fn resolve(mut p: PathBuf) -> Option<PathBuf> {
    for _ in 0..6 {
        let meta = std::fs::metadata(&p).ok()?;
        if meta.len() > 300 {
            return Some(p);
        }
        let text = std::fs::read_to_string(&p).ok()?;
        let t = text.trim();
        if t.starts_with('<') {
            return Some(p);
        }
        p = p.parent()?.join(t);
    }
    None
}

/// `mono`: repaint every pixel in the bar's icon color (keeping alpha), so all
/// monochrome icons match no matter how Papirus colored them.
fn render_svg_as(path: &Path, mono: bool) -> Option<Arc<RenderImage>> {
    use resvg::{tiny_skia, usvg};
    let data = std::fs::read(path).ok()?;
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = SIZE as f32 / size.width().max(size.height());
    let mut pixmap = tiny_skia::Pixmap::new(SIZE, SIZE)?;
    let dx = (SIZE as f32 - size.width() * scale) / 2.0;
    let dy = (SIZE as f32 - size.height() * scale) / 2.0;
    resvg::render(&tree, tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy), &mut pixmap.as_mut());
    // tiny-skia: premultiplied RGBA → gpui: BGRA (render_image un-premultiplies)
    let mut px = pixmap.take();
    for p in px.chunks_exact_mut(4) {
        if mono {
            let a = p[3] as u32;
            let (r, g, b) = MONO_RGB;
            // premultiplied BGRA
            p[0] = (b as u32 * a / 255) as u8;
            p[1] = (g as u32 * a / 255) as u8;
            p[2] = (r as u32 * a / 255) as u8;
        } else {
            p.swap(0, 2);
        }
    }
    icons::render_image(SIZE, SIZE, px, None)
}

fn render_svg(path: &Path) -> Option<Arc<RenderImage>> {
    render_svg_as(path, false)
}

fn render_png(path: &Path) -> Option<Arc<RenderImage>> {
    let data = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&data).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut px = img.into_raw();
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        // render_image expects premultiplied input when alpha is present
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    icons::render_image(w, h, px, None)
}

/// The icon theme's full-colour icon for an app (shown while it is focused).
pub fn lookup_color(exe: &str, name: &str) -> Option<Arc<RenderImage>> {
    if !ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    let key = format!("color|{}|{}", exe.to_lowercase(), name.to_lowercase());
    if let Some(hit) = CACHE.lock().unwrap().get_or_insert_with(HashMap::new).get(&key) {
        return hit.clone();
    }
    let dir = papirus_dir();
    let found = candidates(exe, name)
        .iter()
        .find_map(|c| resolve(dir.join(format!("{c}.svg"))).and_then(|p| render_svg(&p)));
    CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, found.clone());
    found
}

/// Taskbar icon for an app from the icon theme, if it has one.
pub fn lookup(exe: &str, name: &str) -> Option<Arc<RenderImage>> {
    if !ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    let key = format!("{}|{}", exe.to_lowercase(), name.to_lowercase());
    if let Some(hit) = CACHE.lock().unwrap().get_or_insert_with(HashMap::new).get(&key) {
        return hit.clone();
    }
    let cands = candidates(exe, name);
    let mut found = None;
    // 1. user overrides
    'outer: for c in &cands {
        for ext in ["svg", "png"] {
            let p = icons_dir().join(format!("{c}.{ext}"));
            if p.exists() {
                found = if ext == "svg" { render_svg(&p) } else { render_png(&p) };
                if found.is_some() {
                    break 'outer;
                }
            }
        }
    }
    // 2. Papirus monochrome (symbolic / tray)
    if found.is_none() && MONO.load(Ordering::Relaxed) {
        'mono: for c in &cands {
            for p in mono_paths(c) {
                if let Some(p) = resolve(p) {
                    found = render_svg_as(&p, true);
                    if found.is_some() {
                        break 'mono;
                    }
                }
            }
        }
    }
    // 3. Papirus full color
    if found.is_none() {
        let dir = papirus_dir();
        for c in &cands {
            if let Some(p) = resolve(dir.join(format!("{c}.svg"))) {
                found = render_svg(&p);
                if found.is_some() {
                    break;
                }
            }
        }
    }
    CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, found.clone());
    found
}
