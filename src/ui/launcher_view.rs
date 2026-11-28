//! Drawing the launcher: the search field, then the start page (tiles in
//! titled groups), a result list or an image gallery, the footer, and the
//! action panel (Tab). The logic lives in `launcher`.

use super::icon;
use super::launcher::{Glyph, Item, Layout, Mode, Results, acts};
use super::overlay::Overlay;
use crate::sys::Cmd;
use crate::theme;
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::ops::Range;

const WIDTH: f32 = 920.0;
const INPUT_H: f32 = 58.0;
const PAD_X: f32 = 14.0;
/// Width of the content inside the side padding.
const INNER_W: f32 = WIDTH - PAD_X * 2.0;
const ROW_H: f32 = 50.0;
/// Rows the list shows at once.
pub(crate) const ROWS: usize = 9;
const LIST_PAD: f32 = 6.0;
const LIST_H: f32 = ROWS as f32 * ROW_H + LIST_PAD * 2.0;
const FOOTER_H: f32 = 36.0;
const GLYPH: f32 = 28.0;

// start page tiles
const TILE_W: f32 = 108.0;
const TILE_H: f32 = 92.0;
const TILE_GAP: f32 = 6.0;
const TILE_GLYPH: f32 = 40.0;
const SECTION_GAP: f32 = 30.0;
const HEADER_H: f32 = 26.0;
const HOME_ROW_GAP: f32 = 14.0;

// gallery: a Pinterest-style masonry of columns, each image at its own aspect ratio
const MASONRY_COLS: usize = 5;
const MASONRY_GAP: f32 = 8.0;
/// Visible height of the gallery (it scrolls by pixels).
const GALLERY_VIEW_H: f32 = LIST_H - LIST_PAD * 2.0;
/// Smooth scrolling of the gallery.
pub(crate) const SCROLL_CFG: crate::anim::SpringCfg = crate::anim::SpringCfg { stiffness: 300.0, damping: 34.0 };

/// Where each gallery image goes: images are placed one by one into the
/// shortest column, at the column's width and their own aspect ratio.
#[derive(Clone, Debug, Default)]
pub(crate) struct Masonry {
    /// (x, y, w, h) of each item, in content coordinates.
    pub rects: Vec<(f32, f32, f32, f32)>,
    /// Each column's items, top to bottom.
    pub cols: Vec<Vec<usize>>,
    pub col_of: Vec<usize>,
    pub height: f32,
}

pub(crate) fn masonry(aspects: &[f32]) -> Masonry {
    let w = (INNER_W - (MASONRY_COLS - 1) as f32 * MASONRY_GAP) / MASONRY_COLS as f32;
    let mut heights = [0.0f32; MASONRY_COLS];
    let mut m = Masonry { cols: vec![Vec::new(); MASONRY_COLS], ..Default::default() };
    for (i, aspect) in aspects.iter().enumerate() {
        let col = (0..MASONRY_COLS).min_by(|&a, &b| heights[a].total_cmp(&heights[b])).unwrap_or(0);
        // very tall or very wide images are cropped a little
        let h = (w / aspect.clamp(0.45, 2.4)).round();
        m.rects.push((col as f32 * (w + MASONRY_GAP), heights[col], w, h));
        m.cols[col].push(i);
        m.col_of.push(col);
        heights[col] += h + MASONRY_GAP;
    }
    m.height = (heights.into_iter().fold(0.0, f32::max) - MASONRY_GAP).max(0.0);
    m
}

/// How far the gallery can scroll.
pub(crate) fn gallery_max_scroll(m: &Masonry) -> f32 {
    (m.height - GALLERY_VIEW_H).max(0.0)
}

/// The scroll target that shows `rect` (unchanged if it's already in view).
pub(crate) fn scroll_to_show(m: &Masonry, current: f32, (_, y, _, h): (f32, f32, f32, f32)) -> f32 {
    let target = if y < current {
        y
    } else if y + h > current + GALLERY_VIEW_H {
        y + h - GALLERY_VIEW_H
    } else {
        current
    };
    target.clamp(0.0, gallery_max_scroll(m))
}

