//! Shared app state, observed by every bar and overlay (one pair per monitor).

use crate::config::Config;
use crate::sys::shell::{Hwnd, Monitor};
use crate::sys::{self, Cmd, Update};
use gpui::{App, Context, Global};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarElement {
    Launcher,
    Workspaces,
    Dock,
    Clock,
    Media,
    Performance,
    Volume,
    Network,
    /// A button at the left end that opens a new terminal (it took the
    /// place of the old battery element).
    Shell,
}

impl TaskbarElement {
    pub const ALL: [Self; 9] = [
        Self::Launcher, Self::Workspaces, Self::Dock, Self::Clock, Self::Media,
        Self::Performance, Self::Volume, Self::Network, Self::Shell,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Launcher => "Launcher",
            Self::Workspaces => "Workspaces",
            Self::Dock => "App dock",
            Self::Clock => "Clock and date",
            Self::Media => "Now playing",
            Self::Performance => "Performance",
            Self::Volume => "Volume",
            Self::Network => "Network",
            Self::Shell => "Shell",
        }
    }

    /// A one-word label for tight spaces.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Clock => "Clock & date",
            other => other.label(),
        }
    }
}

impl Popout {
    /// Size of the popout surface (logical px). Previews are sized by the
    /// overlay from the window's aspect ratio.
    pub fn size(self) -> (f32, f32) {
        match self {
            Popout::Launcher => (920.0, 558.0),
            Popout::Dashboard => (740.0, 340.0),
            Popout::Media => (440.0, 172.0),
            Popout::Volume => (340.0, 132.0),
            Popout::Power => (320.0, 470.0),
            Popout::Network => (340.0, 560.0),
            Popout::Settings => (826.0, 700.0),
            Popout::Menu => (260.0, 200.0),
            Popout::Performance => (760.0, 290.0),
            Popout::Preview(_) => (300.0, 210.0),
        }
    }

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
    /// HMONITOR with a fullscreen app in front.
    pub fullscreen: Option<isize>,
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
    /// A tray icon's own menu, shown inside the Settings popout.
    pub tray_menu: Option<sys::traymenu::TrayMenu>,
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
    /// User order of dock items (keys: "p:<pinned name>" / "o:<exe>").
    pub order: Vec<String>,

    /// Currently requested popout, the monitor (index) it lives on and the x
    /// (logical, relative to that monitor) it is centered on.
    pub popout: Option<Popout>,
    pub popout_monitor: usize,
    pub anchor_x: f32,
    /// When a popout was closed because the overlay lost focus â€” used to avoid
    /// "click the bar button to close" immediately reopening it.
    pub closed_by_blur: Option<(Popout, Instant)>,
    /// Bumped on every launcher open so it can reset its query.
    pub launcher_epoch: u64,
    /// Debug / automation: dashboard tab to show when it opens.
    pub dash_tab_request: Option<usize>,

    // preview hover tracking
    hover_icon: Option<(Hwnd, usize, f32)>,
    /// All windows of the app being previewed (one card each).
    pub preview_group: Vec<Hwnd>,
    /// Monitors (by layout key) whose bar is translucent. Saved to disk.
    pub translucent: Vec<String>,
    /// caelum starts when the user signs in (registry Run key).
    pub autostart: bool,
    hidden_elements: BTreeMap<String, Vec<TaskbarElement>>,
    hover_card: bool,
    hover_gen: u64,

    cmds: flume::Sender<Cmd>,
}

pub struct ShellHandle(pub gpui::Entity<Shell>);
impl Global for ShellHandle {}

impl Shell {
    pub fn new(cfg: Config, cmds: flume::Sender<Cmd>) -> Self {
        let profile = sys::profile::load(cfg.avatar_path().as_deref());
        if let Some(t) = std::fs::read_to_string(theme_path()).ok().and_then(|s| crate::theme::Theme::from_key(&s)) {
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
            fullscreen: None,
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
            tray_menu: None,
            overlays: std::collections::HashMap::new(),
            tray: Vec::new(),
            keyboard: Default::default(),
            snapshots: std::collections::HashMap::new(),
            profile,
            order: sys::pinned::load_order(),
            popout: None,
            popout_monitor: 0,
            anchor_x: 0.0,
            closed_by_blur: None,
            launcher_epoch: 0,
            dash_tab_request: None,
            hover_icon: None,
            preview_group: Vec::new(),
            translucent: load_translucent(),
            autostart: sys::autostart::is_enabled(),
            hidden_elements: load_hidden_elements(),
            hover_card: false,
            hover_gen: 0,
            cmds,
        }
    }

