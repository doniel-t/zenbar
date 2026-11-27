//! The launcher (Ctrl + Space). Empty, it shows a start page of your
//! favourite apps and folders. Typing searches apps, open windows, files,
//! settings pages and does math, all in one ranked list. Prefixes switch modes:
//!
//! * `>` caelum's own commands (popouts, power, media, themes, desktops, …)
//! * `:r` reaction images, as a gallery (Enter copies the image)
//! * `:c` the Windows clipboard history
//! * `:j` Japanese: DeepL translation, romaji → kana, and a Jisho dictionary lookup
//!
//! Tab (or Ctrl + K) opens more actions for the selected result. Drawing is
//! in `launcher_view`.

use super::calc;
use super::kana;
use super::overlay::Overlay;
use super::text_field::FieldEvent;
use crate::state::{Popout, Shell};
use crate::sys::Cmd;
use crate::sys::media::MediaCmd;
use crate::sys::power::PowerAction;
use crate::theme::{self, Theme, icon as ic};
use gpui::*;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// Most results kept in a list.
const MAX_RESULTS: usize = 60;
/// Files only join the list from this many characters on.
const FILE_MIN_CHARS: usize = 2;
/// Ranking penalties: an app beats a settings page or file that matches as well.
const SETTINGS_PENALTY: i32 = 60;
const FILE_PENALTY: i32 = 250;
/// An open window beats launching the same app again.
const WINDOW_BONUS: i32 = 40;
/// Matches on a keyword count less than matches on the name.
const KEYWORD_PENALTY: i32 = 100;

/// What the launcher searches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Mode {
    Search,
    Commands,
    Reactions,
    Clipboard,
    Japanese,
}

impl Mode {
    /// The modes you can switch to (start page, `>` commands).
    pub const EXTRA: [Mode; 4] = [Mode::Commands, Mode::Reactions, Mode::Clipboard, Mode::Japanese];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Search => "Search",
            Mode::Commands => "Commands",
            Mode::Reactions => "Reactions",
            Mode::Clipboard => "Clipboard",
            Mode::Japanese => "Japanese",
        }
    }

    pub fn prefix(self) -> &'static str {
        match self {
            Mode::Search => "",
            Mode::Commands => ">",
            Mode::Reactions => ":r",
            Mode::Clipboard => ":c",
            Mode::Japanese => ":j",
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Mode::Search => PLACEHOLDER,
            Mode::Commands => "Search caelum commands",
            Mode::Reactions => "Search reaction images",
            Mode::Clipboard => "Search the clipboard history",
            Mode::Japanese => "Look up a word (English, romaji or Japanese)",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Mode::Search => ic::SEARCH,
            Mode::Commands => ic::COMMAND,
            Mode::Reactions => ic::PHOTO,
            Mode::Clipboard => ic::PASTE,
            Mode::Japanese => ic::CHARACTERS,
        }
    }

    /// A mode prefix at the start of what was typed, and the rest.
    fn detect(text: &str) -> Option<(Mode, &str)> {
        if let Some(rest) = text.strip_prefix('>') {
            return Some((Mode::Commands, rest.trim_start()));
        }
        let lower = text.to_lowercase();
        for (prefixes, mode) in [
            (&[":r ", ":reactions "][..], Mode::Reactions),
            (&[":c ", ":clip "][..], Mode::Clipboard),
            (&[":j ", ":jp "][..], Mode::Japanese),
        ] {
            for p in prefixes {
                if lower.starts_with(p) {
                    return Some((mode, text[p.len()..].trim_start()));
                }
            }
        }
        None
    }
}

pub(crate) const PLACEHOLDER: &str = "Search apps, windows, files and settings";

#[derive(Clone)]
pub(crate) enum Glyph {
    Image(Arc<RenderImage>),
    Icon(&'static str),
    Letter(char),
    /// The shell's thumbnail of a path (loaded on demand).
    Thumb(String),
}

#[derive(Clone)]
pub(crate) enum Action {
    /// An app from the app index (AppUserModelID / parsing name).
    App(String),
    /// A settings page or anything else the shell opens.
    Open(String),
    /// A file or folder (Ctrl + Enter shows it in Explorer).
    File(String),
    /// Copy the text (calculator results, kana).
    Copy(String),
    Run(Command),
    /// Bring an open window to the front.
    Window(isize),
    /// A reaction image (Enter copies it).
    Reaction(String),
    /// A clipboard history entry (by id).
    Clip(String),
    /// A dictionary entry.
    Word { word: String, reading: String },
    /// Switch the launcher to another mode.
    Mode(Mode),
}

#[derive(Clone)]
pub(crate) struct Item {
    pub title: String,
    pub subtitle: String,
    pub glyph: Glyph,
    pub action: Action,
    /// Key for launch counts, so what you use most floats up.
    pub usage_key: Option<String>,
}

pub(crate) enum Layout {
    List,
    /// The start page: titled groups of tiles (ranges into `items`).
    Home(Vec<(String, Range<usize>)>),
    /// Image thumbnails in a Pinterest-style masonry.
    Gallery(super::launcher_view::Masonry),
}

pub(crate) struct Results {
    pub layout: Layout,
    pub items: Vec<Item>,
    /// Shown instead of the list when there's nothing to show.
    pub note: Option<String>,
    /// Still loading something (shown in the footer).
    pub busy: Option<&'static str>,
}

impl Results {
    fn list(items: Vec<Item>) -> Self {
        Self { layout: Layout::List, items, note: None, busy: None }
    }
}

/// More things to do with a result (Tab).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Primary,
    Admin,
    Reveal,
    CopyPath,
    CopyFile,
    OpenWith,
    Terminal,
    CloseWindow,
    Uninstall,
    DeleteClip,
    CopyReading,
    Jisho,
    OpenFile,
}

