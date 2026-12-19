//! Enumerates "taskbar" windows (alt-tab style filter) with icons.

use super::icons;
use super::shell::Hwnd;
use gpui::RenderImage;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL as CoreBool, HSTRING, PWSTR};

#[derive(Clone)]
pub struct WinInfo {
    pub hwnd: Hwnd,
    pub title: String,
    pub exe: String,
    pub app_name: String,
    pub icon: Option<Arc<RenderImage>>,
    /// Colour version of the icon (the dock shows it while the app is focused).
    pub icon_color: Option<Arc<RenderImage>>,
    pub minimized: bool,
    /// HMONITOR the window is (mostly) on.
    pub monitor: isize,
    /// Unread count parsed from titles like "(3) Inbox" / "[3] …".
    pub badge: Option<u32>,
    /// AppUserModelID (matches the app's notifications).
    pub aumid: Option<String>,
}

fn parse_badge(title: &str) -> Option<u32> {
    let t = title.trim_start();
    let (open, close) = match t.chars().next()? {
        '(' => ('(', ')'),
        '[' => ('[', ']'),
        _ => return None,
    };
    let inner = t.strip_prefix(open)?.split(close).next()?;
    let n: u32 = inner.trim_end_matches('+').parse().ok()?;
    (n > 0).then_some(n)
}

type Icon = Option<Arc<RenderImage>>;

pub struct WindowTracker {
    /// Icons by exe path: (taskbar icon, colour icon).
    icon_cache: HashMap<String, (Icon, Icon)>,
    aumids: HashMap<isize, Option<String>>,
}

unsafe extern "system" fn enum_proc(h: HWND, lparam: LPARAM) -> CoreBool {
    // SAFETY: `lparam` is the `&mut Vec` passed to EnumWindows, which only
    // calls this before it returns.
    unsafe {
        let v = &mut *(lparam.0 as *mut Vec<HWND>);
        v.push(h);
    }
    CoreBool(1)
}

/// Every top-level window, frontmost first (EnumWindows walks the z-order).
pub(super) fn all_windows() -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: `enum_proc` only pushes into the Vec passed as `lparam`, which
    // outlives the call.
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut all as *mut _ as isize));
    }
    all
}

/// Hidden by DWM (another virtual desktop, a suspended app…) though "visible".
pub(super) fn is_cloaked(h: HWND) -> bool {
    let mut cloaked: u32 = 0;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4).is_ok() && cloaked != 0 }
}

fn window_text(h: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(h);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// AppUserModelID of a packaged (Store / MSIX) app's process, e.g.
/// "Claude_pzs8sxrjxfjjc!Claude" or the new Outlook.
fn package_app_id(pid: u32) -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut len: u32 = 256;
        let mut buf = vec![0u16; len as usize];
        let rc = GetApplicationUserModelId(proc, &mut len, Some(PWSTR(buf.as_mut_ptr())));
        let _ = windows::Win32::Foundation::CloseHandle(proc);
        if rc.0 != 0 {
            return None;
        }
        let end = buf.iter().position(|c| *c == 0).unwrap_or(len as usize);
        Some(String::from_utf16_lossy(&buf[..end])).filter(|s| !s.is_empty())
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(proc);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// For UWP apps hosted in ApplicationFrameHost, find the real app process.
fn uwp_child_pid(h: HWND, host_pid: u32) -> Option<u32> {
    let mut children: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(Some(h), Some(enum_proc), LPARAM(&mut children as *mut _ as isize));
    }
    children.into_iter().find_map(|c| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(c, Some(&mut pid)) };
        (pid != host_pid && pid != 0).then_some(pid)
    })
}

/// Requires COM to be initialized on the calling thread.
pub fn shell_image(parsing_name: &str, size: i32) -> Option<Arc<RenderImage>> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(parsing_name), None).ok()?;
        let hbm = factory
            .GetImage(windows::Win32::Foundation::SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;
        let res = icons::bitmap_bgra(hbm).and_then(|(w, h, px)| icons::render_image(w, h, px, None));
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(hbm.into());
        res
    }
}