    #[allow(dead_code)]
    pub fn global(cx: &App) -> gpui::Entity<Shell> {
        cx.global::<ShellHandle>().0.clone()
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.cmds.send(cmd);
    }

    pub fn own_hwnds(&self) -> Vec<Hwnd> {
        self.monitors.iter().flat_map(|m| [m.bar_hwnd, m.overlay_hwnd]).collect()
    }

    pub fn apply(&mut self, u: Update, cx: &mut Context<Self>) {
        let debug = std::env::var_os("CAELUM_DEBUG").is_some();
        match u {
            Update::Windows(w) => {
                if debug && w.len() != self.windows.len() {
                    eprintln!("windows: {:?}", w.iter().map(|x| (x.app_name.clone(), x.aumid.clone())).collect::<Vec<_>>());
                }
                self.flashing.retain(|h| w.iter().any(|x| x.hwnd == *h));
                self.overlays.retain(|h, _| w.iter().any(|x| x.hwnd == *h));
                self.snapshots.retain(|h, _| w.iter().any(|x| x.hwnd == *h));
                // A previewed window disappeared: close the preview.
                if let Some(Popout::Preview(h)) = self.popout {
                    if !w.iter().any(|x| x.hwnd == h) {
                        self.popout = None;
                    }
                }
                self.windows = w
            }
            Update::Active(h) => {
                if debug {
                    eprintln!("active={h:#x}");
                }
                self.active = h
            }
            Update::Desktops(d) => self.desktops = d,
            Update::Stats(s) => {
                if s == self.stats {
                    return;
                }
                self.stats = s
            }
            Update::Volume(v) => self.volume = v,
            Update::Media(m) => {
                let next_cover = m.as_ref().and_then(|media| media.cover.as_ref());
                if let Some(old) = self.media.as_ref().and_then(|media| media.cover.as_ref()) {
                    if !next_cover.is_some_and(|next| std::sync::Arc::ptr_eq(old, next)) {
                        cx.drop_image(old.original.clone(), None);
                        if old.square.id != old.original.id {
                            cx.drop_image(old.square.clone(), None);
                        }
                    }
                }
                self.media = m;
            }
            Update::Apps(a) => self.apps = a,
            Update::Files(q, hits) => {
                if self.popout != Some(Popout::Launcher) {
                    return;
                }
                self.files = (q, hits);
            }
            Update::Thumbs(t) => {
                for (path, image) in t {
                    if self.thumbs.insert(path.clone(), image).is_none() {
                        self.thumbs_order.push_back(path);
                    }
                }
                // a scroll through the whole gallery shouldn't keep every image in memory
                const THUMBS_MAX: usize = 700;
                while self.thumbs.len() > THUMBS_MAX {
                    let Some(old) = self.thumbs_order.pop_front() else { break };
                    if let Some(image) = self.thumbs.remove(&old) {
                        cx.drop_image(image, None);
                        self.thumbs_evicted += 1;
                    }
                }
            }
            Update::Reactions(r) => self.reactions = Some(r),
            Update::ClipHistory(h) => {
                self.clip_history = Some(h);
                self.clip_gen += 1;
            }
            Update::Jisho(q, words) => self.jisho = (q, words),
            Update::TrayMenu(m) => {
                // only while the tray (in Settings) is still open
                if self.popout != Some(Popout::Settings) {
                    self.send(Cmd::TrayMenuPick(m.token, None));
                    return;
                }
                if let Some(old) = self.tray_menu.replace(m) {
                    self.send(Cmd::TrayMenuPick(old.token, None));
                }
            }
            Update::Translation(q, t) => self.translation = (q, Some(t)),
            Update::Fullscreen(f) => self.fullscreen = f,
            Update::Flashing(f) => {
                if debug {
                    eprintln!("flashing={f:?}");
                }
                self.flashing = f
            }
            Update::Network(n) => {
                if debug {
                    eprintln!("network: {n:?}");
                }
                self.network = n
            }
            Update::Mixer(m) => {
                if debug {
                    eprintln!("mixer: {:?}", m.iter().map(|a| (a.name.clone(), a.level, a.muted, a.active)).collect::<Vec<_>>());
                }
                self.mixer = m
            }
            Update::Pinned(p) => self.pinned = p,
            Update::Weather(w) => self.weather = Some(w),
            Update::OpenTaskbarSettings(monitor) => {
                self.open(Popout::Settings, monitor, 0.0, cx);
                return;
            }
            Update::Quit => {
                cx.quit();
                return;
            }
            Update::Disk(d) => self.disk = d,
            Update::Keyboard(k) => self.keyboard = k,
            Update::Snapshot(h, s) => {
                self.snapshots.insert(h, s);
            }
            Update::Throughput(t) => {
                self.throughput.push_back(t);
                while self.throughput.len() > 60 {
                    self.throughput.pop_front();
                }
                // only the open network panel shows this; don't re-render everything
                if self.popout != Some(Popout::Network) {
                    return;
                }
            }
            Update::Wifi(w) => self.wifi = w,
            Update::OverlayIcon(h, icon) => match icon {
                Some(icon) => self.overlays.entry(h).or_default().icon = Some(icon),
                None => {
                    self.overlays.remove(&h);
                }
            },
            Update::Tray(t) => self.tray = t,
            Update::OverlayDescription(h, text) => {
                if let Some(o) = self.overlays.get_mut(&h) {
                    o.description = text;
                }
            }
            Update::Menu(m) => {
                // open it on the monitor that was clicked, centered on the cursor
                let idx = m.monitor.filter(|&index| index < self.monitors.len()).unwrap_or_else(|| {
                    self.monitors
                        .iter()
                        .position(|s| {
                            let r = s.info.rect;
                            m.x >= r.left && m.x < r.right && m.y >= r.top && m.y < r.bottom
                        })
                        .unwrap_or(0)
                });
                let x = self
                    .monitors
                    .get(idx)
                    .map(|s| (m.x - s.info.rect.left) as f32 / s.info.scale.max(0.5))
                    .unwrap_or(m.x as f32);
                if let Some(old) = self.menu.take() {
                    self.send(Cmd::MenuPick(old.token, None));
                }
                if debug {
                    eprintln!("menu: {} items on monitor {idx} at x={x:.0}: {:?}", m.items.len(), m.items.iter().map(|i| i.label.clone()).collect::<Vec<_>>());
                }
                self.menu = Some(m);
                self.open(Popout::Menu, idx, x, cx);
                return;
            }
            Update::DisplayChanged => {
                crate::relaunch(cx);
                return;
            }
            Update::Hotkey(hmon) => {
                if self.popout == Some(Popout::Launcher) {
                    self.close_popout(cx);
                } else {
                    let m = self.monitors.iter().position(|m| m.info.handle == hmon).unwrap_or(0);
                    let center = self.monitors.get(m).map(|s| s.logical_w / 2.0).unwrap_or(960.0);
                    self.open(Popout::Launcher, m, center, cx);
                }
                return;
            }
        }
        cx.notify();
    }

