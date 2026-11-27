//! Tray icons' own right-click menus, shown in caelum's style.
//!
//! The app still opens its menu (a normal Win32 popup menu), but without
//! foreground rights, so caelum keeps the keyboard and its Settings popout
//! stays open. The menu window is moved off screen right away, its entries are
//! read and shown by caelum. Picking one selects the same entry in the hidden
//! menu (`MN_SELECTITEM` + Enter), so the app gets a real menu choice, however
//! it reads it. Apps that draw their own menus (XAML flyouts, custom windows)
//! simply show them as before.

use super::Update;
use super::menu::MenuItem;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_RIGHT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

const MN_GETHMENU: u32 = 0x01E1;
const MN_SELECTITEM: u32 = 0x01E5;
/// How long an app gets to open its menu.
const OPEN_WAIT: Duration = Duration::from_millis(900);
const SUB_WAIT: Duration = Duration::from_millis(600);

#[derive(Clone, Debug)]
pub struct TrayMenu {
    pub token: u64,
    /// The tray icon it belongs to.
    pub icon: String,
    /// Entry ids encode the position: `(top + 1) | (sub + 1) << 16`.
    pub items: Vec<MenuItem>,
}

struct Active {
    token: u64,
    pid: u32,
    window: isize,
}

static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Visible popup menu windows (`#32768`) of a process, newest first.
fn menu_windows(pid: u32) -> Vec<isize> {
    struct Search {
        pid: u32,
        found: Vec<isize>,
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let s = &mut *(lp.0 as *mut Search);
            let mut class = [0u16; 16];
            let n = GetClassNameW(hwnd, &mut class) as usize;
            if &class[..n] == "#32768".encode_utf16().collect::<Vec<_>>().as_slice() && IsWindowVisible(hwnd).as_bool() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == s.pid {
                    s.found.push(hwnd.0 as isize);
                }
            }
            true.into()
        }
    }
    let mut s = Search { pid, found: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut _ as isize));
    }
    s.found
}

