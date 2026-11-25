//! Jump lists — the per-app actions Windows shows when you right-click a
//! taskbar button.
//!
//! * Tasks / custom categories: apps register them with ICustomDestinationList;
//!   Windows stores them as serialized shell links in
//!   `%APPDATA%\Microsoft\Windows\Recent\CustomDestinations\*.customDestinations-ms`.
//!   We load every link in those files and match files to apps by the links'
//!   target executables.
//! * Recent files: the documented IApplicationDocumentLists API (needs the
//!   app's AppUserModelID).
//!
//! Everything here must run on one STA thread (the shell links are kept alive
//! until the user picks one).

use super::icons;
use gpui::RenderImage;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_IsDestListSeparator, PKEY_Title};
use windows::Win32::System::Com::StructuredStorage::{PropVariantToBoolean, PropVariantToStringAlloc};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, IPersistStream, STGM_READ};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, SW_SHOWNORMAL};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR};

/// One clickable jump list entry (task or recent file).
pub struct JumpEntry {
    pub title: String,
    pub icon: Option<Arc<RenderImage>>,
    action: JumpAction,
}

enum JumpAction {
    Link(IShellLinkW),
    File(String),
}

pub struct JumpList {
    pub tasks: Vec<JumpEntry>,
    pub recent: Vec<JumpEntry>,
}

const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);

fn stem(p: &str) -> String {
    Path::new(p).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

unsafe fn prop_string(store: &IPropertyStore, key: &windows::Win32::Foundation::PROPERTYKEY) -> Option<String> {
    unsafe {
        let v = store.GetValue(key).ok()?;
        let p = PropVariantToStringAlloc(&v).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.filter(|s| !s.is_empty())
    }
}

/// "@C:\app.exe,-123" style strings → real text.
fn resolve_indirect(s: String) -> String {
    if !s.starts_with('@') {
        return s;
    }
    let src = HSTRING::from(s.as_str());
    let mut buf = [0u16; 512];
    unsafe {
        if SHLoadIndirectString(&src, &mut buf, None).is_ok() {
            let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            return String::from_utf16_lossy(&buf[..end]);
        }
    }
    s
}

unsafe fn link_icon(link: &IShellLinkW, target: &str) -> Option<Arc<RenderImage>> {
    unsafe {
        let mut buf = [0u16; 1024];
        let mut index = 0i32;
        let _ = link.GetIconLocation(&mut buf, &mut index);
        let end = buf.iter().position(|c| *c == 0).unwrap_or(0);
        let mut path = String::from_utf16_lossy(&buf[..end]);
        if path.is_empty() {
            path = target.to_string();
            index = 0;
        }
        if path.is_empty() {
            return None;
        }
        let expanded = std::env::var("SystemRoot").map(|r| path.replace("%SystemRoot%", &r).replace("%systemroot%", &r)).unwrap_or(path);
        let mut large = [HICON::default()];
        let n = ExtractIconExW(&HSTRING::from(expanded.as_str()), index, Some(large.as_mut_ptr()), None, 1);
        if n == 0 || large[0].is_invalid() {
            return None;
        }
        let img = icons::hicon_to_image(large[0], false);
        let _ = DestroyIcon(large[0]);
        img
    }
}

unsafe fn link_target(link: &IShellLinkW) -> (String, String) {
    unsafe {
        let mut path = [0u16; 1024];
        let _ = link.GetPath(&mut path, std::ptr::null_mut(), 0);
        let mut args = [0u16; 2048];
        let _ = link.GetArguments(&mut args);
        let s = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
        (s(&path), s(&args))
    }
}

/// All shell links serialized in one .customDestinations-ms file, with
/// separators as None.
unsafe fn links_in(file: &Path) -> Vec<Option<(String, IShellLinkW, String, String)>> {
    let mut out = Vec::new();
    let Ok(bytes) = std::fs::read(file) else { return out };
    // GUID byte order on disk: data1 (LE u32), data2 (LE u16), data3 (LE u16), data4 (8 bytes)
    let g = CLSID_SHELL_LINK;
    let mut pat = Vec::with_capacity(16);
    pat.extend_from_slice(&g.data1.to_le_bytes());
    pat.extend_from_slice(&g.data2.to_le_bytes());
    pat.extend_from_slice(&g.data3.to_le_bytes());
    pat.extend_from_slice(&g.data4);
    let mut i = 0;
    while i + 16 <= bytes.len() {
        if bytes[i..i + 16] != pat[..] {
            i += 1;
            continue;
        }
        i += 16;
        unsafe {
            let Some(stream) = SHCreateMemStream(Some(&bytes[i..])) else { continue };
            let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { continue };
            let Ok(persist) = link.cast::<IPersistStream>() else { continue };
            if persist.Load(&stream).is_err() {
                continue;
            }
            let store: Option<IPropertyStore> = link.cast().ok();
            if let Some(st) = &store {
                if let Ok(v) = st.GetValue(&PKEY_AppUserModel_IsDestListSeparator) {
                    if PropVariantToBoolean(&v).map(|b| b.as_bool()).unwrap_or(false) {
                        out.push(None);
                        continue;
                    }
                }
            }
            let mut title = store.as_ref().and_then(|st| prop_string(st, &PKEY_Title)).unwrap_or_default();
            if title.is_empty() {
                let mut d = [0u16; 512];
                let _ = link.GetDescription(&mut d);
                title = String::from_utf16_lossy(&d[..d.iter().position(|c| *c == 0).unwrap_or(0)]);
            }
            let title = resolve_indirect(title);
            let (path, args) = link_target(&link);
            if !title.trim().is_empty() {
                out.push(Some((title, link, path, args)));
            }
        }
    }
    out
}

fn custom_destinations_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Microsoft\\Windows\\Recent\\CustomDestinations")
}