    pub fn open(&mut self, p: Popout, monitor: usize, anchor_x: f32, cx: &mut Context<Self>) {
        if p == Popout::Launcher {
            self.launcher_epoch += 1;
        }
        if p == Popout::Network && self.popout != Some(Popout::Network) {
            self.send(Cmd::WifiPanel(true));
        }
        if p != Popout::Network && self.popout == Some(Popout::Network) {
            self.send(Cmd::WifiPanel(false));
        }
        if p != Popout::Menu {
            self.cancel_menu();
        }
        self.popout = Some(p);
        self.popout_monitor = monitor;
        self.anchor_x = anchor_x;
        cx.notify();
    }

    pub fn toggle(&mut self, p: Popout, monitor: usize, anchor_x: f32, cx: &mut Context<Self>) {
        if self.popout == Some(p) && self.popout_monitor == monitor {
            self.close_popout(cx);
            return;
        }
        if let Some((closed, at)) = self.closed_by_blur {
            if closed == p && at.elapsed().as_millis() < 250 {
                self.closed_by_blur = None;
                return;
            }
        }
        self.open(p, monitor, anchor_x, cx);
    }

    pub fn close_popout(&mut self, cx: &mut Context<Self>) {
        self.cancel_menu();
        self.tray_menu_pick(None, cx);
        if self.popout.is_some() {
            if self.popout == Some(Popout::Network) {
                self.send(Cmd::WifiPanel(false));
            }
            self.popout = None;
            cx.notify();
        }
    }

    /// Answer the open tray menu: an entry (then Settings closes, like a left
    /// click on a tray icon) or None to just dismiss it.
    pub fn tray_menu_pick(&mut self, id: Option<u32>, cx: &mut Context<Self>) {
        let Some(m) = self.tray_menu.take() else { return };
        self.send(Cmd::TrayMenuPick(m.token, id));
        if id.is_some() {
            self.close_popout(cx);
        }
        cx.notify();
    }