fn wait_for_menu(pid: u32, except: &[isize], wait: Duration) -> Option<isize> {
    let start = Instant::now();
    while start.elapsed() < wait {
        if let Some(w) = menu_windows(pid).into_iter().find(|w| !except.contains(w)) {
            return Some(w);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    None
}

fn hide(window: isize) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let h = HWND(window as *mut _);
        let _ = GetWindowRect(h, &mut r);
        let _ = SetWindowPos(h, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    r
}

/// "&Open\tCtrl+O" → "Open".
fn clean(label: &str) -> String {
    let label = label.split('\t').next().unwrap_or("");
    let mut out = String::new();
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

fn entry(id: u32, label: String, enabled: bool, checked: bool) -> MenuItem {
    let danger = ["exit", "quit", "beenden", "close", "schließen"].iter().any(|w| label.to_lowercase().starts_with(w));
    MenuItem { id, label, enabled, checked, separator: false, header: false, danger, icon: "" }
}

fn separator() -> MenuItem {
    MenuItem { id: 0, label: String::new(), enabled: false, checked: false, separator: true, header: false, danger: false, icon: "" }
}

/// The entries of a popup menu; one level of submenus is shown inline under
/// a header.
unsafe fn read(menu: HMENU, top: Option<u32>, out: &mut Vec<MenuItem>) {
    unsafe {
        let n = GetMenuItemCount(Some(menu));
        for i in 0..n.max(0) as u32 {
            let mut buf = [0u16; 260];
            let mut mii = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU,
                dwTypeData: windows::core::PWSTR(buf.as_mut_ptr()),
                cch: buf.len() as u32 - 1,
                ..Default::default()
            };
            if GetMenuItemInfoW(menu, i, true, &mut mii).is_err() {
                continue;
            }
            if mii.fType.0 & MFT_SEPARATOR.0 != 0 {
                out.push(separator());
                continue;
            }
            let label = clean(&String::from_utf16_lossy(&buf[..(mii.cch as usize).min(buf.len())]));
            if label.is_empty() {
                continue; // owner-drawn without text: nothing to show
            }
            let enabled = mii.fState.0 & (MFS_DISABLED.0 | MFS_GRAYED.0) == 0;
            let checked = mii.fState.0 & MFS_CHECKED.0 != 0;
            let has_sub = !mii.hSubMenu.is_invalid();
            match top {
                None if has_sub => {
                    out.push(MenuItem { id: 0, label, enabled: false, checked: false, separator: false, header: true, danger: false, icon: "" });
                    read(mii.hSubMenu, Some(i), out);
                    out.push(separator());
                }
                None => out.push(entry(i + 1, label, enabled, checked)),
                // deeper submenus can't be shown inline
                Some(_) if has_sub => out.push(entry(0, format!("{label} ›"), false, false)),
                Some(t) => out.push(entry((t + 1) | (i + 1) << 16, label, enabled, checked)),
            }
        }
    }
}

/// Collapse repeated separators and trim them from the ends.
fn tidy(items: Vec<MenuItem>) -> Vec<MenuItem> {
    let mut out: Vec<MenuItem> = Vec::new();
    for it in items {
        if it.separator && out.last().is_none_or(|l| l.separator || l.header) {
            continue;
        }
        out.push(it);
    }
    while out.last().is_some_and(|l| l.separator) {
        out.pop();
    }
    out
}

/// Right-click a tray icon: open its menu hidden and send its entries to the UI.
pub fn open(icon: String, updates: flume::Sender<Update>) {
    dismiss_active();
    std::thread::spawn(move || {
        let Some(pid) = super::tray::click(&icon, true) else { return };
        let Some(window) = wait_for_menu(pid, &[], OPEN_WAIT) else {
            return; // not a standard menu: the app shows whatever it draws itself
        };
        let shown_at = hide(window);
        let items = unsafe {
            let hmenu = HMENU(SendMessageW(HWND(window as *mut _), MN_GETHMENU, None, None).0 as *mut _);
            let mut items = Vec::new();
            if !hmenu.is_invalid() {
                read(hmenu, None, &mut items);
            }
            tidy(items)
        };
        if !items.iter().any(|i| i.enabled) {
            // unreadable (all owner-drawn): give the app its own menu back
            unsafe {
                let _ = SetWindowPos(
                    HWND(window as *mut _),
                    None,
                    shown_at.left,
                    shown_at.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            return;
        }
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        *ACTIVE.lock().unwrap() = Some(Active { token, pid, window });
        let _ = updates.send(Update::TrayMenu(TrayMenu { token, icon, items }));
    });
}

fn key(window: isize, vk: u16) {
    unsafe {
        let _ = PostMessageW(Some(HWND(window as *mut _)), WM_KEYDOWN, WPARAM(vk as usize), LPARAM(1));
        let _ = PostMessageW(Some(HWND(window as *mut _)), WM_KEYUP, WPARAM(vk as usize), LPARAM(0xC000_0001u32 as isize));
    }
}

/// Close the hidden menu without a choice.
fn dismiss_active() {
    if let Some(a) = ACTIVE.lock().unwrap().take() {
        key(a.window, VK_ESCAPE.0);
    }
}

/// The UI's answer for menu `token`: an entry id, or None if it was dismissed.
pub fn pick(token: u64, id: Option<u32>) {
    let active = {
        let mut guard = ACTIVE.lock().unwrap();
        if guard.as_ref().is_none_or(|a| a.token != token) {
            return;
        }
        guard.take().unwrap()
    };
    std::thread::spawn(move || unsafe {
        let window = active.window;
        if !IsWindow(Some(HWND(window as *mut _))).as_bool() {
            return;
        }
        let Some(id) = id.filter(|id| *id & 0xffff != 0) else {
            key(window, VK_ESCAPE.0);
            return;
        };
        // what the app opens may come to the front
        let _ = AllowSetForegroundWindow(active.pid);
        let top = (id & 0xffff) - 1;
        let sub = id >> 16;
        let _ = SendMessageW(HWND(window as *mut _), MN_SELECTITEM, Some(WPARAM(top as usize)), None);
        if sub == 0 {
            key(window, VK_RETURN.0);
            return;
        }
        // a submenu entry: open the submenu, then pick in it
        key(window, VK_RIGHT.0);
        match wait_for_menu(active.pid, &[window], SUB_WAIT) {
            Some(sub_window) => {
                hide(sub_window);
                let _ = SendMessageW(HWND(sub_window as *mut _), MN_SELECTITEM, Some(WPARAM((sub - 1) as usize)), None);
                key(sub_window, VK_RETURN.0);
            }
            None => {
                key(window, VK_ESCAPE.0);
                key(window, VK_ESCAPE.0);
            }
        }
    });
}
