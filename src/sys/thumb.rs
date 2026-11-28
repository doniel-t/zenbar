//! Live window previews via DWM thumbnails. DWM composites the source window
//! directly into our window at a rect we control, so previews are live and
//! cost us nothing to draw. Called from the UI thread (sends no messages to
//! our own windows).

use super::shell::{Hwnd, hwnd};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::*;

pub struct Thumb {
    pub id: isize,
    pub size: (f32, f32),
}

impl Thumb {
    pub fn new(dest: Hwnd, src: Hwnd) -> Option<Thumb> {
        unsafe {
            let id = DwmRegisterThumbnail(hwnd(dest), hwnd(src)).ok()?;
            let sz = DwmQueryThumbnailSourceSize(id).ok()?;
            if sz.cx <= 0 || sz.cy <= 0 {
                let _ = DwmUnregisterThumbnail(id);
                return None;
            }
            Some(Thumb { id, size: (sz.cx as f32, sz.cy as f32) })
        }
    }

    /// `dest` in physical pixels relative to the destination window.
    /// `crop_top` (0..1) hides the top part of the preview (used while the
    /// popout is still growing so the thumbnail never pokes out of it).
    pub fn update(&self, dest: (f32, f32, f32, f32), crop_top: f32, opacity: f32) {
        let (x, y, w, h) = dest;
        let crop = crop_top.clamp(0.0, 0.999);
        let rc_dest = RECT {
            left: x.round() as i32,
            top: (y + h * crop).round() as i32,
            right: (x + w).round() as i32,
            bottom: (y + h).round() as i32,
        };
        let rc_src = RECT {
            left: 0,
            top: (self.size.1 * crop).round() as i32,
            right: self.size.0 as i32,
            bottom: self.size.1 as i32,
        };
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_RECTSOURCE
                | DWM_TNP_OPACITY
                | DWM_TNP_VISIBLE
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: rc_dest,
            rcSource: rc_src,
            opacity: (opacity.clamp(0.0, 1.0) * 255.0) as u8,
            fVisible: (opacity > 0.01 && rc_dest.bottom > rc_dest.top).into(),
            fSourceClientAreaOnly: false.into(),
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(self.id, &props);
        }
    }
}

impl Drop for Thumb {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.id);
        }
    }
}
