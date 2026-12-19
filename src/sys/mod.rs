//! Everything that talks to Windows. It runs on background threads so the UI
//! thread only ever renders: the UI sends `Cmd`s, and the worker (see
//! `worker`) and the other threads send back `Update`s.

pub mod apps;
pub mod audio;
pub mod autostart;
pub mod com;
pub mod desktops;
pub mod events;
pub mod extras;
pub mod files;
pub mod fullscreen;
pub mod hotkey;
pub mod iconpack;
pub mod icons;
pub mod jreading;
pub mod jumplist;
pub mod keyboard;
pub mod launch;
pub mod media;
pub mod menu;
pub mod mixer;
pub mod netstats;
pub mod network;
pub mod pinned;
pub mod power;
pub mod profile;
pub mod sensors;
pub mod shell;
pub mod snapshot;
pub mod stats;
pub mod taskband;
pub mod tempo;
pub mod thumb;
pub mod tray;
pub mod weather;
pub mod window;
pub mod windows_list;
mod worker;

use events::OsEvent;
use shell::Hwnd;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Locks a mutex, also after a thread panicked while holding it. The data
/// behind zenbar's mutexes (icon lists, caches) is still fine then, and a
/// second panic inside a Win32 callback would abort the process.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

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
    WifiConnect {
        profile: Option<String>,
    },
    /// Right-click on the bar background.
    TaskbarMenu {
        monitor: usize,
    },
    /// Right-click on the sound / network icons (Windows' own items).
    QuickMenu(menu::Quick),
    /// Right-click on the music pill.
    MediaMenu {
        playing: bool,
    },
    /// The UI's choice for a menu (None = dismissed).
    MenuPick(u64, Option<u32>),
    /// Right-click on an app icon.
    AppMenu {
        windows: Vec<Hwnd>,
        lnk: Option<String>,
        exe: Option<String>,
        name: String,
        stems: Vec<String>,
    },
    ToggleAppMute(u32),
    Power(power::PowerAction),
    SetOwnWindows(Vec<Hwnd>),
    /// Window management of our own gpui windows is done from the worker
    /// thread so Win32 never re-enters gpui's window procedure mid-frame.
    ShowWindow(Hwnd, bool),
    HideWindow(Hwnd),
    Place {
        hwnd: Hwnd,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        show: bool,
    },
    SetClientBounds(Hwnd, windows::Win32::Foundation::RECT),
    RegisterAppbar(Hwnd, i32, windows::Win32::Foundation::RECT),
    BarRegion {
        hwnd: Hwnd,
        w: i32,
        cw: i32,
        ch: i32,
        taper: f32,
        bar: i32,
    },
    Raise(Hwnd),
    /// Click on a tray icon in the popout (right = the app's menu).
    TrayClick {
        id: String,
        right: bool,
    },
    /// Blur what's behind a window (true) or leave it fully transparent.
    Accent(Hwnd, bool),
    /// Switch the input language (an HKL from `Update::Keyboard`).
    SetKeyboardLayout(isize),
    /// Japanese IME on (あ) / off (A); switches to input language `hkl` first if needed.
    SetIme {
        hkl: isize,
        on: bool,
    },
}

/// Weather refresh loop (every 15 minutes, retrying sooner after failures).
pub fn spawn_weather(updates: flume::Sender<Update>, city: String, lat: f32, lon: f32) {
    std::thread::Builder::new()
        .name("zenbar-weather".into())
        .spawn(move || {
            loop {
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
            }
        })
        .expect("spawn weather thread");
}

/// Starts every background thread; returns the channel for commands.
pub fn spawn(updates: flume::Sender<Update>, hotkey: String, hide_taskbar: bool) -> flume::Sender<Cmd> {
    let (cmd_tx, cmd_rx) = flume::unbounded::<Cmd>();
    let (os_tx, os_rx) = flume::unbounded::<OsEvent>();
    events::spawn(os_tx, updates.clone(), hotkey);
    audio::spawn();

    // App index (icons are slow, so first send names, then names + icons).
    {
        let updates = updates.clone();
        std::thread::Builder::new()
            .name("zenbar-apps".into())
            .spawn(move || {
                com::init_sta();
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
            .expect("spawn apps thread");
    }

    let services = worker::Services {
        file_search: files::spawn(updates.clone()),
        extras: extras::spawn(updates.clone()),
        snapshots: snapshot::spawn(updates.clone()),
    };
    std::thread::Builder::new()
        .name("zenbar-worker".into())
        .spawn(move || {
            com::init_mta();
            worker::run(updates, cmd_rx, os_rx, hide_taskbar, services);
        })
        .expect("spawn worker thread");

    cmd_tx
}
