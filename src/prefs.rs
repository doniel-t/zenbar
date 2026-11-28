//! What caelum remembers between runs, in `state.toml` in the data folder.
//!
//! Unlike `config.toml` this file is written by caelum (theme, dock order,
//! launch counts, per-screen choices) and isn't meant to be edited by hand.
//! Saving happens on a background thread, atomically, so the UI never waits
//! on the disk and a crash never leaves half a file.
//!
//! Older versions kept these in separate files (`theme.txt`, `order.txt`, …);
//! they're read once, merged into `state.toml` and removed.

use crate::state::TaskbarElement;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// The selected color theme (`Theme::key`).
    pub theme: String,
    /// Dock order: "p:<pinned name>" / "o:<exe>" keys.
    pub dock_order: Vec<String>,
    /// How often each launcher result was opened (so favourites float up).
    pub launch_counts: BTreeMap<String, u32>,
    /// Per-screen choices, by screen key (see `Screen::key`).
    pub screens: BTreeMap<String, ScreenPrefs>,
    /// The first release run already switched autostart on.
    pub autostart_initialized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenPrefs {
    /// Bar elements hidden on this screen.
    #[serde(with = "element_keys")]
    pub hidden: Vec<TaskbarElement>,
    /// The bar is see-through on this screen.
    pub translucent: bool,
}

impl ScreenPrefs {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Elements are stored by name; names that no longer exist (like the old
/// "battery") are skipped instead of failing the whole file.
mod element_keys {
    use crate::state::TaskbarElement;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(elements: &[TaskbarElement], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(elements.iter().map(|e| e.key()))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<TaskbarElement>, D::Error> {
        let names = Vec::<String>::deserialize(d)?;
        Ok(names.iter().filter_map(|n| TaskbarElement::from_key(n)).collect())
    }
}

fn dir() -> PathBuf {
    crate::config::dir()
}

impl Prefs {
    /// Reads `state.toml` (or, the first time, the older separate files).
    pub fn load() -> Prefs {
        let path = dir().join("state.toml");
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                log::error!("state.toml is damaged, starting fresh ({e})");
                let _ = std::fs::rename(&path, dir().join("state.toml.bad"));
                Prefs::default()
            }),
            Err(_) => {
                let prefs = legacy::load();
                // written right away (not in the background) so the old files
                // are only removed once their contents are safely in state.toml
                let saved = toml::to_string_pretty(&prefs)
                    .map_err(|e| e.to_string())
                    .and_then(|text| crate::config::write_atomic(&path, &text).map_err(|e| e.to_string()));
                match saved {
                    Ok(()) => legacy::remove(),
                    Err(e) => log::warn!("could not write state.toml: {e}"),
                }
                prefs
            }
        }
    }

    /// Saves in the background (the newest save wins if several are queued).
    pub fn save(&self) {
        if cfg!(test) {
            return; // tests must never touch the real data folder
        }
        match toml::to_string_pretty(self) {
            Ok(text) => {
                let _ = writer().send(text);
            }
            Err(e) => log::error!("could not serialize state.toml: {e}"),
        }
    }

    /// This screen's choices (defaults if it has none yet).
    pub fn screen(&self, screen: &Screen) -> ScreenPrefs {
        screen.keys().iter().find_map(|k| self.screens.get(k)).cloned().unwrap_or_default()
    }

    /// Change this screen's choices. They're stored under the screen's
    /// stable key; an entry under its old layout key is moved over.
    pub fn update_screen(&mut self, screen: &Screen, change: impl FnOnce(&mut ScreenPrefs)) {
        let mut prefs = self.screen(screen);
        change(&mut prefs);
        for key in screen.keys() {
            self.screens.remove(&key);
        }
        if !prefs.is_default() {
            self.screens.insert(screen.key(), prefs);
        }
        self.save();
    }
}

/// How a screen is recognized between runs.
pub struct Screen {
    /// Hash of the monitor's device path (0 = unknown).
    pub device_id: u64,
    /// Its rectangle in the desktop layout: "left,top,right,bottom".
    pub layout: String,
}

impl Screen {
    pub fn of(m: &crate::sys::shell::Monitor) -> Screen {
        let r = m.rect;
        Screen { device_id: m.device_id, layout: format!("{},{},{},{}", r.left, r.top, r.right, r.bottom) }
    }

    /// The key new choices are saved under: the device when known, else the layout.
    fn key(&self) -> String {
        if self.device_id != 0 { format!("{:016x}", self.device_id) } else { self.layout.clone() }
    }

