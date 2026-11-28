//! Low-level window-manager glue: appbar registration, native taskbar
//! hiding (with crash-safe restore), topmost placement and focus tricks.

use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA,
    SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub type Hwnd = isize;

pub fn hwnd(h: Hwnd) -> HWND {
    HWND(h as *mut _)
}

/// Extract the Win32 HWND of a gpui window.
pub fn gpui_hwnd(window: &gpui::Window) -> Option<Hwnd> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Monitor {
    /// HMONITOR
    pub handle: isize,
    /// Full monitor rect in physical pixels.
    pub rect: RECT,
    /// Work area in physical pixels.
    pub work: RECT,
    /// DPI scale (1.0 = 96 dpi).
    pub scale: f32,
    /// The panel's physical pixel density (from its EDID); 0 if unknown.
    pub raw_dpi: f32,
    /// Hash of the monitor's device path: stays the same for one physical
    /// screen on one port, across resolution and arrangement changes.
    /// 0 if Windows didn't say.
    pub device_id: u64,
}

/// FNV-1a: a tiny hash that never changes between Rust versions (stored on disk).
fn stable_hash(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The device path of the monitor attached as `adapter_device` (`\\.\DISPLAY1`).
fn monitor_device_path(adapter_device: &[u16]) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW};
    let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    // SAFETY: `adapter_device` is a NUL-terminated buffer from GetMonitorInfoW; `dd` is sized.
    let ok = unsafe { EnumDisplayDevicesW(PCWSTR(adapter_device.as_ptr()), 0, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME) };
    let len = dd.DeviceID.iter().position(|&c| c == 0).unwrap_or(dd.DeviceID.len());
    (ok.as_bool() && len > 0).then(|| String::from_utf16_lossy(&dd.DeviceID[..len]))
}

unsafe extern "system" fn monitor_proc(
    hmon: windows::Win32::Graphics::Gdi::HMONITOR,
    _hdc: windows::Win32::Graphics::Gdi::HDC,
    _rc: *mut RECT,
    lparam: LPARAM,
) -> windows::core::BOOL {
    // SAFETY: `lparam` is the `&mut Vec` `monitors()` passed to
    // EnumDisplayMonitors, which only calls this before it returns.
    unsafe {
        let v = &mut *(lparam.0 as *mut Vec<windows::Win32::Graphics::Gdi::HMONITOR>);
        v.push(hmon);
    }
    windows::core::BOOL(1)
}

fn monitor_info(hmon: windows::Win32::Graphics::Gdi::HMONITOR) -> Monitor {
    unsafe {
        let mut ex = windows::Win32::Graphics::Gdi::MONITORINFOEXW::default();
        ex.monitorInfo.cbSize = size_of::<windows::Win32::Graphics::Gdi::MONITORINFOEXW>() as u32;
        let _ = GetMonitorInfoW(hmon, &mut ex as *mut _ as *mut MONITORINFO);
        let info = ex.monitorInfo;
        let device_id = monitor_device_path(&ex.szDevice).map_or(0, |p| stable_hash(p.to_lowercase().into_bytes()));
        let (mut dx, mut dy) = (96u32, 96u32);
        let r = windows::Win32::UI::HiDpi::GetDpiForMonitor(
            hmon,
            windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI,
            &mut dx,
            &mut dy,
        );
        let _ = r;
        let (mut rx, mut ry) = (0u32, 0u32);
        if windows::Win32::UI::HiDpi::GetDpiForMonitor(hmon, windows::Win32::UI::HiDpi::MDT_RAW_DPI, &mut rx, &mut ry)
            .is_err()
        {
            rx = 0;
        }
        Monitor {
            handle: hmon.0 as isize,
            rect: info.rcMonitor,
            work: info.rcWork,
            scale: dx as f32 / 96.0,
            raw_dpi: rx as f32,
            device_id,
        }
    }
}

