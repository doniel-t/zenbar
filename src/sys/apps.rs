//! App index for the launcher, built from `shell:AppsFolder` — the same
//! source the Start menu uses, so it includes Win32 *and* Store apps.

use super::icons;
use gpui::RenderImage;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR, w};

#[derive(Clone)]
pub struct AppEntry {
    pub name: String,
    pub id: String,
    pub icon: Option<Arc<RenderImage>>,
}

fn take_pwstr(p: windows::core::PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Requires COM (STA) on the calling thread. Slow-ish (icons): call off the UI thread.
pub fn index_apps(with_icons: bool) -> Vec<AppEntry> {
    let mut out = Vec::new();
    unsafe {
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else {
            return out;
        };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else {
            return out;
        };
        loop {
            let mut buf = [None];
            let mut fetched = 0u32;
            if items.Next(&mut buf, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = buf[0].take() else { break };
            let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(take_pwstr).unwrap_or_default();
            let id = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(take_pwstr).unwrap_or_default();
            if name.is_empty() || id.is_empty() {
                continue;
            }
            let lname = name.to_lowercase();
            if lname.contains("uninstall") || lname.contains("deinstall") || id.starts_with("http") {
                continue;
            }
            let icon = if with_icons { item_icon(&item, 64) } else { None };
            out.push(AppEntry { name, id, icon });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.dedup_by(|a, b| a.name == b.name);
    out
}

pub(crate) fn item_icon(item: &IShellItem, size: i32) -> Option<Arc<RenderImage>> {
    unsafe {
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let hbm = factory
            .GetImage(windows::Win32::Foundation::SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;
        let res = icons::bitmap_bgra(hbm).and_then(|(w, h, px)| icons::render_image(w, h, px, None));
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(hbm.into());
        res
    }
}

pub fn launch(id: &str) {
    let target = HSTRING::from(format!("shell:AppsFolder\\{id}"));
    unsafe {
        ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

// --- launch frequency, so the apps you use float to the top -----------------

pub struct Usage {
    counts: HashMap<String, u32>,
}

impl Usage {
    fn path() -> std::path::PathBuf {
        crate::config::dir().join("usage.txt")
    }

    pub fn load() -> Self {
        let counts = std::fs::read_to_string(Self::path())
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (n, id) = l.split_once('\t')?;
                Some((id.to_string(), n.parse().ok()?))
            })
            .collect();
        Self { counts }
    }

    pub fn get(&self, id: &str) -> u32 {
        self.counts.get(id).copied().unwrap_or(0)
    }

    pub fn bump(&mut self, id: &str) {
        *self.counts.entry(id.to_string()).or_default() += 1;
        let s: String = self.counts.iter().map(|(id, n)| format!("{n}\t{id}\n")).collect();
        let _ = std::fs::write(Self::path(), s);
    }
}

/// Fuzzy score: higher is better, None = no match.
pub fn score(query: &str, name: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let q = query.to_lowercase();
    let n = name.to_lowercase();
    if n == q {
        return Some(1000);
    }
    if n.starts_with(&q) {
        return Some(800 - n.len() as i32);
    }
    // word-start match ("vsc" -> "Visual Studio Code", "code" -> "Visual Studio Code")
    let initials: String = n.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
    if initials.starts_with(&q) {
        return Some(700 - n.len() as i32);
    }
    if n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) {
        return Some(600 - n.len() as i32);
    }
    if let Some(pos) = n.find(&q) {
        return Some(400 - pos as i32 - n.len() as i32);
    }
    // subsequence
    let mut it = n.chars().enumerate();
    let mut gaps = 0;
    let mut last = 0;
    for qc in q.chars() {
        let (i, _) = it.find(|(_, c)| *c == qc)?;
        gaps += i.saturating_sub(last);
        last = i;
    }
    Some(200 - gaps as i32 - n.len() as i32)
}
