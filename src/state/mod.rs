//! The shared state every bar and overlay observes (one pair per monitor).
//!
//! `Shell` holds what the worker reported (windows, media, stats, …), which
//! popout is open, and what zenbar remembers between runs. Its methods are
//! split by topic:
//!
//! * `apply`: taking in the worker's `Update`s;
//! * `popout`: opening and closing popouts, hover previews, right-click menus;
//! * `hover`: when hovering an app icon opens and closes its preview;
//! * `choices`: the user's choices (dock order, per-screen elements,
//!   translucency, theme, input language, autostart, launch counts);
//! * `elements`: the bar elements that can be hidden per screen.

mod apply;
mod choices;
mod elements;
mod hover;
mod popout;

pub use elements::TaskbarElement;
pub use hover::heading_up;

use crate::config::Config;
use crate::prefs::Prefs;
use crate::sys::shell::{Hwnd, Monitor};
use crate::sys::{self, Cmd};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Popout {
    Launcher,
    Dashboard,
    Media,
    Volume,
    Power,
    /// A right-click menu (entries in `Shell::menu`).
    Menu,
    /// Network panel (right corner): connection, throughput, Wi-Fi list.
    Network,
    Settings,
    /// CPU / RAM / storage gauges (from the CPU / RAM pill).
    Performance,
    /// Live preview of a window (hovering an app icon).
    Preview(Hwnd),
}