fn window_icon(h: HWND) -> Option<Arc<RenderImage>> {
    unsafe {
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            h,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            50,
            Some(&mut result),
        );
        let mut icon = result;
        if icon == 0 {
            icon = GetClassLongPtrW(h, GCLP_HICON);
        }
        if icon == 0 {
            return None;
        }
        icons::hicon_to_image(HICON(icon as *mut _), false)
    }
}

pub fn pretty_app_name(exe: &str) -> String {
    let stem = std::path::Path::new(exe).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut c = stem.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => stem,
    }
}

impl WindowTracker {
    pub fn new() -> Self {
        Self { icon_cache: HashMap::new(), aumids: HashMap::new() }
    }

    pub fn list(&mut self, own: &[Hwnd]) -> Vec<WinInfo> {
        let mut all: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM(&mut all as *mut _ as isize));
        }
        let me = unsafe { GetCurrentProcessId() };
        let mut out = Vec::new();
        for h in all {
            unsafe {
                if !IsWindowVisible(h).as_bool() || own.contains(&(h.0 as isize)) {
                    continue;
                }
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                let owner = GetWindow(h, GW_OWNER).unwrap_or_default();
                let app_window = ex & WS_EX_APPWINDOW.0 != 0;
                if !app_window && (ex & WS_EX_TOOLWINDOW.0 != 0 || !owner.is_invalid()) {
                    continue;
                }
                if ex & WS_EX_NOACTIVATE.0 != 0 && !app_window {
                    continue;
                }
                if is_cloaked(h) {
                    continue;
                }
                let title = window_text(h);
                if title.is_empty() {
                    continue;
                }
                let class = class_name(h);
                if class == "Progman" || class == "WorkerW" || class == "Shell_TrayWnd" {
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == me {
                    continue;
                }
                let mut exe = process_path(pid).unwrap_or_default();
                if exe.to_ascii_lowercase().ends_with("applicationframehost.exe")
                    && let Some(child) = uwp_child_pid(h, pid).and_then(process_path)
                {
                    exe = child;
                }
                let (icon, icon_color) = match self.icon_cache.get(&exe) {
                    Some(i) => i.clone(),
                    None => {
                        // the app's own icon
                        let own = (!exe.is_empty()).then(|| shell_image(&exe, 64)).flatten().or_else(|| window_icon(h));
                        // taskbar icon theme first (Papirus / your overrides), then the app's own icon
                        let i = super::iconpack::lookup(&exe, &pretty_app_name(&exe)).or_else(|| own.clone());
                        let c = super::iconpack::lookup_color(&exe, &pretty_app_name(&exe)).or(own);
                        self.icon_cache.insert(exe.clone(), (i.clone(), c.clone()));
                        (i, c)
                    }
                };
                let aumid = self
                    .aumids
                    .entry(h.0 as isize)
                    .or_insert_with(|| {
                        super::jumplist::app_id(Some(h.0 as isize), None).or_else(|| package_app_id(pid))
                    })
                    .clone();
                out.push(WinInfo {
                    aumid,
                    badge: parse_badge(&title),
                    monitor: super::shell::monitor_handle_of(h.0 as isize),
                    hwnd: h.0 as isize,
                    app_name: pretty_app_name(&exe),
                    title,
                    exe,
                    icon,
                    icon_color,
                    minimized: IsIconic(h).as_bool(),
                });
            }
        }
        // Stable order: keep z-order independent ordering by hwnd creation is
        // not available, so sort by exe then hwnd for a stable taskbar.
        out.sort_by(|a, b| a.exe.to_lowercase().cmp(&b.exe.to_lowercase()).then(a.hwnd.cmp(&b.hwnd)));
        out
    }
}

pub fn foreground() -> Hwnd {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Taskbar-like click: focus, or minimize if already focused.
pub fn activate_or_minimize(h: Hwnd, is_active: bool) {
    unsafe {
        let hw = super::shell::hwnd(h);
        if is_active && !IsIconic(hw).as_bool() {
            let _ = ShowWindow(hw, SW_MINIMIZE);
        } else {
            if IsIconic(hw).as_bool() {
                let _ = ShowWindow(hw, SW_RESTORE);
            }
            super::shell::force_foreground(h);
        }
    }
}

pub fn close(h: Hwnd) {
    unsafe {
        let _ = PostMessageW(Some(super::shell::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}
