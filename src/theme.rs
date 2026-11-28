//! Dark Material-You–style palettes (the default is inspired by caelestia's
//! dark scheme). The active palette can be switched at runtime; colors are
//! read through the `SURFACE()`-style accessors below.

use gpui::{Hsla, Rgba, rgb, rgba};
use std::sync::atomic::{AtomicU8, Ordering};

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

/// The selectable color themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Default,
    Midnight,
    Rose,
    /// Midnight's colors plus the portfolio's dithered waves and block reveal. 
    Retro,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::Default, Self::Midnight, Self::Rose, Self::Retro];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Midnight => "Midnight",
            Self::Rose => "Rosé",
            Self::Retro => "Retro",
        }
    }

    /// Name used in the saved settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Midnight => "midnight",
            Self::Rose => "rose",
            Self::Retro => "retro",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            // Retro replaced Forest
            "forest" => Some(Self::Retro),
            k => Self::ALL.into_iter().find(|t| t.key() == k),
        }
    }

    /// Has the dithered-waves / block-reveal effects.
    pub fn retro_effects(self) -> bool {
        self == Self::Retro
    }

    pub fn palette(self) -> &'static Palette {
        &PALETTES[self as usize]
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(Theme::Default as u8);

// ------------------------------------------------------------ style tokens
// Retro restyles the UI like the portfolio: sharp corners, Geist Mono text
// and Geist Pixel display type (fonts are bundled, see `ui::retro_fonts`).

/// Geist Mono (bundled).
pub const MONO: &str = "Geist Mono";
/// Geist Pixel Grid (bundled).
pub const PIXEL: &str = "Geist Pixel Grid";

/// Is the Retro look active?
pub fn retro() -> bool {
    current().retro_effects()
}

/// Corner radius `r` in the current theme (Retro is sharp-cornered).
pub fn rad(r: f32) -> f32 {
    if retro() { 0.0 } else { r }
}

/// The UI's text font.
pub fn font() -> &'static str {
    if retro() { MONO } else { FONT }
}

/// Font for headings and big numbers.
pub fn display() -> &'static str {
    if retro() { PIXEL } else { FONT }
}

pub fn current() -> Theme {
    Theme::ALL[CURRENT.load(Ordering::Relaxed) as usize % Theme::ALL.len()]
}

pub fn set(theme: Theme) {
    CURRENT.store(theme as u8, Ordering::Relaxed);
}

macro_rules! palette {
    ($($field:ident => $name:ident),* $(,)?) => {
        #[allow(dead_code)]
        pub struct Palette {
            $(pub $field: u32,)*
        }
        $(
            #[allow(non_snake_case, dead_code)]
            #[inline]
            pub fn $name() -> u32 {
                current().palette().$field
            }
        )*
    };
}

palette! {
    // Surfaces
    base => BASE,
    surface => SURFACE,
    // taskbar background (and the popouts that grow out of it)
    bar_surface => BAR_SURFACE,
    // taskbar pill background
    bar_container => BAR_CONTAINER,
    container => CONTAINER,
    container_high => CONTAINER_HIGH,
    container_highest => CONTAINER_HIGHEST,
    outline => OUTLINE,
    // Text
    on_surface => ON_SURFACE,
    on_surface_var => ON_SURFACE_VAR,
    dim => DIM,
    // Accents
    primary => PRIMARY,
    on_primary => ON_PRIMARY,
    primary_cont => PRIMARY_CONT,
    secondary => SECONDARY,
    tertiary => TERTIARY,
    tertiary_cont => TERTIARY_CONT,
    green => GREEN,
    yellow => YELLOW,
    error => ERROR,
    error_cont => ERROR_CONT,
}

