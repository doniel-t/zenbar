//! Right-click menus, drawn by zenbar itself (see `ui::menu`).
//!
//! A short-lived thread builds the entries, hands them to the UI, waits for
//! the pick and executes it. App menus mirror the Windows taskbar menu: the
//! app's jump list (its own tasks + recent files, see `jumplist`), then the
//! app itself, pin / unpin and close.

use super::Update;
use super::jumplist::{self, JumpList};
use super::shell::Hwnd;
use gpui::RenderImage;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::*;

const ID_TASKMGR: u32 = 1;
const ID_SETTINGS: u32 = 2;
const ID_QUIT: u32 = 4;
const ID_WINDOWS_SETTINGS: u32 = 5;
const ID_CLOSE: u32 = 13;
const ID_CLOSE_ALL: u32 = 14;
const ID_PLAYPAUSE: u32 = 20;
const ID_NEXT: u32 = 21;
const ID_PREV: u32 = 22;
const ID_LAUNCH: u32 = 30;
const ID_PIN: u32 = 31;
const ID_UNPIN: u32 = 32;
const QUICK_FIRST: u32 = 100;
const JUMP_FIRST: u32 = 2000;

/// The tray icons' menus, with the same entries Windows shows.
#[derive(Clone, Copy, Debug)]
pub enum Quick {
    Sound,
    Network,
}

pub mod glyph {
    pub const OPEN: &str = "\u{E8A7}";
    pub const PIN: &str = "\u{E718}";
    pub const UNPIN: &str = "\u{E77A}";
    pub const MORE: &str = "\u{E712}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const TASKMGR: &str = "\u{E9D9}";
    pub const POWER: &str = "\u{E7E8}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const VOLUME: &str = "\u{E767}";
    pub const REPAIR: &str = "\u{E90F}";
    pub const ETHERNET: &str = "\u{E839}";
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const NEXT: &str = "\u{E893}";
    pub const PREV: &str = "\u{E892}";
    pub const DOC: &str = "\u{E8A5}";
    pub const TASK: &str = "\u{E8A7}";
}

/// (icon, label, target to open) — None = separator.
fn quick_items(q: Quick) -> &'static [Option<(&'static str, &'static str, &'static str)>] {
    match q {
        Quick::Sound => &[
            Some((glyph::VOLUME, "Open volume mixer", "ms-settings:apps-volume")),
            Some((glyph::SETTINGS, "Sound settings", "ms-settings:sound")),
            Some((glyph::REPAIR, "Troubleshoot sound problems", "ms-settings:troubleshoot")),
            None,
            Some((glyph::MORE, "Sound control panel", "mmsys.cpl")),
        ],
        Quick::Network => &[
            Some((glyph::REPAIR, "Diagnose network problems", "ms-settings:troubleshoot")),
            Some((glyph::SETTINGS, "Network and Internet settings", "ms-settings:network")),
            None,
            Some((glyph::ETHERNET, "Network connections", "ncpa.cpl")),
        ],
    }
}

pub enum MenuKind {
    /// The music pill: transport controls.
    Media {
        playing: bool,
    },
    Quick(Quick),
    Taskbar {
        monitor: usize,
    },
    /// An app icon: its windows, its pinned shortcut (if pinned), its exe,
    /// its display name and the exe stems that identify it.
    App {
        windows: Vec<Hwnd>,
        lnk: Option<String>,
        exe: Option<String>,
        name: String,
        stems: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub id: u32,
    pub label: String,
    pub enabled: bool,
    pub checked: bool,
    pub separator: bool,
    /// Section title ("Tasks", "Recent") — not clickable.
    pub header: bool,
    /// Destructive (close / quit): drawn in the error color.
    pub danger: bool,
    /// Segoe Fluent Icons glyph shown left of the label (if no image).
    pub icon: &'static str,
}

#[derive(Clone)]
pub struct MenuData {
    pub token: u64,
    pub monitor: Option<usize>,
    pub items: Vec<MenuItem>,
    /// Real icons (jump list entries, the app itself), parallel to `items`.
    pub images: Vec<Option<Arc<RenderImage>>>,
    /// Cursor position (physical screen pixels) when the menu was requested.
    pub x: i32,
    pub y: i32,
}

impl std::fmt::Debug for MenuData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuData").field("token", &self.token).field("items", &self.items.len()).finish()
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);
/// Menus waiting for the UI's answer, by token.
static PENDING: std::sync::LazyLock<Mutex<HashMap<u64, flume::Sender<Option<u32>>>>> =
    std::sync::LazyLock::new(Default::default);