/// All monitors, in the same order gpui assigns `DisplayId`s.
pub fn monitors() -> Vec<Monitor> {
    let mut v: Vec<windows::Win32::Graphics::Gdi::HMONITOR> = Vec::new();
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::EnumDisplayMonitors(
            None,
            None,
            Some(monitor_proc),
            LPARAM(&mut v as *mut _ as isize),
        );
    }
    v.into_iter().map(monitor_info).collect()
}

/// Monitor under the mouse cursor.
pub fn cursor_monitor() -> isize {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY).0 as isize
    }
}

pub fn monitor_handle_of(h: Hwnd) -> isize {
    unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST).0 as isize }
}

pub fn monitor_of(h: Hwnd) -> Monitor {
    unsafe { monitor_info(MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTOPRIMARY)) }
}

/// Non-client insets (left, top, right, bottom) gpui leaves around the client
/// area. Even with no visible frame, the window keeps an invisible resize
/// border, so the client area is smaller than the window rect.
pub fn client_insets(h: Hwnd) -> (i32, i32, i32, i32) {
    unsafe {
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        if GetWindowRect(hwnd(h), &mut wr).is_err() || GetClientRect(hwnd(h), &mut cr).is_err() {
            return (0, 0, 0, 0);
        }
        let mut origin = POINT::default();
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd(h), &mut origin);
        (origin.x - wr.left, origin.y - wr.top, wr.right - (origin.x + cr.right), wr.bottom - (origin.y + cr.bottom))
    }
}

/// Make a window topmost and place it so that its *client area* covers
/// exactly (x, y, w, h) in physical pixels.
pub fn place_topmost(h: Hwnd, x: i32, y: i32, w: i32, height: i32, show: bool) {
    unsafe {
        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd(h),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            size_of_val(&pref) as u32,
        );
        // No 1px DWM accent border around our windows.
        let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(
            hwnd(h),
            windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR,
            &none as *const _ as *const _,
            4,
        );
        let ex = GetWindowLongPtrW(hwnd(h), GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd(h), GWL_EXSTYLE, ex | (WS_EX_TOOLWINDOW.0 as isize) | (WS_EX_TOPMOST.0 as isize));
        let mut flags = SWP_NOACTIVATE | SWP_FRAMECHANGED;
        if show {
            flags |= SWP_SHOWWINDOW;
        }
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), x, y, w, height, flags);
        let (l, t, r, b) = client_insets(h);
        if l != 0 || t != 0 || r != 0 || b != 0 {
            let _ = SetWindowPos(
                hwnd(h),
                Some(HWND_TOPMOST),
                x - l,
                y - t,
                w + l + r,
                height + t + b,
                SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS(0) },
            );
        }
    }
}

/// Resize or reposition the client area without changing activation or stacking.
pub fn set_client_bounds(h: Hwnd, x: i32, y: i32, w: i32, height: i32) {
    let (l, t, r, b) = client_insets(h);
    unsafe {
        let _ = SetWindowPos(hwnd(h), None, x - l, y - t, w + l + r, height + t + b, SWP_NOACTIVATE | SWP_NOZORDER);
    }
}

pub fn show(h: Hwnd, activate: bool) {
    unsafe {
        let _ = ShowWindow(hwnd(h), if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
        let _ = SetWindowPos(
            hwnd(h),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | if activate { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOACTIVATE },
        );
        if activate {
            force_foreground(h);
        }
    }
}

pub fn hide(h: Hwnd) {
    unsafe {
        let _ = ShowWindow(hwnd(h), SW_HIDE);
    }
}

pub fn is_visible(h: Hwnd) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() }
}

/// SetForegroundWindow that also works when another process is in front.
pub fn force_foreground(h: Hwnd) {
    unsafe {
        let target = hwnd(h);
        let fg = GetForegroundWindow();
        if fg == target {
            return;
        }
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0
            && fg_thread != me
            && windows::Win32::System::Threading::AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = SetForegroundWindow(target);
        let _ = BringWindowToTop(target);
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(target));
        if attached {
            let _ = windows::Win32::System::Threading::AttachThreadInput(me, fg_thread, false);
        }
    }
}

