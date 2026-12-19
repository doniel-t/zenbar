//! When hovering an app icon opens its preview, and when leaving icon and
//! preview closes it again. Pure logic (the time is passed in), so it is unit
//! tested; `popout` runs the timers it asks for.
//!
//! The icon and the preview live in different windows, so the mouse always
//! crosses a small gap between them. Closing therefore waits a moment
//! (`CLOSE_GRACE`), and anything hovered in that moment keeps the preview.

use crate::sys::shell::Hwnd;
use std::time::{Duration, Instant};

/// How long a preview stays after the mouse left both its icon and itself.
pub const CLOSE_GRACE: Duration = Duration::from_millis(300);
/// A preview that closed this recently makes the next one open at once,
/// without the hover delay (sliding along the dock over a gap or an app
/// that isn't running).
pub const WARM: Duration = Duration::from_millis(600);

/// The hovered icon: its app's first window, the monitor and the x the
/// preview is centered on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub hwnd: Hwnd,
    pub monitor: usize,
    pub anchor_x: f32,
}

/// What the caller should do next. Timers carry a generation: when one
/// fires, ask `open_due` / `close_due` whether it still counts.
#[derive(Debug, PartialEq)]
pub enum Action {
    Nothing,
    Open(Target),
    OpenAfter(Duration, u64),
    CloseAfter(Duration, u64),
}

#[derive(Default)]
pub struct PreviewHover {
    icon: Option<Target>,
    card: bool,
    open_gen: u64,
    close_gen: u64,
    /// When a preview last closed because the mouse left it.
    closed_at: Option<Instant>,
}

impl PreviewHover {
    /// The mouse moved onto a running app's icon. `showing`: a preview is open.
    pub fn enter_icon(&mut self, t: Target, showing: bool, now: Instant, delay: Duration) -> Action {
        if self.icon == Some(t) {
            return Action::Nothing;
        }
        self.icon = Some(t);
        self.close_gen += 1; // a pending close no longer applies
        self.open_gen += 1;
        if showing || self.is_warm(now) { Action::Open(t) } else { Action::OpenAfter(delay, self.open_gen) }
    }

    /// The mouse left the icons of this monitor's dock.
    pub fn leave_icon(&mut self, monitor: usize) -> Action {
        if !self.icon.is_some_and(|t| t.monitor == monitor) {
            return Action::Nothing;
        }
        self.icon = None;
        self.open_gen += 1; // a preview still waiting to open never does
        self.schedule_close()
    }

    /// The mouse entered or left the preview itself.
    pub fn card(&mut self, hovered: bool) -> Action {
        if self.card == hovered {
            return Action::Nothing;
        }
        self.card = hovered;
        if hovered {
            self.close_gen += 1;
            Action::Nothing
        } else {
            self.schedule_close()
        }
    }

    fn schedule_close(&mut self) -> Action {
        self.close_gen += 1;
        if self.icon.is_none() && !self.card {
            Action::CloseAfter(CLOSE_GRACE, self.close_gen)
        } else {
            Action::Nothing
        }
    }

    /// An `OpenAfter` timer fired: the preview to open, if still wanted.
    pub fn open_due(&self, generation: u64) -> Option<Target> {
        self.icon.filter(|_| generation == self.open_gen)
    }

    /// A `CloseAfter` timer fired: close now? (Remembers the time for `WARM`.)
    pub fn close_due(&mut self, generation: u64, now: Instant) -> bool {
        let due = generation == self.close_gen && self.icon.is_none() && !self.card;
        if due {
            self.closed_at = Some(now);
        }
        due
    }

    /// A click or a drag: the preview goes away and the next one waits again.
    pub fn dismiss(&mut self) {
        self.card = false;
        self.open_gen += 1;
        self.close_gen += 1;
        self.closed_at = None;
    }

    /// The preview closed some other way (its window went away, another
    /// popout opened): it can't be hovered any more.
    pub fn preview_gone(&mut self) {
        self.card = false;
    }

