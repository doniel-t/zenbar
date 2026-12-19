//! Is a fullscreen app (game / video) in front? Then that monitor's bar hides.
//!
//! "Fullscreen" means the foreground window covers its whole monitor. Screen
//! overlays do too (the Win+Shift+S snipping screen, screenshot tools): those
//! are skipped, so the bar stays while you snip.

use super::shell::{Hwnd, monitor_of};
use super::windows_list::process_path;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// Screen overlays that cover the monitor without being an app in front,
/// by exe name (lowercase), for when their window style doesn't tell.
const OVERLAY_EXES: [&str; 2] = ["screenclippinghost.exe", "snippingtool.exe"];

/// If the foreground window covers its whole monitor (game / video),
/// returns that monitor's handle.
pub fn fullscreen_monitor(own: &[Hwnd]) -> Option<isize> {
    // SAFETY: no arguments; returns a handle or null.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() || own.contains(&(fg.0 as isize)) {
        return None;
    }
    // SAFETY: no arguments; each returns a handle or null.
    let (shell, desktop) = unsafe { (GetShellWindow(), GetDesktopWindow()) };
    if fg == shell || fg == desktop {
        return None;
    }
    let class = class_name(fg);
    if class == "WorkerW" || class == "Progman" {
        return None;
    }
    let mut r = RECT::default();
    // SAFETY: `r` is a valid out-pointer for the duration of the call.
    if unsafe { GetWindowRect(fg, &mut r) }.is_err() {
        return None;
    }
    let m = monitor_of(fg.0 as isize);
    let covers = r.left <= m.rect.left && r.top <= m.rect.top && r.right >= m.rect.right && r.bottom >= m.rect.bottom;
    if !covers {
        return None;
    }
    let exe = exe_name(fg);
    if is_overlay(ex_style(fg), &exe) {
        log::debug!("fullscreen: skipping overlay {exe} ({class})");
        return None;
    }
    log::debug!("fullscreen: {exe} ({class}) covers its monitor, hiding the bar there");
    Some(m.handle)
}

/// Overlays: floating tool windows, windows that never take focus, and the
/// known screen overlays. Games and video players are none of these.
fn is_overlay(ex_style: u32, exe: &str) -> bool {
    ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || OVERLAY_EXES.contains(&exe)
}

fn class_name(h: HWND) -> String {
    let mut class = [0u16; 64];
    // SAFETY: the buffer is valid and its length is passed with it.
    let n = unsafe { GetClassNameW(h, &mut class) };
    class.get(..n.max(0) as usize).map(String::from_utf16_lossy).unwrap_or_default()
}

fn ex_style(h: HWND) -> u32 {
    // SAFETY: reads a window long; an invalid window just returns 0.
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

/// The window's exe file name, lowercase ("" if unknown).
fn exe_name(h: HWND) -> String {
    let mut pid = 0;
    // SAFETY: `pid` is a valid out-pointer for the duration of the call.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    process_path(pid)
        .and_then(|p| std::path::Path::new(&p).file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_and_videos_are_not_overlays() {
        assert!(!is_overlay(0, "game.exe"));
        assert!(!is_overlay(0, "chrome.exe"));
    }

    #[test]
    fn overlays_are_skipped() {
        assert!(is_overlay(WS_EX_TOOLWINDOW.0, "whatever.exe"));
        assert!(is_overlay(WS_EX_NOACTIVATE.0, "whatever.exe"));
        assert!(is_overlay(0, "screenclippinghost.exe"));
    }
}
