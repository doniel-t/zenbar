//! Which app icon the mouse is on, for the hover previews.
//!
//! Worked out from the mouse position over the dock instead of each icon's
//! `on_hover`: GPUI never tells an element the mouse left when it leaves the
//! window (up into the preview, say), so that hover state goes stale, and
//! coming back to the same icon wouldn't be noticed either.

use super::super::Bar;
use crate::state::heading_up;
use gpui::*;

impl Bar {
    /// The id of the running app's icon under `x` (window coordinates).
    pub(in crate::ui::bar) fn dock_item_at(&self, x: f32) -> Option<String> {
        self.dock_slot_at(x, true)
    }

    /// The id of the icon under `x`; `running`: only apps with a window.
    pub(in crate::ui::bar) fn dock_slot_at(&self, x: f32, running: bool) -> Option<String> {
        let anchors = self.anchors.borrow();
        self.dock
            .iter()
            .filter(|i| !i.dying && (!running || !i.windows.is_empty()))
            .find(|i| {
                anchors.get(&SharedString::from(i.id.clone())).is_some_and(|b| {
                    let left = f32::from(b.origin.x);
                    x >= left && x < left + f32::from(b.size.width)
                })
            })
            .map(|i| i.id.clone())
    }

    /// Follows the mouse over the dock; true while it's heading up (towards
    /// an open preview) rather than along the dock.
    pub(in crate::ui::bar) fn note_motion(&mut self, pos: Point<Pixels>) -> bool {
        let (x, y) = (f32::from(pos.x), f32::from(pos.y));
        if let Some((lx, ly)) = self.dock_last {
            // smoothed, so a single jittery event doesn't flip it
            let (vx, vy) = self.dock_vel;
            self.dock_vel = (vx * 0.6 + (x - lx) * 0.4, vy * 0.6 + (y - ly) * 0.4);
        }
        self.dock_last = Some((x, y));
        heading_up(self.dock_vel.0, self.dock_vel.1)
    }

    /// The mouse is now on this icon (or on none): tell the shell on change.
    pub(in crate::ui::bar) fn set_dock_hover(&mut self, id: Option<String>, aiming: bool, cx: &mut Context<Self>) {
        if self.dock_hover == id {
            return;
        }
        let monitor = self.monitor;
        let target = id.as_ref().and_then(|id| {
            let item = self.dock.iter().find(|i| &i.id == id)?;
            let group: Vec<_> = item.windows.iter().map(|w| w.hwnd).collect();
            Some((group, self.anchor_x(id, 0.0)))
        });
        self.dock_hover = id;
        self.shell.update(cx, |s, cx| match target {
            Some((group, x)) => s.enter_icon(group, monitor, x, aiming, cx),
            None => s.leave_icon(monitor, cx),
        });
    }

    /// Run every frame: once the mouse has left the bar window, forget the
    /// hovered icon and the magnification (no element hears about it).
    pub(in crate::ui::bar) fn check_pointer_left(&mut self, window: &Window, cx: &mut Context<Self>) {
        if window.is_window_hovered() {
            return;
        }
        self.dock_last = None;
        self.dock_vel = (0.0, 0.0);
        if self.dock_mouse.take().is_some() {
            for it in &mut self.dock {
                it.press.set(0.0);
            }
        }
        let shell_thinks_here = self.shell.read(cx).hovered_icon_monitor() == Some(self.monitor);
        if self.dock_hover.take().is_some() || shell_thinks_here {
            let (shell, monitor) = (self.shell.clone(), self.monitor);
            // not while rendering: the shell notifies every bar
            cx.defer(move |cx| shell.update(cx, |s, cx| s.leave_icon(monitor, cx)));
        }
    }
}
