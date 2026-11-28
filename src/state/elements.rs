//! The bar's elements that can be hidden per screen (Settings → Enabled UI
//! elements). Settings and Power are not among them: they always show.

use super::Popout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
        Self::Launcher,
        Self::Workspaces,
        Self::Dock,
        Self::Clock,
        Self::Media,
        Self::Performance,
        Self::Volume,
        Self::Network,
        Self::Shell,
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

    /// A shorter label for tight spaces (the Retro theme's one-line tiles).
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Clock => "Clock & date",
            other => other.label(),
        }
    }

    /// The name it's saved under in `state.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Workspaces => "workspaces",
            Self::Dock => "dock",
            Self::Clock => "clock",
            Self::Media => "media",
            Self::Performance => "performance",
            Self::Volume => "volume",
            Self::Network => "network",
            Self::Shell => "shell",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.key() == key)
    }

    /// Whether `popout` grows out of this element (it closes when the element is hidden).
    pub(super) fn owns(self, popout: Popout) -> bool {
        matches!(
            (self, popout),
            (Self::Dock, Popout::Preview(_))
                | (Self::Clock, Popout::Dashboard)
                | (Self::Media, Popout::Media)
                | (Self::Performance, Popout::Performance)
                | (Self::Volume, Popout::Volume)
                | (Self::Network, Popout::Network)
        )
    }
}