// ---------------------------------------------------------------------------
// Appbar: reserve space at the bottom of the screen so maximized windows
// don't cover the bar.
// ---------------------------------------------------------------------------

/// Our registered appbars (unregistered on exit).
static APPBARS: Mutex<Vec<Hwnd>> = Mutex::new(Vec::new());

/// Physical pixels maximized windows may extend under the bar: their 1px
/// bottom border then sits behind the bar instead of drawing a line on top of it.
const APPBAR_OVERLAP_PX: i32 = 2;

/// Registers `h` as a bottom appbar of `height_px` physical pixels on `mon`,
/// so the work area (where maximized windows go) ends at the bar's top.
///
/// The bar never moves, so appbar notifications (`uCallbackMessage`) aren't
/// handled; monitor changes restart caelum instead.
pub fn register_appbar(h: Hwnd, height_px: i32, mon: RECT) {
    let height_px = (height_px - APPBAR_OVERLAP_PX).max(1);
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd(h),
            uCallbackMessage: WM_APP + 0x42,
            uEdge: ABE_BOTTOM,
            rc: RECT { left: mon.left, top: mon.bottom - height_px, right: mon.right, bottom: mon.bottom },
            lParam: LPARAM(0),
        };
        SHAppBarMessage(ABM_NEW, &mut abd);
        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        abd.rc.top = abd.rc.bottom - height_px;
        SHAppBarMessage(ABM_SETPOS, &mut abd);
        super::lock(&APPBARS).push(h);
    }
}

pub fn unregister_appbar() {
    for h in super::lock(&APPBARS).drain(..) {
        unsafe {
            let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd(h), ..Default::default() };
            SHAppBarMessage(ABM_REMOVE, &mut abd);
        }
    }
}

// ---------------------------------------------------------------------------
// Native taskbar hiding. The original auto-hide state is written to disk
// before anything is changed so a crash can always be undone with
// `caelum --restore-taskbar` (or simply by starting caelum again).
// ---------------------------------------------------------------------------

fn restore_file() -> std::path::PathBuf {
    crate::config::dir().join("taskbar_restore")
}

fn taskbar_state() -> u32 {
    unsafe {
        let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
        SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32
    }
}

fn set_taskbar_state(state: u32) {
    unsafe {
        let mut abd =
            APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, lParam: LPARAM(state as isize), ..Default::default() };
        if let Some(tray) = explorer_tray() {
            abd.hWnd = tray;
        }
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

/// Explorer's taskbar window (caelum registers its own Shell_TrayWnd for tray icons).
pub fn explorer_tray() -> Option<HWND> {
    let mine = super::tray::window();
    unsafe {
        let mut after: Option<HWND> = None;
        for _ in 0..8 {
            let h = FindWindowExW(None, after, w!("Shell_TrayWnd"), PCWSTR::null()).ok()?;
            if h.is_invalid() {
                return None;
            }
            if h.0 as isize != mine {
                return Some(h);
            }
            after = Some(h);
        }
        None
    }
}

fn for_each_taskbar(mut f: impl FnMut(HWND)) {
    unsafe {
        if let Some(tray) = explorer_tray() {
            f(tray);
        }
        // Collect first, act afterwards: showing / hiding changes the z-order,
        // which would make a FindWindowEx walk bounce between windows forever.
        let mut found: Vec<HWND> = Vec::new();
        let mut after: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) {
            if h.is_invalid() || found.contains(&h) || found.len() > 16 {
                break;
            }
            found.push(h);
            after = Some(h);
        }
        for h in found {
            f(h);
        }
    }
}

