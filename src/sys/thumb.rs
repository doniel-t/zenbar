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

    /// `dest` (x, y, w, h) and `clip` (left, top, right, bottom) in physical
    /// pixels relative to the destination window. Only the part of the
    /// preview inside `clip` is drawn (DWM itself would draw it anywhere, so
    /// this keeps it inside a popout that is still growing or morphing).
    pub fn update(&self, dest: (f32, f32, f32, f32), clip: (f32, f32, f32, f32), opacity: f32) {
        let fitted = fit(dest, clip, self.size);
        let ((dl, dt, dr, db), (sl, st, sr, sb)) = fitted.unwrap_or_default();
        let rc_dest = RECT {
            left: dl.round() as i32,
            top: dt.round() as i32,
            right: dr.round() as i32,
            bottom: db.round() as i32,
        };
        let rc_src = RECT {
            left: sl.round() as i32,
            top: st.round() as i32,
            right: sr.round() as i32,
            bottom: sb.round() as i32,
        };
        let visible = fitted.is_some() && opacity > 0.01;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_RECTSOURCE
                | DWM_TNP_OPACITY
                | DWM_TNP_VISIBLE
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: rc_dest,
            rcSource: rc_src,
            opacity: (opacity.clamp(0.0, 1.0) * 255.0) as u8,
            fVisible: visible.into(),
            fSourceClientAreaOnly: false.into(),
        };
        // SAFETY: `self.id` is a live thumbnail handle (unregistered only in Drop)
        // and `props` outlives the call.
        unsafe {
            let _ = DwmUpdateThumbnailProperties(self.id, &props);
        }
    }
}

type Edges = (f32, f32, f32, f32);

/// The part of `dest` (x, y, w, h) inside `clip` and the matching part of a
/// source of `src` size, both as (left, top, right, bottom). None when
/// nothing is left to draw.
fn fit(dest: (f32, f32, f32, f32), clip: Edges, src: (f32, f32)) -> Option<(Edges, Edges)> {
    let (x, y, w, h) = dest;
    if w < 1.0 || h < 1.0 {
        return None;
    }
    let (l, t) = (x.max(clip.0), y.max(clip.1));
    let (r, b) = ((x + w).min(clip.2), (y + h).min(clip.3));
    if r - l < 1.0 || b - t < 1.0 {
        return None;
    }
    let (fx, fy) = (src.0 / w, src.1 / h);
    Some(((l, t, r, b), ((l - x) * fx, (t - y) * fy, (r - x) * fx, (b - y) * fy)))
}

impl Drop for Thumb {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn inside_the_clip_draws_everything() {
        let got = fit((10.0, 10.0, 100.0, 50.0), (0.0, 0.0, 500.0, 500.0), (200.0, 100.0));
        assert_eq!(got, Some(((10.0, 10.0, 110.0, 60.0), (0.0, 0.0, 200.0, 100.0))));
    }

    #[test]
    fn clipped_sides_crop_the_source_too() {
        // the right half and the top fifth are outside
        let got = fit((0.0, 0.0, 100.0, 50.0), (0.0, 10.0, 50.0, 500.0), (200.0, 100.0));
        assert_eq!(got, Some(((0.0, 10.0, 50.0, 50.0), (0.0, 20.0, 100.0, 100.0))));
    }

    #[test]
    fn outside_draws_nothing() {
        assert_eq!(fit((0.0, 0.0, 100.0, 50.0), (200.0, 0.0, 300.0, 500.0), (200.0, 100.0)), None);
        assert_eq!(fit((0.0, 0.0, 0.0, 50.0), (0.0, 0.0, 300.0, 500.0), (200.0, 100.0)), None);
    }
}
