//! The apps pinned to the Windows taskbar (read from explorer's own pinned
//! folder, so pins you make in Windows show up here too).

use super::windows_list;
use gpui::RenderImage;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

#[derive(Clone)]
pub struct Pinned {
    /// Shortcut name, e.g. "Discord".
    pub name: String,
    /// Path of the .lnk (what we launch).
    pub lnk: String,
    /// Lowercased target exe path, if resolvable.
    pub target: String,
    /// Lowercased exe stems that count as "this app" when matching windows.
    pub stems: Vec<String>,
    pub icon: Option<Arc<RenderImage>>,
    /// Colour version of the icon (shown while the app is focused).
    pub icon_color: Option<Arc<RenderImage>>,
    /// AppUserModelID of the shortcut, if it declares one.
    pub aumid: Option<String>,
}

impl Pinned {
    pub fn key(&self) -> String {
        format!("p:{}", self.name.to_lowercase())
    }

    pub fn matches(&self, exe: &str) -> bool {
        let lower = exe.to_lowercase();
        if !self.target.is_empty() && lower == self.target {
            return true;
        }
        let stem = Path::new(&lower).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        !stem.is_empty() && self.stems.iter().any(|s| *s == stem)
    }
}

pub fn folder() -> PathBuf {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    appdata.join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar")
}

/// Last-modified stamp of the pinned folder (to notice pin / unpin).
pub fn stamp() -> Option<std::time::SystemTime> {
    let mut latest = std::fs::metadata(folder()).ok()?.modified().ok()?;
    for e in std::fs::read_dir(folder()).ok()?.flatten() {
        if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
            latest = latest.max(m);
        }
    }
    Some(latest)
}

fn resolve(lnk: &Path) -> (String, String) {
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
            return Default::default();
        };
        let Ok(file) = link.cast::<IPersistFile>() else { return Default::default() };
        if file.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).is_err() {
            return Default::default();
        }
        let mut path = [0u16; 1024];
        let _ = link.GetPath(&mut path, std::ptr::null_mut(), 0);
        let mut args = [0u16; 2048];
        let _ = link.GetArguments(&mut args);
        let s = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
        (s(&path), s(&args))
    }
}

/// Requires COM (STA) on the calling thread.
pub fn load() -> Vec<Pinned> {
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir(folder()) else { return out };
    let mut entries: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .collect();
    entries.sort();
    for lnk in entries {
        let name = lnk.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (target, args) = resolve(&lnk);
        let mut stems = vec![name.to_lowercase()];
        // "File Explorer" pins point at a shell folder, not at explorer.exe
        if name.to_lowercase().contains("explorer") && !name.to_lowercase().contains("internet") {
            stems.push("explorer".into());
        }
        if let Some(stem) = Path::new(&target).file_stem() {
            let st = stem.to_string_lossy().to_lowercase();
            // squirrel-style launchers (Discord, Slack…): "Update.exe --processStart X.exe"
            if st != "update" {
                stems.push(st);
            }
        }
        if let Some(i) = args.find("--processStart") {
            let rest = args[i + "--processStart".len()..].trim().trim_matches('"');
            let exe = rest.split(['"', ' ']).next().unwrap_or("");
            if let Some(stem) = Path::new(exe).file_stem() {
                stems.push(stem.to_string_lossy().to_lowercase());
            }
        }
        let lnk_str = lnk.to_string_lossy().into_owned();
        // taskbar icon theme first (Papirus / your overrides), then the shortcut's own icon
        let themed = std::iter::once(target.clone())
            .chain(stems.iter().map(|s| format!("{s}.exe")))
            .find_map(|exe| super::iconpack::lookup(&exe, &name));
        let own = windows_list::shell_image(&lnk_str, 64);
        let icon_color = std::iter::once(target.clone())
            .chain(stems.iter().map(|s| format!("{s}.exe")))
            .find_map(|exe| super::iconpack::lookup_color(&exe, &name))
            .or_else(|| own.clone());
        let icon = themed.or(own);
        let aumid = super::jumplist::app_id(None, Some(&lnk_str));
        out.push(Pinned { name, lnk: lnk_str, target: target.to_lowercase(), stems, icon, icon_color, aumid });
    }
    out
}

pub fn launch(lnk: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(lnk), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

// --- saved icon order (drag & drop) ----------------------------------------

fn order_file() -> PathBuf {
    crate::config::dir().join("order.txt")
}

pub fn load_order() -> Vec<String> {
    std::fs::read_to_string(order_file())
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn save_order(keys: &[String]) {
    let _ = std::fs::write(order_file(), keys.join("\n"));
}
