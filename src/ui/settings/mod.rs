//! The Settings dashboard (bar's settings button): profile header with a
//! kaomoji speech bubble, tray icons, per-screen taskbar elements, color
//! theme, keyboard input language and a kaomoji card.
//!
//! Everything spawns in staggered (fade + rise with a little overshoot) and
//! every state change glides on springs.

use super::overlay::Overlay;
use super::popouts::section_title;
use super::{Dir, enter, icon, mix, mixa};
use crate::state::TaskbarElement;
use crate::theme::{self, icon as ic};
use chrono::Timelike;
use gpui::prelude::FluentBuilder;
use gpui::*;

/// The Settings kaomoji: a random start per open, manual shuffles, and when
/// it last changed (for the swap animation).
#[derive(Default)]
pub(crate) struct KaomojiState {
    pub seed: usize,
    pub shift: usize,
    pub changed_at: Option<std::time::Instant>,
}

// ------------------------------------------------------------------- metrics

mod elements;
mod header;
mod keyboard;
mod mood;
mod themes;
mod tray;

#[allow(unused_imports)]
pub(crate) use elements::*;
#[allow(unused_imports)]
pub(crate) use header::*;
#[allow(unused_imports)]
pub(crate) use keyboard::*;
#[allow(unused_imports)]
pub(crate) use mood::*;
#[allow(unused_imports)]
pub(crate) use themes::*;
#[allow(unused_imports)]
pub(crate) use tray::*;

const TRAY_COLS: usize = 7;

const TRAY_CELL: f32 = 40.0;

const TRAY_GAP: f32 = 4.0;

const OUTER_PAD: f32 = 18.0;

const CARD_GAP: f32 = 14.0;

const CARD_PAD: f32 = 16.0;

const CARD_HEAD: f32 = 28.0;

const CARD_RADIUS: f32 = 18.0;

const HEADER_H: f32 = 140.0;

const AVATAR: f32 = 82.0;

const RING: f32 = 3.0;

const ELEMENT_COLS: usize = 3;

const ELEMENT_W: f32 = 96.0;

const ELEMENT_H: f32 = 84.0;

const ELEMENT_GAP: f32 = 8.0;

const GRID_W: f32 = ELEMENT_COLS as f32 * ELEMENT_W + (ELEMENT_COLS - 1) as f32 * ELEMENT_GAP;

const TOGGLE_H: f32 = 42.0;

const TOGGLE_GAP: f32 = 12.0;

const TOGGLE_ROW_GAP: f32 = 8.0;

const LEFT_W: f32 = GRID_W + 2.0 * CARD_PAD;

const RIGHT_W: f32 = 460.0;

const RIGHT_INNER: f32 = RIGHT_W - 2.0 * CARD_PAD;

const THEME_GAP: f32 = 10.0;

const THEME_TILE_W: f32 = (RIGHT_INNER - 3.0 * THEME_GAP) / 4.0;

const THEME_TILE_H: f32 = 104.0;

const LANG_ROW: f32 = 46.0;

const LANG_GAP: f32 = 6.0;

const MOOD_MIN_H: f32 = 190.0;

/// One line of the problems banner (a broken config, an invalid hotkey).
const PROBLEM_ROW: f32 = 22.0;

const PROBLEM_PAD: f32 = 10.0;

/// Exact card heights: the panel is laid out as one fixed unit (no scrolling).
#[derive(Clone, Copy)]
struct Layout {
    tray: f32,
    elements: f32,
    theme: f32,
    keyboard: f32,
    mood: f32,
    body: f32,
}

