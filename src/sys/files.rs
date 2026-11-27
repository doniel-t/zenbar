//! File search for the launcher, answered by the Windows Search index (the
//! same index Explorer's search box uses), so results come back in tens of
//! milliseconds instead of walking the disk.
//!
//! Runs on its own thread: while you type, only the newest query is searched.

use super::Update;
use gpui::RenderImage;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Storage::EnhancedStorage::{PKEY_DateModified, PKEY_ItemNameDisplay};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Search::Common::{COP_WORD_STARTSWITH, CT_AND_CONDITION};
use windows::Win32::System::Search::{CONDITION_CREATION_DEFAULT, ConditionFactory, ICondition, IConditionFactory2};
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, PCWSTR};

/// How many hits to hand the launcher per query (it ranks them), and how
/// many index items to look at at most to find them.
const MAX_HITS: usize = 60;
const MAX_SCANNED: usize = 600;
/// Folders full of files nobody searches for by hand.
const NOISE_DIRS: &[&str] = &["node_modules", "target", "__pycache__", "site-packages", "appdata"];

/// Hidden (dot) folders, AppData (app shortcuts come from the app index),
/// build output and package caches. `relative` is the path below the user folder.
fn is_noise(relative: &str) -> bool {
    relative.split('\\').filter(|c| !c.is_empty()).any(|c| {
        c.starts_with('.') || c.starts_with('$') || NOISE_DIRS.iter().any(|n| c.eq_ignore_ascii_case(n))
    })
}

#[derive(Clone)]
pub struct FileHit {
    /// File name with extension.
    pub name: String,
    pub path: String,
    /// The folder it is in, with the user folder shortened to `~`.
    pub folder: String,
    pub is_dir: bool,
    pub icon: Option<Arc<RenderImage>>,
}

/// Start the search thread. Send it a query; it answers with `Update::Files`.
pub fn spawn(updates: flume::Sender<Update>) -> flume::Sender<String> {
    let (tx, rx) = flume::unbounded::<String>();
    std::thread::Builder::new()
        .name("caelum-files".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let mut icons: HashMap<String, Option<Arc<RenderImage>>> = HashMap::new();
            while let Ok(mut query) = rx.recv() {
                // typing fast: skip to the newest query
                while let Ok(newer) = rx.try_recv() {
                    query = newer;
                }
                let hits = search(&query, &mut icons);
                if updates.send(Update::Files(query, hits)).is_err() {
                    break;
                }
            }
        })
        .expect("spawn files thread");
    tx
}

fn home() -> String {
    std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users".into())
}

fn search(query: &str, icons: &mut HashMap<String, Option<Arc<RenderImage>>>) -> Vec<FileHit> {
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let home = home();
    let Some(items) = (unsafe { enumerate(&words, &home) }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    unsafe {
        for _ in 0..MAX_SCANNED {
            let mut buf = [None];
            let mut fetched = 0u32;
            if items.Next(&mut buf, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = buf[0].take() else { break };
            let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) else { continue };
            let path = take_pwstr(p);
            let relative = match path.get(..home.len()) {
                Some(prefix) if prefix.eq_ignore_ascii_case(&home) => &path[home.len()..],
                _ => path.as_str(),
            };
            if path.is_empty() || is_noise(relative) {
                continue;
            }
            let pb = std::path::Path::new(&path);
            let name = pb.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
            let parent = pb.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let folder = match parent.get(..home.len()) {
                Some(prefix) if prefix.eq_ignore_ascii_case(&home) => format!("~{}", &parent[home.len()..]),
                _ => parent,
            };
            let is_dir = pb.is_dir();
            let icon = file_icon(&item, &path, is_dir, icons);
            out.push(FileHit { name, path, folder, is_dir, icon });
            if out.len() >= MAX_HITS {
                break;
            }
        }
    }
    out
}

/// A shell search folder over the user folder: every indexed item whose
/// name has a word starting with each of `words`, newest first.
unsafe fn enumerate(words: &[&str], home: &str) -> Option<IEnumShellItems> {
    unsafe {
        let factory: ISearchFolderItemFactory = CoCreateInstance(&SearchFolderItemFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let conditions: IConditionFactory2 = CoCreateInstance(&ConditionFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let leaves: Vec<Option<ICondition>> = words
            .iter()
            .filter_map(|w| {
                conditions
                    .CreateStringLeaf::<_, _, ICondition>(
                        &PKEY_ItemNameDisplay,
                        COP_WORD_STARTSWITH,
                        &HSTRING::from(*w),
                        PCWSTR::null(),
                        CONDITION_CREATION_DEFAULT,
                    )
                    .ok()
            })
            .map(Some)
            .collect();
        let condition: ICondition = match leaves.as_slice() {
            [] => return None,
            [one] => one.clone()?,
            _ => conditions.CreateCompoundFromArray(CT_AND_CONDITION, &leaves, CONDITION_CREATION_DEFAULT).ok()?,
        };
        factory.SetCondition(&condition).ok()?;
        let root: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(home), None).ok()?;
        let scope: IShellItemArray = SHCreateShellItemArrayFromShellItem(&root).ok()?;
        factory.SetScope(&scope).ok()?;
        let _ = factory.SetSortColumns(&[SORTCOLUMN { propkey: PKEY_DateModified, direction: SORT_DESCENDING }]);
        let folder: IShellItem = factory.GetShellItem().ok()?;
        folder.BindToHandler(None, &BHID_EnumItems).ok()
    }
}

/// Icons look the same for every file of a type, so they're cached by
/// extension — except for files that carry their own (programs, shortcuts).
fn file_icon(
    item: &IShellItem,
    path: &str,
    is_dir: bool,
    cache: &mut HashMap<String, Option<Arc<RenderImage>>>,
) -> Option<Arc<RenderImage>> {
    let ext = if is_dir {
        "<dir>".to_string()
    } else {
        std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
    };
    let own_icon = matches!(ext.as_str(), "exe" | "lnk" | "url" | "ico" | "appref-ms" | "msc");
    if !own_icon {
        if let Some(icon) = cache.get(&ext) {
            return icon.clone();
        }
    }
    let icon = super::apps::item_icon(item, 48);
    if !own_icon {
        cache.insert(ext, icon.clone());
    }
    icon
}

fn take_pwstr(p: windows::core::PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Show a file in Explorer with it selected.
pub fn reveal(path: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
}

#[cfg(test)]
mod tests {
    /// Needs the Windows Search index: `cargo test --bin caelum files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn index_search() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        for q in ["readme", "cargo", "desk"] {
            let t = std::time::Instant::now();
            let hits = super::search(q, &mut Default::default());
            println!("{q}: {} hits in {:?}", hits.len(), t.elapsed());
            for h in hits.iter().take(5) {
                println!("  {} | {} | dir={} icon={}", h.name, h.folder, h.is_dir, h.icon.is_some());
            }
        }
    }
}
