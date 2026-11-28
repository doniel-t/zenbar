//! Placing zenbar's own windows, and placing them *again* a little later.
//!
//! Moving a window onto a monitor with a different DPI makes GPUI apply the
//! system's suggested (rescaled) rect, and the bar's window region can be
//! reset the same way. So every placement is repeated once things settle.

use crate::sys::shell::{self, Hwnd};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

/// A window's client rect in physical pixels.
#[derive(Clone, Copy)]
struct Bounds {
    hwnd: Hwnd,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// The bar's click region: its width, the edge curves and the bar height.
#[derive(Clone, Copy)]
struct Region {
    hwnd: Hwnd,
    w: i32,
    corner_w: i32,
    corner_h: i32,
    taper: f32,
    bar: i32,
}

#[derive(Default)]
pub struct Placements {
    bounds: Vec<(Instant, Bounds)>,
    regions: Vec<(Instant, Region)>,
}

impl Placements {
    /// Make a window topmost and give its client area exactly this rect.
    pub fn place(&mut self, hwnd: Hwnd, x: i32, y: i32, w: i32, h: i32, show: bool) {
        shell::place_topmost(hwnd, x, y, w, h, show);
        let now = Instant::now();
        for ms in [250, 900] {
            self.bounds.push((now + Duration::from_millis(ms), Bounds { hwnd, x, y, w, h }));
        }
    }

    /// Resize a window (the overlay growing to full screen and back).
    pub fn set_client_bounds(&mut self, hwnd: Hwnd, rect: RECT) {
        let b = Bounds { hwnd, x: rect.left, y: rect.top, w: rect.right - rect.left, h: rect.bottom - rect.top };
        // a pending re-placement must not undo this
        for (_, pending) in self.bounds.iter_mut().filter(|(_, p)| p.hwnd == hwnd) {
            *pending = b;
        }
        shell::set_client_bounds(b.hwnd, b.x, b.y, b.w, b.h);
    }

    pub fn bar_region(&mut self, hwnd: Hwnd, w: i32, corner_w: i32, corner_h: i32, taper: f32, bar: i32) {
        shell::set_bar_region(hwnd, w, corner_w, corner_h, taper, bar);
        let region = Region { hwnd, w, corner_w, corner_h, taper, bar };
        self.regions.push((Instant::now() + Duration::from_millis(950), region));
    }

    /// Re-applies placements that are due.
    pub fn tick(&mut self, now: Instant) {
        self.bounds.retain(|(at, b)| {
            let due = now >= *at;
            if due {
                shell::set_client_bounds(b.hwnd, b.x, b.y, b.w, b.h);
            }
            !due
        });
        self.regions.retain(|(at, r)| {
            let due = now >= *at;
            if due {
                shell::set_bar_region(r.hwnd, r.w, r.corner_w, r.corner_h, r.taper, r.bar);
            }
            !due
        });
    }
}