    /// Position of a dock key in the user's order (unknown keys go last).
    pub fn order_rank(&self, key: &str) -> usize {
        self.order.iter().position(|k| k == key).unwrap_or(usize::MAX)
    }

    /// Drag & drop: move `dragged` to the slot of `target` within `group`
    /// (the keys currently shown, in display order) and persist.
    pub fn reorder(&mut self, group: &[String], dragged: &str, target: &str, cx: &mut Context<Self>) {
        if dragged == target {
            return;
        }
        let mut keys: Vec<String> = group.to_vec();
        let (Some(from), Some(to)) = (keys.iter().position(|k| k == dragged), keys.iter().position(|k| k == target)) else {
            return;
        };
        let k = keys.remove(from);
        keys.insert(to, k);
        // merge: keys of this group in their new order, everything else keeps its place
        let mut order: Vec<String> = self.order.iter().filter(|k| !keys.contains(k)).cloned().collect();
        let insert_at = self
            .order
            .iter()
            .position(|k| keys.contains(k))
            .map(|p| p.min(order.len()))
            .unwrap_or(order.len());
        for (i, k) in keys.into_iter().enumerate() {
            order.insert(insert_at + i, k);
        }
        self.order = order;
        sys::pinned::save_order(&self.order);
        cx.notify();
    }

    // ---------------------------------------------------------------- previews

    fn preview_allowed(&self) -> bool {
        self.cfg.previews && self.popout.is_none_or(|p| p.is_preview())
    }

    pub fn icon_hover(&mut self, group: Vec<Hwnd>, monitor: usize, anchor_x: f32, hovered: bool, cx: &mut Context<Self>) {
        let Some(&hwnd) = group.first() else { return };
        if hovered {
            self.preview_group = group;
        }
        if !hovered {
            if self.hover_icon.is_some_and(|(h, _, _)| h == hwnd) {
                self.hover_icon = None;
                self.schedule_preview_close(cx);
            }
            return;
        }
        self.hover_icon = Some((hwnd, monitor, anchor_x));
        if !self.preview_allowed() {
            return;
        }
        if self.popout.is_some_and(|p| p.is_preview()) {
            // Already previewing: glide straight to this window.
            self.open(Popout::Preview(hwnd), monitor, anchor_x, cx);
            return;
        }
        self.hover_gen += 1;
        let generation = self.hover_gen;
        let delay = Duration::from_millis(self.cfg.preview_delay_ms);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |s, cx| {
                if s.hover_gen == generation && s.preview_allowed() {
                    if let Some((h, m, x)) = s.hover_icon {
                        if h == hwnd {
                            s.open(Popout::Preview(h), m, x, cx);
                        }
                    }
                }
            });
        })
        .detach();
    }

    pub fn card_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.hover_card = hovered;
        if !hovered {
            self.schedule_preview_close(cx);
        }
    }

    fn schedule_preview_close(&mut self, cx: &mut Context<Self>) {
        self.hover_gen += 1;
        let generation = self.hover_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(180)).await;
            let _ = this.update(cx, |s, cx| {
                if s.hover_gen == generation
                    && s.hover_icon.is_none()
                    && !s.hover_card
                    && s.popout.is_some_and(|p| p.is_preview())
                {
                    s.close_popout(cx);
                }
            });
        })
        .detach();
    }

    fn cancel_menu(&mut self) {
        if let Some(m) = self.menu.take() {
            if std::env::var_os("CAELUM_DEBUG").is_some() {
                eprintln!("menu {} dismissed", m.token);
            }
            self.send(Cmd::MenuPick(m.token, None));
        }
    }

    /// The user picked a menu entry.
    pub fn menu_pick(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(m) = self.menu.take() {
            self.send(Cmd::MenuPick(m.token, Some(id)));
        }
        self.close_popout(cx);
    }

    pub fn show_taskbar_menu(&self, monitor: usize) {
        self.send(Cmd::TaskbarMenu { monitor });
    }

    pub fn hidden_taskbar_elements(&self, monitor: usize) -> &[TaskbarElement] {
        self.monitors
            .get(monitor)
            .and_then(|m| self.hidden_elements.get(&monitor_key(&m.info)))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn toggle_taskbar_element(&mut self, monitor: usize, element: TaskbarElement, cx: &mut Context<Self>) {
        let Some(m) = self.monitors.get(monitor) else { return };
        let key = monitor_key(&m.info);
        let hidden = self.hidden_elements.entry(key.clone()).or_default();
        if let Some(index) = hidden.iter().position(|&candidate| candidate == element) {
            hidden.remove(index);
            if hidden.is_empty() {
                self.hidden_elements.remove(&key);
            }
        } else {
            hidden.push(element);
            if element == TaskbarElement::Dock {
                if self.hover_icon.is_some_and(|(_, screen, _)| screen == monitor) {
                    self.hover_icon = None;
                    self.hover_gen += 1;
                }
                if self.popout_monitor == monitor && self.popout.is_some_and(Popout::is_preview) {
                    self.close_popout(cx);
                }
            }
        }
        if let Ok(text) = toml::to_string_pretty(&self.hidden_elements) {
            let _ = std::fs::write(hidden_elements_path(), text);
        }
        cx.notify();
    }

    // ------------------------------------------------------------ translucency

    pub fn is_translucent(&self, monitor: usize) -> bool {
        self.monitors.get(monitor).is_some_and(|m| self.translucent.contains(&monitor_key(&m.info)))
    }

    pub fn toggle_translucent(&mut self, monitor: usize, cx: &mut Context<Self>) {
        let Some(m) = self.monitors.get(monitor) else { return };
        let key = monitor_key(&m.info);
        if let Some(i) = self.translucent.iter().position(|k| *k == key) {
            self.translucent.remove(i);
        } else {
            self.translucent.push(key);
        }
        let _ = std::fs::write(crate::config::dir().join("translucent.txt"), self.translucent.join("\n"));
        cx.notify();
    }

    pub fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        sys::autostart::set(!self.autostart);
        self.autostart = sys::autostart::is_enabled();
        cx.notify();
    }

    // ------------------------------------------------------------ theme / input

    pub fn set_theme(&mut self, theme: crate::theme::Theme, cx: &mut Context<Self>) {
        crate::theme::set(theme);
        let _ = std::fs::write(theme_path(), theme.key());
        cx.notify();
    }

    /// Japanese IME on (あ) / off (A).
    pub fn set_ime(&mut self, hkl: isize, on: bool, cx: &mut Context<Self>) {
        self.keyboard.current = hkl;
        self.keyboard.ime_on = on;
        self.send(Cmd::SetIme { hkl, on });
        cx.notify();
    }

    pub fn set_keyboard_layout(&mut self, hkl: isize, cx: &mut Context<Self>) {
        self.keyboard.current = hkl;
        self.send(Cmd::SetKeyboardLayout(hkl));
        cx.notify();
    }

    /// Called when an icon is clicked: previews get out of the way.
    pub fn dismiss_preview(&mut self, cx: &mut Context<Self>) {
        self.hover_gen += 1;
        self.hover_card = false;
        if self.popout.is_some_and(|p| p.is_preview()) {
            self.close_popout(cx);
        }
    }
}

