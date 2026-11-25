//! Receiving apps' taskbar overlay badges (ITaskbarList3::SetOverlayIcon) —
//! Discord's red dot, Outlook's unread envelope, Teams' status bubble — the
//! way alternative shells do it (reference: ManagedShell, used by Cairo /
//! RetroBar).
//!
//! An app's in-process ITaskbarList implementation finds the taskbar by the
//! `TaskbandHWND` window property on `Shell_TrayWnd` and sends it private
//! messages. We point that property at our own hidden window while caelum
//! runs (the original value is restored on exit), and receive:
//!
//! | message      | meaning                    | wParam      | lParam                         |
//! |--------------|----------------------------|-------------|--------------------------------|
//! | WM_USER + 79 | overlay icon               | app HWND    | HICON (0 = removed)            |
//! | WM_USER + 85 | overlay description        | app HWND    | shared-memory handle (string)  |
//! | WM_USER + 64 | progress value             | app HWND    | value                          |
//! | WM_USER + 65 | progress state             | app HWND    | TBPFLAG                        |
//!
//! Every taskbar-list message is answered with 0, like ManagedShell does,
//! so apps never wait on us. These are undocumented; verified on this
//! Windows 11 build with tools/overlay-test.ps1.

use super::events::OsEvent;
use super::shell::Hwnd;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{SHLockShared, SHUnlockShared};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const OVERLAY_ICON: u32 = WM_USER + 79;
const OVERLAY_DESC: u32 = WM_USER + 85;
const PROGRESS_VALUE: u32 = WM_USER + 64;
const PROGRESS_STATE: u32 = WM_USER + 65;

static SINK: OnceLock<flume::Sender<OsEvent>> = OnceLock::new();
static RECEIVER: AtomicIsize = AtomicIsize::new(0);
/// TaskbandHWND before we took it over (restored on exit).
static ORIGINAL: AtomicIsize = AtomicIsize::new(0);

fn debug() -> bool {
    std::env::var_os("CAELUM_DEBUG").is_some()
}

fn emit(ev: OsEvent) {
    if let Some(tx) = SINK.get() {
        let _ = tx.send(ev);
    }
}

/// The overlay description lives in shared memory owned by the app's process.
unsafe fn read_description(app: HWND, handle: isize) -> Option<String> {
    if handle == 0 {
        return None;
    }
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(app, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let p = SHLockShared(HANDLE(handle as *mut _), pid);
        if p.is_null() {
            return None;
        }
        let text = PCWSTR(p as *const u16).to_string().ok();
        let _ = SHUnlockShared(p);
        text
    }
}

unsafe extern "system" fn receiver_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let app = wp.0 as isize;
    match msg {
        OVERLAY_ICON => {
            // the HICON belongs to the app; copy it into an image right away
            let icon = if lp.0 == 0 { None } else { unsafe { super::icons::hicon_to_image(HICON(lp.0 as *mut _), false) } };
            if debug() {
                eprintln!("taskband: overlay icon hwnd={app:#x} icon={:#x} decoded={}", lp.0, icon.is_some());
            }
            emit(OsEvent::OverlayIcon(app, icon));
            LRESULT(0)
        }
        OVERLAY_DESC => {
            let text = unsafe { read_description(HWND(app as *mut _), lp.0) };
            if debug() {
                eprintln!("taskband: overlay description hwnd={app:#x} text={text:?}");
            }
            emit(OsEvent::OverlayDescription(app, text.unwrap_or_default()));
            LRESULT(0)
        }
        PROGRESS_VALUE | PROGRESS_STATE => {
            if debug() {
                eprintln!("taskband: progress {} hwnd={app:#x} value={}", if msg == PROGRESS_VALUE { "value" } else { "state" }, lp.0);
            }
            LRESULT(0)
        }
        // the rest of ITaskbarList (tabs, thumbnail buttons, clips, tooltips …)
        m if (WM_USER + 50..=WM_USER + 90).contains(&m) => {
            if debug() {
                eprintln!("taskband: unhandled WM_USER+{} hwnd={app:#x}", m - WM_USER);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Points Shell_TrayWnd's TaskbandHWND at our receiver (again after explorer restarts).
pub fn claim() {
    let me = RECEIVER.load(Ordering::Relaxed);
    if me == 0 {
        return;
    }
    unsafe {
        // apps look it up on the first Shell_TrayWnd: ours while caelum hosts the tray
        let mine = super::tray::window();
        if mine != 0 {
            let _ = SetPropW(HWND(mine as *mut _), w!("TaskbandHWND"), Some(HANDLE(me as *mut _)));
        }
        let Some(tray) = super::shell::explorer_tray() else { return };
        let current = GetPropW(tray, w!("TaskbandHWND")).0 as isize;
        if current != me {
            // remember Explorer's receiver (not a stale one from a crashed caelum)
            if current != 0 && IsWindow(Some(HWND(current as *mut _))).as_bool() {
                ORIGINAL.store(current, Ordering::Relaxed);
            }
            let _ = SetPropW(tray, w!("TaskbandHWND"), Some(HANDLE(me as *mut _)));
            if debug() {
                eprintln!("taskband: TaskbandHWND {current:#x} -> {me:#x}");
            }
        }
    }
}

/// Gives the TaskbandHWND property back to Explorer (on exit).
pub fn release() {
    let original = ORIGINAL.load(Ordering::Relaxed);
    unsafe {
        let Some(tray) = super::shell::explorer_tray() else { return };
        if original != 0 && IsWindow(Some(HWND(original as *mut _))).as_bool() {
            let _ = SetPropW(tray, w!("TaskbandHWND"), Some(HANDLE(original as *mut _)));
        } else {
            // fall back to Explorer's task switcher window, like ManagedShell
            let sw = FindWindowExW(Some(tray), None, w!("ReBarWindow32"), PCWSTR::null())
                .ok()
                .and_then(|rebar| FindWindowExW(Some(rebar), None, w!("MSTaskSwWClass"), PCWSTR::null()).ok());
            match sw {
                Some(h) if !h.is_invalid() => {
                    let _ = SetPropW(tray, w!("TaskbandHWND"), Some(HANDLE(h.0)));
                }
                _ => {
                    let _ = RemovePropW(tray, w!("TaskbandHWND"));
                }
            }
        }
    }
}

/// Ask running apps to re-send their badges (as if their taskbar button had
/// just been created). Not every app responds.
pub fn request_existing(windows: &[Hwnd]) {
    unsafe {
        let msg = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        for h in windows {
            let _ = SendNotifyMessageW(HWND(*h as *mut _), msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// Creates the receiver window. Must run on a thread with a message loop.
pub unsafe fn create(sink: flume::Sender<OsEvent>) {
    let _ = SINK.set(sink);
    unsafe {
        let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let class = w!("caelum-taskband");
        let wc = WNDCLASSW { lpfnWndProc: Some(receiver_proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        if let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("caelum taskband"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None) {
            RECEIVER.store(h.0 as isize, Ordering::Relaxed);
            claim();
        }
    }
}
