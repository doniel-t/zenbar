//! Switching the Japanese IME between A and あ from the Settings flyout.
//!
//! The IME state belongs to the *focused* app, and while you click the
//! flyout, caelum has the focus. So a request waits until an app is focused
//! again (right away if one already is), then a moment longer for the focus
//! change to settle, and is dropped if nothing gets focus for two minutes.

use crate::sys::keyboard;
use crate::sys::shell::Hwnd;
use std::time::{Duration, Instant};

const SETTLE: Duration = Duration::from_millis(150);
const GIVE_UP: Duration = Duration::from_secs(120);

#[derive(Default)]
pub struct Ime {
    /// The state caelum last asked for (shown by the keyboard card).
    pub on: bool,
    /// A request waiting for an app to have focus, and when it was made.
    pending: Option<(bool, Instant)>,
    /// When to apply the pending request.
    fire_at: Option<Instant>,
}

impl Ime {
    /// The input language is about to change to `hkl`.
    pub fn switching_layout(&mut self, hkl: isize) {
        // a fresh switch to the Japanese IME starts in A mode
        if keyboard::is_japanese(hkl) && !keyboard::is_japanese(keyboard::current()) {
            self.on = false;
        }
    }

    /// The user asked for あ (`on`) or A.
    pub fn request(&mut self, on: bool, own: &[Hwnd]) {
        let now = Instant::now();
        self.on = on;
        self.pending = Some((on, now));
        self.fire_at = if keyboard::foreground_is(own) { None } else { Some(now + SETTLE) };
    }

    /// Another window came to the front.
    pub fn focus_changed(&mut self, own: &[Hwnd]) {
        if self.pending.is_some() && !keyboard::foreground_is(own) {
            self.fire_at = Some(Instant::now() + SETTLE);
        }
    }

    /// Applies a pending request once it's due.
    pub fn tick(&mut self, now: Instant, own: &[Hwnd]) {
        if self.pending.is_some_and(|(_, since)| now.duration_since(since) > GIVE_UP) {
            self.pending = None;
            self.fire_at = None;
        }
        if !self.fire_at.is_some_and(|at| now >= at) {
            return;
        }
        self.fire_at = None;
        let Some((on, _)) = self.pending else { return };
        if keyboard::foreground_is(own) {
            return; // focus came back to caelum before it fired: wait for the next app
        }
        self.pending = None;
        if keyboard::is_japanese(keyboard::current()) {
            keyboard::send_ime(on);
        }
    }
}
