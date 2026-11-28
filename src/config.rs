use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Height of the bar in logical pixels. The bar is docked to the bottom
    /// edge of every monitor and maximized windows end exactly at its top.
    pub bar_height: f32,
    /// Corner radius of popouts.
    pub radius: f32,
    /// The tapered curves where the bar meets the left/right screen edges:
    /// thick in the corner, fading into thin tails along the bar and up the
    /// side. `corner_width` is how far the tail runs along the bar,
    /// `corner_height` how far it climbs up the edge. 0 disables them.
    pub corner_width: f32,
    pub corner_height: f32,
    /// Shape of the curve: 0.5 = smooth parabola-like sweep that meets both
    /// edges tangentially; lower = tighter bend with longer thin tails;
    /// towards 1 = straighter (diagonal).
    pub corner_taper: f32,
    /// Hide the native Windows taskbar while zenbar runs (restored on exit).
    pub hide_taskbar: bool,
    /// Global hotkey that opens the launcher, e.g. "win+space", "alt+space".
    /// Combos Windows reserves (Win + Space switches input languages) are
    /// intercepted, so Windows no longer sees them.
    pub launcher_hotkey: String,
    /// 24h clock.
    pub clock_24h: bool,
    /// Hide a monitor's bar while a fullscreen app (game/video) is in front on it.
    pub hide_on_fullscreen: bool,
    /// Each bar only shows the windows that are on its monitor.
    pub apps_per_monitor: bool,
    /// Blur the screen behind popouts (not behind hover previews).
    pub blur: bool,
    /// How much to darken the screen behind popouts (0..1).
    pub dim: f32,
    /// Name shown on the dashboard. Empty = your Windows account's name.
    pub user_name: String,
    /// Profile picture for the dashboard (png / jpg). Defaults to
    /// `avatar.png` (or .jpg) in the data folder (`config::dir()`) when empty.
    pub avatar: String,
    /// Weather location for the dashboard (both coordinates 0 = no weather).
    pub weather_city: String,
    pub weather_lat: f32,
    pub weather_lon: f32,
    /// Use the icon theme in ~/.config/zenbar/icons (Papirus + your own
    /// <app>.svg / .png overrides) for the taskbar's app icons.
    pub icon_theme: bool,
    /// Draw the taskbar's app icons in black and white.
    pub icon_grayscale: bool,
    /// Prefer Papirus' monochrome (symbolic / tray) icons where they exist.
    pub icon_mono: bool,
    /// Show live window previews when hovering app icons.
    pub previews: bool,
    /// Hover delay before the first preview appears (ms).
    pub preview_delay_ms: u64,
    /// The launcher's start page: groups of apps (by their Start menu name)
    /// and folders / programs (by path, `~` = your user folder). Write
    /// "Label | path" to give a path its own name.
    pub launcher_home: Vec<HomeGroup>,
    /// Folder the launcher's `:r` mode shows (sub folders included).
    /// Empty = no `:r` mode.
    pub reaction_dir: String,
    /// DeepL API key for translations in the launcher's `:j` mode (free keys
    /// end in ":fx"; get one at deepl.com/pro-api). Empty = no translations.
    pub deepl_key: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HomeGroup {
    pub title: String,
    pub items: Vec<String>,
}

fn group(title: &str, items: &[&str]) -> HomeGroup {
    HomeGroup { title: title.into(), items: items.iter().map(|s| s.to_string()).collect() }
}

