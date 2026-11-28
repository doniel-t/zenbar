//! Start zenbar when the user signs in to Windows: a `zenbar` value under
//! `HKCU\...\CurrentVersion\Run` pointing at the running executable.
//!
//! Task Manager's Startup tab can switch the entry off without removing it
//! (`Explorer\StartupApproved\Run`, first byte odd = disabled), so that is
//! read too, and cleared when zenbar switches autostart on again.

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("zenbar");
/// The entry's name before the rename (moved over once).
const OLD_NAME: PCWSTR = w!("caelum");

/// The command line stored in the Run key under `name`, if any.
fn run_value(name: PCWSTR) -> Option<String> {
    unsafe {
        let mut len: u32 = 0;
        RegGetValueW(HKEY_CURRENT_USER, RUN, name, RRF_RT_REG_SZ, None, None, Some(&mut len)).ok().ok()?;
        let mut buf = vec![0u16; (len as usize).div_ceil(2)];
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
        .ok()
        .ok()?;
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

/// The entry `name` is switched off in Task Manager's Startup tab.
fn disabled_in_task_manager(name: PCWSTR) -> bool {
    unsafe {
        let mut buf = [0u8; 12];
        let mut len = buf.len() as u32;
        let ok = RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED,
            name,
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
        .is_ok();
        ok && len > 0 && buf[0] & 1 == 1
    }
}

fn command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

/// Whether zenbar starts when the user signs in.
pub fn is_enabled() -> bool {
    run_value(NAME).is_some() && !disabled_in_task_manager(NAME)
}

/// Turn starting at sign-in on (for the running executable) or off.
pub fn set(enabled: bool) {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
        if !enabled {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
            return;
        }
        let Some(cmd) = command() else { return };
        let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
        let r = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            REG_SZ.0,
            Some(wide.as_ptr() as *const _),
            (wide.len() * 2) as u32,
        );
        if r.is_err() {
            log::warn!("could not register autostart ({r:?})");
        }
    }
}

/// Called at launch of a release build. The first run switches autostart on;
/// after that the user's choice (Settings) stands, and an existing entry is
/// pointed at this executable in case it moved.
pub fn sync_on_launch(first_run: bool) {
    // zenbar used to be called caelum: its entry moves to the new name, on or off as it was
    if run_value(OLD_NAME).is_some() {
        let was_on = !disabled_in_task_manager(OLD_NAME);
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, OLD_NAME);
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, OLD_NAME);
        }
        set(was_on);
        return;
    }
    if first_run {
        set(true);
        return;
    }
    if let Some(current) = run_value(NAME)
        && Some(current) != command()
        && !disabled_in_task_manager(NAME)
    {
        set(true);
    }
}
