//! caelum's hook DLL, loaded into Explorer's taskbar thread with
//! SetWindowsHookEx (see `src/sys/taskband.rs`).
//!
//! An app's ITaskbarList looks up the taskband window once, in `HrInit`, and
//! keeps sending to it while that window exists. Apps that started before
//! caelum (Discord at logon) therefore keep sending their overlay badges to
//! Explorer's hidden `MSTaskSwWClass`, never to caelum. This hook sees those
//! messages on Explorer's thread, before Explorer handles them, and hands a
//! copy to caelum's receiver window synchronously, while the app's icon and
//! shared-memory description are still alive.
//!
//! Runs inside explorer.exe: it must never panic, block for long or keep
//! state that outlives an unhook.

use core::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const OVERLAY_ICON: u32 = WM_USER + 79;
const OVERLAY_DESC: u32 = WM_USER + 85;
/// The receiver tells forwarded copies apart by this offset (WM_APP + 79 / + 85).
const FORWARD_OFFSET: u32 = WM_APP - WM_USER;
const FORWARD_TIMEOUT_MS: u32 = 250;

/// Explorer's taskband window, once seen (saves a class-name lookup).
static TASKBAND: AtomicIsize = AtomicIsize::new(0);

fn wide(s: &str) -> [u16; 32] {
    let mut buf = [0u16; 32];
    for (slot, c) in buf.iter_mut().zip(s.encode_utf16()) {
        *slot = c;
    }
    buf
}

unsafe fn is_taskband(h: HWND) -> bool {
    if h.is_null() {
        return false;
    }
    if TASKBAND.load(Ordering::Relaxed) == h as isize {
        return true;
    }
    let mut class = [0u16; 32];
    let n = unsafe { GetClassNameW(h, class.as_mut_ptr(), class.len() as i32) };
    let want = wide("MSTaskSwWClass");
    let hit = n == 14 && class[..14] == want[..14];
    if hit {
        TASKBAND.store(h as isize, Ordering::Relaxed);
    }
    hit
}

unsafe fn forward(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
    if msg != OVERLAY_ICON && msg != OVERLAY_DESC {
        return;
    }
    unsafe {
        if !is_taskband(h) {
            return;
        }
        let class = wide("caelum-taskband");
        let rx = FindWindowW(class.as_ptr(), core::ptr::null());
        if rx.is_null() {
            return;
        }
        let mut result = 0usize;
        SendMessageTimeoutW(
            rx,
            msg + FORWARD_OFFSET,
            wp,
            lp,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            FORWARD_TIMEOUT_MS,
            &mut result,
        );
    }
}

/// WH_CALLWNDPROC: messages sent to the taskband (from another thread or process).
///
/// # Safety
/// Only Windows calls this, as a hook procedure: `lp` is null or points to a
/// valid `CWPSTRUCT` for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn caelum_callwndproc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && lp != 0 {
            let cwp = &*(lp as *const CWPSTRUCT);
            forward(cwp.hwnd, cwp.message, cwp.wParam, cwp.lParam);
        }
        CallNextHookEx(core::ptr::null_mut(), code, wp, lp)
    }
}

/// WH_GETMESSAGE: messages posted to the taskband (taken off the queue once).
///
/// # Safety
/// Only Windows calls this, as a hook procedure: `lp` is null or points to a
/// valid `MSG` for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn caelum_getmsgproc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && wp == PM_REMOVE as usize && lp != 0 {
            let m = &*(lp as *const MSG);
            forward(m.hwnd, m.message, m.wParam, m.lParam);
        }
        CallNextHookEx(core::ptr::null_mut(), code, wp, lp)
    }
}
