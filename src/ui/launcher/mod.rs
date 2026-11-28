//! The launcher (Win + Space by default). Empty, it shows a start page of your
//! favourite apps and folders. Typing searches apps, open windows, files,
//! settings pages and does math, all in one ranked list. Prefixes switch modes:
//!
//! * `>` zenbar's own commands (popouts, power, media, themes, desktops, …)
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

mod actions;
mod keys;
mod modes;
mod search;

#[allow(unused_imports)]
pub(crate) use actions::*;
#[allow(unused_imports)]
pub(crate) use keys::*;
#[allow(unused_imports)]
pub(crate) use modes::*;
#[allow(unused_imports)]
pub(crate) use search::*;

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
            Mode::Commands => "Search zenbar commands",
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

    /// Whether this mode can be used: `:r` needs `reaction_dir` in the config.
    pub fn available(self, s: &Shell) -> bool {
        match self {
            Mode::Reactions => !s.cfg.reaction_dir.trim().is_empty(),
            _ => true,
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

/// The launcher's own state, kept by each monitor's overlay.
pub(crate) struct LauncherState {
    /// What's typed (without a mode prefix).
    pub query: String,
    pub field: Entity<super::text_field::TextField>,
    /// What the launcher searches (a typed prefix like `>` or `:r` switches it).
    pub mode: Mode,
    /// The action panel (Tab) is open, with this action selected.
    pub actions: Option<usize>,
    /// Thumbnails already asked for.
    pub thumbs_asked: std::collections::HashSet<String>,
    /// `Shell::thumbs_evicted` when `thumbs_asked` was last tidied.
    pub thumbs_evicted_seen: u64,
    /// The reaction gallery's scroll position (px, smooth).
    pub gallery_scroll: crate::anim::Spring,
    /// Results of the last query (render runs every frame while open).
    pub results_cache: std::cell::RefCell<Option<(u64, Rc<Results>)>>,
    /// The selected result, its highlight's (smooth) position and the first visible row.
    pub selected: usize,
    pub sel_y: crate::anim::Spring,
    pub scroll: usize,
    /// `Shell::launcher_epoch` when the launcher was last reset.
    pub epoch: u64,
    /// Last query sent to the file search (so each is asked once).
    pub files_asked: String,
}

impl LauncherState {
    pub fn new(field: Entity<super::text_field::TextField>) -> Self {
        LauncherState {
            query: String::new(),
            field,
            mode: Mode::Search,
            actions: None,
            thumbs_asked: Default::default(),
            thumbs_evicted_seen: 0,
            gallery_scroll: crate::anim::Spring::new(0.0, super::launcher_view::SCROLL_CFG),
            results_cache: Default::default(),
            selected: 0,
            sel_y: crate::anim::Spring::new(0.0, super::launcher_view::SEL_CFG),
            scroll: 0,
            epoch: 0,
            files_asked: String::new(),
        }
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
    Word {
        word: String,
        reading: String,
    },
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
        Action::Window(_) => {
            vec![(Primary, "Switch to window", ic::OPEN, "↵"), (CloseWindow, "Close window", ic::CLOSE, "")]
        }
        Action::Reaction(_) => vec![
            (Primary, "Copy image", ic::COPY, "↵"),
            (OpenFile, "Open", ic::OPEN, ""),
            (Reveal, "Show in folder", ic::FOLDER, "Ctrl ↵"),
            (CopyPath, "Copy path", ic::COPY, ""),
        ],
        Action::Clip(_) => {
            vec![(Primary, "Copy to clipboard", ic::PASTE, "↵"), (DeleteClip, "Delete from history", ic::DELETE, "")]
        }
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

/// zenbar's own features, for `>` mode.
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
    RestartZenbar,
    QuitZenbar,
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
        (self.launcher.mode, &self.launcher.query, s.apps.as_ptr() as usize, s.apps.len()).hash(&mut h);
        (&s.files.0, s.files.1.len(), &self.launcher.files_asked, theme::current().key()).hash(&mut h);
        (s.keyboard.current, s.keyboard.ime_on, s.keyboard.langs.len(), s.desktops.current, s.desktops.count)
            .hash(&mut h);
        (s.reactions.as_ref().map(|r| (r.as_ptr() as usize, r.len())), s.clip_gen, &s.jisho.0, s.jisho.1.len())
            .hash(&mut h);
        (&s.translation.0, s.translation.1.as_ref().map(|t| t.as_ref().map(|t| t.text.clone()).map_err(|e| e.clone())))
            .hash(&mut h);
        if self.launcher.mode == Mode::Search {
            for w in &s.windows {
                (w.hwnd, &w.title).hash(&mut h);
            }
        }
        let key = h.finish();
        if let Some((k, r)) = &*self.launcher.results_cache.borrow()
            && *k == key
        {
            return r.clone();
        }
        let r = Rc::new(self.compute_results(s));
        *self.launcher.results_cache.borrow_mut() = Some((key, r.clone()));
        r
    }

    fn compute_results(&self, s: &Shell) -> Results {
        let q = self.launcher.query.trim();
        match self.launcher.mode {
            Mode::Commands => {
                let mut items = self.command_results(s, q);
                // the other modes are commands too
                for m in [Mode::Reactions, Mode::Clipboard, Mode::Japanese].into_iter().filter(|m| m.available(s)) {
                    let title = format!("{} ({})", m.label(), m.prefix());
                    if q.is_empty() || best(q, &title, "mode search images history dictionary kana").is_some() {
                        items.push(Item {
                            title,
                            subtitle: "Launcher".into(),
                            glyph: Glyph::Icon(m.icon()),
                            action: Action::Mode(m),
                            usage_key: None,
                        });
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

    /// Ask the index for files matching the query (once per distinct query),
    /// or Jisho for the word in Japanese mode.
    fn request_lookups(&mut self, cx: &mut Context<Self>) {
        let q = self.launcher.query.trim().to_string();
        match self.launcher.mode {
            Mode::Search if q.chars().count() >= FILE_MIN_CHARS && q != self.launcher.files_asked => {
                self.launcher.files_asked = q;
                self.shell.read(cx).send(Cmd::SearchFiles(self.launcher.files_asked.clone()));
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
        let mode = if mode.available(self.shell.read(cx)) { mode } else { Mode::Search };
        self.launcher.mode = mode;
        self.launcher.actions = None;
        self.launcher.field.update(cx, |f, cx| {
            f.set_text(text, cx);
            f.set_placeholder(mode.placeholder());
        });
        self.launcher.query = text.to_string();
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
        self.launcher.selected = 0;
        self.launcher.scroll = 0;
        self.launcher.actions = None;
        self.launcher.sel_y.snap(0.0);
        self.launcher.gallery_scroll.snap(0.0);
        self.request_lookups(cx);
        cx.notify();
    }

    /// The text field changed: update the query (a mode prefix becomes a chip).
    pub(crate) fn on_field_event(&mut self, ev: &FieldEvent, cx: &mut Context<Self>) {
        match ev {
            FieldEvent::Changed => {
                let text = self.launcher.field.read(cx).text().to_string();
                if self.launcher.mode == Mode::Search
                    && let Some((mode, rest)) = Mode::detect(&text)
                    && mode.available(self.shell.read(cx))
                {
                    let rest = rest.to_string();
                    self.set_mode(mode, &rest, cx);
                    return;
                }
                self.launcher.query = text;
            }
            FieldEvent::BackspaceAtStart => {
                if self.launcher.mode == Mode::Search {
                    return;
                }
                self.launcher.mode = Mode::Search;
                self.launcher.field.update(cx, |f, _| f.set_placeholder(Mode::Search.placeholder()));
                self.launcher.query = self.launcher.field.read(cx).text().to_string();
            }
        }
        self.query_changed(cx);
    }

    /// A fresh open: empty field, the start page.
    pub(crate) fn reset_launcher(&mut self, cx: &mut Context<Self>) {
        self.launcher.query.clear();
        self.launcher.mode = Mode::Search;
        self.launcher.actions = None;
        self.launcher.files_asked.clear();
        self.launcher.selected = 0;
        self.launcher.scroll = 0;
        self.launcher.sel_y.snap(0.0);
        self.launcher.results_cache.take();
        self.launcher.field.update(cx, |f, cx| {
            f.reset(cx);
            f.set_placeholder(PLACEHOLDER);
        });
        // debug aid (with ZENBAR_DEBUG_OPEN=launcher): start with this typed
        if let Ok(q) = std::env::var("ZENBAR_DEBUG_QUERY") {
            // a trailing "|actions" opens the action panel too
            let (q, panel) = match q.strip_suffix("|actions") {
                Some(q) => (q.to_string(), true),
                None => (q, false),
            };
            self.launcher.field.update(cx, |f, cx| f.set_text(&q, cx));
            self.on_field_event(&FieldEvent::Changed, cx);
            if panel {
                self.launcher.actions = Some(0);
            }
        }
    }

    /// Esc: closes the action panel first. Returns whether it did.
    pub(crate) fn launcher_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.launcher.actions.take().is_some() {
            cx.notify();
            return true;
        }
        false
    }
}
