//! System tray host: apps' notification-area icons (Shell_NotifyIcon), shown
//! in caelum's tray popout, without touching Explorer.
//!
//! Shell_NotifyIcon sends WM_COPYDATA to the first `Shell_TrayWnd` window in
//! z-order. Like ManagedShell (Cairo / RetroBar), we register our own
//! topmost `Shell_TrayWnd` while caelum runs, then broadcast
//! `TaskbarCreated`, which makes running apps add their icons again — now to
//! us. Appbar messages are forwarded to Explorer's taskbar window.
//! On exit our window goes
//! away and a second broadcast hands every icon back to Explorer.
//!
//! WM_COPYDATA payloads:
//!   dwData 0 = appbar message
//!   dwData 1 = SHELLTRAYDATA  { signature, NIM_* message, NOTIFYICONDATA (32-bit layout) }
//!   dwData 3 = icon identifier (Shell_NotifyIconGetRect)
//!   anything else → Explorer.

use super::events::OsEvent;
use gpui::RenderImage;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::Shell::{
    ABM_GETTASKBARPOS, ABM_QUERYPOS, ABM_SETPOS, SHAllocShared, SHFreeShared, SHLockShared,
    SHUnlockShared,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, PCWSTR, w};

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 0x1;
const NIF_ICON: u32 = 0x2;
const NIF_TIP: u32 = 0x4;
const NIF_STATE: u32 = 0x8;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x1;
const NIN_SELECT: u32 = WM_USER;
const TRAY_SIGNATURE: u32 = 0x3475_3423;

