//! Converting Win32 icons / bitmaps into gpui images.

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use std::sync::Arc;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

/// Reads a 32-bit HBITMAP into BGRA rows (top-down). Returns (w, h, pixels).
pub unsafe fn bitmap_bgra(hbm: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(hbm.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, hbm, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if lines == 0 {
            return None;
        }
        Some((w as u32, h as u32, buf))
    }
}

/// Turns BGRA pixels into a gpui image (gpui wants BGRA internally).
pub fn render_image(w: u32, h: u32, mut bgra: Vec<u8>, mask_bgra: Option<&[u8]>) -> Option<Arc<RenderImage>> {
    // Icons without an alpha channel: derive alpha from the AND mask.
    let has_alpha = bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    if !has_alpha {
        for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let transparent = mask_bgra.map(|m| m.get(i * 4).copied().unwrap_or(0) != 0).unwrap_or(false);
            px[3] = if transparent { 0 } else { 255 };
        }
    } else {
        // Shell images are premultiplied: un-premultiply.
        for px in bgra.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            if a > 0 && a < 255 {
                for c in &mut px[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
    let img = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(img)])))
}

/// Converts an HICON (and destroys it if `owned`).
pub unsafe fn hicon_to_image(icon: HICON, owned: bool) -> Option<Arc<RenderImage>> {
    unsafe {
        let mut ii = ICONINFO::default();
        let result = if GetIconInfo(icon, &mut ii).is_ok() {
            let color = bitmap_bgra(ii.hbmColor);
            let mask = bitmap_bgra(ii.hbmMask);
            if !ii.hbmColor.is_invalid() {
                let _ = DeleteObject(ii.hbmColor.into());
            }
            if !ii.hbmMask.is_invalid() {
                let _ = DeleteObject(ii.hbmMask.into());
            }
            color.and_then(|(w, h, px)| render_image(w, h, px, mask.as_ref().map(|m| m.2.as_slice())))
        } else {
            None
        };
        if owned {
            let _ = DestroyIcon(icon);
        }
        result
    }
}