/// Indexed by `Theme as usize`.
static PALETTES: [Palette; 4] = [
    // Default: indigo on blue-grey.
    Palette {
        base: 0x0f1016,
        surface: 0x14151c,
        bar_surface: 0x0d0e13,
        bar_container: 0x16171e,
        container: 0x1c1d26,
        container_high: 0x262833,
        container_highest: 0x31333f,
        outline: 0x3a3c4a,
        on_surface: 0xe4e1ee,
        on_surface_var: 0xa9a8bb,
        dim: 0x6f6f84,
        primary: 0xbac3ff,
        on_primary: 0x1d2a64,
        primary_cont: 0x343f7c,
        secondary: 0xc3c4e0,
        tertiary: 0xe8b9d8,
        tertiary_cont: 0x5b3a54,
        green: 0xa6e3b4,
        yellow: 0xf2d58e,
        error: 0xffb4ab,
        error_cont: 0x6b2a27,
    },
    // Midnight: near-black with cool blue accents.
    Palette {
        base: 0x07080b,
        surface: 0x0b0c10,
        bar_surface: 0x060709,
        bar_container: 0x101218,
        container: 0x13151b,
        container_high: 0x1b1e26,
        container_highest: 0x252933,
        outline: 0x2e3340,
        on_surface: 0xe2e6f0,
        on_surface_var: 0xa2a9ba,
        dim: 0x646b7e,
        primary: 0x9ecaff,
        on_primary: 0x003258,
        primary_cont: 0x1e4a74,
        secondary: 0xb9c6dc,
        tertiary: 0x9fd8e8,
        tertiary_cont: 0x1f4b57,
        green: 0xa6e3b4,
        yellow: 0xf2d58e,
        error: 0xffb4ab,
        error_cont: 0x6b2a27,
    },
    // Rosé: warm dark with pink / mauve accents.
    Palette {
        base: 0x140f12,
        surface: 0x1a1418,
        bar_surface: 0x120d10,
        bar_container: 0x1d161a,
        container: 0x241c21,
        container_high: 0x2f252b,
        container_highest: 0x3b2f36,
        outline: 0x4a3b43,
        on_surface: 0xf0e3ea,
        on_surface_var: 0xbfa9b5,
        dim: 0x85707b,
        primary: 0xffb0cd,
        on_primary: 0x5a1a36,
        primary_cont: 0x7a3352,
        secondary: 0xe3bdcb,
        tertiary: 0xf2c4a4,
        tertiary_cont: 0x5e3b24,
        green: 0xa6e3b4,
        yellow: 0xf2d58e,
        error: 0xffb4ab,
        error_cont: 0x6b2a27,
    },
    // Retro: Midnight's colors (the effects come from `ui::retro`).
    Palette {
        base: 0x07080b,
        surface: 0x0b0c10,
        bar_surface: 0x060709,
        bar_container: 0x101218,
        container: 0x13151b,
        container_high: 0x1b1e26,
        container_highest: 0x252933,
        outline: 0x2e3340,
        on_surface: 0xe2e6f0,
        on_surface_var: 0xa2a9ba,
        dim: 0x646b7e,
        primary: 0x9ecaff,
        on_primary: 0x003258,
        primary_cont: 0x1e4a74,
        secondary: 0xb9c6dc,
        tertiary: 0x9fd8e8,
        tertiary_cont: 0x1f4b57,
        green: 0xa6e3b4,
        yellow: 0xf2d58e,
        error: 0xffb4ab,
        error_cont: 0x6b2a27,
    },
];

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
    pub const KEYBOARD: &str = "\u{E765}";
    pub const CHECK: &str = "\u{E73E}";
    pub const DASHBOARD: &str = "\u{E80F}";
    pub const PERFORMANCE: &str = "\u{E945}";
    pub const WIFI: &str = "\u{E701}";
    pub const THEME: &str = "\u{E790}";
    pub const DESKTOPS: &str = "\u{E7C4}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const DOCUMENT: &str = "\u{E8A5}";
    pub const CALCULATOR: &str = "\u{E8EF}";
    pub const EDIT: &str = "\u{E70F}";
    pub const COMMAND: &str = "\u{E756}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const SHIELD: &str = "\u{EA18}";
    pub const DELETE: &str = "\u{E74D}";
    pub const FOLDER_OPEN: &str = "\u{E838}";
    pub const OPEN_WITH: &str = "\u{E7AC}";
    pub const COPY: &str = "\u{E8C8}";
    pub const PASTE: &str = "\u{E77F}";
    pub const GLOBE: &str = "\u{E774}";
    pub const PHOTO: &str = "\u{E91B}";
    pub const CHARACTERS: &str = "\u{E8C1}";
}