fn layout(tray_count: usize, lang_count: usize) -> Layout {
    let tray_rows = tray_count.max(1).div_ceil(TRAY_COLS);
    let tray_grid = tray_rows as f32 * TRAY_CELL + (tray_rows - 1) as f32 * TRAY_GAP;
    let element_rows = TaskbarElement::ALL.len().div_ceil(ELEMENT_COLS);
    let element_grid = element_rows as f32 * ELEMENT_H + (element_rows - 1) as f32 * ELEMENT_GAP;
    let tray = 2.0 * CARD_PAD + CARD_HEAD + tray_grid;
    let elements_min = 2.0 * CARD_PAD + CARD_HEAD + element_grid + TOGGLE_GAP + 2.0 * TOGGLE_H + TOGGLE_ROW_GAP;

    let lang_rows = lang_count.max(1);
    let theme = 2.0 * CARD_PAD + CARD_HEAD + THEME_TILE_H;
    let keyboard = 2.0 * CARD_PAD + CARD_HEAD + lang_rows as f32 * LANG_ROW + (lang_rows - 1) as f32 * LANG_GAP;

    let body = (tray + CARD_GAP + elements_min).max(theme + CARD_GAP + keyboard + CARD_GAP + MOOD_MIN_H);
    Layout {
        tray,
        elements: body - tray - CARD_GAP,
        theme,
        keyboard,
        mood: body - theme - keyboard - 2.0 * CARD_GAP,
        body,
    }
}

pub(crate) fn settings_size(tray_count: usize, lang_count: usize, problems: usize) -> (f32, f32) {
    let l = layout(tray_count, lang_count);
    (2.0 * OUTER_PAD + LEFT_W + CARD_GAP + RIGHT_W, 2.0 * OUTER_PAD + HEADER_H + CARD_GAP + l.body + banner_h(problems))
}

/// Height of the problems banner (0 without problems).
fn banner_h(problems: usize) -> f32 {
    if problems == 0 { 0.0 } else { 2.0 * PROBLEM_PAD + problems as f32 * PROBLEM_ROW + CARD_GAP }
}

/// Problems zenbar wants you to know about, e.g. a config file it couldn't read.
fn problems_banner(problems: &[String]) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .px(px(14.))
        .py(px(PROBLEM_PAD))
        .rounded(px(theme::rad(CARD_RADIUS)))
        .bg(theme::c(theme::ERROR_CONT()))
        .children(problems.iter().map(|p| {
            div()
                .h(px(PROBLEM_ROW))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(theme::c(theme::ON_SURFACE()))
                .child(icon(ic::WARNING, 13.0, theme::c(theme::ERROR())))
                .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(p.clone()))
        }))
}

/// How far cards glide in (px).
const CARD_DIST: f32 = 38.0;

// ----------------------------------------------------------------- animation

/// Delay before the first item appears (the surface is still growing).
const SPAWN_BASE: f32 = 0.08;

/// Delay between consecutive items.
const SPAWN_STEP: f32 = 0.032;

/// Duration of one item's spawn.
const SPAWN_DUR: f32 = 0.62;

/// How far items rise while spawning (px).
const SPAWN_RISE: f32 = 16.0;

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (0.35, 1.35);
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Fade + rise (with a soft overshoot) for an item `p` (0..1) into its spawn.
fn rise<E: Styled>(e: E, p: f32) -> E {
    let fade = ease_out_cubic(p * 1.5);
    let y = (1.0 - ease_out_back(p)) * SPAWN_RISE;
    e.opacity(fade).relative().top(px(y))
}

// ------------------------------------------------------------------ kaomoji

fn card() -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .p(px(CARD_PAD))
        .rounded(px(theme::rad(CARD_RADIUS)))
        .bg(theme::c(theme::CONTAINER()))
        .map(super::border_1)
        .border_color(theme::ca(theme::OUTLINE(), 0.3))
        .map(super::retro_edge)
}

fn card_head(title: &'static str, note: Option<String>) -> Div {
    div()
        .h(px(CARD_HEAD))
        .flex_none()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(12.))
        .px(px(2.))
        .child(section_title(title).flex_none())
        .when_some(note, |d, note| {
            d.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(11.))
                    .text_color(theme::c(theme::DIM()))
                    .child(note),
            )
        })
}