/// `~` → the user folder, `%VAR%` → its value.
pub fn expand_path(p: &str) -> String {
    let mut out = p.trim().to_string();
    if let Some(rest) = out.strip_prefix('~') {
        out = format!("{}{rest}", std::env::var("USERPROFILE").unwrap_or_default());
    }
    while let Some(start) = out.find('%') {
        let Some(len) = out[start + 1..].find('%') else { break };
        let name = &out[start + 1..start + 1 + len];
        let value = std::env::var(name).unwrap_or_default();
        out = format!("{}{value}{}", &out[..start], &out[start + 2 + len..]);
    }
    out
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bar_height: 44.0,
            radius: 18.0,
            corner_width: 130.0,
            corner_height: 120.0,
            corner_taper: 0.35,
            hide_taskbar: true,
            launcher_hotkey: "win+space".into(),
            clock_24h: true,
            hide_on_fullscreen: true,
            apps_per_monitor: true,
            blur: true,
            dim: 0.05,
            user_name: String::new(),
            avatar: String::new(),
            weather_city: String::new(),
            weather_lat: 0.0,
            weather_lon: 0.0,
            icon_theme: true,
            icon_grayscale: true,
            icon_mono: true,
            previews: true,
            preview_delay_ms: 350,
            launcher_home: vec![
                group("Apps", &["File Explorer", "Settings", "Terminal"]),
                group("Folders", &["Documents | ~\\Documents", "Downloads | ~\\Downloads", "Pictures | ~\\Pictures"]),
            ],
            reaction_dir: String::new(),
            deepl_key: String::new(),
        }
    }
}

impl Config {
    /// The avatar image to show, if one exists.
    pub fn avatar_path(&self) -> Option<PathBuf> {
        if !self.avatar.trim().is_empty() {
            let p = PathBuf::from(self.avatar.trim());
            return p.exists().then_some(p);
        }
        ["avatar.png", "avatar.jpg", "avatar.jpeg"].iter().map(|n| dir().join(n)).find(|p| p.exists())
    }
}

/// zenbar's data folder: `%USERPROFILE%\.config\zenbar`.
///
/// Deliberately *not* under AppData: when zenbar is started by a packaged
/// (MSIX) app, Windows silently redirects AppData writes into that app's
/// private container, so the files would be invisible and differ depending on
/// how zenbar was launched. The user profile folder is never redirected.
pub fn dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let d = home.join(".config").join("zenbar");
        if !d.exists() {
            adopt_old_folder(&home, &d);
        }
        let _ = std::fs::create_dir_all(&d);
        d
    })
    .clone()
}

/// zenbar used to be called caelum (and before that kept its files in
/// AppData). The first time zenbar runs, it takes over the old folder:
/// `%USERPROFILE%\.config\caelum` is moved (copied if it's in use), or
/// `%APPDATA%\caelum` is copied.
fn adopt_old_folder(home: &Path, new: &Path) {
    let old = home.join(".config").join("caelum");
    if old.is_dir() {
        if std::fs::rename(&old, new).is_err() {
            copy_dir(&old, new);
        }
        // the old name's logs
        for log in ["caelum.log", "caelum.old.log"] {
            let _ = std::fs::remove_file(new.join(log));
        }
        return;
    }
    if let Some(appdata) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("caelum"))
        && appdata.is_dir()
    {
        copy_dir(&appdata, new);
    }
}

/// Copies a folder with everything in it (best effort).
fn copy_dir(from: &Path, to: &Path) {
    let _ = std::fs::create_dir_all(to);
    let Ok(entries) = std::fs::read_dir(from) else { return };
    for e in entries.flatten() {
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            let _ = std::fs::copy(e.path(), target);
        }
    }
}

impl Config {
    /// Reads `config.toml`, creating it on first run. Options the file lacks
    /// are added to it (its comments and everything else are kept).
    ///
    /// A file that doesn't parse is never overwritten: it's copied to
    /// `config.toml.bad`, zenbar runs on the defaults, and the problem is
    /// returned so the UI can show it.
    pub fn load() -> (Config, Option<String>) {
        let path = dir().join("config.toml");
        let Ok(text) = std::fs::read_to_string(&path) else {
            let cfg = Config::default();
            if let Ok(text) = toml::to_string_pretty(&cfg) {
                write_or_log(&path, &text);
            }
            return (cfg, None);
        };
        match toml::from_str::<Config>(&text) {
            Ok(cfg) => {
                if let Some(updated) = with_missing_keys(&text, &cfg) {
                    write_or_log(&path, &updated);
                }
                (cfg, None)
            }
            Err(e) => {
                let problem = format!("config.toml has an error, using defaults: {}", e.message().trim());
                log::error!("{problem} ({e})");
                let _ = std::fs::copy(&path, dir().join("config.toml.bad"));
                (Config::default(), Some(problem))
            }
        }
    }
}

