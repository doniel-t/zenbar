//! Background worker: owns every slow / blocking OS call so the UI thread
//! only ever renders. It pushes `Update`s to the UI and executes `Cmd`s.

pub mod apps;
pub mod audio;
pub mod autostart;
pub mod desktops;
pub mod events;
pub mod extras;
pub mod files;
pub mod hotkey;
pub mod iconpack;
pub mod jreading;
pub mod icons;
pub mod jumplist;
pub mod keyboard;
pub mod media;
pub mod menu;
pub mod mixer;
pub mod netstats;
pub mod network;
pub mod pinned;
pub mod sensors;
pub mod weather;
pub mod power;
pub mod profile;
pub mod shell;
pub mod snapshot;
pub mod stats;
pub mod taskband;
pub mod tempo;
pub mod tray;
pub mod traymenu;
pub mod thumb;
pub mod windows_list;

use events::OsEvent;
use shell::Hwnd;
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx};

pub enum Update {
    Windows(Vec<windows_list::WinInfo>),
    Active(Hwnd),
    Desktops(desktops::Desktops),
    Stats(stats::Stats),
    Volume(Option<stats::Volume>),
    Media(Option<media::Media>),
    Apps(Vec<apps::AppEntry>),
    /// File search results for the launcher, and the query they answer.
    Files(String, Vec<files::FileHit>),
    /// Launcher thumbnails (path, image).
    Thumbs(Vec<(String, std::sync::Arc<gpui::RenderImage>)>),
    /// The reaction image folder's files.
    Reactions(Vec<extras::Reaction>),
    /// Windows clipboard history, or why it can't be shown.
    ClipHistory(Result<Vec<extras::ClipEntry>, String>),
    /// Dictionary entries for a query.
    Jisho(String, Vec<extras::Word>),
    /// A tray icon's own menu, read so caelum can show it (see `traymenu`).
    TrayMenu(traymenu::TrayMenu),
    /// DeepL's translation of a query (or why there isn't one).
    Translation(String, Result<extras::Translation, String>),
    /// Launcher hotkey, with the monitor under the cursor.
    Hotkey(isize),
    /// Monitor that currently has a fullscreen app in front, if any.
    Fullscreen(Option<isize>),
    /// Windows currently asking for attention.
    Flashing(Vec<Hwnd>),
    DisplayChanged,
    Network(network::Net),
    Mixer(Vec<mixer::AppVolume>),
    Pinned(Vec<pinned::Pinned>),
    Weather(weather::Weather),
    OpenTaskbarSettings(usize),
    /// A right-click menu to show (drawn by the UI).
    Menu(menu::MenuData),
    Throughput(netstats::Throughput),
    /// An app's taskbar overlay badge image (None = removed).
    OverlayIcon(Hwnd, Option<std::sync::Arc<gpui::RenderImage>>),
    OverlayDescription(Hwnd, String),
    /// Apps' notification-area icons.
    Tray(Vec<tray::TrayIcon>),
    /// None = no Wi-Fi adapter.
    Wifi(Option<Vec<netstats::WifiNet>>),
    Quit,
    Disk(sensors::Disk),
    /// Installed input languages and the active one.
    Keyboard(keyboard::Keyboard),
    /// Last seen frame of a window (the preview while it's minimized).
    Snapshot(Hwnd, snapshot::Snap),
}

