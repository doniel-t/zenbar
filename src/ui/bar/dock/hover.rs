//! Which app icon the mouse is on, for the hover previews.
//!
//! Worked out from the mouse position over the dock instead of each icon's
//! `on_hover`: GPUI never tells an element the mouse left when it leaves the
//! window (up into the preview, say), so that hover state goes stale, and
//! coming back to the same icon wouldn't be noticed either.

use super::super::Bar;
use gpui::*;

impl Bar {
    /// The id of the running app's icon under `x` (window coordinates).
    pub(in crate::ui::bar) fn dock_item_at(&self, x: f32) -> Option<String> {
        let anchors = self.anchors.borrow();
        self.dock
            .iter()
            .filter(|i| !i.dying && !i.windows.is_empty())
            .find(|i| {
                anchors.get(&SharedString::from(i.id.clone())).is_some_and(|b| {
                    let left = f32::from(b.origin.x);
                    x >= left && x < left + f32::from(b.size.width)
                })
            })
            .map(|i| i.id.clone())
    }

    /// The mouse is now on this icon (or on none): tell the shell on change.
    pub(in crate::ui::bar) fn set_dock_hover(&mut self, id: Option<String>, cx: &mut Context<Self>) {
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
            Some((group, x)) => s.enter_icon(group, monitor, x, cx),
            None => s.leave_icon(monitor, cx),
        });
    }

    /// Run every frame: once the mouse has left the bar window, forget the
    /// hovered icon and the magnification (no element hears about it).
    pub(in crate::ui::bar) fn check_pointer_left(&mut self, window: &Window, cx: &mut Context<Self>) {
        if window.is_window_hovered() {
            return;
        }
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
