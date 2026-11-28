//! Keyboard navigation: the list, the gallery grid and the action panel.

use super::*;

impl Overlay {
    /// Move the selection in a grid: `dx` along the items, `dy` rows.
    pub(super) fn grid_move(&mut self, r: &Results, dx: isize, dy: isize) {
        let n = r.items.len();
        if n == 0 {
            return;
        }
        // masonry: up / down within the column, left / right to the image
        // beside it in the next column
        if let Layout::Gallery(m) = &r.layout {
            let sel = self.launcher.selected.min(n - 1);
            let col = m.col_of[sel];
            if dy != 0 {
                let list = &m.cols[col];
                let pos = list.iter().position(|&i| i == sel).unwrap_or(0) as isize;
                self.launcher.selected = list[(pos + dy).clamp(0, list.len() as isize - 1) as usize];
            }
            if dx != 0 {
                let target = (col as isize + dx).clamp(0, m.cols.len() as isize - 1) as usize;
                let (_, y, _, h) = m.rects[sel];
                let mid = y + h / 2.0;
                let center = |i: usize| (m.rects[i].1 + m.rects[i].3 / 2.0 - mid).abs();
                if let Some(&i) = m.cols[target].iter().min_by(|&&a, &&b| center(a).total_cmp(&center(b))) {
                    self.launcher.selected = i;
                }
            }
            self.keep_visible(r);
            return;
        }
        if dx != 0 {
            self.launcher.selected = (self.launcher.selected as isize + dx).clamp(0, n as isize - 1) as usize;
        }
        if dy != 0 {
            let rows = super::super::launcher_view::grid_rows(r);
            let Some((ri, x)) = rows
                .iter()
                .enumerate()
                .find_map(|(ri, row)| row.iter().find(|(i, _)| *i == self.launcher.selected).map(|(_, x)| (ri, *x)))
            else {
                return;
            };
            let target = (ri as isize + dy).clamp(0, rows.len() as isize - 1) as usize;
            if let Some((i, _)) = rows[target].iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())) {
                self.launcher.selected = *i;
            }
        }
        self.keep_visible(r);
    }

    /// Scroll so the selection is on screen (rows of the list or gallery).
    pub(super) fn keep_visible(&mut self, r: &Results) {
        use super::super::launcher_view::ROWS;
        let (row, visible) = match &r.layout {
            Layout::List => (self.launcher.selected, ROWS),
            Layout::Gallery(m) => {
                if let Some(&rect) = m.rects.get(self.launcher.selected) {
                    let target =
                        super::super::launcher_view::scroll_to_show(m, self.launcher.gallery_scroll.target, rect);
                    self.launcher.gallery_scroll.set(target);
                }
                return;
            }
            Layout::Home(_) => return,
        };
        if row < self.launcher.scroll {
            self.launcher.scroll = row;
        } else if row >= self.launcher.scroll + visible {
            self.launcher.scroll = row + 1 - visible;
        }
    }

    /// Left / right move through tiles; they're taken before the text field
    /// sees them, but only in the grids.
    pub(crate) fn launcher_capture_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        if self.launcher.actions.is_some() || m.control || m.alt || m.shift || m.platform {
            return;
        }
        let r = self.results(cx);
        if matches!(r.layout, Layout::List) {
            return;
        }
        let dx = match ks.key.as_str() {
            "left" => -1,
            "right" => 1,
            _ => return,
        };
        cx.stop_propagation();
        self.grid_move(&r, dx, 0);
        cx.notify();
    }

    /// Keys the text field passes on: the selection, Enter, Tab for actions.
    pub(crate) fn launcher_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let ctrl = ks.modifiers.control;
        let key = ks.key.as_str();
        let r = self.results(cx);
        let n = r.items.len();

        // the action panel has the keyboard while it's open
        if let Some(a) = self.launcher.actions {
            let Some(item) = r.items.get(self.launcher.selected).cloned() else {
                self.launcher.actions = None;
                return;
            };
            let list = acts(&item);
            match key {
                "down" => self.launcher.actions = Some((a + 1) % list.len()),
                "up" => self.launcher.actions = Some((a + list.len() - 1) % list.len()),
                "enter" => {
                    cx.stop_propagation();
                    if let Some((act, ..)) = list.get(a) {
                        self.run_act(&item, *act, cx);
                    }
                    return;
                }
                "tab" => self.launcher.actions = None,
                "k" if ctrl => self.launcher.actions = None,
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }

        let grid = !matches!(r.layout, Layout::List);
        match key {
            "tab" => {
                if n > 0 {
                    self.launcher.actions = Some(0);
                }
            }
            "k" if ctrl => {
                if n > 0 {
                    self.launcher.actions = Some(0);
                }
            }
            "enter" => {
                cx.stop_propagation();
                if let Some(item) = r.items.get(self.launcher.selected).cloned() {
                    self.activate(&item, ctrl, cx);
                }
                return;
            }
            "down" if grid => self.grid_move(&r, 0, 1),
            "up" if grid => self.grid_move(&r, 0, -1),
            "pagedown" if grid => self.grid_move(&r, 0, 3),
            "pageup" if grid => self.grid_move(&r, 0, -3),
            "down" | "up" | "pagedown" | "pageup" if n > 0 => {
                let page = super::super::launcher_view::ROWS;
                self.launcher.selected = match key {
                    "down" => (self.launcher.selected + 1) % n,
                    "up" => (self.launcher.selected + n - 1) % n,
                    "pagedown" => (self.launcher.selected + page).min(n - 1),
                    _ => self.launcher.selected.saturating_sub(page),
                };
                self.keep_visible(&r);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}