/// The UI's answer for menu `token` (None = dismissed).
pub fn pick(token: u64, id: Option<u32>) {
    if let Some(tx) = super::lock(&PENDING).remove(&token) {
        let _ = tx.send(id);
    }
}

fn item(id: u32, icon: &'static str, label: &str, enabled: bool, checked: bool) -> MenuItem {
    let danger = matches!(id, ID_CLOSE | ID_CLOSE_ALL | ID_QUIT);
    MenuItem { id, label: label.into(), enabled, checked, separator: false, header: false, danger, icon }
}

fn sep() -> MenuItem {
    MenuItem {
        id: 0,
        label: String::new(),
        enabled: false,
        checked: false,
        separator: true,
        header: false,
        danger: false,
        icon: "",
    }
}

fn header(label: &str) -> MenuItem {
    MenuItem {
        id: 0,
        label: label.into(),
        enabled: false,
        checked: false,
        separator: false,
        header: true,
        danger: false,
        icon: "",
    }
}

/// Collapse repeated separators and trim them from the ends.
fn tidy(items: Vec<(MenuItem, Option<Arc<RenderImage>>)>) -> Vec<(MenuItem, Option<Arc<RenderImage>>)> {
    let mut out: Vec<(MenuItem, Option<Arc<RenderImage>>)> = Vec::new();
    for it in items {
        if it.0.separator && out.last().is_none_or(|l| l.0.separator) {
            continue;
        }
        out.push(it);
    }
    while out.last().is_some_and(|l| l.0.separator) {
        out.pop();
    }
    out
}