/// The selection highlight glides between rows, quickly and without overshoot.
pub(crate) const SEL_CFG: crate::anim::SpringCfg = crate::anim::SpringCfg { stiffness: 900.0, damping: 60.0 };

/// Size of the launcher popout (a fixed height, so nothing jumps while typing).
pub(crate) fn size() -> (f32, f32) {
    (WIDTH, INPUT_H + 2.0 + LIST_H + 2.0 + FOOTER_H)
}

fn section_w(n: usize) -> f32 {
    n as f32 * TILE_W + n.saturating_sub(1) as f32 * TILE_GAP
}

/// Start page groups packed into rows that fit the width (group indices).
fn home_rows(sections: &[(String, Range<usize>)]) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut x = 0.0;
    for (i, (_, r)) in sections.iter().enumerate() {
        let w = section_w(r.len());
        match rows.last_mut() {
            Some(row) if x + SECTION_GAP + w <= INNER_W => {
                row.push(i);
                x += SECTION_GAP + w;
            }
            _ => {
                rows.push(vec![i]);
                x = w;
            }
        }
    }
    rows
}

/// The rows of a grid layout as (item index, x of its center), for moving
/// the selection up / down to the nearest tile.
pub(crate) fn grid_rows(r: &Results) -> Vec<Vec<(usize, f32)>> {
    match &r.layout {
        Layout::Home(sections) => home_rows(sections)
            .into_iter()
            .map(|row| {
                let mut out = Vec::new();
                let mut x = 0.0;
                for si in row {
                    let range = sections[si].1.clone();
                    let n = range.len();
                    for (k, i) in range.enumerate() {
                        out.push((i, x + k as f32 * (TILE_W + TILE_GAP) + TILE_W / 2.0));
                    }
                    x += section_w(n) + SECTION_GAP;
                }
                out
            })
            .collect(),
        // the gallery moves by its columns instead (see `grid_move`)
        Layout::Gallery(_) => Vec::new(),
        Layout::List => (0..r.items.len()).map(|i| vec![(i, 0.0)]).collect(),
    }
}

fn glyph_el(glyph: &Glyph, size: f32, selected: bool) -> AnyElement {
    let color = theme::c(if selected { theme::PRIMARY() } else { theme::ON_SURFACE_VAR() });
    let tile = || {
        div()
            .flex_none()
            .size(px(size))
            .rounded(px(theme::rad(size * 0.28)))
            .bg(theme::ca(theme::CONTAINER_HIGH(), 0.8))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(size * 0.46))
            .text_color(color)
    };
    match glyph {
        Glyph::Image(src) => {
            img(src.clone()).flex_none().size(px(size)).object_fit(ObjectFit::Contain).into_any_element()
        }
        Glyph::Icon("") => tile().into_any_element(),
        Glyph::Icon(g) => tile().child(icon(g, size * 0.5, color)).into_any_element(),
        Glyph::Letter(c) => tile().child(c.to_string()).into_any_element(),
        Glyph::Thumb(_) => tile().into_any_element(),
    }
}

/// `keys` in the normal text color, then what they do, dimmed.
fn key_hint(keys: &'static str, label: &'static str) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_size(px(11.))
        .child(div().text_color(theme::c(theme::ON_SURFACE_VAR())).child(keys))
        .child(div().text_color(theme::c(theme::DIM())).child(label))
}

fn rule() -> AnyElement {
    if theme::retro() {
        super::dashboard::dots_h().into_any_element()
    } else {
        div().flex_none().h(px(1.)).bg(theme::ca(theme::OUTLINE(), 0.6)).into_any_element()
    }
}

fn section_header(title: String) -> Div {
    div()
        .h(px(HEADER_H))
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(6.))
        .text_size(px(11.5))
        .text_color(theme::c(theme::DIM()))
        .when(theme::retro(), |d| d.child(div().size(px(5.)).bg(theme::c(theme::PRIMARY()))))
        .child(title)
}