/// The AppUserModelID of a window, or of a shortcut.
pub fn app_id(window: Option<isize>, lnk: Option<&str>) -> Option<String> {
    unsafe {
        if let Some(h) = window {
            if let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(HWND(h as *mut _)) {
                if let Some(id) = prop_string(&store, &PKEY_AppUserModel_ID) {
                    return Some(id);
                }
            }
        }
        if let Some(l) = lnk {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(l), STGM_READ).ok()?;
            let store: IPropertyStore = link.cast().ok()?;
            return prop_string(&store, &PKEY_AppUserModel_ID);
        }
        None
    }
}

/// Jump list for an app identified by its executable stems
/// (e.g. ["msedge"], ["discord", "update"]) and optional AppUserModelID.
pub fn load(stems: &[String], app_id: Option<&str>) -> JumpList {
    let mut tasks = Vec::new();
    unsafe {
        if let Ok(dir) = std::fs::read_dir(custom_destinations_dir()) {
            for e in dir.flatten() {
                let links = links_in(&e.path());
                let ours = links.iter().flatten().any(|(_, _, path, args)| {
                    let s = stem(path);
                    stems.iter().any(|k| *k == s || (s == "update" && args.to_lowercase().contains(k.as_str())))
                });
                if !ours {
                    continue;
                }
                for l in links.into_iter().flatten() {
                    let (title, link, path, _) = l;
                    let icon = link_icon(&link, &path);
                    tasks.push(JumpEntry { title, icon, action: JumpAction::Link(link) });
                }
                break;
            }
        }
    }
    let mut recent = Vec::new();
    if let Some(id) = app_id {
        unsafe {
            if let Ok(lists) = CoCreateInstance::<_, IApplicationDocumentLists>(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) {
                if lists.SetAppID(&HSTRING::from(id)).is_ok() {
                    if let Ok(arr) = lists.GetList::<IObjectArray>(ADLT_RECENT, 6) {
                        let n = arr.GetCount().unwrap_or(0);
                        for i in 0..n {
                            let Ok(item) = arr.GetAt::<IShellItem>(i) else { continue };
                            let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(take);
                            let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take);
                            if let (Some(name), Some(path)) = (name, path) {
                                let icon = super::windows_list::shell_image(&path, 32);
                                recent.push(JumpEntry { title: name, icon, action: JumpAction::File(path) });
                            }
                        }
                    }
                }
            }
        }
    }
    JumpList { tasks, recent }
}

fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

impl JumpEntry {
    pub fn run(&self) {
        unsafe {
            match &self.action {
                JumpAction::File(path) => super::pinned::launch(path),
                JumpAction::Link(link) => {
                    // run exactly what the link describes (target or shell item + args)
                    let (path, args) = link_target(link);
                    let mut wd = [0u16; 1024];
                    let _ = link.GetWorkingDirectory(&mut wd);
                    let pidl = link.GetIDList().ok();
                    let args_h = HSTRING::from(args.as_str());
                    let mut info = SHELLEXECUTEINFOW {
                        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                        fMask: SEE_MASK_INVOKEIDLIST,
                        lpParameters: if args.is_empty() { PCWSTR::null() } else { PCWSTR(args_h.as_ptr()) },
                        lpDirectory: if wd[0] == 0 { PCWSTR::null() } else { PCWSTR(wd.as_ptr()) },
                        nShow: SW_SHOWNORMAL.0,
                        ..Default::default()
                    };
                    let path_h = HSTRING::from(path.as_str());
                    if let Some(p) = pidl {
                        info.lpIDList = p as *mut _;
                    } else {
                        info.lpFile = PCWSTR(path_h.as_ptr());
                    }
                    let _ = ShellExecuteExW(&mut info);
                    if let Some(p) = pidl {
                        CoTaskMemFree(Some(p as *const _));
                    }
                }
            }
        }
    }
}

/// Pin an executable to the (caelum + Windows) taskbar pinned folder.
pub fn pin(exe: &str, name: &str) -> bool {
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return false };
        if link.SetPath(&HSTRING::from(exe)).is_err() {
            return false;
        }
        let dest = super::pinned::folder().join(format!("{name}.lnk"));
        let _ = std::fs::create_dir_all(super::pinned::folder());
        link.cast::<IPersistFile>().and_then(|f| f.Save(&HSTRING::from(dest.as_os_str()), true)).is_ok()
    }
}

pub fn unpin(lnk: &str) -> bool {
    std::fs::remove_file(lnk).is_ok()
}
