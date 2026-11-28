//! Still snapshots of app windows, shown as the preview of a *minimized*
//! window. DWM renders nothing for minimized windows (and has no public way
//! to hand out the frame the real taskbar uses), so we keep the last frame we
//! saw ourselves: windows are captured while they're visible — when they lose
//! focus, every few seconds while focused, and right before the taskbar
//! minimizes them.

use super::shell::{Hwnd, hwnd};
use gpui::RenderImage;
use image::Frame;
use std::sync::Arc;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsHungAppWindow, IsIconic, IsWindowVisible};

/// Longest side of a stored snapshot (px).
const MAX_SIDE: u32 = 720;
/// PW_RENDERFULLCONTENT: also captures DirectX / Chromium content.
const PW_RENDERFULLCONTENT: u32 = 2;

#[derive(Clone)]
pub struct Snap {
    pub image: Arc<RenderImage>,
    /// Window size (physical px) — the preview keeps its aspect ratio.
    pub size: (f32, f32),
}

/// Capture `h` as it looks right now. None if it's minimized, hidden, hung
/// or renders nothing useful.
pub fn capture(h: Hwnd) -> Option<Snap> {
    unsafe {
        let hw = hwnd(h);
        if h == 0 || IsIconic(hw).as_bool() || !IsWindowVisible(hw).as_bool() || IsHungAppWindow(hw).as_bool() {
            return None;
        }
        let mut wr = RECT::default();
        GetWindowRect(hw, &mut wr).ok()?;
        // the visible frame, without the invisible resize borders / shadow
        let mut fr = RECT::default();
        if DwmGetWindowAttribute(hw, DWMWA_EXTENDED_FRAME_BOUNDS, &mut fr as *mut _ as *mut _, size_of::<RECT>() as u32)
            .is_err()
        {
            fr = wr;
        }
        let (w, hgt) = (wr.right - wr.left, wr.bottom - wr.top);
        if w <= 8 || hgt <= 8 || w > 16384 || hgt > 16384 {
            return None;
        }

        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, hgt);
        let old = SelectObject(mem, bmp.into());
        let printed = PrintWindow(hw, mem, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
        SelectObject(mem, old);

        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -hgt, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * hgt * 4) as usize];
        let lines = GetDIBits(mem, bmp, 0, hgt as u32, Some(buf.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !printed || lines == 0 {
            return None;
        }

        // GDI gives BGRA (what gpui stores) with junk alpha: make it opaque.
        for px in buf.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let full = image::RgbaImage::from_raw(w as u32, hgt as u32, buf)?;
        let (x0, y0) = ((fr.left - wr.left).clamp(0, w - 1) as u32, (fr.top - wr.top).clamp(0, hgt - 1) as u32);
        let cw = ((fr.right - fr.left).max(1) as u32).min(w as u32 - x0);
        let ch = ((fr.bottom - fr.top).max(1) as u32).min(hgt as u32 - y0);
        let frame = image::imageops::crop_imm(&full, x0, y0, cw, ch).to_image();

        // Some apps (protected / GPU-only surfaces) print solid black.
        if is_blank(&frame) {
            return None;
        }

        let scale = (MAX_SIDE as f32 / cw.max(ch) as f32).min(1.0);
        let frame = if scale < 1.0 {
            let (tw, th) = (((cw as f32 * scale).round() as u32).max(1), ((ch as f32 * scale).round() as u32).max(1));
            image::imageops::resize(&frame, tw, th, image::imageops::FilterType::Triangle)
        } else {
            frame
        };
        Some(Snap {
            image: Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(frame)])),
            size: (cw as f32, ch as f32),
        })
    }
}

/// True when (a sample of) the image is all near-black.
fn is_blank(img: &image::RgbaImage) -> bool {
    let (w, h) = img.dimensions();
    let step_x = (w / 24).max(1);
    let step_y = (h / 24).max(1);
    for y in (0..h).step_by(step_y as usize) {
        for x in (0..w).step_by(step_x as usize) {
            let p = img.get_pixel(x, y).0;
            if p[0] > 12 || p[1] > 12 || p[2] > 12 {
                return false;
            }
        }
    }
    true
}

/// Background capture thread: PrintWindow sends messages to the target app,
/// so it never runs on the worker (a slow app would stall the whole bar).
pub fn spawn(updates: flume::Sender<super::Update>) -> flume::Sender<Request> {
    let (tx, rx) = flume::unbounded::<Request>();
    std::thread::Builder::new()
        .name("zenbar-snapshot".into())
        .spawn(move || {
            while let Ok(first) = rx.recv() {
                // coalesce bursts: one capture per window
                let mut batch = vec![first];
                for r in rx.try_iter() {
                    match batch.iter_mut().find(|b| b.hwnd == r.hwnd) {
                        Some(b) => b.then_minimize |= r.then_minimize,
                        None => batch.push(r),
                    }
                }
                for r in batch {
                    if let Some(s) = capture(r.hwnd)
                        && updates.send(super::Update::Snapshot(r.hwnd, s)).is_err()
                    {
                        return;
                    }
                    if r.then_minimize {
                        super::windows_list::activate_or_minimize(r.hwnd, true);
                    }
                }
            }
        })
        .expect("spawn snapshot thread");
    tx
}

/// A window to capture, and whether to minimize it afterwards (clicking the
/// focused app's icon: its last frame is kept for the preview first).
#[derive(Clone, Copy)]
pub struct Request {
    pub hwnd: Hwnd,
    pub then_minimize: bool,
}

impl Request {
    pub fn capture(hwnd: Hwnd) -> Self {
        Request { hwnd, then_minimize: false }
    }
}