impl Overlay {
    /// The launcher's content, laid out at `size()` on the popout surface.
    pub(crate) fn launcher(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let r = self.results(cx);
        let n = r.items.len();
        if self.launcher.selected >= n {
            self.launcher.selected = n.saturating_sub(1);
        }
        // the items on screen, and those worth loading a thumbnail for
        let (visible, ahead): (Vec<usize>, Vec<usize>) = match &r.layout {
            Layout::List => {
                self.launcher.scroll = self.launcher.scroll.min(n.saturating_sub(ROWS));
                let v: Vec<usize> = (self.launcher.scroll..(self.launcher.scroll + ROWS).min(n)).collect();
                (v.clone(), v)
            }
            Layout::Gallery(m) => {
                let max = gallery_max_scroll(m);
                if self.launcher.gallery_scroll.target > max {
                    self.launcher.gallery_scroll.set(max);
                }
                let top = self.launcher.gallery_scroll.value;
                let within = |i: &usize, above: f32, below: f32| {
                    let (_, y, _, h) = m.rects[*i];
                    y + h >= top - above && y <= top + GALLERY_VIEW_H + below
                };
                let v = (0..n).filter(|i| within(i, 24.0, 24.0)).collect();
                let a = (0..n).filter(|i| within(i, GALLERY_VIEW_H * 0.5, GALLERY_VIEW_H)).collect();
                (v, a)
            }
            Layout::Home(_) => ((0..n).collect(), (0..n).collect()),
        };
        self.launcher.sel_y.set(self.launcher.selected.saturating_sub(self.launcher.scroll) as f32 * ROW_H);

        // resolve thumbnails, and ask for the missing ones (a screen ahead in the gallery)
        let (glyphs, wanted) = {
            let s = self.shell.read(cx);
            // thumbnails were dropped to save memory: they may be asked for again
            if s.thumbs_evicted != self.launcher.thumbs_evicted_seen {
                self.launcher.thumbs_evicted_seen = s.thumbs_evicted;
                self.launcher.thumbs_asked.retain(|p| s.thumbs.contains_key(p));
            }
            let resolve = |g: &Glyph| match g {
                Glyph::Thumb(p) => s.thumbs.get(p).map(|i| Glyph::Image(i.clone())).unwrap_or(Glyph::Icon("")),
                g => g.clone(),
            };
            let glyphs: Vec<Glyph> = visible.iter().map(|&i| resolve(&r.items[i].glyph)).collect();
            let wanted: Vec<String> = ahead
                .iter()
                .filter_map(|&i| match &r.items[i].glyph {
                    Glyph::Thumb(p) if !s.thumbs.contains_key(p) && !self.launcher.thumbs_asked.contains(p) => {
                        Some(p.clone())
                    }
                    _ => None,
                })
                .collect();
            (glyphs, wanted)
        };
        if !wanted.is_empty() {
            self.launcher.thumbs_asked.extend(wanted.iter().cloned());
            self.shell.read(cx).send(Cmd::Thumbs(wanted));
        }

        let body = match &r.layout {
            Layout::List => self.list_view(&r, visible, glyphs, cx),
            Layout::Home(sections) => self.home_view(&r, sections, glyphs, cx).into_any_element(),
            Layout::Gallery(m) => self.gallery_view(&r, m, visible, glyphs, cx),
        };

        let mode = self.launcher.mode;
        let selected_item = r.items.get(self.launcher.selected).cloned();
        let status: SharedString = match (&r.busy, &r.layout, &selected_item) {
            (Some(b), ..) => (*b).into(),
            (None, Layout::Gallery(_), Some(item)) => {
                item.subtitle.split("  ·  ").next().map(|f| format!("{f} / {}", item.title)).unwrap_or_default().into()
            }
            (None, Layout::Home(_), _) => "Start page".into(),
            _ if n == 1 => "1 result".into(),
            _ => format!("{n} results").into(),
        };
        let mut hints = vec![key_hint(if matches!(r.layout, Layout::List) { "↑ ↓" } else { "← ↑ ↓ →" }, "select")];
        if let Some(item) = &selected_item {
            if let Some((_, label, ..)) = acts(item).first() {
                hints.push(key_hint("↵", label));
            }
            hints.push(key_hint("Tab", "actions"));
        }
        hints.push(key_hint("Esc", "close"));
        let panel = self.launcher.actions.zip(selected_item.clone()).map(|(a, item)| self.actions_panel(&item, a, cx));

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .px(px(PAD_X))
            .capture_key_down(cx.listener(Self::launcher_capture_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                    if this.launcher.actions.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(
                // search field
                div()
                    .h(px(INPUT_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .child(icon(
                        mode.icon(),
                        15.0,
                        theme::c(if mode == Mode::Search { theme::ON_SURFACE_VAR() } else { theme::PRIMARY() }),
                    ))
                    .when(mode != Mode::Search, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(theme::rad(6.)))
                                .bg(theme::ca(theme::PRIMARY(), 0.12))
                                .text_size(px(11.5))
                                .text_color(theme::c(theme::PRIMARY()))
                                .child(mode.label()),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .items_center()
                            .text_size(px(17.))
                            .line_height(px(24.))
                            .text_color(theme::c(theme::ON_SURFACE()))
                            .child(self.launcher.field.clone()),
                    ),
            )
            .child(rule())
            .child(div().relative().flex_none().h(px(LIST_H)).w_full().child(body))
            .child(rule())
            .child(
                div()
                    .h(px(FOOTER_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .px(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(11.))
                            .text_color(theme::c(theme::DIM()))
                            .child(status),
                    )
                    .child(div().flex_none().flex().items_center().gap(px(16.)).children(hints)),
            )
            .children(panel)
    }

    fn note_view(text: String) -> Div {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .text_color(theme::c(theme::DIM()))
            .child(text)
    }

    fn list_view(
        &mut self,
        r: &Results,
        visible: Vec<usize>,
        glyphs: Vec<Glyph>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if r.items.is_empty() {
            return Self::note_view(r.note.clone().unwrap_or_default()).into_any_element();
        }
        let selected = self.launcher.selected;
        let rows: Vec<_> = visible
            .into_iter()
            .zip(glyphs)
            .map(|(i, glyph)| {
                let item = r.items[i].clone();
                let is_sel = i == selected;
                let hint = acts(&item).first().map(|a| a.1).unwrap_or("Open");
                let (title, subtitle) = (item.title.clone(), item.subtitle.clone());
                div()
                    .id(("launcher-row", i))
                    .h(px(ROW_H))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .px(px(14.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::ca(theme::CONTAINER_HIGH(), 0.3)))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _w, cx| {
                        this.activate(&item, ev.modifiers().control, cx)
                    }))
                    .child(glyph_el(&glyph, GLYPH, is_sel))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(14.))
                                    .text_color(theme::c(if is_sel {
                                        theme::ON_SURFACE()
                                    } else {
                                        theme::ON_SURFACE_VAR()
                                    }))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(11.))
                                    .text_color(theme::c(theme::DIM()))
                                    .child(subtitle),
                            ),
                    )
                    .when(is_sel, |d| d.child(key_hint("↵", hint)))
            })
            .collect();
        div()
            .id("launcher-list")
            .size_full()
            .relative()
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(p) => p.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / ROW_H,
                };
                let max = this.results(cx).items.len().saturating_sub(ROWS);
                if dy < 0.0 {
                    this.launcher.scroll = (this.launcher.scroll + 1).min(max);
                } else if dy > 0.0 {
                    this.launcher.scroll = this.launcher.scroll.saturating_sub(1);
                }
                this.launcher.selected =
                    this.launcher.selected.clamp(this.launcher.scroll, this.launcher.scroll + ROWS - 1);
                cx.notify();
            }))
            .child(
                // gliding selection highlight
                div()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .top(px(LIST_PAD + self.launcher.sel_y.value))
                    .h(px(ROW_H))
                    .rounded(px(theme::rad(12.)))
                    .bg(theme::ca(theme::CONTAINER_HIGH(), 0.7))
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(16.))
                            .w(px(2.))
                            .h(px(ROW_H - 32.))
                            .rounded(px(theme::rad(1.)))
                            .bg(theme::c(theme::PRIMARY())),
                    ),
            )
            .child(div().absolute().top(px(LIST_PAD)).left(px(0.)).right(px(0.)).flex().flex_col().children(rows))
            .into_any_element()
    }

    fn home_view(
        &mut self,
        r: &Results,
        sections: &[(String, Range<usize>)],
        glyphs: Vec<Glyph>,
        cx: &mut Context<Self>,
    ) -> Div {
        let selected = self.launcher.selected;
        let rows = home_rows(sections).into_iter().map(|row| {
            div().flex().gap(px(SECTION_GAP)).children(row.into_iter().map(|si| {
                let (title, range) = &sections[si];
                let tiles = range.clone().map(|i| {
                    let item = r.items[i].clone();
                    let is_sel = i == selected;
                    let glyph = glyph_el(&glyphs[i], TILE_GLYPH, is_sel);
                    let title = item.title.clone();
                    div()
                        .id(("home-tile", i))
                        .w(px(TILE_W))
                        .h(px(TILE_H))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(9.))
                        .rounded(px(theme::rad(12.)))
                        .when(is_sel, |d| d.bg(theme::ca(theme::CONTAINER_HIGH(), 0.7)))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::ca(theme::CONTAINER_HIGH(), 0.3)))
                        .on_click(cx.listener(move |this, ev: &ClickEvent, _w, cx| {
                            this.activate(&item, ev.modifiers().control, cx)
                        }))
                        .child(glyph)
                        .child(
                            div()
                                .max_w(px(TILE_W - 10.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(12.))
                                .text_color(theme::c(if is_sel {
                                    theme::ON_SURFACE()
                                } else {
                                    theme::ON_SURFACE_VAR()
                                }))
                                .child(title),
                        )
                });
                div()
                    .flex()
                    .flex_col()
                    .child(section_header(title.clone()))
                    .child(div().flex().gap(px(TILE_GAP)).children(tiles))
            }))
        });
        div().size_full().pt(px(10.)).flex().flex_col().gap(px(HOME_ROW_GAP)).children(rows)
    }

    fn gallery_view(
        &mut self,
        r: &Results,
        m: &Masonry,
        visible: Vec<usize>,
        glyphs: Vec<Glyph>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if r.items.is_empty() {
            return Self::note_view(r.note.clone().unwrap_or_default()).into_any_element();
        }
        let selected = self.launcher.selected;
        let top = self.launcher.gallery_scroll.value;
        let radius = theme::rad(10.);
        let tiles: Vec<_> = visible
            .into_iter()
            .zip(glyphs)
            .map(|(i, glyph)| {
                let item = r.items[i].clone();
                let (x, y, w, h) = m.rects[i];
                let is_sel = i == selected;
                let ext = std::path::Path::new(match &item.action {
                    super::launcher::Action::Reaction(p) => p.as_str(),
                    _ => "",
                })
                .extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or_default();
                let badge = matches!(ext.as_str(), "GIF" | "MP4" | "WEBM" | "MOV").then_some(ext);
                div()
                    .id(("gallery", i))
                    .absolute()
                    .left(px(x))
                    .top(px(LIST_PAD + y - top))
                    .w(px(w))
                    .h(px(h))
                    .overflow_hidden()
                    .rounded(px(radius))
                    .bg(theme::ca(theme::CONTAINER_HIGH(), 0.5))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _w, cx| {
                        this.activate(&item, ev.modifiers().control, cx)
                    }))
                    .map(|d| match glyph {
                        Glyph::Image(src) => {
                            d.child(img(src).size_full().rounded(px(radius)).object_fit(ObjectFit::Cover))
                        }
                        _ => d,
                    })
                    .when(!is_sel, |d| d.opacity(0.85).hover(|s| s.opacity(1.0)))
                    .children(badge.map(|b| {
                        div()
                            .absolute()
                            .left(px(6.))
                            .bottom(px(6.))
                            .px(px(5.))
                            .rounded(px(theme::rad(4.)))
                            .bg(theme::ca(0x000000, 0.6))
                            .text_size(px(9.5))
                            .text_color(theme::c(0xffffff))
                            .child(b)
                    }))
                    .when(is_sel, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(0.))
                                .left(px(0.))
                                .size_full()
                                .rounded(px(radius))
                                .border_2()
                                .border_color(theme::c(theme::PRIMARY())),
                        )
                    })
            })
            .collect();
        let max = gallery_max_scroll(m);
        div()
            .id("launcher-gallery")
            .size_full()
            .relative()
            .overflow_hidden()
            .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(p) => p.y * 110.0,
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                };
                let target = (this.launcher.gallery_scroll.target - dy).clamp(0.0, max);
                this.launcher.gallery_scroll.set(target);
                // keep the selection on screen: the nearest image in its column
                let r = this.results(cx);
                if let Layout::Gallery(m) = &r.layout
                    && let Some(&(_, y, _, h)) = m.rects.get(this.launcher.selected)
                {
                    let off = y + h < target || y > target + GALLERY_VIEW_H;
                    if off {
                        let col = m.col_of[this.launcher.selected];
                        let mid = target + GALLERY_VIEW_H / 2.0;
                        if let Some(&i) = m.cols[col].iter().min_by(|&&a, &&b| {
                            let c = |i: usize| (m.rects[i].1 + m.rects[i].3 / 2.0 - mid).abs();
                            c(a).total_cmp(&c(b))
                        }) {
                            this.launcher.selected = i;
                        }
                    }
                }
                cx.notify();
            }))
            .children(tiles)
            .into_any_element()
    }

    fn actions_panel(&mut self, item: &Item, selected: usize, cx: &mut Context<Self>) -> Div {
        let list = acts(item);
        let selected = selected.min(list.len().saturating_sub(1));
        let rows = list.into_iter().enumerate().map(|(i, (act, label, glyph, keys))| {
            let is_sel = i == selected;
            let item = item.clone();
            div()
                .id(("launcher-act", i))
                .h(px(34.))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .rounded(px(theme::rad(8.)))
                .when(is_sel, |d| d.bg(theme::ca(theme::CONTAINER_HIGH(), 0.9)))
                .cursor_pointer()
                .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _w, cx| {
                    if this.launcher.actions != Some(i) {
                        this.launcher.actions = Some(i);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| this.run_act(&item, act, cx)))
                .child(icon(glyph, 13.0, theme::c(if is_sel { theme::PRIMARY() } else { theme::ON_SURFACE_VAR() })))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.))
                        .text_color(theme::c(if is_sel { theme::ON_SURFACE() } else { theme::ON_SURFACE_VAR() }))
                        .child(label),
                )
                .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(keys))
        });
        div()
            .absolute()
            .right(px(PAD_X + 8.))
            .bottom(px(FOOTER_H + 8.))
            .w(px(300.))
            .p(px(6.))
            .flex()
            .flex_col()
            .rounded(px(theme::rad(14.)))
            .bg(theme::c(theme::CONTAINER()))
            .map(super::border_1)
            .border_color(theme::ca(theme::OUTLINE(), 0.6))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(px(10.))
                    .pt(px(4.))
                    .pb(px(6.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(11.))
                    .text_color(theme::c(theme::DIM()))
                    .child(item.title.clone()),
            )
            .children(rows)
    }
}
