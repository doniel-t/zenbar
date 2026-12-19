//! Which monitors have a fullscreen app (game / video) in front? Their bars hide.
//!
//! Each monitor is decided by the frontmost real window on it, focused or
//! not: clicking on another screen doesn't bring the bar back over a video
//! playing fullscreen on this one. "Fullscreen" means that window covers its
//! whole monitor. Overlays are looked through: tooltips, notifications, and
//! screen overlays like the Win+Shift+S snipping screen (the bar stays while
//! you snip).

use super::shell::{Hwnd, monitor_of};
use super::windows_list::{all_windows, is_cloaked, process_path};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetClassNameW, GetDesktopWindow, GetShellWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

/// Screen overlays that cover the monitor without being an app in front,
/// by exe name (lowercase), for when their window style doesn't tell.
const OVERLAY_EXES: [&str; 2] = ["screenclippinghost.exe", "snippingtool.exe"];

/// Window classes that are never the app in front: the desktop and menus.
const SKIP_CLASSES: [&str; 3] = ["WorkerW", "Progman", "#32768"];

/// The monitors (handles) whose frontmost window covers them.
pub fn fullscreen_monitors(own: &[Hwnd]) -> Vec<isize> {
    // SAFETY: no arguments; each returns a handle or null.
    let (shell, desktop) = unsafe { (GetShellWindow(), GetDesktopWindow()) };
    let fronts = all_windows().into_iter().filter_map(|h| {
        if own.contains(&(h.0 as isize)) || h == shell || h == desktop || !is_app_window(h) {
            return None;
        }
        let mut r = RECT::default();
        // SAFETY: `r` is a valid out-pointer for the duration of the call.
        if unsafe { GetWindowRect(h, &mut r) }.is_err() || r.right <= r.left || r.bottom <= r.top {
            return None;
        }
        let m = monitor_of(h.0 as isize);
        let covers =
            r.left <= m.rect.left && r.top <= m.rect.top && r.right >= m.rect.right && r.bottom >= m.rect.bottom;
        // the snipping screen covers the monitor but is no app in front
        if covers && OVERLAY_EXES.contains(&exe_name(h).as_str()) {
            return None;
        }
        Some((m.handle, covers))
    });
    let monitors = frontmost_cover(fronts);
    if !monitors.is_empty() {
        log::debug!("fullscreen apps in front on monitors {monitors:?}");
    }
    monitors
}

/// Given the windows front to back as (monitor, covers it), the monitors
/// whose frontmost window covers them.
fn frontmost_cover(fronts: impl Iterator<Item = (isize, bool)>) -> Vec<isize> {
    let mut decided: Vec<isize> = Vec::new();
    let mut covered = Vec::new();
    for (monitor, covers) in fronts {
        if decided.contains(&monitor) {
            continue;
        }
        decided.push(monitor);
        if covers {
            covered.push(monitor);
        }
    }
    covered
}

/// A window an app shows: visible, not minimized, not hidden on another
/// desktop, not the desktop or a menu, and no overlay.
fn is_app_window(h: HWND) -> bool {
    // SAFETY: both only read the state of a window handle (false if invalid).
    let shown = unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() };
    shown && !is_overlay(ex_style(h)) && !SKIP_CLASSES.contains(&class_name(h).as_str()) && !is_cloaked(h)
}

/// Floating tool windows (tooltips…), windows that never take focus
/// (notifications…) and click-through ones. Games and videos are none of these.
fn is_overlay(ex_style: u32) -> bool {
    ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) != 0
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
    fn the_frontmost_window_decides_each_monitor() {
        // monitor 1: a video in front; monitor 2: a normal window in front of
        // a fullscreen one; monitor 3: nothing covering
        let fronts = [(1, true), (2, false), (2, true), (1, false), (3, false)];
        assert_eq!(frontmost_cover(fronts.into_iter()), [1]);
    }

    #[test]
    fn several_monitors_can_be_fullscreen() {
        assert_eq!(frontmost_cover([(1, true), (2, true)].into_iter()), [1, 2]);
        assert!(frontmost_cover(std::iter::empty()).is_empty());
    }

    #[test]
    fn games_and_videos_are_not_overlays() {
        assert!(!is_overlay(0));
        assert!(is_overlay(WS_EX_TOOLWINDOW.0));
        assert!(is_overlay(WS_EX_NOACTIVATE.0));
        assert!(is_overlay(WS_EX_TRANSPARENT.0));
    }
}