/// On/off switch with a gliding knob (`t` = 0 off … 1 on, may overshoot).
fn switch(t: f32) -> Div {
    let tc = t.clamp(0.0, 1.0);
    div()
        .w(px(42.))
        .h(px(24.))
        .flex_none()
        .rounded(px(theme::rad(12.)))
        .bg(mix(theme::CONTAINER_HIGHEST(), theme::PRIMARY(), tc))
        .relative()
        .child(div().absolute().top(px(4.)).left(px(4. + 18. * t)).size(px(16.)).rounded(px(theme::rad(8.))).bg(mix(
            theme::DIM(),
            theme::ON_PRIMARY(),
            tc,
        )))
}

impl Overlay {
    /// Spawn progress (0..1) of the item at stagger position `order`.
    fn spawn(&self, order: f32) -> f32 {
        let t = self.shown_at.elapsed().as_secs_f32() * super::ANIM_SPEED - SPAWN_BASE - order * SPAWN_STEP;
        (t / SPAWN_DUR).clamp(0.0, 1.0)
    }

    /// Seconds since Settings opened.
    fn age(&self) -> f32 {
        self.shown_at.elapsed().as_secs_f32()
    }

    /// A smooth spring toward `target` (created at the target: no animation
    /// the first time a state is seen).
    fn glide(&mut self, key: impl Into<SharedString>, target: f32) -> f32 {
        let k = key.into();
        self.springs.set_from(k.clone(), target, target);
        self.springs.get(&k)
    }

    /// A bouncy spring toward `target` (for things that pop in).
    fn pop(&mut self, key: impl Into<SharedString>, target: f32) -> f32 {
        let k = key.into();
        self.pops.set_from(k.clone(), target, target);
        self.pops.get(&k)
    }

    pub(crate) fn settings(&mut self, monitor: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (l, problems) = {
            let s = self.shell.read(cx);
            (layout(s.tray.iter().filter(|i| !i.hidden).count(), s.keyboard.langs.len()), s.problems.clone())
        };
        // each card glides in from its own side, staggered (like the dashboard)
        let header = enter(self.profile_header(cx), self.spawn(0.0), Dir::Top, CARD_DIST);
        let tray = enter(self.tray_card(cx).h(px(l.tray)), self.spawn(1.5), Dir::Left, CARD_DIST);
        let elements = enter(self.elements_card(monitor, cx).h(px(l.elements)), self.spawn(3.5), Dir::Left, CARD_DIST);
        let themes = enter(self.theme_card(cx).h(px(l.theme)), self.spawn(2.0), Dir::Right, CARD_DIST);
        let keyboard = enter(self.keyboard_card(cx).h(px(l.keyboard)), self.spawn(4.0), Dir::Right, CARD_DIST);
        let mood = enter(self.mood_card(cx).h(px(l.mood)), self.spawn(5.5), Dir::Bottom, CARD_DIST);
        div()
            .id("taskbar-settings")
            .size_full()
            .overflow_hidden()
            .p(px(OUTER_PAD))
            .flex()
            .flex_col()
            .gap(px(CARD_GAP))
            .child(header)
            .when(!problems.is_empty(), |d| d.child(problems_banner(&problems)))
            .child(
                div()
                    .h(px(l.body))
                    .flex_none()
                    .flex()
                    .gap(px(CARD_GAP))
                    .child(
                        div().w(px(LEFT_W)).flex_none().flex().flex_col().gap(px(CARD_GAP)).child(tray).child(elements),
                    )
                    .child(
                        div()
                            .w(px(RIGHT_W))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(CARD_GAP))
                            .child(themes)
                            .child(keyboard)
                            .child(mood),
                    ),
            )
    }

    // ------------------------------------------------------------------ header
}

/// `mix` for two already-blended colors.
fn mix_h(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
        .into()
}

/// `mix` returning a hex color (to feed into another `mix`).
fn mix_hex(a: u32, b: u32, t: f32) -> u32 {
    let c = Rgba::from(mix(a, b, t));
    ((c.r * 255.0).round() as u32) << 16 | ((c.g * 255.0).round() as u32) << 8 | (c.b * 255.0).round() as u32
}
