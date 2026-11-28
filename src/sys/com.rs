//! COM set-up for caelum's threads. Every thread that uses COM calls one of
//! these once, before anything else.

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx,
};

/// Single-threaded apartment: what the shell APIs (`ShellExecute`, shell
/// items, thumbnails, the IME, Windows Search) expect.
pub fn init_sta() {
    // SAFETY: plain FFI call; repeated calls on one thread are harmless
    // (they return S_FALSE).
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if hr.is_err() {
        log::warn!("CoInitializeEx (STA) failed: {hr:?}");
    }
}

/// Multithreaded apartment: for Core Audio and WinRT polling on worker threads.
pub fn init_mta() {
    // SAFETY: as above.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if hr.is_err() {
        log::warn!("CoInitializeEx (MTA) failed: {hr:?}");
    }
}