/// NOTIFYICONDATAW as it travels in WM_COPYDATA (handles are 32-bit).
#[repr(C)]
#[derive(Clone, Copy)]
struct Nid32 {
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: u32,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: GUID,
    balloon_icon: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TrayData {
    signature: u32,
    message: u32,
    nid: Nid32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct IconIdent {
    magic: u32,
    message: u32,
    cb_size: u32,
    padding: u32,
    hwnd: u32,
    uid: u32,
    guid: GUID,
}

/// One app's tray icon.
#[derive(Clone)]
pub struct TrayIcon {
    /// Stable id: the icon's GUID, or "<hwnd>:<uid>".
    pub id: String,
    pub hwnd: isize,
    pub uid: u32,
    guid: Option<GUID>,
    callback: u32,
    version: u32,
    pub icon: Option<Arc<RenderImage>>,
    pub tip: String,
    pub hidden: bool,
}

static SINK: OnceLock<flume::Sender<OsEvent>> = OnceLock::new();
static ICONS: Mutex<Vec<TrayIcon>> = Mutex::new(Vec::new());
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Set while we broadcast TaskbarCreated ourselves (so we don't answer it).
static BROADCASTING: AtomicBool = AtomicBool::new(false);
static SHUTDOWN: AtomicBool = AtomicBool::new(false);
/// Screen point of the last click on a tray icon (for Shell_NotifyIconGetRect).
static LAST_CLICK: Mutex<(i32, i32)> = Mutex::new((0, 0));

const TIMER_ID: usize = 1;

fn debug() -> bool {
    std::env::var_os("CAELUM_DEBUG").is_some()
}

fn changed() {
    if let Some(tx) = SINK.get() {
        let _ = tx.send(OsEvent::TrayChanged);
    }
}

/// Our own Shell_TrayWnd (0 if not created).
pub fn window() -> isize {
    WINDOW.load(Ordering::Relaxed)
}

pub fn is_broadcasting() -> bool {
    BROADCASTING.load(Ordering::Relaxed)
}

pub fn shutting_down() -> bool {
    SHUTDOWN.load(Ordering::Relaxed)
}

/// Current icons, in the order apps added them.
pub fn snapshot() -> Vec<TrayIcon> {
    ICONS.lock().unwrap().clone()
}

fn wstr(s: &[u16]) -> String {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n])
}

fn has_guid(nid: &Nid32) -> Option<GUID> {
    (nid.flags & NIF_GUID != 0 && nid.guid != GUID::zeroed()).then_some(nid.guid)
}

fn matches(i: &TrayIcon, nid: &Nid32) -> bool {
    match has_guid(nid) {
        Some(g) => i.guid == Some(g),
        None => i.hwnd == nid.hwnd as isize && i.uid == nid.uid,
    }
}

fn apply(i: &mut TrayIcon, nid: &Nid32) {
    if nid.flags & NIF_MESSAGE != 0 {
        i.callback = nid.callback;
    }
    if nid.flags & NIF_ICON != 0 {
        // the HICON belongs to the app: copy it into an image right away
        i.icon = if nid.hicon == 0 { None } else { unsafe { super::icons::hicon_to_image(HICON(nid.hicon as usize as *mut _), false) } };
    }
    if nid.flags & NIF_TIP != 0 {
        i.tip = wstr(&nid.tip);
    }
    if nid.flags & NIF_STATE != 0 && nid.state_mask & NIS_HIDDEN != 0 {
        i.hidden = nid.state & NIS_HIDDEN != 0;
    }
    // the window / id can change while the GUID stays the same
    if nid.hwnd != 0 {
        i.hwnd = nid.hwnd as isize;
        i.uid = nid.uid;
    }
}

fn notify_icon(message: u32, nid: &Nid32) -> bool {
    let mut icons = ICONS.lock().unwrap();
    let pos = icons.iter().position(|i| matches(i, nid));
    let ok = match (message, pos) {
        (NIM_ADD | NIM_MODIFY, Some(p)) => {
            apply(&mut icons[p], nid);
            true
        }
        // some apps modify an icon they never added: treat it as an add
        (NIM_ADD, None) | (NIM_MODIFY, None) if message == NIM_ADD || nid.flags & NIF_ICON != 0 => {
            let guid = has_guid(nid);
            let id = match guid {
                Some(g) => format!("{g:?}"),
                None => format!("{}:{}", nid.hwnd, nid.uid),
            };
            let mut i = TrayIcon {
                id,
                hwnd: nid.hwnd as isize,
                uid: nid.uid,
                guid,
                callback: 0,
                version: 0,
                icon: None,
                tip: String::new(),
                hidden: false,
            };
            apply(&mut i, nid);
            icons.push(i);
            true
        }
        (NIM_DELETE, Some(p)) => {
            icons.remove(p);
            true
        }
        (NIM_SETVERSION, Some(p)) => {
            icons[p].version = nid.version;
            true
        }
        (_, Some(_)) => true,
        _ => false,
    };
    drop(icons);
    if debug() {
        eprintln!("tray: NIM {message} hwnd={:#x} uid={} flags={:#x} ok={ok} tip={:?}", nid.hwnd, nid.uid, nid.flags, wstr(&nid.tip));
    }
    if ok && message != NIM_SETVERSION {
        changed();
    }
    ok
}

/// Copies a WM_COPYDATA payload into `T` (shorter payloads are zero-filled).
unsafe fn read<T: Copy>(cds: &COPYDATASTRUCT) -> Option<T> {
    if cds.lpData.is_null() || cds.cbData == 0 {
        return None;
    }
    unsafe {
        let mut out: T = std::mem::zeroed();
        let n = (cds.cbData as usize).min(std::mem::size_of::<T>());
        std::ptr::copy_nonoverlapping(cds.lpData as *const u8, &mut out as *mut T as *mut u8, n);
        Some(out)
    }
}

fn makelong(lo: i32, hi: i32) -> isize {
    ((lo as u16 as u32) | ((hi as u16 as u32) << 16)) as i32 as isize
}

/// Windows sends this fixed-width packet as WM_COPYDATA with dwData = 0.
#[repr(C)]
#[derive(Clone, Copy)]
struct AppbarMessage {
    data_size: u32,
    window: u32,
    callback: u32,
    edge: u32,
    rect: RECT,
    param: i64,
    message: u32,
    reserved: u32,
    shared_handle: i64,
    shared_pid: u32,
    reserved_tail: u32,
}

const APPBAR_DATA_SIZE: u32 = std::mem::offset_of!(AppbarMessage, message) as u32;

/// Explorer needs the shared position buffer in its own process. Copy its
/// reply back into the original buffer before returning to SHAppBarMessage.
unsafe fn forward_appbar(explorer: HWND, sender: WPARAM, copy: &COPYDATASTRUCT) -> LRESULT {
    unsafe {
        if copy.cbData as usize == size_of::<AppbarMessage>() && !copy.lpData.is_null() {
            let packet = copy.lpData.cast::<AppbarMessage>().read_unaligned();
            if packet.data_size == APPBAR_DATA_SIZE
                && packet.shared_handle != 0
                && matches!(packet.message, ABM_QUERYPOS | ABM_SETPOS | ABM_GETTASKBARPOS)
            {
                return forward_appbar_position(explorer, sender, packet);
            }
        }
        SendMessageW(explorer, WM_COPYDATA, Some(sender), Some(LPARAM(std::ptr::from_ref(copy) as isize)))
    }
}

unsafe fn forward_appbar_position(explorer: HWND, sender: WPARAM, mut packet: AppbarMessage) -> LRESULT {
    unsafe {
        let mut explorer_pid = 0;
        GetWindowThreadProcessId(explorer, Some(&mut explorer_pid));
        if explorer_pid == 0 {
            return LRESULT(0);
        }

        let original = SHLockShared(HANDLE(packet.shared_handle as isize as *mut _), packet.shared_pid);
        if original.is_null() {
            return LRESULT(0);
        }

        let shared = SHAllocShared(Some(original.cast_const()), APPBAR_DATA_SIZE, explorer_pid);
        if shared.is_invalid() {
            let _ = SHUnlockShared(original);
            return LRESULT(0);
        }

        packet.shared_handle = shared.0 as isize as i64;
        packet.shared_pid = explorer_pid;
        let copy = COPYDATASTRUCT {
            dwData: 0,
            cbData: size_of::<AppbarMessage>() as u32,
            lpData: std::ptr::from_mut(&mut packet).cast(),
        };
        let mut result = SendMessageW(explorer, WM_COPYDATA, Some(sender), Some(LPARAM(&copy as *const _ as isize)));
        if result.0 != 0 {
            let reply = SHLockShared(shared, explorer_pid);
            if reply.is_null() {
                result = LRESULT(0);
            } else {
                std::ptr::copy_nonoverlapping(reply.cast::<u8>(), original.cast(), APPBAR_DATA_SIZE as usize);
                let _ = SHUnlockShared(reply);
            }
        }

        let _ = SHFreeShared(shared, explorer_pid);
        let _ = SHUnlockShared(original);
        result
    }
}

unsafe extern "system" fn tray_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_COPYDATA if lp.0 != 0 => {
                let cds = &*(lp.0 as *const COPYDATASTRUCT);
                match cds.dwData {
                    0 => match super::shell::explorer_tray() {
                        Some(explorer) => forward_appbar(explorer, wp, cds),
                        None => LRESULT(0),
                    },
                    1 => {
                        let Some(d) = read::<TrayData>(cds) else { return LRESULT(0) };
                        if d.signature != TRAY_SIGNATURE {
                            return LRESULT(0);
                        }
                        LRESULT(notify_icon(d.message, &d.nid) as isize)
                    }
                    3 => {
                        // Shell_NotifyIconGetRect: report a small box around where it was clicked
                        let Some(id) = read::<IconIdent>(cds) else { return LRESULT(0) };
                        let (x, y) = *LAST_CLICK.lock().unwrap();
                        match id.message {
                            1 => LRESULT(makelong(x - 12, y - 12)),
                            2 => LRESULT(makelong(x + 12, y + 12)),
                            _ => LRESULT(0),
                        }
                    }
                    // Explorer handles other messages directly.
                    _ => match super::shell::explorer_tray() {
                        Some(ex) => SendMessageW(ex, WM_COPYDATA, Some(wp), Some(lp)),
                        None => LRESULT(0),
                    },
                }
            }
            WM_TIMER if wp.0 == TIMER_ID => {
                // stay first in line for Shell_NotifyIcon, and drop icons of dead apps
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                let removed = {
                    let mut icons = ICONS.lock().unwrap();
                    let before = icons.len();
                    icons.retain(|i| IsWindow(Some(HWND(i.hwnd as *mut _))).as_bool());
                    before != icons.len()
                };
                if removed {
                    changed();
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

unsafe extern "system" fn def_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// Ask every app to (re-)add its tray icons — to whichever Shell_TrayWnd is first.
pub fn broadcast_created() {
    unsafe {
        BROADCASTING.store(true, Ordering::Relaxed);
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        BROADCASTING.store(false, Ordering::Relaxed);
    }
}

/// Explorer restarted (and announced its new taskbar): get in front of it again.
pub fn reassert() {
    let me = window();
    if me == 0 || shutting_down() {
        return;
    }
    unsafe {
        let _ = SetWindowPos(HWND(me as *mut _), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    broadcast_created();
}

/// Creates our Shell_TrayWnd. Must run on a thread with a message loop.
pub unsafe fn create(sink: flume::Sender<OsEvent>) {
    let _ = SINK.set(sink);
    unsafe {
        let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let class = w!("Shell_TrayWnd");
        let wc = WNDCLASSW { lpfnWndProc: Some(tray_proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(h) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            PCWSTR::null(),
            WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            eprintln!("caelum: could not create the tray window");
            return;
        };
        // some apps look for the notification area inside the taskbar
        let child = w!("TrayNotifyWnd");
        let wc2 = WNDCLASSW { lpfnWndProc: Some(def_proc), hInstance: hinst.into(), lpszClassName: child, ..Default::default() };
        RegisterClassW(&wc2);
        let _ = CreateWindowExW(WINDOW_EX_STYLE(0), child, PCWSTR::null(), WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(hinst.into()), None);
        WINDOW.store(h.0 as isize, Ordering::Relaxed);
        let _ = SetTimer(Some(h), TIMER_ID, 1000, None);
        // overlay badges are looked up on the first Shell_TrayWnd too
        super::taskband::claim();
        broadcast_created();
    }
}

/// On exit: remove our tray window and hand every icon back to Explorer.
pub fn release() {
    SHUTDOWN.store(true, Ordering::Relaxed);
    let me = WINDOW.swap(0, Ordering::Relaxed);
    if me != 0 {
        unsafe {
            let _ = SendMessageTimeoutW(HWND(me as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
        }
    }
    broadcast_created();
}

/// Forwards a click on an icon in our popout to its app (as if it was
/// clicked in the notification area). Returns the app's process id.
///
/// A left click lets the app come to the front (it usually opens a window).
/// A right click doesn't: the app's menu then opens without taking the
/// keyboard, so caelum can show it in its own style (see `traymenu`).
pub fn click(id: &str, right: bool) -> Option<u32> {
    let i = ICONS.lock().unwrap().iter().find(|i| i.id == id).cloned()?;
    if i.callback == 0 {
        return None;
    }
    let mut pid = 0u32;
    unsafe {
        let mut pt = POINT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
        *LAST_CLICK.lock().unwrap() = (pt.x, pt.y);
        GetWindowThreadProcessId(HWND(i.hwnd as *mut _), Some(&mut pid));
        if !right {
            // the app needs foreground rights to show its window
            let _ = AllowSetForegroundWindow(pid);
        }
        let v4 = i.version >= 4;
        let post = |event: u32| {
            let (wp, lp) = if v4 {
                (makelong(pt.x, pt.y) as usize, (event & 0xffff | (i.uid & 0xffff) << 16) as isize)
            } else {
                (i.uid as usize, event as isize)
            };
            let _ = PostMessageW(Some(HWND(i.hwnd as *mut _)), i.callback, WPARAM(wp), LPARAM(lp));
        };
        if right {
            post(WM_RBUTTONDOWN);
            post(WM_RBUTTONUP);
            if v4 {
                post(WM_CONTEXTMENU);
            }
        } else {
            post(WM_LBUTTONDOWN);
            post(WM_LBUTTONUP);
            if v4 {
                post(NIN_SELECT);
            }
        }
    }
    if debug() {
        eprintln!("tray: click {} right={right} v{}", i.id, i.version);
    }
    Some(pid)
}
