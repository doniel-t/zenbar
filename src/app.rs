//! The shell itself: start-up, one bar + one overlay window per monitor,
//! restarting after display changes, and giving everything back on exit.

use crate::config::Config;
use crate::prefs::Prefs;
use crate::state::{MonitorSlot, Popout, Shell};
use crate::sys::shell::{self as wm, Monitor};
use crate::sys::{self, Cmd, Update};
use crate::{logger, ui};
use gpui::*;
use std::time::Duration;

/// Starts the shell. `wait_for` is the process id of a previous zenbar that
/// is still shutting down (a restart), 0 if unknown.
pub fn run(wait_for: Option<u32>) {
    if let Some(pid) = wait_for {
        wait_for_exit(pid);
    }
    if !take_single_instance(wait_for.is_some()) {
        eprintln!("zenbar is already running");
        return;
    }
    logger::init();
    log::info!("zenbar {} starting", env!("CARGO_PKG_VERSION"));

    let (cfg, config_problem) = Config::load();
    let mut problems: Vec<String> = config_problem.into_iter().collect();
    if sys::hotkey::parse(&cfg.launcher_hotkey).is_none() {
        problems.push(format!("launcher_hotkey \"{}\" isn't a hotkey zenbar understands", cfg.launcher_hotkey));
    }
    let mut prefs = Prefs::load();
    // only release builds register themselves (a `cargo run` debug build
    // shouldn't take over sign-in); Settings can switch it either way
    if !cfg!(debug_assertions) {
        sys::autostart::sync_on_launch(!prefs.autostart_initialized);
        if !prefs.autostart_initialized {
            prefs.autostart_initialized = true;
            prefs.save();
        }
    }
    sys::iconpack::set_enabled(cfg.icon_theme);
    sys::iconpack::set_mono(cfg.icon_mono);
    install_panic_hook();

    Application::new().run(move |cx: &mut App| start(cx, cfg, prefs, problems));
    restore_everything();
}

/// Gives the user their normal desktop back: tray icons, badges, work area
/// and the native taskbar. Safe to call more than once.
fn restore_everything() {
    sys::tray::release();
    sys::taskband::release();
    wm::unregister_appbar();
    wm::restore_taskbar();
}

/// Whatever goes wrong, the taskbar comes back. A panic on any thread ends
/// the whole process: a shell with a dead worker would leave frozen bars on
/// top of the restored taskbar.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        restore_everything();
        default_hook(info);
        log::logger().flush();
        std::process::exit(1);
    }));
}

/// Monitor layout changed (or `> restart`): start a fresh instance, which
/// rebuilds every bar, and quit this one.
pub fn relaunch(cx: &mut App) {
    restore_everything();
    if let Ok(exe) = std::env::current_exe() {
        let pid = std::process::id().to_string();
        if let Err(e) = std::process::Command::new(exe).args(["--wait-for-instance", &pid]).spawn() {
            log::error!("could not restart zenbar: {e}");
        }
    }
    cx.quit();
}

/// Waits (up to 30 s) for the previous instance to exit.
fn wait_for_exit(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    if pid == 0 {
        return;
    }
    // SAFETY: plain FFI calls on a handle we own and close.
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(process, 30_000);
            let _ = CloseHandle(process);
        }
    }
}

