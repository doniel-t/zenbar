#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod config;
mod state;
mod sys;
mod theme;
mod ui;

use gpui::*;
use state::{MonitorSlot, Shell, ShellHandle};
use sys::shell as wm;
use sys::{Cmd, Update};

fn restore_everything() {
    sys::events::restore_taskman();
    sys::tray::release();
    sys::taskband::release();
    wm::unregister_appbar();
    wm::restore_taskbar();
}

/// Monitor layout changed: start a fresh instance (which rebuilds every bar)
/// and quit this one.
pub fn relaunch(cx: &mut App) {
    restore_everything();
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--wait-for-instance").spawn();
    }
    cx.quit();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Diagnostics: print what the right-click menu would show for an app,
    // e.g. `caelum --dump-jumplist msedge`.
    if let Some(i) = args.iter().position(|a| a == "--dump-jumplist") {
        let stem = args.get(i + 1).cloned().unwrap_or_default().to_lowercase();
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let list = sys::jumplist::load(&[stem], None);
        for t in &list.tasks {
            println!("task: {} (icon: {})", t.title, t.icon.is_some());
        }
        for r in &list.recent {
            println!("recent: {}", r.title);
        }
        println!("{} tasks, {} recent", list.tasks.len(), list.recent.len());
        return;
    }
    if args.iter().any(|a| a == "--restore-taskbar") {
        sys::taskband::release();
        // apps whose tray icons died with a crashed caelum add them to Explorer again
        sys::tray::broadcast_created();
        wm::restore_taskbar();
        return;
    }
    let wait = args.iter().any(|a| a == "--wait-for-instance");
    let mut tries = 0;
    while !wm::single_instance() {
        tries += 1;
        if !wait || tries > 50 {
            eprintln!("caelum is already running");
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    let cfg = config::Config::load();
    // only release builds register themselves (a `cargo run` debug build
    // shouldn't take over sign-in); Settings can switch it either way
    if !cfg!(debug_assertions) {
        sys::autostart::sync_on_launch();
    }
    sys::iconpack::set_enabled(cfg.icon_theme);
    sys::iconpack::set_mono(cfg.icon_mono);

    // Whatever happens, give the user their taskbar back.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_everything();
        default_hook(info);
    }));

    Application::new().run(move |cx: &mut App| {
        if let Err(e) = cx.text_system().add_fonts(ui::retro_fonts()) {
            eprintln!("retro fonts: {e}");
        }
        let (up_tx, up_rx) = flume::unbounded::<Update>();
        sys::spawn_weather(up_tx.clone(), cfg.weather_city.clone(), cfg.weather_lat, cfg.weather_lon);
        let worker = sys::spawn(up_tx, cfg.launcher_hotkey.clone(), cfg.hide_taskbar);
        let cmds = worker.cmds.clone();
        let shell = cx.new(|_| Shell::new(cfg.clone(), worker.cmds.clone()));
        cx.set_global(ShellHandle(shell.clone()));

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
            let scale = mon.scale.max(0.5);
            let phys_w = mon.rect.right - mon.rect.left;
            let lw = phys_w as f32 / scale;
            let bar_px = (cfg.bar_height * scale).round() as i32;
            let cw = cfg.corner_width.max(0.0);
            let ch = if cw > 0.0 { cfg.corner_height.max(0.0) } else { 0.0 };
            let cw_px = (cw * scale).round() as i32;
            let corner_px = (ch * scale).round() as i32;
            let phys_h = mon.rect.bottom - mon.rect.top;
            let overlay_px = phys_h - bar_px;
            let overlay_lh = overlay_px as f32 / scale;
            let display = displays.get(index).map(|d| d.id());
            let origin = point(px(mon.rect.left as f32 / scale), px(mon.rect.top as f32 / scale));

            let opts = |size: Size<Pixels>, show: bool, blur: bool| WindowOptions {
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
                window_background: {
                    let _ = blur;
                    WindowBackgroundAppearance::Transparent
                },
                app_id: Some("caelum".into()),
                ..Default::default()
            };

            let bar_shell = shell.clone();
            let bar = cx
                .open_window(opts(size(px(lw), px(cfg.bar_height + ch)), true, false), move |window, cx| {
                    cx.new(|cx| ui::bar::Bar::new(bar_shell, index, window, cx))
                })
                .expect("open bar window");
            let bar_hwnd = bar.update(cx, |_, w, _| wm::gpui_hwnd(w)).ok().flatten().unwrap_or(0);

            let ov_shell = shell.clone();
            let overlay = cx
                .open_window(opts(size(px(lw), px(overlay_lh)), false, true), move |window, cx| {
                    cx.new(|cx| ui::overlay::Overlay::new(ov_shell, index, overlay_px, window, cx))
                })
                .expect("open overlay window");
            let overlay_hwnd = overlay.update(cx, |_, w, _| wm::gpui_hwnd(w)).ok().flatten().unwrap_or(0);

            let r = mon.rect;
            let _ = cmds.send(Cmd::RegisterAppbar(bar_hwnd, bar_px, r));
            let _ = cmds.send(Cmd::Place {
                hwnd: bar_hwnd,
                x: r.left,
                y: r.bottom - bar_px - corner_px,
                w: phys_w,
                h: bar_px + corner_px,
                show: true,
            });
            let _ = cmds.send(Cmd::BarRegion { hwnd: bar_hwnd, w: phys_w, cw: cw_px, ch: corner_px, taper: cfg.corner_taper, bar: bar_px });
            let _ = cmds.send(Cmd::Place {
                hwnd: overlay_hwnd,
                x: r.left,
                y: r.top,
                w: phys_w,
                h: overlay_px,
                show: false,
            });
            slots.push(MonitorSlot { info: mon, bar_hwnd, overlay_hwnd, logical_w: lw });
        }

        shell.update(cx, |s, _| s.monitors = slots);
        let _ = cmds.send(Cmd::SetOwnWindows(shell.read(cx).own_hwnds()));

        // Hide a monitor's bar while a fullscreen app is in front on it.
        if cfg.hide_on_fullscreen {
            let mut last: Option<isize> = None;
            cx.observe(&shell, move |shell, cx| {
                let s = shell.read(cx);
                if s.fullscreen != last {
                    for m in &s.monitors {
                        let was = last == Some(m.info.handle);
                        let now = s.fullscreen == Some(m.info.handle);
                        if was != now {
                            s.send(if now { Cmd::HideWindow(m.bar_hwnd) } else { Cmd::ShowWindow(m.bar_hwnd, false) });
                        }
                    }
                    last = s.fullscreen;
                }
            })
            .detach();
        }

        // Debug aid: CAELUM_DEBUG_OPEN=dashboard|launcher|media|volume|power[:monitor]
        // opens a popout a few seconds after start (for automated testing).
        if let Ok(spec) = std::env::var("CAELUM_DEBUG_OPEN") {
            let shell = shell.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                let mut parts = spec.split(':');
                let name = parts.next().unwrap_or("dashboard");
                let mon = parts.next().unwrap_or("1");
                let at: Option<f32> = parts.next().and_then(|x| x.parse().ok());
                let tab = match name {
                    "media-tab" => Some(1),
                    "perf" => Some(2),
                    _ => None,
                };
                let p = match name {
                    "launcher" => state::Popout::Launcher,
                    "media" => state::Popout::Media,
                    "volume" => state::Popout::Volume,
                    "power" => state::Popout::Power,
                    "performance" => state::Popout::Performance,
                    "network" => state::Popout::Network,
                    "settings" | "tray" => state::Popout::Settings,
                    _ => state::Popout::Dashboard,
                };
                let mon: usize = mon.parse().unwrap_or(1);
                if name == "menu" {
                    let _ = shell.update(cx, |s, _| s.show_taskbar_menu(mon));
                    return;
                }
                let _ = shell.update(cx, |s, cx| {
                    s.dash_tab_request = tab;
                    let x = at.unwrap_or_else(|| s.monitors.get(mon).map(|m| m.logical_w / 2.0).unwrap_or(800.0));
                    s.open(p, mon, x, cx)
                });
                // stop forcing the tab so it can be switched normally afterwards
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let _ = shell.update(cx, |s, _| s.dash_tab_request = None);
            })
            .detach();
        }

        cx.on_app_quit(|_| async {
            restore_everything();
        })
        .detach();

        std::mem::forget(worker);
    });

    restore_everything();
}