    /// Every key this screen may have been saved under (newest kind first).
    fn keys(&self) -> Vec<String> {
        let mut keys = vec![self.key()];
        if self.device_id != 0 {
            keys.push(self.layout.clone());
        }
        keys
    }
}

/// The background writer: takes serialized files, writes the newest one.
fn writer() -> &'static flume::Sender<String> {
    static WRITER: OnceLock<flume::Sender<String>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (tx, rx) = flume::unbounded::<String>();
        std::thread::Builder::new()
            .name("caelum-prefs".into())
            .spawn(move || {
                while let Ok(mut text) = rx.recv() {
                    // a burst of changes: only the last state matters
                    while let Ok(newer) = rx.try_recv() {
                        text = newer;
                    }
                    crate::config::write_or_log(&dir().join("state.toml"), &text);
                }
            })
            .expect("spawn prefs thread");
        tx
    })
}

/// The separate files older versions wrote.
mod legacy {
    use super::*;

    const FILES: [&str; 6] =
        ["theme.txt", "order.txt", "usage.txt", "translucent.txt", "taskbar-elements.toml", "autostart-initialized"];

    fn read(name: &str) -> Option<String> {
        std::fs::read_to_string(dir().join(name)).ok()
    }

    fn lines(text: &str) -> impl Iterator<Item = &str> {
        text.lines().map(str::trim).filter(|l| !l.is_empty())
    }

    pub fn load() -> Prefs {
        let mut prefs = Prefs {
            theme: read("theme.txt").map(|t| t.trim().to_string()).unwrap_or_default(),
            dock_order: read("order.txt").map(|t| lines(&t).map(String::from).collect()).unwrap_or_default(),
            autostart_initialized: dir().join("autostart-initialized").exists(),
            ..Default::default()
        };
        if let Some(text) = read("usage.txt") {
            // "<count>\t<key>" per line
            for line in text.lines() {
                if let Some((n, key)) = line.split_once('\t')
                    && let Ok(n) = n.parse()
                {
                    prefs.launch_counts.insert(key.to_string(), n);
                }
            }
        }
        if let Some(text) = read("taskbar-elements.toml")
            && let Ok(map) = toml::from_str::<BTreeMap<String, Vec<String>>>(&text)
        {
            for (screen, names) in map {
                let hidden: Vec<_> = names.iter().filter_map(|n| TaskbarElement::from_key(n)).collect();
                prefs.screens.entry(screen).or_default().hidden = hidden;
            }
        }
        if let Some(text) = read("translucent.txt") {
            for screen in lines(&text) {
                prefs.screens.entry(screen.to_string()).or_default().translucent = true;
            }
        }
        prefs.screens.retain(|_, s| !s.is_default());
        prefs
    }

    pub fn remove() {
        for name in FILES {
            let _ = std::fs::remove_file(dir().join(name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_skips_unknown_elements() {
        let text = r#"
            theme = "retro"
            dock_order = ["p:a", "o:b"]
            [launch_counts]
            "app:x" = 3
            [screens."0,0,1920,1080"]
            hidden = ["clock", "battery", "dock"]
            translucent = true
        "#;
        let prefs: Prefs = toml::from_str(text).unwrap();
        let screen = &prefs.screens["0,0,1920,1080"];
        assert_eq!(screen.hidden, [TaskbarElement::Clock, TaskbarElement::Dock]);
        assert!(screen.translucent);
        let back: Prefs = toml::from_str(&toml::to_string_pretty(&prefs).unwrap()).unwrap();
        assert_eq!(back, prefs);
    }

    #[test]
    fn screen_choices_move_to_the_device_key() {
        let mut prefs = Prefs::default();
        prefs.screens.insert("0,0,1920,1080".into(), ScreenPrefs { hidden: vec![], translucent: true });
        let screen = Screen { device_id: 0xabc, layout: "0,0,1920,1080".into() };
        assert!(prefs.screen(&screen).translucent, "found under the old layout key");
        prefs.update_screen(&screen, |s| s.hidden.push(TaskbarElement::Media));
        assert_eq!(prefs.screens.keys().collect::<Vec<_>>(), ["0000000000000abc"]);
        assert!(prefs.screen(&screen).translucent);
        // back to defaults: the entry disappears
        prefs.update_screen(&screen, |s| *s = ScreenPrefs::default());
        assert!(prefs.screens.is_empty());
    }
}