/// The actions for a result: what, its label, icon and shortcut.
pub(crate) fn acts(item: &Item) -> Vec<(Act, &'static str, &'static str, &'static str)> {
    use Act::*;
    match &item.action {
        Action::App(_) => vec![
            (Primary, "Open", ic::OPEN, "↵"),
            (Admin, "Run as administrator", ic::SHIELD, ""),
            (Uninstall, "Uninstall…", ic::DELETE, ""),
        ],
        Action::File(p) if std::path::Path::new(p).is_dir() => vec![
            (Primary, "Open", ic::FOLDER_OPEN, "↵"),
            (Terminal, "Open in terminal", ic::COMMAND, ""),
            (Reveal, "Show in folder", ic::FOLDER, "Ctrl ↵"),
            (CopyPath, "Copy path", ic::COPY, ""),
        ],
        Action::File(p) => {
            let mut v = vec![
                (Primary, "Open", ic::OPEN, "↵"),
                (Reveal, "Show in folder", ic::FOLDER, "Ctrl ↵"),
                (OpenWith, "Open with…", ic::OPEN_WITH, ""),
                (CopyFile, "Copy file", ic::COPY, ""),
                (CopyPath, "Copy path", ic::COPY, ""),
            ];
            if p.to_lowercase().ends_with(".exe") {
                v.insert(1, (Admin, "Run as administrator", ic::SHIELD, ""));
            }
            v
        }
        Action::Window(_) => vec![(Primary, "Switch to window", ic::OPEN, "↵"), (CloseWindow, "Close window", ic::CLOSE, "")],
        Action::Reaction(_) => vec![
            (Primary, "Copy image", ic::COPY, "↵"),
            (OpenFile, "Open", ic::OPEN, ""),
            (Reveal, "Show in folder", ic::FOLDER, "Ctrl ↵"),
            (CopyPath, "Copy path", ic::COPY, ""),
        ],
        Action::Clip(_) => vec![(Primary, "Copy to clipboard", ic::PASTE, "↵"), (DeleteClip, "Delete from history", ic::DELETE, "")],
        Action::Word { .. } => vec![
            (Primary, "Copy word", ic::COPY, "↵"),
            (CopyReading, "Copy reading", ic::COPY, ""),
            (Jisho, "Open on jisho.org", ic::GLOBE, ""),
        ],
        Action::Copy(_) => vec![(Primary, "Copy", ic::COPY, "↵")],
        Action::Run(_) => vec![(Primary, "Run", ic::COMMAND, "↵")],
        Action::Mode(_) | Action::Open(_) => vec![(Primary, "Open", ic::OPEN, "↵")],
    }
}

/// caelum's own features, for `>` mode.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Command {
    Open(Popout),
    Power(PowerAction),
    Media(MediaCmd),
    ToggleMute,
    DesktopDelta(i32),
    Desktop(usize),
    Theme(Theme),
    Language(isize),
    Ime { hkl: isize, on: bool },
    ToggleTranslucent,
    RestartCaelum,
    QuitCaelum,
}

/// Settings pages: name, extra search words, `ms-settings:` page.
const SETTINGS: &[(&str, &str, &str)] = &[
    ("Display", "screen resolution brightness monitor scale hdr refresh rate", "display"),
    ("Night light", "blue light warm evening", "nightlight"),
    ("Graphics", "gpu performance preference", "display-advancedgraphics"),
    ("Sound", "audio speakers headphones microphone output input", "sound"),
    ("Volume mixer", "app volume audio", "apps-volume"),
    ("Notifications", "alerts banners toast", "notifications"),
    ("Focus", "do not disturb concentrate", "focus"),
    ("Power & battery", "sleep energy saver screen timeout", "powersleep"),
    ("Storage", "disk space cleanup storage sense drives", "storagesense"),
    ("Multitasking", "snap windows alt tab desktops", "multitasking"),
    ("Clipboard", "history copy paste", "clipboard"),
    ("Remote Desktop", "rdp remote access", "remotedesktop"),
    ("Troubleshoot", "fix problems", "troubleshoot"),
    ("Recovery", "reset reinstall advanced startup", "recovery"),
    ("Activation", "product key license", "activation"),
    ("About", "pc name specs device version system info", "about"),
    ("Bluetooth & devices", "pair headphones controller", "bluetooth"),
    ("Printers & scanners", "print", "printers"),
    ("Mouse", "pointer cursor scroll speed", "mousetouchpad"),
    ("Touchpad", "trackpad gestures", "devices-touchpad"),
    ("Pen & Windows Ink", "stylus", "pen"),
    ("AutoPlay", "usb removable", "autoplay"),
    ("Network & internet", "connection status", "network-status"),
    ("Wi-Fi", "wireless wlan networks", "network-wifi"),
    ("Ethernet", "lan cable", "network-ethernet"),
    ("VPN", "virtual private network", "network-vpn"),
    ("Mobile hotspot", "share internet tethering", "network-mobilehotspot"),
    ("Proxy", "network proxy", "network-proxy"),
    ("Airplane mode", "flight", "network-airplanemode"),
    ("Personalization", "appearance customize", "personalization"),
    ("Background", "wallpaper desktop image", "personalization-background"),
    ("Colors", "accent dark mode light mode transparency", "colors"),
    ("Themes", "appearance", "themes"),
    ("Lock screen", "screensaver", "lockscreen"),
    ("Fonts", "typeface", "fonts"),
    ("Start", "start menu", "personalization-start"),
    ("Taskbar", "system tray", "taskbar"),
    ("Installed apps", "uninstall programs remove software", "appsfeatures"),
    ("Default apps", "browser file associations open with", "defaultapps"),
    ("Startup apps", "autostart boot login", "startupapps"),
    ("Optional features", "add features", "optionalfeatures"),
    ("Your info", "account microsoft profile picture", "yourinfo"),
    ("Sign-in options", "password pin windows hello fingerprint face", "signinoptions"),
    ("Email & accounts", "mail", "emailandaccounts"),
    ("Backup", "onedrive sync", "backup"),
    ("Date & time", "clock time zone", "dateandtime"),
    ("Language & region", "locale format display language", "regionlanguage"),
    ("Typing", "autocorrect suggestions touch keyboard", "typing"),
    ("Keyboard", "input language layout hot keys", "keyboard"),
    ("Speech", "voice recognition", "speech"),
    ("Gaming", "game mode game bar xbox", "gaming-gamemode"),
    ("Accessibility", "ease of access", "easeofaccess"),
    ("Text size", "font size bigger", "easeofaccess-display"),
    ("Privacy & security", "permissions", "privacy"),
    ("Camera permissions", "webcam privacy", "privacy-webcam"),
    ("Microphone permissions", "mic privacy", "privacy-microphone"),
    ("Location", "gps privacy", "privacy-location"),
    ("Windows Security", "defender antivirus firewall virus", "windowsdefender"),
    ("Windows Update", "updates upgrade patch", "windowsupdate"),
    ("For developers", "developer mode sudo terminal", "developers"),
];

