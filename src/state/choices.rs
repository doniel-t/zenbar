//! The user's choices, saved between runs: dock order, per-screen bar
//! elements and translucency, theme, input language, autostart and launch
//! counts.

use super::{Shell, TaskbarElement};
use crate::prefs::Screen;
use crate::sys::shell::Hwnd;
use crate::sys::{self, Cmd};
use gpui::Context;

impl Shell {
    /// Position of a dock key in the user's order (unknown keys go last).
    pub fn order_rank(&self, key: &str) -> usize {
        self.prefs.dock_order.iter().position(|k| k == key).unwrap_or(usize::MAX)
    }

    /// Drag & drop: move `dragged` to the slot of `target` within `group`
    /// (the keys currently shown, in display order) and persist.
    pub fn reorder(&mut self, group: &[String], dragged: &str, target: &str, cx: &mut Context<Self>) {
        let Some(order) = reordered(&self.prefs.dock_order, group, dragged, target) else { return };
        self.prefs.dock_order = order;
        self.prefs.save();
        cx.notify();
    }

    /// Position of a window in the order its preview cards were dragged into.
    pub fn window_rank(&self, hwnd: Hwnd) -> usize {
        self.window_order.iter().position(|h| *h == hwnd).unwrap_or(usize::MAX)
    }

    /// Drag & drop of preview cards: move `dragged` to the slot of `target`
    /// among the previewed windows. Kept for as long as the windows live.
    pub fn reorder_preview(&mut self, dragged: Hwnd, target: Hwnd, cx: &mut Context<Self>) {
        let Some(order) = reordered(&self.window_order, &self.preview_group, &dragged, &target) else { return };
        self.window_order = order;
        let mut group = std::mem::take(&mut self.preview_group);
        group.sort_by_key(|h| self.window_rank(*h));
        self.preview_group = group;
        cx.notify();
    }

    // ------------------------------------------------------- per-screen choices

    fn screen(&self, monitor: usize) -> Option<Screen> {
        self.monitors.get(monitor).map(|m| Screen::of(&m.info))
    }

    /// Bar elements hidden on this monitor.
    pub fn hidden_taskbar_elements(&self, monitor: usize) -> Vec<TaskbarElement> {
        self.screen(monitor).map(|s| self.prefs.screen(&s).hidden).unwrap_or_default()
    }

    /// Show or hide a bar element on one monitor (saved right away).
    pub fn toggle_taskbar_element(&mut self, monitor: usize, element: TaskbarElement, cx: &mut Context<Self>) {
        let Some(screen) = self.screen(monitor) else { return };
        let mut now_hidden = false;
        self.prefs.update_screen(&screen, |s| match s.hidden.iter().position(|&e| e == element) {
            Some(i) => {
                s.hidden.remove(i);
            }
            None => {
                s.hidden.push(element);
                now_hidden = true;
            }
        });
        if now_hidden {
            // a popout growing out of the element would point at nothing
            if element == TaskbarElement::Dock {
                self.leave_icon(monitor, cx);
            }
            if self.popout_monitor == monitor && self.popout.is_some_and(|p| element.owns(p)) {
                self.close_popout(cx);
            }
        }
        cx.notify();
    }

    pub fn is_translucent(&self, monitor: usize) -> bool {
        self.screen(monitor).is_some_and(|s| self.prefs.screen(&s).translucent)
    }

    pub fn toggle_translucent(&mut self, monitor: usize, cx: &mut Context<Self>) {
        let Some(screen) = self.screen(monitor) else { return };
        self.prefs.update_screen(&screen, |s| s.translucent = !s.translucent);
        cx.notify();
    }

    // ------------------------------------------------------------ launch counts

    /// How often a launcher result was opened.
    pub fn launch_count(&self, key: &str) -> u32 {
        self.prefs.launch_counts.get(key).copied().unwrap_or(0)
    }

    pub fn count_launch(&mut self, key: &str) {
        *self.prefs.launch_counts.entry(key.to_string()).or_default() += 1;
        self.prefs.save();
    }

    // --------------------------------------------------------------- autostart

    pub fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        sys::autostart::set(!self.autostart);
        self.autostart = sys::autostart::is_enabled();
        cx.notify();
    }

    // ------------------------------------------------------------ theme / input

    pub fn set_theme(&mut self, theme: crate::theme::Theme, cx: &mut Context<Self>) {
        crate::theme::set(theme);
        self.prefs.theme = theme.key().to_string();
        self.prefs.save();
        cx.notify();
    }

    /// Japanese IME on (あ) / off (A).
    pub fn set_ime(&mut self, hkl: isize, on: bool, cx: &mut Context<Self>) {
        self.keyboard.current = hkl;
        self.keyboard.ime_on = on;
        self.send(Cmd::SetIme { hkl, on });
        cx.notify();
    }

    pub fn set_keyboard_layout(&mut self, hkl: isize, cx: &mut Context<Self>) {
        self.keyboard.current = hkl;
        self.send(Cmd::SetKeyboardLayout(hkl));
        cx.notify();
    }
}

/// The saved dock order after dragging `dragged` onto `target` within `group`
/// (the keys currently shown, in display order). The group's keys move as a
/// block to where the group first appeared; every other key keeps its place.
/// `None` when nothing changes.
fn reordered<T, Q>(order: &[T], group: &[T], dragged: &Q, target: &Q) -> Option<Vec<T>>
where
    T: Clone + PartialEq + PartialEq<Q>,
    Q: PartialEq + ?Sized,
{
    if dragged == target {
        return None;
    }
    let mut keys: Vec<T> = group.to_vec();
    let from = keys.iter().position(|k| k == dragged)?;
    let to = keys.iter().position(|k| k == target)?;
    let k = keys.remove(from);
    keys.insert(to, k);
    let mut merged: Vec<T> = order.iter().filter(|k| !keys.contains(k)).cloned().collect();
    let insert_at = order.iter().position(|k| keys.contains(k)).map_or(merged.len(), |p| p.min(merged.len()));
    for (i, k) in keys.into_iter().enumerate() {
        merged.insert(insert_at + i, k);
    }
    Some(merged)
}

#[cfg(test)]
mod tests {
    use super::reordered;

    fn keys(s: &[&str]) -> Vec<String> {
        s.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn dragging_moves_within_the_group() {
        let order = keys(&["p:a", "p:b", "p:c"]);
        let got = reordered(&order, &order, "p:c", "p:a").unwrap();
        assert_eq!(got, keys(&["p:c", "p:a", "p:b"]));
    }

    #[test]
    fn other_keys_keep_their_place() {
        let order = keys(&["o:x", "p:a", "p:b", "o:y"]);
        let group = keys(&["p:a", "p:b"]);
        let got = reordered(&order, &group, "p:a", "p:b").unwrap();
        assert_eq!(got, keys(&["o:x", "p:b", "p:a", "o:y"]));
    }

    #[test]
    fn unknown_keys_join_the_order() {
        let got = reordered(&[], &keys(&["o:a", "o:b"]), "o:b", "o:a").unwrap();
        assert_eq!(got, keys(&["o:b", "o:a"]));
    }

    #[test]
    fn windows_reorder_too() {
        let got = reordered(&[], &[10isize, 20, 30], &30, &10).unwrap();
        assert_eq!(got, [30, 10, 20]);
    }

    #[test]
    fn no_change_is_none() {
        let order = keys(&["p:a", "p:b"]);
        assert!(reordered(&order, &order, "p:a", "p:a").is_none());
        assert!(reordered(&order, &order, "p:zzz", "p:a").is_none());
    }
}