#[derive(Debug)]
pub enum Cmd {
    Media(media::MediaCmd),
    SetVolume(f32),
    ToggleMute,
    SwitchDesktop(usize),
    DesktopDelta(i32),
    Focus(Hwnd, bool),
    Close(Hwnd),
    Launch(String),
    /// Open a file / shortcut / URI with the shell.
    LaunchPath(String),
    /// Search indexed files by name (answered with `Update::Files`).
    SearchFiles(String),
    /// Show a file in Explorer.
    Reveal(String),
    /// Make thumbnails for these paths (answered with `Update::Thumbs`).
    Thumbs(Vec<String>),
    ListReactions(String),
    ClipHistory,
    ClipUse(String),
    ClipDelete(String),
    /// Look a word up (and translate it with this DeepL key, if not empty).
    Jisho(String, String),
    /// Put a file on the clipboard (owner window for the clipboard).
    CopyFile(String, Hwnd),
    RunAsAdmin(String),
    OpenWith(String),
    Terminal(String),
    SetAppVolume(u32, f32),
    /// The network panel opened / closed (Wi-Fi scanning only runs while open).
    WifiPanel(bool),
    /// Connect to a Wi-Fi network (saved profile), or open Windows' Wi-Fi list.
    WifiConnect { profile: Option<String> },
    /// Right-click on the bar background.
    TaskbarMenu { monitor: usize },
    /// Right-click on the sound / network icons (Windows' own items).
    QuickMenu(menu::Quick),
    /// Right-click on the music pill.
    MediaMenu { playing: bool },
    /// The UI's choice for a menu (None = dismissed).
    MenuPick(u64, Option<u32>),
    /// Right-click on an app icon.
    AppMenu { windows: Vec<Hwnd>, lnk: Option<String>, exe: Option<String>, name: String, stems: Vec<String> },
    ToggleAppMute(u32),
    Power(power::PowerAction),
    SetOwnWindows(Vec<Hwnd>),
    /// Window management of our own gpui windows is done from the worker
    /// thread so Win32 never re-enters gpui's window procedure mid-frame.
    ShowWindow(Hwnd, bool),
    HideWindow(Hwnd),
    Place { hwnd: Hwnd, x: i32, y: i32, w: i32, h: i32, show: bool },
    SetClientBounds(Hwnd, windows::Win32::Foundation::RECT),
    RegisterAppbar(Hwnd, i32, windows::Win32::Foundation::RECT),
    BarRegion { hwnd: Hwnd, w: i32, cw: i32, ch: i32, taper: f32, bar: i32 },
    Raise(Hwnd),
    /// Click on a tray icon in the popout (right = the app's menu).
    TrayClick { id: String, right: bool },
    /// Answer for a tray icon's menu: the entry picked, or None.
    TrayMenuPick(u64, Option<u32>),
    /// Blur what's behind a window (true) or leave it fully transparent.
    Accent(Hwnd, bool),
    /// Switch the input language (an HKL from `Update::Keyboard`).
    SetKeyboardLayout(isize),
    /// Japanese IME on (あ) / off (A); switches to input language `hkl` first if needed.
    SetIme { hkl: isize, on: bool },
}

pub struct Worker {
    pub cmds: flume::Sender<Cmd>,
}

/// Weather refresh loop (every 15 minutes, retrying sooner after failures).
pub fn spawn_weather(updates: flume::Sender<Update>, city: String, lat: f32, lon: f32) {
    std::thread::Builder::new()
        .name("caelum-weather".into())
        .spawn(move || loop {
            let wait = match weather::fetch(&city, lat, lon) {
                Some(w) => {
                    if updates.send(Update::Weather(w)).is_err() {
                        break;
                    }
                    900
                }
                None => 60,
            };
            std::thread::sleep(std::time::Duration::from_secs(wait));
        })
        .unwrap();
}

pub fn spawn(updates: flume::Sender<Update>, hotkey: String, hide_taskbar: bool) -> Worker {
    let (cmd_tx, cmd_rx) = flume::unbounded::<Cmd>();
    let (os_tx, os_rx) = flume::unbounded::<OsEvent>();
    events::spawn(os_tx, hotkey);
    let file_search = files::spawn(updates.clone());
    let services = extras::spawn(updates.clone());
    audio::spawn();

    // App index (icons are slow, so first send names, then names + icons).
    {
        let updates = updates.clone();
        std::thread::Builder::new()
            .name("caelum-apps".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let _ = updates.send(Update::Pinned(pinned::load()));
                let _ = updates.send(Update::Apps(apps::index_apps(false)));
                let _ = updates.send(Update::Apps(apps::index_apps(true)));
                // watch the taskbar's pinned folder for pin / unpin
                let mut last = pinned::stamp();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    let now = pinned::stamp();
                    if now != last {
                        last = now;
                        if updates.send(Update::Pinned(pinned::load())).is_err() {
                            break;
                        }
                    }
                }
            })
            .unwrap();
    }

    std::thread::Builder::new()
        .name("caelum-worker".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            run(updates, cmd_rx, os_rx, hide_taskbar, file_search, services);
        })
        .unwrap();

    Worker { cmds: cmd_tx }
}