fn best(query: &str, name: &str, keywords: &str) -> Option<i32> {
    let name_score = crate::sys::apps::score(query, name);
    let kw_score = keywords
        .split(' ')
        .filter_map(|k| crate::sys::apps::score(query, k))
        .filter(|s| *s >= 600)
        .max()
        .map(|s| s - KEYWORD_PENALTY);
    name_score.max(kw_score)
}

/// A file matches if the name matches the query, or every typed word.
fn file_score(query: &str, name: &str) -> Option<i32> {
    crate::sys::apps::score(query, name).or_else(|| {
        let n = name.to_lowercase();
        query.to_lowercase().split_whitespace().all(|w| n.contains(w)).then_some(150)
    })
}

fn app_item(a: &crate::sys::apps::AppEntry, label: Option<&str>) -> Item {
    Item {
        title: label.map(str::to_string).unwrap_or_else(|| a.name.clone()),
        subtitle: "App".into(),
        glyph: match &a.icon {
            Some(i) => Glyph::Image(i.clone()),
            None => Glyph::Letter(a.name.chars().next().unwrap_or('?')),
        },
        action: Action::App(a.id.clone()),
        usage_key: Some(a.id.clone()),
    }
}

/// A start page entry: an app by its Start menu name, or a path
/// ("Label | path" names it).
fn home_item(s: &Shell, spec: &str) -> Option<Item> {
    let (label, target) = match spec.split_once('|') {
        Some((l, t)) => (Some(l.trim()), t.trim()),
        None => (None, spec.trim()),
    };
    let is_path = target.contains(":\\") || target.starts_with('~') || target.starts_with('%') || target.starts_with("\\\\");
    if !is_path {
        let a = s.apps.iter().find(|a| a.name.eq_ignore_ascii_case(target))?;
        return Some(app_item(a, label));
    }
    let path = crate::config::expand_path(target);
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return None;
    }
    let is_dir = p.is_dir();
    let name = label.map(str::to_string).unwrap_or_else(|| p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    Some(Item {
        title: name,
        subtitle: if is_dir { "Folder" } else { "App" }.into(),
        glyph: Glyph::Thumb(path.clone()),
        action: Action::File(path.clone()),
        usage_key: Some(path),
    })
}

fn ago(unix: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    match (now - unix).max(0) {
        d if d < 60 => "just now".into(),
        d if d < 3600 => format!("{} min ago", d / 60),
        d if d < 86400 => format!("{} h ago", d / 3600),
        d => format!("{} d ago", d / 86400),
    }
}

impl Overlay {
    pub(crate) fn owner_hwnd(&self, cx: &App) -> isize {
        self.shell.read(cx).monitors.get(self.monitor).map(|m| m.overlay_hwnd).unwrap_or(0)
    }