/// Stable per-screen key: the monitor's position and size in the desktop
/// layout (survives reboots as long as the display arrangement is the same).
pub fn monitor_key(m: &Monitor) -> String {
    format!("{},{},{},{}", m.rect.left, m.rect.top, m.rect.right, m.rect.bottom)
}

fn theme_path() -> std::path::PathBuf {
    crate::config::dir().join("theme.txt")
}

fn hidden_elements_path() -> std::path::PathBuf {
    crate::config::dir().join("taskbar-elements.toml")
}

/// Hidden taskbar elements per screen. Names of elements that no longer
/// exist (like "battery") are skipped instead of failing the whole file.
fn load_hidden_elements() -> BTreeMap<String, Vec<TaskbarElement>> {
    let Some(raw) = std::fs::read_to_string(hidden_elements_path())
        .ok()
        .and_then(|text| toml::from_str::<BTreeMap<String, Vec<String>>>(&text).ok())
    else {
        return BTreeMap::new();
    };
    raw.into_iter()
        .map(|(screen, names)| {
            let elements = names.iter().filter_map(|n| serde_json::from_value(serde_json::Value::String(n.clone())).ok()).collect();
            (screen, elements)
        })
        .filter(|(_, elements): &(String, Vec<TaskbarElement>)| !elements.is_empty())
        .collect()
}

fn load_translucent() -> Vec<String> {
    std::fs::read_to_string(crate::config::dir().join("translucent.txt"))
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// An app's taskbar overlay badge, exactly as it sent it.
#[derive(Clone, Default)]
pub struct Overlay {
    pub icon: Option<std::sync::Arc<gpui::RenderImage>>,
    pub description: String,
}