/// Takes the single-instance lock; while restarting, keeps trying for a few
/// seconds in case the old instance is slow to let go.
fn take_single_instance(restarting: bool) -> bool {
    let tries = if restarting { 50 } else { 1 };
    for _ in 0..tries {
        if wm::single_instance() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Everything that runs once GPUI is up.
fn start(cx: &mut App, cfg: Config, prefs: Prefs, problems: Vec<String>) {
    if let Err(e) = cx.text_system().add_fonts(ui::retro_fonts()) {
        log::warn!("retro fonts: {e}");
    }
    let (up_tx, up_rx) = flume::unbounded::<Update>();
    if cfg.weather_lat != 0.0 || cfg.weather_lon != 0.0 {
        sys::spawn_weather(up_tx.clone(), cfg.weather_city.clone(), cfg.weather_lat, cfg.weather_lon);
    }
    let cmds = sys::spawn(up_tx, cfg.launcher_hotkey.clone(), cfg.hide_taskbar);
    let shell = cx.new(|_| Shell::new(cfg.clone(), prefs, problems, cmds.clone()));

    // Pump worker updates into the shared state.
    {
        let shell = shell.clone();
        cx.spawn(async move |cx| {
            while let Ok(u) = up_rx.recv_async().await {
                if shell.update(cx, |s, cx| s.apply(u, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    if cfg.hide_taskbar {
        wm::hide_taskbar();
    }

    let displays = cx.displays();
    let mut slots = Vec::new();
    for (index, mon) in wm::monitors().into_iter().enumerate() {
        let display = display_for(&displays, &mon, index);
        if let Some(slot) = open_monitor_windows(cx, &shell, &cmds, &cfg, index, mon, display) {
            slots.push(slot);
        }
    }
    shell.update(cx, |s, _| s.monitors = slots);
    let _ = cmds.send(Cmd::SetOwnWindows(shell.read(cx).own_hwnds()));

    if cfg.hide_on_fullscreen {
        hide_bars_behind_fullscreen_apps(cx, &shell);
    }
    if let Ok(spec) = std::env::var("ZENBAR_DEBUG_OPEN") {
        debug_open(cx, &shell, spec);
    }
    cx.on_app_quit(|_| async {
        restore_everything();
    })
    .detach();
}

/// Where one monitor's two windows go.
#[derive(Debug, PartialEq)]
struct Geometry {
    /// Monitor width in logical pixels.
    logical_w: f32,
    /// Bar window height in logical pixels (bar + edge curves).
    bar_window_h: f32,
    /// Bar height, edge-curve width and edge-curve height in physical pixels.
    bar_px: i32,
    corner_w_px: i32,
    corner_h_px: i32,
    /// The overlay covers the rest of the screen: physical and logical height.
    overlay_px: i32,
    overlay_h: f32,
}

fn geometry(mon: &Monitor, cfg: &Config) -> Geometry {
    let scale = mon.scale.max(0.5);
    let phys_w = mon.rect.right - mon.rect.left;
    let phys_h = mon.rect.bottom - mon.rect.top;
    let corner_w = cfg.corner_width.max(0.0);
    let corner_h = if corner_w > 0.0 { cfg.corner_height.max(0.0) } else { 0.0 };
    let bar_px = (cfg.bar_height * scale).round() as i32;
    let overlay_px = phys_h - bar_px;
    Geometry {
        logical_w: phys_w as f32 / scale,
        bar_window_h: cfg.bar_height + corner_h,
        bar_px,
        corner_w_px: (corner_w * scale).round() as i32,
        corner_h_px: (corner_h * scale).round() as i32,
        overlay_px,
        overlay_h: overlay_px as f32 / scale,
    }
}

/// GPUI's display for a monitor: the one at the same position (in physical
/// or logical pixels), else the one at the same index.
fn display_for(displays: &[std::rc::Rc<dyn PlatformDisplay>], mon: &Monitor, index: usize) -> Option<DisplayId> {
    let scale = mon.scale.max(0.5);
    let (x, y) = (mon.rect.left as f32, mon.rect.top as f32);
    let near = |a: f32, b: f32| (a - b).abs() < 1.5;
    displays
        .iter()
        .find(|d| {
            let o = d.bounds().origin;
            let (dx, dy) = (f32::from(o.x), f32::from(o.y));
            (near(dx, x) && near(dy, y)) || (near(dx, x / scale) && near(dy, y / scale))
        })
        .or_else(|| displays.get(index))
        .map(|d| d.id())
}

/// Opens a monitor's bar and overlay and asks the worker to place them.
fn open_monitor_windows(
    cx: &mut App,
    shell: &Entity<Shell>,
    cmds: &flume::Sender<Cmd>,
    cfg: &Config,
    index: usize,
    mon: Monitor,
    display: Option<DisplayId>,
) -> Option<MonitorSlot> {
    let g = geometry(&mon, cfg);
    let scale = mon.scale.max(0.5);
    let origin = point(px(mon.rect.left as f32 / scale), px(mon.rect.top as f32 / scale));
    let options = |size: Size<Pixels>, show: bool| WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds { origin, size })),
        titlebar: None,
        focus: false,
        show,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: display,
        // The overlay's blur is switched per popout at runtime (Cmd::Accent).
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("zenbar".into()),
        ..Default::default()
    };

    let bar_shell = shell.clone();
    let bar = cx.open_window(options(size(px(g.logical_w), px(g.bar_window_h)), true), move |window, cx| {
        cx.new(|cx| ui::bar::Bar::new(bar_shell, index, window, cx))
    });
    let ov_shell = shell.clone();
    let overlay_px = g.overlay_px;
    let overlay = cx.open_window(options(size(px(g.logical_w), px(g.overlay_h)), false), move |window, cx| {
        cx.new(|cx| ui::overlay::Overlay::new(ov_shell, index, overlay_px, window, cx))
    });
    let (bar, overlay) = match (bar, overlay) {
        (Ok(b), Ok(o)) => (b, o),
        (b, o) => {
            log::error!("could not open the windows for monitor {index}: {:?} {:?}", b.err(), o.err());
            return None;
        }
    };
    let bar_hwnd = bar.update(cx, |_, w, _| wm::gpui_hwnd(w)).ok().flatten();
    let overlay_hwnd = overlay.update(cx, |_, w, _| wm::gpui_hwnd(w)).ok().flatten();
    let (Some(bar_hwnd), Some(overlay_hwnd)) = (bar_hwnd, overlay_hwnd) else {
        log::error!("monitor {index}: no window handle for the bar or overlay");
        return None;
    };

    let r = mon.rect;
    let phys_w = r.right - r.left;
    let _ = cmds.send(Cmd::RegisterAppbar(bar_hwnd, g.bar_px, r));
    let _ = cmds.send(Cmd::Place {
        hwnd: bar_hwnd,
        x: r.left,
        y: r.bottom - g.bar_px - g.corner_h_px,
        w: phys_w,
        h: g.bar_px + g.corner_h_px,
        show: true,
    });
    let _ = cmds.send(Cmd::BarRegion {
        hwnd: bar_hwnd,
        w: phys_w,
        cw: g.corner_w_px,
        ch: g.corner_h_px,
        taper: cfg.corner_taper,
        bar: g.bar_px,
    });
    let _ = cmds.send(Cmd::Place { hwnd: overlay_hwnd, x: r.left, y: r.top, w: phys_w, h: g.overlay_px, show: false });
    Some(MonitorSlot { info: mon, bar_hwnd, overlay_hwnd, logical_w: g.logical_w })
}

/// Hides a monitor's bar while a fullscreen app is in front on it.
fn hide_bars_behind_fullscreen_apps(cx: &mut App, shell: &Entity<Shell>) {
    let mut last: Vec<isize> = Vec::new();
    cx.observe(shell, move |shell, cx| {
        let s = shell.read(cx);
        if s.fullscreen == last {
            return;
        }
        for m in &s.monitors {
            let was = last.contains(&m.info.handle);
            let now = s.fullscreen.contains(&m.info.handle);
            if was != now {
                s.send(if now { Cmd::HideWindow(m.bar_hwnd) } else { Cmd::ShowWindow(m.bar_hwnd, false) });
            }
        }
        last = s.fullscreen.clone();
    })
    .detach();
}

/// Debug aid: `ZENBAR_DEBUG_OPEN=<popout>[:monitor[:x]]` opens a popout a
/// few seconds after start (for automated testing).
fn debug_open(cx: &mut App, shell: &Entity<Shell>, spec: String) {
    let shell = shell.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(3)).await;
        let mut parts = spec.split(':');
        let name = parts.next().unwrap_or("dashboard");
        let mon: usize = parts.next().and_then(|m| m.parse().ok()).unwrap_or(1);
        let at: Option<f32> = parts.next().and_then(|x| x.parse().ok());
        if name == "menu" {
            let _ = shell.update(cx, |s, _| s.show_taskbar_menu(mon));
            return;
        }
        let tab = match name {
            "media-tab" => Some(1),
            "perf" => Some(2),
            _ => None,
        };
        let popout = match name {
            "launcher" => Popout::Launcher,
            "media" => Popout::Media,
            "volume" => Popout::Volume,
            "power" => Popout::Power,
            "performance" => Popout::Performance,
            "network" => Popout::Network,
            "settings" | "tray" => Popout::Settings,
            _ => Popout::Dashboard,
        };
        let _ = shell.update(cx, |s, cx| {
            s.dash_tab_request = tab;
            let x = at.unwrap_or_else(|| s.monitors.get(mon).map_or(800.0, |m| m.logical_w / 2.0));
            s.open(popout, mon, x, cx)
        });
        // stop forcing the tab so it can be switched normally afterwards
        cx.background_executor().timer(Duration::from_millis(500)).await;
        let _ = shell.update(cx, |s, _| s.dash_tab_request = None);
    })
    .detach();
}

#[cfg(test)]
mod tests {
    // (not `super::*`: gpui's glob import brings its own `test` attribute)
    use super::{Config, Monitor, geometry};
    use windows::Win32::Foundation::RECT;

    fn monitor(w: i32, h: i32, scale: f32) -> Monitor {
        Monitor { rect: RECT { left: 0, top: 0, right: w, bottom: h }, scale, ..Default::default() }
    }

    #[test]
    fn geometry_at_150_percent() {
        let cfg = Config { bar_height: 44.0, corner_width: 130.0, corner_height: 120.0, ..Config::default() };
        let g = geometry(&monitor(2560, 1440, 1.5), &cfg);
        assert_eq!(g.bar_px, 66);
        assert_eq!(g.corner_w_px, 195);
        assert_eq!(g.corner_h_px, 180);
        assert_eq!(g.overlay_px, 1440 - 66);
        assert!((g.logical_w - 2560.0 / 1.5).abs() < 1e-3);
        assert_eq!(g.bar_window_h, 164.0);
    }

    #[test]
    fn no_curves_without_corner_width() {
        let cfg = Config { corner_width: 0.0, corner_height: 120.0, ..Config::default() };
        let g = geometry(&monitor(1920, 1080, 1.0), &cfg);
        assert_eq!((g.corner_w_px, g.corner_h_px), (0, 0));
        assert_eq!(g.bar_window_h, cfg.bar_height);
    }
}