fn run(
    updates: flume::Sender<Update>,
    cmds: flume::Receiver<Cmd>,
    os: flume::Receiver<OsEvent>,
    hide_taskbar: bool,
    file_search: flume::Sender<String>,
    services: extras::Services,
) {
    let mut own: Vec<Hwnd> = Vec::new();
    let mut tracker = windows_list::WindowTracker::new();
    let mut sampler = stats::StatsSampler::new();
    let mut media = media::MediaWatcher::new();
    let mut mix = mixer::Mixer::new();
    let mut last_net: Option<network::Net> = None;
    let mut last_mix: Option<Vec<mixer::AppVolume>> = None;

    let now = Instant::now();
    let mut next_windows = now;
    let mut windows_dirty_at: Option<Instant> = None;
    let mut next_desktops = now;
    let mut next_stats = now;
    let mut next_media = now;
    let mut next_taskbar = now;
    let mut next_net = now;
    let mut next_mixer = now;
    let mut next_disk = now;
    let mut next_tp = now;
    let mut requested_overlays = false;
    let mut next_wifi = now;
    let mut next_keyboard = now;
    let mut last_keyboard: Option<keyboard::Keyboard> = None;
    // Japanese IME: state we last set, a request waiting for an app to be
    // focused again (the flyout has focus while it's clicked) and when to send it.
    let mut ime_on = false;
    let mut ime_pending: Option<(bool, Instant)> = None;
    let mut ime_fire_at: Option<Instant> = None;
    let mut wifi_wanted = false;
    let mut meter = netstats::ThroughputMeter::new();
    // Snapshots for minimized-window previews: the window that just lost
    // focus right away, the focused one shortly after and then periodically.
    let snaps = snapshot::spawn(updates.clone());
    let mut snap_focused_at: Option<Instant> = None;
    let mut next_snap = now + Duration::from_secs(4);
    let mut last_desktops = None;
    let mut last_active = 0;
    let mut last_fullscreen: Option<isize> = None;
    let mut flashing: Vec<Hwnd> = Vec::new();
    let mut display_changed_at: Option<Instant> = None;
    let mut last_volume = None;
    let mut last_windows_refresh = now;
    let mut replace: Vec<(Instant, (Hwnd, i32, i32, i32, i32))> = Vec::new();
    let mut region: Vec<(Instant, (Hwnd, i32, i32, i32, f32, i32))> = Vec::new();

    let send_active = |own: &[Hwnd], last_active: &mut Hwnd| {
        let fg = windows_list::foreground();
        if fg != 0 && !own.contains(&fg) && fg != *last_active {
            *last_active = fg;
            let _ = updates.send(Update::Active(fg));
        }
    };

    loop {
        // Wait for whatever comes first: a command, an OS event, or the next tick.
        let timeout = Duration::from_millis(50);
        let got = flume::Selector::new()
            .recv(&cmds, |c| c.ok().map(either_cmd))
            .recv(&os, |e| e.ok().map(either_os))
            .wait_timeout(timeout)
            .ok()
            .flatten();
        let mut items: Vec<Either> = got.into_iter().collect();
        items.extend(cmds.try_iter().map(either_cmd));
        items.extend(os.try_iter().map(either_os));

        for item in items {
            match item {
                Either::Os(OsEvent::Hotkey) => {
                    let _ = updates.send(Update::Hotkey(shell::cursor_monitor()));
                }
                Either::Os(OsEvent::Flash(h)) => {
                    if h != 0 && h != last_active && !flashing.contains(&h) {
                        flashing.push(h);
                        let _ = updates.send(Update::Flashing(flashing.clone()));
                    }
                }
                Either::Os(OsEvent::OverlayIcon(h, icon)) => {
                    let _ = updates.send(Update::OverlayIcon(h, icon));
                }
                Either::Os(OsEvent::TrayChanged) => {
                    let _ = updates.send(Update::Tray(tray::snapshot()));
                }
                Either::Os(OsEvent::OverlayDescription(h, text)) => {
                    let _ = updates.send(Update::OverlayDescription(h, text));
                }
                Either::Os(OsEvent::DisplayChanged) => {
                    display_changed_at = Some(Instant::now());
                }
                Either::Os(OsEvent::Foreground) => {
                    let prev_active = last_active;
                    send_active(&own, &mut last_active);
                    if last_active != prev_active {
                        if prev_active != 0 {
                            let _ = snaps.send(prev_active);
                        }
                        snap_focused_at = Some(Instant::now() + Duration::from_millis(700));
                    }
                    if ime_pending.is_some() && !keyboard::foreground_is(&own) {
                        ime_fire_at = Some(Instant::now() + Duration::from_millis(150));
                    }
                    let fg = windows_list::foreground();
                    if flashing.contains(&fg) {
                        flashing.retain(|h| *h != fg);
                        let _ = updates.send(Update::Flashing(flashing.clone()));
                    }
                    windows_dirty_at.get_or_insert(Instant::now());
                    let fs = shell::fullscreen_monitor(&own);
                    if fs != last_fullscreen {
                        last_fullscreen = fs;
                        let _ = updates.send(Update::Fullscreen(fs));
                    }
                }
                Either::Os(OsEvent::WindowsChanged) => {
                    windows_dirty_at.get_or_insert(Instant::now());
                }
                Either::Cmd(cmd) => match cmd {
                    Cmd::Media(c) => {
                        media.command(c);
                        next_media = Instant::now() + Duration::from_millis(120);
                    }
                    Cmd::SetVolume(v) => {
                        stats::set_volume(v);
                        next_stats = Instant::now();
                    }
                    Cmd::ToggleMute => {
                        stats::toggle_mute();
                        next_stats = Instant::now();
                    }
                    Cmd::SwitchDesktop(i) => {
                        desktops::switch_to(i);
                        next_desktops = Instant::now() + Duration::from_millis(30);
                    }
                    Cmd::DesktopDelta(d) => {
                        let cur = desktops::query();
                        let target = (cur.current as i32 + d).clamp(0, cur.count as i32 - 1);
                        desktops::switch_by(target - cur.current as i32);
                        next_desktops = Instant::now() + Duration::from_millis(30);
                    }
                    Cmd::Focus(h, active) => {
                        if active {
                            // about to be minimized: keep its last frame for the preview
                            if let Some(s) = snapshot::capture(h) {
                                let _ = updates.send(Update::Snapshot(h, s));
                            }
                        }
                        windows_list::activate_or_minimize(h, active);
                        windows_dirty_at.get_or_insert(Instant::now());
                    }
                    Cmd::Close(h) => windows_list::close(h),
                    Cmd::Launch(id) => apps::launch(&id),
                    Cmd::LaunchPath(p) => pinned::launch(&p),
                    Cmd::SearchFiles(q) => {
                        let _ = file_search.send(q);
                    }
                    Cmd::Reveal(p) => files::reveal(&p),
                    Cmd::Thumbs(paths) => {
                        let _ = services.thumbs.send(extras::ThumbReq::Thumbs(paths));
                    }
                    Cmd::ListReactions(dir) => {
                        let _ = services.thumbs.send(extras::ThumbReq::ListReactions(dir));
                    }
                    Cmd::ClipHistory => {
                        let _ = services.clip.send(extras::ClipReq::Load);
                    }
                    Cmd::ClipUse(id) => {
                        let _ = services.clip.send(extras::ClipReq::Use(id));
                    }
                    Cmd::ClipDelete(id) => {
                        let _ = services.clip.send(extras::ClipReq::Delete(id));
                    }
                    Cmd::Jisho(q, key) => {
                        let _ = services.jisho.send((q, key));
                    }
                    Cmd::CopyFile(p, owner) => {
                        extras::copy_file(&p, owner);
                    }
                    Cmd::RunAsAdmin(t) => extras::run_as_admin(&t),
                    Cmd::OpenWith(p) => extras::open_with(&p),
                    Cmd::Terminal(p) => extras::terminal(&p),
                    Cmd::WifiPanel(open) => {
                        wifi_wanted = open;
                        if open {
                            netstats::scan();
                            let _ = updates.send(Update::Wifi(netstats::networks()));
                            next_wifi = Instant::now() + Duration::from_millis(1800);
                        }
                    }
                    Cmd::WifiConnect { profile } => {
                        let ok = profile.as_deref().is_some_and(netstats::connect);
                        if !ok {
                            pinned::launch("ms-availablenetworks:");
                        }
                        next_wifi = Instant::now() + Duration::from_millis(2500);
                    }
                    Cmd::TaskbarMenu { monitor } => {
                        menu::show(menu::MenuKind::Taskbar { monitor }, updates.clone())
                    }
                    Cmd::AppMenu { windows, lnk, exe, name, stems } => {
                        menu::show(menu::MenuKind::App { windows, lnk, exe, name, stems }, updates.clone())
                    }
                    Cmd::QuickMenu(q) => menu::show(menu::MenuKind::Quick(q), updates.clone()),
                    Cmd::MediaMenu { playing } => menu::show(menu::MenuKind::Media { playing }, updates.clone()),
                    Cmd::MenuPick(token, id) => menu::pick(token, id),
                    Cmd::SetAppVolume(pid, v) => {
                        mixer::set_level(pid, v);
                        next_mixer = Instant::now() + Duration::from_millis(60);
                    }
                    Cmd::ToggleAppMute(pid) => {
                        mixer::toggle_mute(pid);
                        next_mixer = Instant::now();
                    }
                    Cmd::Power(a) => power::run(a),
                    Cmd::SetOwnWindows(v) => own = v,
                    Cmd::ShowWindow(h, activate) => {
                        if std::env::var_os("CAELUM_DEBUG").is_some() {
                            eprintln!("show begin {h:#x}");
                        }
                        shell::show(h, activate);
                        if std::env::var_os("CAELUM_DEBUG").is_some() {
                            eprintln!("show {h:#x} activate={activate} visible_now={}", shell::is_visible(h));
                        }
                    }
                    Cmd::HideWindow(h) => {
                        if std::env::var_os("CAELUM_DEBUG").is_some() {
                            eprintln!("hide {h:#x}");
                        }
                        shell::hide(h)
                    }
                    Cmd::Place { hwnd, x, y, w, h, show } => {
                        shell::place_topmost(hwnd, x, y, w, h, show);
                        // Moving a window onto a monitor with a different DPI makes gpui
                        // apply the system's suggested (rescaled) rect. Re-apply the exact
                        // physical placement once that has settled.
                        let t = Instant::now();
                        for ms in [250u64, 900] {
                            replace.push((t + Duration::from_millis(ms), (hwnd, x, y, w, h)));
                        }
                    }
                    Cmd::SetClientBounds(hwnd, rect) => {
                        let bounds = (hwnd, rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top);
                        for (_, pending) in &mut replace {
                            if pending.0 == hwnd {
                                *pending = bounds;
                            }
                        }
                        shell::set_client_bounds(bounds.0, bounds.1, bounds.2, bounds.3, bounds.4);
                    }
                    Cmd::BarRegion { hwnd, w, cw, ch, taper, bar } => {
                        shell::set_bar_region(hwnd, w, cw, ch, taper, bar);
                        region.push((Instant::now() + Duration::from_millis(950), (hwnd, w, cw, ch, taper, bar)));
                    }
                    Cmd::Raise(h) => shell::raise(h),
                    Cmd::TrayClick { id, right: false } => {
                        tray::click(&id, false);
                    }
                    Cmd::TrayClick { id, right: true } => traymenu::open(id, updates.clone()),
                    Cmd::TrayMenuPick(token, pick) => traymenu::pick(token, pick),
                    Cmd::Accent(h, blur) => shell::set_accent(h, blur),
                    Cmd::SetKeyboardLayout(hkl) => {
                        if keyboard::is_japanese(hkl) && !keyboard::is_japanese(keyboard::current()) {
                            ime_on = false;
                        }
                        keyboard::set(hkl);
                        next_keyboard = Instant::now() + Duration::from_millis(80);
                    }
                    Cmd::SetIme { hkl, on } => {
                        let now = Instant::now();
                        if keyboard::current() != hkl {
                            keyboard::set(hkl);
                        }
                        ime_on = on;
                        // The IME state belongs to the focused app: apply it once an
                        // app has focus again (right away if one already has).
                        ime_pending = Some((on, now));
                        ime_fire_at = if keyboard::foreground_is(&own) { None } else { Some(now + Duration::from_millis(150)) };
                        next_keyboard = now + Duration::from_millis(80);
                    }
                    Cmd::RegisterAppbar(h, height, mon) => {
                        shell::register_appbar(h, height, mon);
                    }
                },
            }
        }

        let now = Instant::now();
        replace.retain(|(at, (hwnd, x, y, w, h))| {
            if now >= *at {
                shell::set_client_bounds(*hwnd, *x, *y, *w, *h);
                false
            } else {
                true
            }
        });
        region.retain(|(at, (h, w, cw, ch, taper, b))| {
            if now >= *at {
                shell::set_bar_region(*h, *w, *cw, *ch, *taper, *b);
                false
            } else {
                true
            }
        });
        // Coalesce bursts (title changes can fire many times per second), but
        // react to the first event quickly.
        let debounced = windows_dirty_at.is_some_and(|t| now.duration_since(t) > Duration::from_millis(25))
            && now.duration_since(last_windows_refresh) > Duration::from_millis(200);
        if debounced || now >= next_windows {
            windows_dirty_at = None;
            last_windows_refresh = now;
            next_windows = now + Duration::from_secs(2);
            let list = tracker.list(&own);
            if !requested_overlays && !own.is_empty() {
                // apps re-send badges they set before caelum started
                requested_overlays = true;
                taskband::request_existing(&list.iter().map(|w| w.hwnd).collect::<Vec<_>>());
            }
            let _ = updates.send(Update::Windows(list));
            send_active(&own, &mut last_active);
        }
        if now >= next_desktops {
            next_desktops = now + Duration::from_millis(200);
            let d = desktops::query();
            if Some(d) != last_desktops {
                last_desktops = Some(d);
                let _ = updates.send(Update::Desktops(d));
                windows_dirty_at.get_or_insert(now);
            }
        }
        if now >= next_stats {
            next_stats = now + Duration::from_millis(1000);
            let _ = updates.send(Update::Stats(sampler.sample()));
            let v = stats::volume();
            if v != last_volume {
                last_volume = v;
                let _ = updates.send(Update::Volume(v));
            }
            let fs = shell::fullscreen_monitor(&own);
            if fs != last_fullscreen {
                last_fullscreen = fs;
                let _ = updates.send(Update::Fullscreen(fs));
            }
        }
        if now >= next_tp {
            next_tp = now + Duration::from_millis(1000);
            let _ = updates.send(Update::Throughput(meter.sample()));
        }
        if wifi_wanted && now >= next_wifi {
            next_wifi = now + Duration::from_secs(4);
            let _ = updates.send(Update::Wifi(netstats::networks()));
            netstats::scan();
        }
        if ime_pending.is_some_and(|(_, since)| now.duration_since(since) > Duration::from_secs(120)) {
            ime_pending = None;
            ime_fire_at = None;
        }
        if ime_fire_at.is_some_and(|at| now >= at) {
            ime_fire_at = None;
            if let Some((on, _)) = ime_pending {
                if keyboard::foreground_is(&own) {
                    // focus went back to us before it fired: wait for the next app
                } else {
                    ime_pending = None;
                    if keyboard::is_japanese(keyboard::current()) {
                        keyboard::send_ime(on);
                    }
                }
            }
        }
        let snap_due = snap_focused_at.is_some_and(|t| now >= t) || now >= next_snap;
        if snap_due {
            snap_focused_at = None;
            next_snap = now + Duration::from_secs(4);
            // not while a fullscreen app (game / video) is in front
            if last_active != 0 && last_fullscreen.is_none() {
                let _ = snaps.send(last_active);
            }
        }
        if now >= next_keyboard {
            next_keyboard = now + Duration::from_millis(400);
            let k = keyboard::query(ime_on);
            if last_keyboard.as_ref() != Some(&k) {
                last_keyboard = Some(k.clone());
                let _ = updates.send(Update::Keyboard(k));
            }
        }
        if now >= next_disk {
            next_disk = now + Duration::from_secs(30);
            let _ = updates.send(Update::Disk(sensors::disk()));
        }
        if now >= next_net {
            next_net = now + Duration::from_secs(2);
            let n = network::query();
            if last_net.as_ref() != Some(&n) {
                last_net = Some(n.clone());
                let _ = updates.send(Update::Network(n));
            }
        }
        if now >= next_mixer {
            next_mixer = now + Duration::from_millis(1000);
            let m = mix.sessions();
            if last_mix.as_ref() != Some(&m) {
                last_mix = Some(m.clone());
                let _ = updates.send(Update::Mixer(m));
            }
        }
        if now >= next_media {
            next_media = now + Duration::from_millis(1000);
            let _ = updates.send(Update::Media(media.poll()));
        }
        // Monitor layout changed: wait for it to settle, then tell the UI.
        if display_changed_at.is_some_and(|t| now.duration_since(t) > Duration::from_millis(1500)) {
            display_changed_at = None;
            let _ = updates.send(Update::DisplayChanged);
        }
        if hide_taskbar && now >= next_taskbar {
            next_taskbar = now + Duration::from_secs(2);
            shell::enforce_taskbar_hidden();
        }
    }
}

enum Either {
    Cmd(Cmd),
    Os(OsEvent),
}
fn either_cmd(c: Cmd) -> Either {
    Either::Cmd(c)
}
fn either_os(e: OsEvent) -> Either {
    Either::Os(e)
}