/// `text` with every option of `cfg` it lacks added; `None` when nothing is missing.
fn with_missing_keys(text: &str, cfg: &Config) -> Option<String> {
    let mut doc: toml_edit::DocumentMut = text.parse().ok()?;
    let full: toml_edit::DocumentMut = toml::to_string_pretty(cfg).ok()?.parse().ok()?;
    let mut added = false;
    for (key, item) in full.iter() {
        if !doc.contains_key(key) {
            doc.insert(key, item.clone());
            added = true;
        }
    }
    added.then(|| doc.to_string())
}

/// Writes a whole file safely: to a temporary file first, then renamed over
/// the old one, so a crash mid-write never leaves half a file.
pub fn write_atomic(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}

/// [`write_atomic`], logging a failure instead of returning it.
pub fn write_or_log(path: &std::path::Path, contents: &str) {
    if let Err(e) = write_atomic(path, contents) {
        log::warn!("could not write {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_home_and_variables() {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        assert_eq!(expand_path("~\\Pictures"), format!("{home}\\Pictures"));
        let windir = std::env::var("WINDIR").unwrap_or_default();
        assert_eq!(expand_path("%WINDIR%\\System32"), format!("{windir}\\System32"));
        assert_eq!(expand_path("  C:\\plain  "), "C:\\plain");
        // an unclosed % is left alone
        assert_eq!(expand_path("50%"), "50%");
    }

    #[test]
    fn default_config_round_trips() {
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(toml::to_string_pretty(&back).unwrap(), text);
    }

    #[test]
    fn missing_options_are_added_and_comments_kept() {
        let text = "# my comment\nbar_height = 50.0 # tall\n\n[[launcher_home]]\ntitle = \"A\"\nitems = [\"x\"]\n";
        let cfg: Config = toml::from_str(text).unwrap();
        let updated = with_missing_keys(text, &cfg).expect("options were missing");
        assert!(updated.contains("# my comment") && updated.contains("# tall"));
        let back: Config = toml::from_str(&updated).unwrap();
        assert_eq!(back.bar_height, 50.0);
        assert_eq!(back.launcher_home.len(), 1);
        assert_eq!(back.launcher_hotkey, Config::default().launcher_hotkey);
        // nothing left to add the second time
        assert!(with_missing_keys(&updated, &back).is_none());
    }

    /// Every option is documented in the README and shown in config.example.toml.
    #[test]
    fn docs_cover_every_option() {
        let readme = include_str!("../README.md");
        let example_text = include_str!("../config.example.toml");
        let example: toml::Table = toml::from_str(example_text).expect("config.example.toml parses");
        toml::from_str::<Config>(example_text).expect("config.example.toml is a valid config");
        let defaults: toml::Table = toml::from_str(&toml::to_string(&Config::default()).unwrap()).unwrap();
        for key in defaults.keys() {
            assert!(readme.contains(&format!("`{key}`")), "README.md doesn't document `{key}`");
            assert!(example.contains_key(key), "config.example.toml lacks `{key}`");
        }
    }

    #[test]
    fn missing_keys_get_defaults() {
        let cfg: Config = toml::from_str("bar_height = 50.0").unwrap();
        assert_eq!(cfg.bar_height, 50.0);
        assert_eq!(cfg.launcher_hotkey, Config::default().launcher_hotkey);
    }
}