pub fn hide_taskbar() {
    let path = restore_file();
    if !path.exists() {
        let _ = std::fs::write(&path, taskbar_state().to_string());
    }
    set_taskbar_state(ABS_AUTOHIDE);
    enforce_taskbar_hidden();
}

/// Called periodically: explorer re-shows the taskbar after restarts.
pub fn enforce_taskbar_hidden() {
    for_each_taskbar(|h| unsafe {
        if IsWindowVisible(h).as_bool() {
            let _ = ShowWindow(h, SW_HIDE);
        }
    });
}

pub fn restore_taskbar() {
    let t = std::time::Instant::now();
    let log = |m: &str| log::debug!("restore [{:?}] {m}", t.elapsed());
    let path = restore_file();
    log(&format!("file {path:?}"));
    let original = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<u32>().ok());
    if let Some(state) = original {
        log("set state");
        set_taskbar_state(state);
    }
    log("show taskbars");
    for_each_taskbar(|h| unsafe {
        log(&format!("  show {:?}", h.0));
        let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(h, None, true); // give it its normal shape back
        let _ = ShowWindow(h, SW_SHOWNA);
    });
    log("done showing");
    let _ = std::fs::remove_file(path);
    // Ask explorer to recompute the work area.
    unsafe {
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(SPI_SETWORKAREA.0 as usize), LPARAM(0));
    }
}

/// Returns false if another caelum instance is already running.
pub fn single_instance() -> bool {
    unsafe {
        let _ = CreateMutexW(None, true, w!("Local\\caelum-shell-single-instance"));
        windows::Win32::Foundation::GetLastError() != windows::Win32::Foundation::ERROR_ALREADY_EXISTS
    }
}

/// If the foreground window covers its whole monitor (game / video),
/// returns that monitor's handle.
pub fn fullscreen_monitor(own: &[Hwnd]) -> Option<isize> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || own.contains(&(fg.0 as isize)) {
            return None;
        }
        let shell = GetShellWindow();
        let desktop = GetDesktopWindow();
        if fg == shell || fg == desktop {
            return None;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(fg, &mut class);
        let class = String::from_utf16_lossy(&class[..n as usize]);
        if class == "WorkerW" || class == "Progman" {
            return None;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return None;
        }
        let m = monitor_of(fg.0 as isize);
        (r.left <= m.rect.left && r.top <= m.rect.top && r.right >= m.rect.right && r.bottom >= m.rect.bottom)
            .then_some(m.handle)
    }
}

/// The edge curve: a tapered superellipse (exponent `taper`, default 0.5). It runs almost
/// straight up the screen edge, bends tightly in the corner and fades into a
/// long flat tail along the bar — thick in the corner, hair-thin at the ends,
/// meeting both edges tangentially. Points go from the bar end (cw, ch) up to
/// the screen edge (0, 0). Shared by the renderer and the click region.
pub fn edge_curve(cw: f32, ch: f32, taper: f32, samples: usize) -> Vec<(f32, f32)> {
    // superellipse |u/cw|^n + |v/ch|^n = 1; smaller n = thinner tails
    let exp = 2.0 / taper.clamp(0.3, 2.0);
    (0..=samples)
        .map(|i| {
            let t = (i as f32 / samples as f32) * std::f32::consts::FRAC_PI_2;
            let u = cw * t.cos().max(0.0).powf(exp);
            let v = ch * t.sin().max(0.0).powf(exp);
            (u, ch - v)
        })
        .collect()
}

/// Rough size of the thick part of the curve (keeps popouts clear of it).
pub fn edge_bulge(cw: f32) -> f32 {
    cw * 0.25
}

