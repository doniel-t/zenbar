//! Receiving apps' taskbar overlay badges (ITaskbarList3::SetOverlayIcon) —
//! Discord's red dot, Outlook's unread envelope, Teams' status bubble — the
//! way alternative shells do it (reference: ManagedShell, used by Cairo /
//! RetroBar).
//!
//! An app's in-process ITaskbarList implementation finds the taskbar by the
//! `TaskbandHWND` window property on `Shell_TrayWnd` and sends it private
//! messages. We point that property at our own hidden window while zenbar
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
//!
//! An ITaskbarList resolves TaskbandHWND once, in `HrInit`, and only looks
//! again after that window is destroyed. So a zenbar restart heals itself,
//! but apps that bound to Explorer before zenbar started (Discord at logon,
//! via Electron's per-window TaskbarHost) keep sending to Explorer's hidden
//! `MSTaskSwWClass`. For those, zenbar hooks Explorer's taskbar thread with
//! `zenbar_hook.dll` (the `hook/` crate), which forwards the same two
//! messages here as WM_APP + 79 / + 85.

use super::events::OsEvent;
use super::shell::Hwnd;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::{SHLockShared, SHUnlockShared};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, s, w};

const OVERLAY_ICON: u32 = WM_USER + 79;
const OVERLAY_DESC: u32 = WM_USER + 85;
const PROGRESS_VALUE: u32 = WM_USER + 64;
const PROGRESS_STATE: u32 = WM_USER + 65;
/// The same two messages, forwarded by the hook in Explorer (see `hook/`).
const FWD_OVERLAY_ICON: u32 = WM_APP + 79;
const FWD_OVERLAY_DESC: u32 = WM_APP + 85;

static SINK: OnceLock<flume::Sender<OsEvent>> = OnceLock::new();
static RECEIVER: AtomicIsize = AtomicIsize::new(0);
/// TaskbandHWND before we took it over (restored on exit).
static ORIGINAL: AtomicIsize = AtomicIsize::new(0);
/// zenbar_hook.dll, loaded into this process once (0 = not found).
static HOOK_MODULE: OnceLock<isize> = OnceLock::new();
/// Explorer's taskband thread we hooked, and its two hooks (0 = none).
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
static HOOK_CALL: AtomicIsize = AtomicIsize::new(0);
static HOOK_GET: AtomicIsize = AtomicIsize::new(0);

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

/// Window procedure of the badge receiver. `wp` is the app's window, `lp` an
/// HICON or a shared-memory handle owned by the app (only read, never kept).
unsafe extern "system" fn receiver_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let app = wp.0 as isize;
    let via = if msg == FWD_OVERLAY_ICON || msg == FWD_OVERLAY_DESC { " (via explorer)" } else { "" };
    match msg {
        OVERLAY_ICON | FWD_OVERLAY_ICON => {
            // the HICON belongs to the app; copy it into an image right away
            let icon =
                if lp.0 == 0 { None } else { unsafe { super::icons::hicon_to_image(HICON(lp.0 as *mut _), false) } };
            log::debug!("taskband: overlay icon{via} hwnd={app:#x} icon={:#x} decoded={}", lp.0, icon.is_some());

            emit(OsEvent::OverlayIcon(app, icon));
            LRESULT(0)
        }
        OVERLAY_DESC | FWD_OVERLAY_DESC => {
            let text = unsafe { read_description(HWND(app as *mut _), lp.0) };
            log::debug!("taskband: overlay description{via} hwnd={app:#x} text={text:?}");

            emit(OsEvent::OverlayDescription(app, text.unwrap_or_default()));
            LRESULT(0)
        }
        PROGRESS_VALUE | PROGRESS_STATE => {
            log::debug!(
                "taskband: progress {} hwnd={app:#x} value={}",
                if msg == PROGRESS_VALUE { "value" } else { "state" },
                lp.0
            );

            LRESULT(0)
        }
        // the rest of ITaskbarList (tabs, thumbnail buttons, clips, tooltips …)
        m if (WM_USER + 50..=WM_USER + 90).contains(&m) => {
            log::debug!("taskband: unhandled WM_USER+{} hwnd={app:#x}", m - WM_USER);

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
        // apps look it up on the first Shell_TrayWnd: ours while zenbar hosts the tray
        let mine = super::tray::window();
        if mine != 0 {
            let _ = SetPropW(HWND(mine as *mut _), w!("TaskbandHWND"), Some(HANDLE(me as *mut _)));
        }
        let Some(tray) = super::shell::explorer_tray() else { return };
        let current = GetPropW(tray, w!("TaskbandHWND")).0 as isize;
        if current != me {
            // remember Explorer's receiver (not a stale one from a crashed zenbar)
            if current != 0 && IsWindow(Some(HWND(current as *mut _))).as_bool() {
                ORIGINAL.store(current, Ordering::Relaxed);
            }
            let _ = SetPropW(tray, w!("TaskbandHWND"), Some(HANDLE(me as *mut _)));
            log::debug!("taskband: TaskbandHWND {current:#x} -> {me:#x}");
        }
    }
    hook_explorer();
}