impl Popout {
    pub fn is_preview(self) -> bool {
        matches!(self, Popout::Preview(_))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MonitorSlot {
    pub info: Monitor,
    pub bar_hwnd: Hwnd,
    pub overlay_hwnd: Hwnd,
    /// Monitor width in logical px.
    pub logical_w: f32,
}

pub struct Shell {
    pub cfg: Config,
    pub windows: Vec<sys::windows_list::WinInfo>,
    pub active: Hwnd,
    pub desktops: sys::desktops::Desktops,
    pub stats: sys::stats::Stats,
    pub volume: Option<sys::stats::Volume>,
    pub media: Option<sys::media::Media>,
    pub apps: Vec<sys::apps::AppEntry>,
    /// Latest file search results and the query they answer.
    pub files: (String, Vec<sys::files::FileHit>),
    /// Launcher thumbnails by path, oldest first in `thumbs_order`; past
    /// `THUMBS_MAX` the oldest are dropped (`thumbs_evicted` counts that).
    pub thumbs: std::collections::HashMap<String, std::sync::Arc<gpui::RenderImage>>,
    pub thumbs_order: std::collections::VecDeque<String>,
    pub thumbs_evicted: u64,
    /// Reaction images (None until listed).
    pub reactions: Option<Vec<sys::extras::Reaction>>,
    /// Clipboard history (None while loading) and a counter that changes with it.
    pub clip_history: Option<Result<Vec<sys::extras::ClipEntry>, String>>,
    pub clip_gen: u64,
    pub jisho: (String, Vec<sys::extras::Word>),
    pub translation: (String, Option<Result<sys::extras::Translation, String>>),
    /// HMONITORs with a fullscreen app in front.
    pub fullscreen: Vec<isize>,
    pub flashing: Vec<Hwnd>,
    pub monitors: Vec<MonitorSlot>,
    pub network: sys::network::Net,
    pub mixer: Vec<sys::mixer::AppVolume>,
    pub pinned: Vec<sys::pinned::Pinned>,
    pub weather: Option<sys::weather::Weather>,
    pub disk: sys::sensors::Disk,
    /// Last 60 seconds of throughput (oldest first).
    pub throughput: std::collections::VecDeque<sys::netstats::Throughput>,
    pub wifi: Option<Vec<sys::netstats::WifiNet>>,
    /// The open right-click menu, if any.
    pub menu: Option<sys::menu::MenuData>,
    /// Apps' taskbar overlay badges: original image + description, per window.
    pub overlays: std::collections::HashMap<Hwnd, Overlay>,
    /// Apps' notification-area icons.
    pub tray: Vec<sys::tray::TrayIcon>,
    /// Installed keyboard input languages and the active one.
    pub keyboard: sys::keyboard::Keyboard,
    /// Last seen frame of each window (previews of minimized windows).
    pub snapshots: std::collections::HashMap<Hwnd, sys::snapshot::Snap>,
    /// Signed-in user, Windows version and profile picture.
    pub profile: sys::profile::Profile,
    /// What zenbar remembers between runs (theme, dock order, per-screen choices…).
    prefs: Prefs,
    /// Problems to show the user (a broken config file, an invalid hotkey).
    pub problems: Vec<String>,

    /// Currently requested popout, the monitor (index) it lives on and the x
    /// (logical, relative to that monitor) it is centered on.
    pub popout: Option<Popout>,
    pub popout_monitor: usize,
    pub anchor_x: f32,
    /// When a popout was closed because the overlay lost focus — used to avoid
    /// "click the bar button to close" immediately reopening it.
    pub closed_by_blur: Option<(Popout, Instant)>,
    /// Bumped on every launcher open so it can reset its query.
    pub launcher_epoch: u64,
    /// Debug / automation: dashboard tab to show when it opens.
    pub dash_tab_request: Option<usize>,

    // preview hover tracking
    preview_hover: hover::PreviewHover,
    /// All windows of the app being previewed (one card each).
    pub preview_group: Vec<Hwnd>,
    /// The windows of the hovered app, previewed once the hover settles.
    hover_group: Vec<Hwnd>,
    /// The order the user dragged preview cards into (windows don't outlive
    /// a session, so this isn't saved).
    window_order: Vec<Hwnd>,
    /// zenbar starts when the user signs in (registry Run key).
    pub autostart: bool,

    cmds: flume::Sender<Cmd>,
}

impl Shell {
    pub fn new(mut cfg: Config, prefs: Prefs, problems: Vec<String>, cmds: flume::Sender<Cmd>) -> Self {
        let profile = sys::profile::load(cfg.avatar_path().as_deref());
        if cfg.user_name.trim().is_empty() {
            cfg.user_name = profile.full_name.clone();
        }
        if let Some(t) = crate::theme::Theme::from_key(&prefs.theme) {
            crate::theme::set(t);
        }
        Self {
            cfg,
            windows: Vec::new(),
            active: 0,
            desktops: Default::default(),
            stats: Default::default(),
            volume: None,
            media: None,
            apps: Vec::new(),
            files: (String::new(), Vec::new()),
            thumbs: Default::default(),
            thumbs_order: Default::default(),
            thumbs_evicted: 0,
            reactions: None,
            clip_history: None,
            clip_gen: 0,
            jisho: (String::new(), Vec::new()),
            translation: (String::new(), None),
            fullscreen: Vec::new(),
            flashing: Vec::new(),
            monitors: Vec::new(),
            network: Default::default(),
            mixer: Vec::new(),
            pinned: Vec::new(),
            weather: None,
            disk: Default::default(),
            throughput: std::collections::VecDeque::with_capacity(61),
            wifi: None,
            menu: None,
            overlays: std::collections::HashMap::new(),
            tray: Vec::new(),
            keyboard: Default::default(),
            snapshots: std::collections::HashMap::new(),
            profile,
            prefs,
            problems,
            popout: None,
            popout_monitor: 0,
            anchor_x: 0.0,
            closed_by_blur: None,
            launcher_epoch: 0,
            dash_tab_request: None,
            preview_hover: Default::default(),
            preview_group: Vec::new(),
            hover_group: Vec::new(),
            window_order: Vec::new(),
            autostart: sys::autostart::is_enabled(),
            cmds,
        }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.cmds.send(cmd);
    }

    pub fn own_hwnds(&self) -> Vec<Hwnd> {
        self.monitors.iter().flat_map(|m| [m.bar_hwnd, m.overlay_hwnd]).collect()
    }
}

/// An app's taskbar overlay badge, exactly as it sent it.
#[derive(Clone, Default)]
pub struct Overlay {
    pub icon: Option<std::sync::Arc<gpui::RenderImage>>,
    pub description: String,
}
