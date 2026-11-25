//! Dark Material-You–style palette (inspired by caelestia's dark scheme).

use gpui::{Hsla, Rgba, rgb, rgba};

pub const FONT: &str = "Segoe UI Variable Display";
pub const FONT_TEXT: &str = "Segoe UI Variable Text";
pub const ICONS: &str = "Segoe Fluent Icons";

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

pub fn ca(hex: u32, alpha: f32) -> Hsla {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    rgba((hex << 8) | a).into()
}

// Surfaces
pub const BASE: u32 = 0x0f1016;
pub const SURFACE: u32 = 0x14151c;
pub const CONTAINER: u32 = 0x1c1d26;
pub const CONTAINER_HIGH: u32 = 0x262833;
pub const CONTAINER_HIGHEST: u32 = 0x31333f;
pub const OUTLINE: u32 = 0x3a3c4a;

// Text
pub const ON_SURFACE: u32 = 0xe4e1ee;
pub const ON_SURFACE_VAR: u32 = 0xa9a8bb;
pub const DIM: u32 = 0x6f6f84;

// Accents
pub const PRIMARY: u32 = 0xbac3ff;
pub const ON_PRIMARY: u32 = 0x1d2a64;
pub const PRIMARY_CONT: u32 = 0x343f7c;
pub const SECONDARY: u32 = 0xc3c4e0;
pub const TERTIARY: u32 = 0xe8b9d8;
pub const TERTIARY_CONT: u32 = 0x5b3a54;
pub const GREEN: u32 = 0xa6e3b4;
pub const YELLOW: u32 = 0xf2d58e;
pub const ERROR: u32 = 0xffb4ab;
pub const ERROR_CONT: u32 = 0x6b2a27;

/// Opacity of the bar / popout surface.
pub const SURFACE_ALPHA: f32 = 0.94;

/// Segoe Fluent Icons glyphs.
pub mod icon {
    pub const SEARCH: &str = "\u{E721}";
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const PREV: &str = "\u{E892}";
    pub const NEXT: &str = "\u{E893}";
    pub const VOL_MUTE: &str = "\u{E74F}";
    pub const VOL_0: &str = "\u{E992}";
    pub const VOL_1: &str = "\u{E993}";
    pub const VOL_2: &str = "\u{E994}";
    pub const VOL_3: &str = "\u{E995}";
    pub const POWER: &str = "\u{E7E8}";
    pub const LOCK: &str = "\u{E72E}";
    pub const RESTART: &str = "\u{E72C}";
    pub const SLEEP: &str = "\u{E708}";
    pub const SIGN_OUT: &str = "\u{F3B1}";
    pub const CLOSE: &str = "\u{E711}";
    pub const MUSIC: &str = "\u{E8D6}";
    pub const CALENDAR: &str = "\u{E787}";
    pub const CHEVRON_L: &str = "\u{E76B}";
    pub const CHEVRON_R: &str = "\u{E76C}";
    pub const BATTERY_CHARGING: &str = "\u{EA93}";
    pub const SPARKLE: &str = "\u{ED54}";
    pub const APPS: &str = "\u{ECAA}";
    pub const EXIT: &str = "\u{E7E8}";
    pub const ETHERNET: &str = "\u{E839}";
    pub const SETTINGS: &str = "\u{E713}";
}
