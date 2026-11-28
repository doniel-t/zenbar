//! Creating zenbar's own invisible Win32 windows (shell hook, tray host,
//! badge receiver). They only exist to receive messages, on the thread that
//! creates them, which must run a message loop.

use windows::Win32::Foundation::{ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW, WNDPROC,
};
use windows::core::PCWSTR;

/// One window to create.
pub struct Spec {
    pub class: PCWSTR,
    pub title: PCWSTR,
    pub wndproc: WNDPROC,
    pub ex_style: WINDOW_EX_STYLE,
    pub style: WINDOW_STYLE,
    pub parent: Option<HWND>,
}

/// Registers the window class (once) and creates a zero-sized window of it.
/// Failures are logged and give `None`.
pub fn create(spec: Spec) -> Option<HWND> {
    let name = || unsafe { spec.class.to_string() }.unwrap_or_default();
    // SAFETY: `spec.class` and `spec.title` are static wide strings (`w!`), the
    // window procedure is a valid `extern "system"` fn, and the class struct
    // outlives the call.
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: spec.wndproc,
            hInstance: instance.into(),
            lpszClassName: spec.class,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            log::error!("could not register window class {}: {:?}", name(), GetLastError());
            return None;
        }
        let window = CreateWindowExW(
            spec.ex_style,
            spec.class,
            spec.title,
            spec.style,
            0,
            0,
            0,
            0,
            spec.parent,
            None,
            Some(instance.into()),
            None,
        );
        match window {
            Ok(h) => Some(h),
            Err(e) => {
                log::error!("could not create the {} window: {e}", name());
                None
            }
        }
    }
}