/// Builds the menu, asks the UI to show it, then executes the pick.
pub fn show(kind: MenuKind, updates: flume::Sender<Update>) {
    let spawned = std::thread::Builder::new().name("zenbar-menu".into()).spawn(move || unsafe {
        super::com::init_sta();
        let mut items: Vec<(MenuItem, Option<Arc<RenderImage>>)> = Vec::new();
        let mut jump: Option<JumpList> = None;

        match &kind {
            MenuKind::Media { playing } => {
                items.push((
                    if *playing {
                        item(ID_PLAYPAUSE, glyph::PAUSE, "Pause", true, false)
                    } else {
                        item(ID_PLAYPAUSE, glyph::PLAY, "Play", true, false)
                    },
                    None,
                ));
                items.push((item(ID_NEXT, glyph::NEXT, "Next track", true, false), None));
                items.push((item(ID_PREV, glyph::PREV, "Previous track", true, false), None));
            }
            MenuKind::Quick(q) => {
                for (i, it) in quick_items(*q).iter().enumerate() {
                    items.push((
                        match it {
                            Some((icon, label, _)) => item(QUICK_FIRST + i as u32, icon, label, true, false),
                            None => sep(),
                        },
                        None,
                    ));
                }
            }
            MenuKind::Taskbar { .. } => {
                items.push((item(ID_TASKMGR, glyph::TASKMGR, "Task Manager", true, false), None));
                items.push((item(ID_SETTINGS, glyph::SETTINGS, "Zenbar settings", true, false), None));
                items.push((item(ID_WINDOWS_SETTINGS, glyph::SETTINGS, "Windows taskbar settings", true, false), None));
                items.push((sep(), None));
                items.push((item(ID_QUIT, glyph::POWER, "Quit zenbar", true, false), None));
            }
            MenuKind::App { windows, lnk, exe, name, stems } => {
                // 1. the app's jump list, exactly as the Windows taskbar shows it
                let id = jumplist::app_id(windows.first().copied(), lnk.as_deref());
                let list = jumplist::load(stems, id.as_deref());
                if !list.tasks.is_empty() {
                    items.push((header("Tasks"), None));
                    for (i, t) in list.tasks.iter().enumerate() {
                        items.push((item(JUMP_FIRST + i as u32, glyph::TASK, &t.title, true, false), t.icon.clone()));
                    }
                    items.push((sep(), None));
                }
                if !list.recent.is_empty() {
                    items.push((header("Recent"), None));
                    let base = JUMP_FIRST + list.tasks.len() as u32;
                    for (i, r) in list.recent.iter().enumerate() {
                        items.push((item(base + i as u32, glyph::DOC, &r.title, true, false), r.icon.clone()));
                    }
                    items.push((sep(), None));
                }
                jump = Some(list);
                // 2. the app itself (starts a new instance), pin / unpin
                let target = lnk.clone().or_else(|| exe.clone());
                let app_icon = target.as_deref().and_then(|t| super::windows_list::shell_image(t, 32));
                if target.is_some() {
                    items.push((item(ID_LAUNCH, glyph::OPEN, name, true, false), app_icon));
                }
                if lnk.is_some() {
                    items.push((item(ID_UNPIN, glyph::UNPIN, "Unpin from taskbar", true, false), None));
                } else if exe.is_some() {
                    items.push((item(ID_PIN, glyph::PIN, "Pin to taskbar", true, false), None));
                }
                // 3. close
                match windows.len() {
                    0 => {}
                    1 => items.push((item(ID_CLOSE, glyph::CLOSE, "Close window", true, false), None)),
                    n => items
                        .push((item(ID_CLOSE_ALL, glyph::CLOSE, &format!("Close all {n} windows"), true, false), None)),
                }
            }
        }
        let items = tidy(items);
        if items.is_empty() {
            return;
        }

        // hand the menu to the UI and wait for the choice
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = flume::bounded(1);
        super::lock(&PENDING).insert(token, tx);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let (items, images): (Vec<MenuItem>, Vec<Option<Arc<RenderImage>>>) = items.into_iter().unzip();
        let monitor = match &kind {
            MenuKind::Taskbar { monitor, .. } => Some(*monitor),
            _ => None,
        };
        let _ = updates.send(Update::Menu(MenuData { token, monitor, items, images, x: pt.x, y: pt.y }));
        let choice = rx.recv_timeout(Duration::from_secs(120)).ok().flatten();
        pick(token, None); // make sure the entry is gone

        match (&kind, choice) {
            (_, None) => {}
            (MenuKind::Media { .. }, Some(c)) => {
                let cmd = match c {
                    ID_PLAYPAUSE => super::media::MediaCmd::PlayPause,
                    ID_NEXT => super::media::MediaCmd::Next,
                    _ => super::media::MediaCmd::Prev,
                };
                super::media::MediaWatcher::new().command(cmd);
            }
            (MenuKind::Quick(q), Some(c)) => {
                if let Some(Some((_, _, target))) = quick_items(*q).get(c.wrapping_sub(QUICK_FIRST) as usize) {
                    super::launch::open(target);
                }
            }
            (MenuKind::Taskbar { monitor, .. }, Some(c)) => match c {
                ID_TASKMGR => super::launch::open("taskmgr.exe"),
                ID_SETTINGS => {
                    let _ = updates.send(Update::OpenTaskbarSettings(*monitor));
                }
                ID_WINDOWS_SETTINGS => super::launch::open("ms-settings:taskbar"),
                ID_QUIT => {
                    let _ = updates.send(Update::Quit);
                }
                _ => {}
            },
            (MenuKind::App { windows, lnk, exe, name, .. }, Some(c)) => match c {
                c if c >= JUMP_FIRST => {
                    if let Some(list) = &jump {
                        let i = (c - JUMP_FIRST) as usize;
                        let entry = list.tasks.get(i).or_else(|| list.recent.get(i - list.tasks.len().min(i)));
                        if let Some(e) = entry {
                            e.run();
                        }
                    }
                }
                ID_LAUNCH => {
                    if let Some(t) = lnk.as_ref().or(exe.as_ref()) {
                        super::launch::open(t);
                    }
                }
                ID_PIN => {
                    if let Some(e) = exe {
                        jumplist::pin(e, name);
                    }
                }
                ID_UNPIN => {
                    if let Some(l) = lnk {
                        jumplist::unpin(l);
                    }
                }
                ID_CLOSE => super::windows_list::close(windows[0]),
                ID_CLOSE_ALL => windows.iter().for_each(|h| super::windows_list::close(*h)),
                _ => {}
            },
        }
    });
    if let Err(e) = spawned {
        log::error!("could not start a menu thread: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(items: &[(MenuItem, Option<Arc<RenderImage>>)]) -> Vec<String> {
        items.iter().map(|(i, _)| if i.separator { "-".into() } else { i.label.clone() }).collect()
    }

    #[test]
    fn tidy_collapses_and_trims_separators() {
        let a = item(1, "", "a", true, false);
        let b = item(2, "", "b", true, false);
        let items = vec![(sep(), None), (a, None), (sep(), None), (sep(), None), (b, None), (sep(), None)];
        assert_eq!(labels(&tidy(items)), ["a", "-", "b"]);
    }

    #[test]
    fn destructive_entries_are_marked() {
        assert!(item(ID_QUIT, "", "Quit", true, false).danger);
        assert!(!item(ID_LAUNCH, "", "Open", true, false).danger);
    }
}