/// Shapes the bar window: the bar rect plus the two edge curves. Clicks
/// outside this shape fall through to the windows underneath.
pub fn set_bar_region(h: Hwnd, w: i32, cw: i32, ch: i32, taper: f32, bar: i32) {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let rgn = CreateRectRgn(0, ch, w, ch + bar);
        if cw > 0 && ch > 0 {
            for mirror in [false, true] {
                let fx = |x: f32| if mirror { w as f32 - x } else { x };
                let mut pts = vec![POINT { x: fx(0.0) as i32, y: ch + 1 }];
                for (x, y) in edge_curve(cw as f32, ch as f32, taper, 96) {
                    pts.push(POINT { x: fx(x).round() as i32, y: y.round() as i32 });
                }
                let c = CreatePolygonRgn(&pts, WINDING);
                let _ = CombineRgn(Some(rgn), Some(rgn), Some(c), RGN_OR);
                let _ = DeleteObject(c.into());
            }
        }
        // Region coordinates are relative to the window rect, not the client area.
        let (l, t, _, _) = client_insets(h);
        let _ = OffsetRgn(rgn, l, t);
        // on success Windows owns the region; otherwise it's ours to free
        if SetWindowRgn(hwnd(h), Some(rgn), true) == 0 {
            let _ = DeleteObject(rgn.into());
        }
    }
}

/// Put `h` back on top of the topmost band (keeps the bar above the overlay).
pub fn raise(h: Hwnd) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Sets the DWM accent of a window: plain blur-behind (`blur = true`) or fully
/// transparent. The tint is ARGB-less ABGR as DWM expects.
pub fn set_accent(h: Hwnd, blur: bool) {
    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        gradient: u32,
        animation: u32,
    }
    #[repr(C)]
    struct CompositionData {
        attrib: u32,
        data: *mut core::ffi::c_void,
        size: usize,
    }
    type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> windows::core::BOOL;
    unsafe {
        let Ok(user32) = windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("user32.dll")) else {
            return;
        };
        let Some(f) = windows::Win32::System::LibraryLoader::GetProcAddress(
            user32,
            windows::core::s!("SetWindowCompositionAttribute"),
        ) else {
            return;
        };
        // SAFETY: SetWindowCompositionAttribute (undocumented, in user32 since
        // Windows 7) has exactly the `SetWca` signature; `data` and `policy`
        // outlive the call.
        let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, SetWca>(f);
        // 3 = ACCENT_ENABLE_BLURBEHIND (plain blur, no acrylic noise/luminosity)
        // 2 = ACCENT_ENABLE_TRANSPARENTGRADIENT with a fully transparent color
        // Blur: acrylic (4) with an almost clear tint. (Plain blur-behind, 3,
        // renders black behind DirectComposition windows like gpui's.)
        // No blur: transparent gradient (2) with flags = 2, i.e. "use our fully
        // transparent color" — without the flag DWM fills with the accent color.
        let mut policy = if blur {
            AccentPolicy { state: 4, flags: 0, gradient: 0x0800_0000, animation: 0 }
        } else {
            AccentPolicy { state: 2, flags: 2, gradient: 0, animation: 0 }
        };
        let mut data = CompositionData {
            attrib: 19, // WCA_ACCENT_POLICY
            data: &mut policy as *mut _ as *mut _,
            size: size_of::<AccentPolicy>(),
        };
        let _ = f(hwnd(h), &mut data);
    }
}

#[cfg(test)]
mod tests {
    use super::edge_curve;

    #[test]
    fn edge_curve_runs_from_the_bar_to_the_screen_edge() {
        let pts = edge_curve(130.0, 120.0, 0.35, 64);
        assert_eq!(pts.len(), 65);
        let (x0, y0) = pts[0];
        let (x1, y1) = *pts.last().unwrap();
        assert!((x0 - 130.0).abs() < 1e-3 && (y0 - 120.0).abs() < 1e-3, "starts at the bar end");
        assert!(x1.abs() < 1e-3 && y1.abs() < 1e-3, "ends at the top of the screen edge");
        // monotonic: x shrinks while y climbs
        assert!(pts.windows(2).all(|w| w[1].0 <= w[0].0 + 1e-4 && w[1].1 <= w[0].1 + 1e-4));
    }
}