    /// The results, computed once per change of the query or of what they're
    /// built from (render runs every frame while the launcher is open).
    pub(crate) fn results(&self, cx: &App) -> Rc<Results> {
        let s = self.shell.read(cx);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.mode, &self.query, s.apps.as_ptr() as usize, s.apps.len()).hash(&mut h);
        (&s.files.0, s.files.1.len(), &self.files_asked, theme::current().key()).hash(&mut h);
        (s.keyboard.current, s.keyboard.ime_on, s.keyboard.langs.len(), s.desktops.current, s.desktops.count).hash(&mut h);
        (s.reactions.as_ref().map(|r| (r.as_ptr() as usize, r.len())), s.clip_gen, &s.jisho.0, s.jisho.1.len()).hash(&mut h);
        (&s.translation.0, s.translation.1.as_ref().map(|t| t.as_ref().map(|t| t.text.clone()).map_err(|e| e.clone()))).hash(&mut h);
        if self.mode == Mode::Search {
            for w in &s.windows {
                (w.hwnd, &w.title).hash(&mut h);
            }
        }
        let key = h.finish();
        if let Some((k, r)) = &*self.results_cache.borrow() {
            if *k == key {
                return r.clone();
            }
        }
        let r = Rc::new(self.compute_results(s));
        *self.results_cache.borrow_mut() = Some((key, r.clone()));
        r
    }

    fn usage_bonus(&self, key: &str) -> i32 {
        self.usage.get(key).min(50) as i32 * 8
    }

    fn compute_results(&self, s: &Shell) -> Results {
        let q = self.query.trim();
        match self.mode {
            Mode::Commands => {
                let mut items = self.command_results(s, q);
                // the other modes are commands too
                for m in [Mode::Reactions, Mode::Clipboard, Mode::Japanese] {
                    let title = format!("{} ({})", m.label(), m.prefix());
                    if q.is_empty() || best(q, &title, "mode search images history dictionary kana").is_some() {
                        items.push(Item { title, subtitle: "Launcher".into(), glyph: Glyph::Icon(m.icon()), action: Action::Mode(m), usage_key: None });
                    }
                }
                Results::list(items)
            }
            Mode::Reactions => self.reaction_results(s, q),
            Mode::Clipboard => self.clip_results(s, q),
            Mode::Japanese => self.japanese_results(s, q),
            Mode::Search if q.is_empty() => self.home(s),
            Mode::Search => self.search_results(s, q),
        }
    }

    fn home(&self, s: &Shell) -> Results {
        let mut items = Vec::new();
        let mut sections = Vec::new();
        for g in &s.cfg.launcher_home {
            let start = items.len();
            items.extend(g.items.iter().filter_map(|spec| home_item(s, spec)));
            if items.len() > start {
                sections.push((g.title.clone(), start..items.len()));
            }
        }
        let start = items.len();
        for m in Mode::EXTRA {
            items.push(Item {
                title: m.label().into(),
                subtitle: m.prefix().into(),
                glyph: Glyph::Icon(m.icon()),
                action: Action::Mode(m),
                usage_key: None,
            });
        }
        sections.push(("Modes".into(), start..items.len()));
        let busy = s.apps.is_empty().then_some("Indexing apps…");
        Results { layout: Layout::Home(sections), items, note: None, busy }
    }

    fn search_results(&self, s: &Shell, q: &str) -> Results {
        let mut out = Vec::new();
        if let Some(v) = calc::eval(q) {
            let text = calc::format(v);
            out.push(Item {
                title: format!("= {text}"),
                subtitle: format!("{q}  ·  Calculator"),
                glyph: Glyph::Icon(ic::CALCULATOR),
                action: Action::Copy(text),
                usage_key: None,
            });
        }
        let mut scored: Vec<(i32, Item)> = Vec::new();
        for w in &s.windows {
            if w.title.trim().is_empty() {
                continue;
            }
            let sc = crate::sys::apps::score(q, &w.app_name).max(crate::sys::apps::score(q, &w.title).map(|x| x - 40));
            if let Some(sc) = sc {
                scored.push((
                    sc + WINDOW_BONUS,
                    Item {
                        title: w.title.clone(),
                        subtitle: format!("{}  ·  Open window", w.app_name),
                        glyph: match w.icon_color.as_ref().or(w.icon.as_ref()) {
                            Some(i) => Glyph::Image(i.clone()),
                            None => Glyph::Icon(ic::APPS),
                        },
                        action: Action::Window(w.hwnd),
                        usage_key: None,
                    },
                ));
            }
        }
        for a in &s.apps {
            if let Some(sc) = crate::sys::apps::score(q, &a.name) {
                scored.push((sc + self.usage_bonus(&a.id), app_item(a, None)));
            }
        }
        for (name, keywords, page) in SETTINGS {
            if let Some(sc) = best(q, name, keywords) {
                let uri = format!("ms-settings:{page}");
                scored.push((
                    sc - SETTINGS_PENALTY + self.usage_bonus(&uri),
                    Item {
                        title: (*name).into(),
                        subtitle: "Settings".into(),
                        glyph: Glyph::Icon(ic::SETTINGS),
                        action: Action::Open(uri.clone()),
                        usage_key: Some(uri),
                    },
                ));
            }
        }
        // Results for an earlier prefix of the query stay until the newer ones arrive.
        let (files_q, files) = &s.files;
        if q.chars().count() >= FILE_MIN_CHARS && !files_q.is_empty() && q.to_lowercase().starts_with(&files_q.to_lowercase()) {
            for f in files {
                if let Some(sc) = file_score(q, &f.name) {
                    // the shallower, the likelier it's what you mean
                    let depth = f.folder.matches('\\').count() as i32;
                    scored.push((
                        sc - FILE_PENALTY - depth * 6 + self.usage_bonus(&f.path),
                        Item {
                            title: f.name.clone(),
                            subtitle: f.folder.clone(),
                            glyph: match &f.icon {
                                Some(i) => Glyph::Image(i.clone()),
                                None => Glyph::Icon(if f.is_dir { ic::FOLDER } else { ic::DOCUMENT }),
                            },
                            action: Action::File(f.path.clone()),
                            usage_key: Some(f.path.clone()),
                        },
                    ));
                }
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.to_lowercase().cmp(&b.1.title.to_lowercase())));
        out.extend(scored.into_iter().map(|(_, i)| i));
        out.truncate(MAX_RESULTS);
        let mut r = Results::list(out);
        if !self.files_asked.is_empty() && s.files.0 != self.files_asked {
            r.busy = Some("Searching files…");
        }
        if r.items.is_empty() {
            r.note = Some(format!("No results for “{q}”"));
        }
        r
    }

    fn reaction_results(&self, s: &Shell, q: &str) -> Results {
        let mut r = Results { layout: Layout::Gallery(Default::default()), items: Vec::new(), note: None, busy: None };
        let Some(list) = &s.reactions else {
            r.busy = Some("Loading images…");
            r.note = Some("Loading reaction images…".into());
            return r;
        };
        let ql = q.to_lowercase();
        let mut scored: Vec<(i32, usize)> = list
            .iter()
            .enumerate()
            .filter_map(|(i, x)| {
                let sc = if q.is_empty() {
                    Some(0)
                } else {
                    crate::sys::apps::score(q, &x.name).or_else(|| crate::sys::apps::score(q, &x.folder).map(|s| s - 80)).or_else(|| {
                        let hay = format!("{} {}", x.folder, x.name).to_lowercase();
                        ql.split_whitespace().all(|w| hay.contains(w)).then_some(100)
                    })
                };
                sc.map(|sc| (sc + self.usage_bonus(&x.path), i))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let aspects: Vec<f32> = scored.iter().map(|(_, i)| list[*i].aspect).collect();
        r.layout = Layout::Gallery(super::launcher_view::masonry(&aspects));
        r.items = scored
            .into_iter()
            .map(|(_, i)| {
                let x = &list[i];
                Item {
                    title: x.name.clone(),
                    subtitle: if x.folder.is_empty() { x.ext.to_uppercase() } else { format!("{}  ·  {}", x.folder, x.ext.to_uppercase()) },
                    glyph: Glyph::Thumb(x.path.clone()),
                    action: Action::Reaction(x.path.clone()),
                    usage_key: Some(x.path.clone()),
                }
            })
            .collect();
        if r.items.is_empty() {
            r.note = Some(if list.is_empty() {
                format!("No images in {}", crate::config::expand_path(&s.cfg.reaction_dir))
            } else {
                format!("No images match “{q}”")
            });
        }
        r
    }

    fn clip_results(&self, s: &Shell, q: &str) -> Results {
        let mut r = Results::list(Vec::new());
        match &s.clip_history {
            None => {
                r.busy = Some("Loading…");
                r.note = Some("Loading the clipboard history…".into());
            }
            Some(Err(e)) if !e.contains("is off") => r.note = Some(e.clone()),
            Some(Err(e)) => {
                r.items.push(Item {
                    title: "Turn on clipboard history".into(),
                    subtitle: format!("{e}  ·  opens Settings › Clipboard"),
                    glyph: Glyph::Icon(ic::SETTINGS),
                    action: Action::Open("ms-settings:clipboard".into()),
                    usage_key: None,
                });
            }
            Some(Ok(list)) => {
                let ql = q.to_lowercase();
                r.items = list
                    .iter()
                    .filter(|e| q.is_empty() || e.text.as_ref().is_some_and(|t| t.to_lowercase().contains(&ql)))
                    .map(|e| {
                        let (title, detail) = match &e.text {
                            Some(t) => {
                                let one_line: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
                                let short: String = one_line.chars().take(160).collect();
                                (short, format!("{} characters", t.chars().count()))
                            }
                            None => ("Image".to_string(), "Picture".to_string()),
                        };
                        Item {
                            title,
                            subtitle: format!("{}  ·  {detail}", ago(e.time)),
                            glyph: match &e.image {
                                Some(i) => Glyph::Image(i.clone()),
                                None => Glyph::Icon(ic::PASTE),
                            },
                            action: Action::Clip(e.id.clone()),
                            usage_key: None,
                        }
                    })
                    .collect();
                if r.items.is_empty() {
                    r.note = Some(if list.is_empty() { "The clipboard history is empty".into() } else { format!("Nothing matches “{q}”") });
                }
            }
        }
        r
    }

    fn japanese_results(&self, s: &Shell, q: &str) -> Results {
        let mut items = Vec::new();
        let config_file = crate::config::dir().join("config.toml").to_string_lossy().into_owned();
        let has_key = !s.cfg.deepl_key.trim().is_empty();
        let translated = !has_key || s.translation.0 == q;
        if has_key && s.translation.0 == q {
            match &s.translation.1 {
                Some(Ok(t)) if !t.text.is_empty() => {
                    items.push(Item {
                        title: t.text.clone(),
                        subtitle: format!("Translation  ·  {} → {}  ·  DeepL", t.from, t.to.trim_end_matches("-US")),
                        glyph: Glyph::Icon(ic::GLOBE),
                        action: Action::Copy(t.text.clone()),
                        usage_key: None,
                    });
                    // how the Japanese side reads
                    if !t.words.is_empty() {
                        let roma = kana::romaji_sentence(&t.words);
                        let reading: String = t.words.iter().map(|(_, r)| r.as_str()).collect::<Vec<_>>().join(" ");
                        items.push(Item {
                            title: roma.clone(),
                            subtitle: format!("Romaji  ·  {reading}"),
                            glyph: Glyph::Icon(ic::CHARACTERS),
                            action: Action::Copy(roma),
                            usage_key: None,
                        });
                    }
                }
                Some(Err(e)) => items.push(Item {
                    title: "Couldn't translate".into(),
                    subtitle: e.clone(),
                    glyph: Glyph::Icon(ic::GLOBE),
                    action: Action::Open(config_file.clone()),
                    usage_key: None,
                }),
                _ => {}
            }
        }
        if let Some(h) = kana::hiragana(q) {
            let k = kana::katakana(&h);
            items.push(Item { title: h.clone(), subtitle: "Hiragana".into(), glyph: Glyph::Letter('あ'), action: Action::Copy(h), usage_key: None });
            items.push(Item { title: k.clone(), subtitle: "Katakana".into(), glyph: Glyph::Letter('ア'), action: Action::Copy(k), usage_key: None });
        }
        let answered = s.jisho.0 == q;
        if answered {
            for w in &s.jisho.1 {
                let title = if w.reading.is_empty() || w.reading == w.word { w.word.clone() } else { format!("{}  【{}】", w.word, w.reading) };
                let mut sub = w.meanings.join("; ");
                if w.common {
                    sub.push_str("  ·  common");
                }
                if let Some(j) = &w.jlpt {
                    sub.push_str(&format!("  ·  {j}"));
                }
                items.push(Item {
                    title,
                    subtitle: sub,
                    glyph: Glyph::Letter(w.word.chars().next().unwrap_or('?')),
                    action: Action::Word { word: w.word.clone(), reading: w.reading.clone() },
                    usage_key: None,
                });
            }
        }
        if !has_key && !q.is_empty() {
            items.push(Item {
                title: "Add a DeepL key for translations".into(),
                subtitle: "deepl_key in config.toml  ·  free at deepl.com/pro-api".into(),
                glyph: Glyph::Icon(ic::GLOBE),
                action: Action::Open(config_file),
                usage_key: None,
            });
        }
        let mut r = Results::list(items);
        if q.is_empty() {
            r.note = Some(if has_key { "Type a word or sentence to translate and look up" } else { "Type a word in English, romaji or Japanese" }.into());
        } else if !answered || !translated {
            r.busy = Some("Looking up…");
        } else if r.items.is_empty() {
            r.note = Some(format!("No entries for “{q}”"));
        }
        r
    }

    fn command_results(&self, s: &Shell, q: &str) -> Vec<Item> {
        let mut all: Vec<(&'static str, String, &'static str, &'static str, Command)> = vec![
            ("Dashboard", "Open dashboard".into(), "calendar weather clock date home", ic::DASHBOARD, Command::Open(Popout::Dashboard)),
            ("Dashboard", "Open now playing".into(), "media music player spotify", ic::MUSIC, Command::Open(Popout::Media)),
            ("Dashboard", "Open performance".into(), "cpu ram memory gpu disk stats usage", ic::PERFORMANCE, Command::Open(Popout::Performance)),
            ("Volume", "Open volume mixer".into(), "sound audio apps", ic::VOL_3, Command::Open(Popout::Volume)),
            ("Volume", "Mute / unmute".into(), "sound audio silence", ic::VOL_MUTE, Command::ToggleMute),
            ("Network", "Open network panel".into(), "wifi wi-fi internet ethernet throughput", ic::WIFI, Command::Open(Popout::Network)),
            ("caelum", "Open caelum settings".into(), "preferences taskbar config tray", ic::SETTINGS, Command::Open(Popout::Settings)),
            ("Power", "Open power menu".into(), "shutdown restart", ic::POWER, Command::Open(Popout::Power)),
            ("Media", "Play / pause".into(), "music song resume stop", ic::PLAY, Command::Media(MediaCmd::PlayPause)),
            ("Media", "Next track".into(), "music song skip forward", ic::NEXT, Command::Media(MediaCmd::Next)),
            ("Media", "Previous track".into(), "music song back", ic::PREV, Command::Media(MediaCmd::Prev)),
            ("Power", "Lock".into(), "screen away", ic::LOCK, Command::Power(PowerAction::Lock)),
            ("Power", "Sleep".into(), "suspend standby", ic::SLEEP, Command::Power(PowerAction::Sleep)),
            ("Power", "Sign out".into(), "log off logout", ic::SIGN_OUT, Command::Power(PowerAction::SignOut)),
            ("Power", "Restart".into(), "reboot", ic::RESTART, Command::Power(PowerAction::Restart)),
            ("Power", "Shut down".into(), "shutdown power off turn off", ic::POWER, Command::Power(PowerAction::Shutdown)),
            ("Desktops", "Next desktop".into(), "virtual workspace right", ic::DESKTOPS, Command::DesktopDelta(1)),
            ("Desktops", "Previous desktop".into(), "virtual workspace left", ic::DESKTOPS, Command::DesktopDelta(-1)),
        ];
        for i in 0..s.desktops.count {
            all.push(("Desktops", format!("Switch to desktop {}", i + 1), "virtual workspace go", ic::DESKTOPS, Command::Desktop(i)));
        }
        for t in Theme::ALL {
            all.push(("Theme", format!("Theme: {}", t.label()), "color scheme appearance look", ic::THEME, Command::Theme(t)));
        }
        for lang in &s.keyboard.langs {
            all.push((
                "Keyboard",
                format!("Input language: {} ({})", lang.name, lang.layout),
                "keyboard layout switch language",
                ic::KEYBOARD,
                Command::Language(lang.hkl),
            ));
        }
        if let Some(jp) = s.keyboard.langs.iter().find(|l| l.ime) {
            let on = !(s.keyboard.ime_on && crate::sys::keyboard::is_japanese(s.keyboard.current));
            let label = if on { "Japanese input: switch to あ" } else { "Japanese input: switch to A" };
            all.push(("Keyboard", label.into(), "ime japanese hiragana kana toggle", ic::KEYBOARD, Command::Ime { hkl: jp.hkl, on }));
        }
        all.extend([
            ("caelum", "Toggle translucent bar on this screen".to_string(), "transparent blur bar", ic::THEME, Command::ToggleTranslucent),
            ("caelum", "Restart caelum".into(), "reload relaunch", ic::RESTART, Command::RestartCaelum),
            ("caelum", "Quit caelum".into(), "exit close stop", ic::CLOSE, Command::QuitCaelum),
        ]);

        let current_theme = theme::current();
        let mut scored: Vec<(i32, usize, Item)> = all
            .into_iter()
            .enumerate()
            .filter_map(|(order, (category, title, keywords, glyph, cmd))| {
                let sc = best(q, &title, keywords).or_else(|| best(q, category, "").map(|s| s - KEYWORD_PENALTY))?;
                let key = format!("cmd:{title}");
                let active = match cmd {
                    Command::Theme(t) => t == current_theme,
                    Command::Language(hkl) => hkl == s.keyboard.current,
                    Command::Desktop(i) => i == s.desktops.current,
                    _ => false,
                };
                let subtitle = if active { format!("{category}  ·  current") } else { category.to_string() };
                let bonus = if q.is_empty() { 0 } else { self.usage.get(&key).min(50) as i32 * 8 };
                Some((sc + bonus, order, Item { title, subtitle, glyph: Glyph::Icon(glyph), action: Action::Run(cmd), usage_key: Some(key) }))
            })
            .collect();
        // empty query: everything in its natural order
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut out: Vec<Item> = scored.into_iter().map(|(_, _, i)| i).collect();
        out.extend(
            [
                ("Open caelum's config folder", crate::config::dir()),
                ("Edit config.toml", crate::config::dir().join("config.toml")),
            ]
            .into_iter()
            .filter(|(title, _)| q.is_empty() || best(q, title, "folder files config settings").is_some())
            .map(|(title, path)| Item {
                title: title.into(),
                subtitle: "caelum".into(),
                glyph: Glyph::Icon(if title.starts_with("Edit") { ic::EDIT } else { ic::FOLDER }),
                action: Action::Open(path.to_string_lossy().into_owned()),
                usage_key: None,
            }),
        );
        out
    }

    pub(crate) fn activate(&mut self, item: &Item, reveal: bool, cx: &mut Context<Self>) {
        if let Some(k) = &item.usage_key {
            self.usage.bump(k);
        }
        let owner = self.owner_hwnd(cx);
        let send = |this: &Self, cx: &mut Context<Self>, c: Cmd| this.shell.read(cx).send(c);
        match &item.action {
            Action::App(id) => send(self, cx, Cmd::Launch(id.clone())),
            Action::Open(p) => send(self, cx, Cmd::LaunchPath(p.clone())),
            Action::File(p) => send(self, cx, if reveal { Cmd::Reveal(p.clone()) } else { Cmd::LaunchPath(p.clone()) }),
            Action::Copy(t) => cx.write_to_clipboard(ClipboardItem::new_string(t.clone())),
            Action::Window(h) => send(self, cx, Cmd::Focus(*h, false)),
            Action::Reaction(p) => send(self, cx, if reveal { Cmd::Reveal(p.clone()) } else { Cmd::CopyFile(p.clone(), owner) }),
            Action::Clip(id) => send(self, cx, Cmd::ClipUse(id.clone())),
            Action::Word { word, .. } => cx.write_to_clipboard(ClipboardItem::new_string(word.clone())),
            Action::Mode(m) => {
                self.set_mode(*m, "", cx);
                return;
            }
            Action::Run(c) => {
                self.run_command(*c, cx);
                return;
            }
        }
        self.close(cx);
    }

    /// Run one of the Tab actions on a result.
    pub(crate) fn run_act(&mut self, item: &Item, act: Act, cx: &mut Context<Self>) {
        self.actions = None;
        let owner = self.owner_hwnd(cx);
        let send = |this: &Self, cx: &mut Context<Self>, c: Cmd| this.shell.read(cx).send(c);
        let copy = |cx: &mut Context<Self>, t: &str| cx.write_to_clipboard(ClipboardItem::new_string(t.to_string()));
        match (act, &item.action) {
            (Act::Primary, _) => return self.activate(item, false, cx),
            (Act::Reveal, Action::File(p) | Action::Reaction(p)) => send(self, cx, Cmd::Reveal(p.clone())),
            (Act::CopyPath, Action::File(p) | Action::Reaction(p)) => copy(cx, p),
            (Act::CopyFile, Action::File(p)) => send(self, cx, Cmd::CopyFile(p.clone(), owner)),
            (Act::OpenWith, Action::File(p)) => send(self, cx, Cmd::OpenWith(p.clone())),
            (Act::Terminal, Action::File(p)) => send(self, cx, Cmd::Terminal(p.clone())),
            (Act::OpenFile, Action::Reaction(p)) => send(self, cx, Cmd::LaunchPath(p.clone())),
            (Act::Admin, Action::App(id)) => send(self, cx, Cmd::RunAsAdmin(format!("shell:AppsFolder\\{id}"))),
            (Act::Admin, Action::File(p)) => send(self, cx, Cmd::RunAsAdmin(p.clone())),
            (Act::Uninstall, _) => send(self, cx, Cmd::LaunchPath("ms-settings:appsfeatures".into())),
            (Act::CopyReading, Action::Word { reading, .. }) => copy(cx, reading),
            (Act::Jisho, Action::Word { word, .. }) => {
                let url = format!("https://jisho.org/search/{}", crate::sys::extras::url_encode(word));
                send(self, cx, Cmd::LaunchPath(url));
            }
            // these keep the launcher open: the list updates in place
            (Act::CloseWindow, Action::Window(h)) => {
                send(self, cx, Cmd::Close(*h));
                cx.notify();
                return;
            }
            (Act::DeleteClip, Action::Clip(id)) => {
                send(self, cx, Cmd::ClipDelete(id.clone()));
                cx.notify();
                return;
            }
            _ => {}
        }
        self.close(cx);
    }

    fn run_command(&mut self, c: Command, cx: &mut Context<Self>) {
        let monitor = self.monitor;
        match c {
            Command::Open(p) => {
                self.shell.update(cx, |s, cx| {
                    let center = s.monitors.get(monitor).map(|m| m.logical_w / 2.0).unwrap_or(960.0);
                    s.open(p, monitor, center, cx);
                });
                return;
            }
            Command::RestartCaelum => {
                crate::relaunch(cx);
                return;
            }
            Command::QuitCaelum => {
                cx.quit();
                return;
            }
            _ => {}
        }
        self.close(cx);
        self.shell.update(cx, |s, cx| match c {
            Command::Power(a) => s.send(Cmd::Power(a)),
            Command::Media(m) => s.send(Cmd::Media(m)),
            Command::ToggleMute => s.send(Cmd::ToggleMute),
            Command::DesktopDelta(d) => s.send(Cmd::DesktopDelta(d)),
            Command::Desktop(i) => s.send(Cmd::SwitchDesktop(i)),
            Command::Theme(t) => s.set_theme(t, cx),
            Command::Language(hkl) => s.set_keyboard_layout(hkl, cx),
            Command::Ime { hkl, on } => s.set_ime(hkl, on, cx),
            Command::ToggleTranslucent => s.toggle_translucent(monitor, cx),
            Command::Open(_) | Command::RestartCaelum | Command::QuitCaelum => {}
        });
    }

    /// Ask the index for files matching the query (once per distinct query),
    /// or Jisho for the word in Japanese mode.
    fn request_lookups(&mut self, cx: &mut Context<Self>) {
        let q = self.query.trim().to_string();
        match self.mode {
            Mode::Search if q.chars().count() >= FILE_MIN_CHARS && q != self.files_asked => {
                self.files_asked = q;
                self.shell.read(cx).send(Cmd::SearchFiles(self.files_asked.clone()));
            }
            Mode::Japanese if !q.is_empty() && q != self.shell.read(cx).jisho.0 => {
                let key = self.shell.read(cx).cfg.deepl_key.clone();
                self.shell.read(cx).send(Cmd::Jisho(q, key));
            }
            _ => {}
        }
    }

    /// Switch mode, with `text` in the field.
    pub(crate) fn set_mode(&mut self, mode: Mode, text: &str, cx: &mut Context<Self>) {
        self.mode = mode;
        self.actions = None;
        self.field.update(cx, |f, cx| {
            f.set_text(text, cx);
            f.set_placeholder(mode.placeholder());
        });
        self.query = text.to_string();
        let s = self.shell.read(cx);
        match mode {
            Mode::Reactions => s.send(Cmd::ListReactions(crate::config::expand_path(&s.cfg.reaction_dir))),
            Mode::Clipboard => s.send(Cmd::ClipHistory),
            _ => {}
        }
        self.query_changed(cx);
    }

    fn query_changed(&mut self, cx: &mut Context<Self>) {
        // new results: the best one is selected, without the highlight travelling
        self.selected = 0;
        self.scroll = 0;
        self.actions = None;
        self.sel_y.snap(0.0);
        self.gallery_scroll.snap(0.0);
        self.request_lookups(cx);
        cx.notify();
    }

    /// The text field changed: update the query (a mode prefix becomes a chip).
    pub(crate) fn on_field_event(&mut self, ev: &FieldEvent, cx: &mut Context<Self>) {
        match ev {
            FieldEvent::Changed => {
                let text = self.field.read(cx).text().to_string();
                if self.mode == Mode::Search {
                    if let Some((mode, rest)) = Mode::detect(&text) {
                        let rest = rest.to_string();
                        self.set_mode(mode, &rest, cx);
                        return;
                    }
                }
                self.query = text;
            }
            FieldEvent::BackspaceAtStart => {
                if self.mode == Mode::Search {
                    return;
                }
                self.mode = Mode::Search;
                self.field.update(cx, |f, _| f.set_placeholder(Mode::Search.placeholder()));
                self.query = self.field.read(cx).text().to_string();
            }
        }
        self.query_changed(cx);
    }

    /// A fresh open: empty field, the start page.
    pub(crate) fn reset_launcher(&mut self, cx: &mut Context<Self>) {
        self.query.clear();
        self.mode = Mode::Search;
        self.actions = None;
        self.files_asked.clear();
        self.selected = 0;
        self.scroll = 0;
        self.sel_y.snap(0.0);
        self.results_cache.take();
        self.field.update(cx, |f, cx| {
            f.reset(cx);
            f.set_placeholder(PLACEHOLDER);
        });
        // debug aid (with CAELUM_DEBUG_OPEN=launcher): start with this typed
        if let Ok(q) = std::env::var("CAELUM_DEBUG_QUERY") {
            // a trailing "|actions" opens the action panel too
            let (q, panel) = match q.strip_suffix("|actions") {
                Some(q) => (q.to_string(), true),
                None => (q, false),
            };
            self.field.update(cx, |f, cx| f.set_text(&q, cx));
            self.on_field_event(&FieldEvent::Changed, cx);
            if panel {
                self.actions = Some(0);
            }
        }
    }

    /// Esc: closes the action panel first. Returns whether it did.
    pub(crate) fn launcher_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.actions.take().is_some() {
            cx.notify();
            return true;
        }
        false
    }

    /// Move the selection in a grid: `dx` along the items, `dy` rows.
    fn grid_move(&mut self, r: &Results, dx: isize, dy: isize) {
        let n = r.items.len();
        if n == 0 {
            return;
        }
        // masonry: up / down within the column, left / right to the image
        // beside it in the next column
        if let Layout::Gallery(m) = &r.layout {
            let sel = self.selected.min(n - 1);
            let col = m.col_of[sel];
            if dy != 0 {
                let list = &m.cols[col];
                let pos = list.iter().position(|&i| i == sel).unwrap_or(0) as isize;
                self.selected = list[(pos + dy).clamp(0, list.len() as isize - 1) as usize];
            }
            if dx != 0 {
                let target = (col as isize + dx).clamp(0, m.cols.len() as isize - 1) as usize;
                let (_, y, _, h) = m.rects[sel];
                let mid = y + h / 2.0;
                let center = |i: usize| (m.rects[i].1 + m.rects[i].3 / 2.0 - mid).abs();
                if let Some(&i) = m.cols[target].iter().min_by(|&&a, &&b| center(a).total_cmp(&center(b))) {
                    self.selected = i;
                }
            }
            self.keep_visible(r);
            return;
        }
        if dx != 0 {
            self.selected = (self.selected as isize + dx).clamp(0, n as isize - 1) as usize;
        }
        if dy != 0 {
            let rows = super::launcher_view::grid_rows(r);
            let Some((ri, x)) = rows.iter().enumerate().find_map(|(ri, row)| row.iter().find(|(i, _)| *i == self.selected).map(|(_, x)| (ri, *x))) else {
                return;
            };
            let target = (ri as isize + dy).clamp(0, rows.len() as isize - 1) as usize;
            if let Some((i, _)) = rows[target].iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())) {
                self.selected = *i;
            }
        }
        self.keep_visible(r);
    }

    /// Scroll so the selection is on screen (rows of the list or gallery).
    fn keep_visible(&mut self, r: &Results) {
        use super::launcher_view::ROWS;
        let (row, visible) = match &r.layout {
            Layout::List => (self.selected, ROWS),
            Layout::Gallery(m) => {
                if let Some(&rect) = m.rects.get(self.selected) {
                    let target = super::launcher_view::scroll_to_show(m, self.gallery_scroll.target, rect);
                    self.gallery_scroll.set(target);
                }
                return;
            }
            Layout::Home(_) => return,
        };
        if row < self.scroll {
            self.scroll = row;
        } else if row >= self.scroll + visible {
            self.scroll = row + 1 - visible;
        }
    }

    /// Left / right move through tiles; they're taken before the text field
    /// sees them, but only in the grids.
    pub(crate) fn launcher_capture_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        if self.actions.is_some() || m.control || m.alt || m.shift || m.platform {
            return;
        }
        let r = self.results(cx);
        if matches!(r.layout, Layout::List) {
            return;
        }
        let dx = match ks.key.as_str() {
            "left" => -1,
            "right" => 1,
            _ => return,
        };
        cx.stop_propagation();
        self.grid_move(&r, dx, 0);
        cx.notify();
    }

    /// Keys the text field passes on: the selection, Enter, Tab for actions.
    pub(crate) fn launcher_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let ctrl = ks.modifiers.control;
        let key = ks.key.as_str();
        let r = self.results(cx);
        let n = r.items.len();

        // the action panel has the keyboard while it's open
        if let Some(a) = self.actions {
            let Some(item) = r.items.get(self.selected).cloned() else {
                self.actions = None;
                return;
            };
            let list = acts(&item);
            match key {
                "down" => self.actions = Some((a + 1) % list.len()),
                "up" => self.actions = Some((a + list.len() - 1) % list.len()),
                "enter" => {
                    cx.stop_propagation();
                    if let Some((act, ..)) = list.get(a) {
                        self.run_act(&item, *act, cx);
                    }
                    return;
                }
                "tab" => self.actions = None,
                "k" if ctrl => self.actions = None,
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }

        let grid = !matches!(r.layout, Layout::List);
        match key {
            "tab" => {
                if n > 0 {
                    self.actions = Some(0);
                }
            }
            "k" if ctrl => {
                if n > 0 {
                    self.actions = Some(0);
                }
            }
            "enter" => {
                cx.stop_propagation();
                if let Some(item) = r.items.get(self.selected).cloned() {
                    self.activate(&item, ctrl, cx);
                }
                return;
            }
            "down" if grid => self.grid_move(&r, 0, 1),
            "up" if grid => self.grid_move(&r, 0, -1),
            "pagedown" if grid => self.grid_move(&r, 0, 3),
            "pageup" if grid => self.grid_move(&r, 0, -3),
            "down" | "up" | "pagedown" | "pageup" if n > 0 => {
                let page = super::launcher_view::ROWS;
                self.selected = match key {
                    "down" => (self.selected + 1) % n,
                    "up" => (self.selected + n - 1) % n,
                    "pagedown" => (self.selected + page).min(n - 1),
                    _ => self.selected.saturating_sub(page),
                };
                self.keep_visible(&r);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}
