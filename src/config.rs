use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
    /// Hide the native Windows taskbar while caelum runs (restored on exit).
    pub hide_taskbar: bool,
    /// Global hotkey that opens the launcher, e.g. "alt+space", "ctrl+alt+space".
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
    /// Name shown on the dashboard profile card.
    pub user_name: String,
    /// Profile picture for the dashboard (png / jpg). Defaults to
    /// %APPDATA%\caelumvatar.png (or .jpg) when empty.
    pub avatar: String,
    /// Weather location for the dashboard.
    pub weather_city: String,
    pub weather_lat: f32,
    pub weather_lon: f32,
    /// Use the icon theme in ~/.config/caelum/icons (Papirus + your own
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
            launcher_hotkey: "alt+space".into(),
            clock_24h: true,
            hide_on_fullscreen: true,
            apps_per_monitor: true,
            blur: true,
            dim: 0.05,
            user_name: "Donel".into(),
            avatar: String::new(),
            weather_city: "Ingolstadt".into(),
            weather_lat: 48.7665,
            weather_lon: 11.4251,
            icon_theme: true,
            icon_grayscale: true,
            icon_mono: true,
            previews: true,
            preview_delay_ms: 350,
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

/// caelum's data folder: `%USERPROFILE%\.config\caelum`.
///
/// Deliberately *not* under AppData: when caelum is started by a packaged
/// (MSIX) app, Windows silently redirects AppData writes into that app's
/// private container, so the files would be invisible and differ depending on
/// how caelum was launched. The user profile folder is never redirected.
pub fn dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let d = home.join(".config").join("caelum");
        let _ = std::fs::create_dir_all(&d);
        // one-time migration from the old AppData location
        if !d.join("config.toml").exists() {
            if let Some(old) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("caelum")) {
                if let Ok(entries) = std::fs::read_dir(&old) {
                    for e in entries.flatten() {
                        let _ = std::fs::copy(e.path(), d.join(e.file_name()));
                    }
                }
            }
        }
        d
    })
    .clone()
}

impl Config {
    pub fn load() -> Self {
        let path = dir().join("config.toml");
        let cfg = match std::fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                eprintln!("caelum: invalid config ({e}), using defaults");
                Config::default()
            }),
            Err(_) => Config::default(),
        };
        // Rewrite so new options show up in the file (unknown old keys are dropped).
        if let Ok(s) = toml::to_string_pretty(&cfg) {
            let _ = std::fs::write(&path, s);
        }
        cfg
    }
}