    pub fn card_hovered(&self) -> bool {
        self.card
    }

    /// The monitor whose dock icon the mouse is on.
    pub fn icon_monitor(&self) -> Option<usize> {
        self.icon.map(|t| t.monitor)
    }

    fn is_warm(&self, now: Instant) -> bool {
        self.closed_at.is_some_and(|t| now.saturating_duration_since(t) < WARM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELAY: Duration = Duration::from_millis(350);

    fn target(hwnd: Hwnd) -> Target {
        Target { hwnd, monitor: 0, anchor_x: 100.0 }
    }

    #[test]
    fn hovering_waits_then_opens() {
        let mut h = PreviewHover::default();
        let Action::OpenAfter(d, generation) = h.enter_icon(target(1), false, Instant::now(), DELAY) else {
            panic!("should wait first")
        };
        assert_eq!(d, DELAY);
        assert_eq!(h.open_due(generation), Some(target(1)));
    }

    #[test]
    fn leaving_before_the_delay_cancels_the_open() {
        let mut h = PreviewHover::default();
        let Action::OpenAfter(_, generation) = h.enter_icon(target(1), false, Instant::now(), DELAY) else { panic!() };
        h.leave_icon(0);
        assert_eq!(h.open_due(generation), None);
    }

    #[test]
    fn moving_from_icon_to_preview_keeps_it() {
        let mut h = PreviewHover::default();
        let now = Instant::now();
        h.enter_icon(target(1), true, now, DELAY);
        let Action::CloseAfter(_, generation) = h.leave_icon(0) else { panic!("should close later") };
        assert_eq!(h.card(true), Action::Nothing);
        assert!(!h.close_due(generation, now), "reaching the preview in time keeps it");
    }

    #[test]
    fn moving_from_preview_back_to_an_icon_keeps_it() {
        let mut h = PreviewHover::default();
        let now = Instant::now();
        h.enter_icon(target(1), true, now, DELAY);
        h.leave_icon(0);
        h.card(true);
        let Action::CloseAfter(_, generation) = h.card(false) else { panic!() };
        assert_eq!(h.enter_icon(target(2), true, now, DELAY), Action::Open(target(2)));
        assert!(!h.close_due(generation, now));
    }

    #[test]
    fn leaving_everything_closes() {
        let mut h = PreviewHover::default();
        let now = Instant::now();
        h.enter_icon(target(1), true, now, DELAY);
        let Action::CloseAfter(d, generation) = h.leave_icon(0) else { panic!() };
        assert_eq!(d, CLOSE_GRACE);
        assert!(h.close_due(generation, now));
    }

    #[test]
    fn the_next_icon_opens_at_once_right_after_a_close() {
        let mut h = PreviewHover::default();
        let now = Instant::now();
        h.enter_icon(target(1), true, now, DELAY);
        let Action::CloseAfter(_, generation) = h.leave_icon(0) else { panic!() };
        assert!(h.close_due(generation, now));
        let soon = now + Duration::from_millis(200);
        assert_eq!(h.enter_icon(target(2), false, soon, DELAY), Action::Open(target(2)));
        h.leave_icon(0);
        let later = now + WARM + Duration::from_millis(1);
        assert!(matches!(h.enter_icon(target(3), false, later, DELAY), Action::OpenAfter(..)));
    }

    #[test]
    fn a_dismissed_preview_waits_again() {
        let mut h = PreviewHover::default();
        let now = Instant::now();
        h.enter_icon(target(1), true, now, DELAY);
        h.dismiss();
        h.leave_icon(0);
        assert!(matches!(h.enter_icon(target(2), false, now, DELAY), Action::OpenAfter(..)));
    }

    #[test]
    fn another_monitor_leaving_changes_nothing() {
        let mut h = PreviewHover::default();
        h.enter_icon(target(1), true, Instant::now(), DELAY);
        assert_eq!(h.leave_icon(1), Action::Nothing);
        assert_eq!(h.icon_monitor(), Some(0));
    }
}