/// Explorer's own taskband window (its task switcher).
fn explorer_taskband(tray: HWND) -> Option<HWND> {
    unsafe {
        let rebar = FindWindowExW(Some(tray), None, w!("ReBarWindow32"), PCWSTR::null()).ok()?;
        FindWindowExW(Some(rebar), None, w!("MSTaskSwWClass"), PCWSTR::null()).ok().filter(|h| !h.is_invalid())
    }
}

/// zenbar_hook.dll from next to zenbar.exe (cargo builds both into one folder).
fn hook_module() -> Option<HMODULE> {
    let m = *HOOK_MODULE.get_or_init(|| {
        let path = std::env::current_exe().ok().map(|p| p.with_file_name("zenbar_hook.dll"));
        let loaded = path.as_ref().and_then(|p| unsafe { LoadLibraryW(&HSTRING::from(p.as_os_str())).ok() });
        if loaded.is_none() {
            log::warn!(
                "no zenbar_hook.dll next to zenbar.exe ({path:?}): badges of apps started before zenbar are missed"
            );
        }
        loaded.map(|m| m.0 as isize).unwrap_or(0)
    });
    (m != 0).then_some(HMODULE(m as *mut _))
}

/// Hooks the thread of Explorer's taskband, so badges that apps bound to it
/// before zenbar started reach us too (again after Explorer restarts). The
/// hooks belong to the calling thread: call from the long-lived events thread.
fn hook_explorer() {
    if std::env::var_os("ZENBAR_NO_EXPLORER_HOOK").is_some() {
        return;
    }
    let Some(sw) = super::shell::explorer_tray().and_then(explorer_taskband) else { return };
    let tid = unsafe { GetWindowThreadProcessId(sw, None) };
    if tid == 0 || (tid == HOOK_THREAD.load(Ordering::Relaxed) && HOOK_CALL.load(Ordering::Relaxed) != 0) {
        return;
    }
    unhook_explorer(); // Explorer restarted: its old thread is gone
    let Some(module) = hook_module() else { return };
    unsafe {
        let (Some(call), Some(get)) =
            (GetProcAddress(module, s!("zenbar_callwndproc")), GetProcAddress(module, s!("zenbar_getmsgproc")))
        else {
            log::warn!("zenbar_hook.dll lacks its hook procedures");
            return;
        };
        type Proc = unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT;
        // SAFETY: both exports are `extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT` (see hook/src/lib.rs).
        type Raw = unsafe extern "system" fn() -> isize;
        let (call, get) = (std::mem::transmute::<Raw, Proc>(call), std::mem::transmute::<Raw, Proc>(get));
        let inst = Some(HINSTANCE(module.0));
        let hc = SetWindowsHookExW(WH_CALLWNDPROC, Some(call), inst, tid);
        let hg = SetWindowsHookExW(WH_GETMESSAGE, Some(get), inst, tid);
        log::debug!(
            "taskband: hooked explorer taskband {:#x} thread {tid}: callwndproc={} getmessage={}",
            sw.0 as isize,
            hc.is_ok(),
            hg.is_ok()
        );

        HOOK_CALL.store(hc.map(|h| h.0 as isize).unwrap_or(0), Ordering::Relaxed);
        HOOK_GET.store(hg.map(|h| h.0 as isize).unwrap_or(0), Ordering::Relaxed);
        HOOK_THREAD.store(tid, Ordering::Relaxed);
    }
}

fn unhook_explorer() {
    HOOK_THREAD.store(0, Ordering::Relaxed);
    for hook in [&HOOK_CALL, &HOOK_GET] {
        let h = hook.swap(0, Ordering::Relaxed);
        if h != 0 {
            unsafe {
                let _ = UnhookWindowsHookEx(HHOOK(h as *mut _));
            }
        }
    }
}

/// Gives the TaskbandHWND property back to Explorer (on exit).
pub fn release() {
    unhook_explorer();
    let original = ORIGINAL.load(Ordering::Relaxed);
    unsafe {
        let Some(tray) = super::shell::explorer_tray() else { return };
        if original != 0 && IsWindow(Some(HWND(original as *mut _))).as_bool() {
            let _ = SetPropW(tray, w!("TaskbandHWND"), Some(HANDLE(original as *mut _)));
        } else {
            // fall back to Explorer's task switcher window, like ManagedShell
            match explorer_taskband(tray) {
                Some(h) => {
                    let _ = SetPropW(tray, w!("TaskbandHWND"), Some(HANDLE(h.0)));
                }
                None => {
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
pub fn create(sink: flume::Sender<OsEvent>) {
    let _ = SINK.set(sink);
    let receiver = super::window::create(super::window::Spec {
        class: w!("zenbar-taskband"),
        title: w!("zenbar taskband"),
        wndproc: Some(receiver_proc),
        ex_style: WS_EX_TOOLWINDOW,
        style: WS_POPUP,
        parent: None,
    });
    if let Some(h) = receiver {
        RECEIVER.store(h.0 as isize, Ordering::Relaxed);
        claim();
    }
}
