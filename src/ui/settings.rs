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

// ------------------------------------------------------------------- metrics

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

pub(crate) fn settings_size(tray_count: usize, lang_count: usize, _has_ime: bool) -> (f32, f32) {
    let l = layout(tray_count, lang_count);
    (2.0 * OUTER_PAD + LEFT_W + CARD_GAP + RIGHT_W, 2.0 * OUTER_PAD + HEADER_H + CARD_GAP + l.body)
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

/// (frames, meaning). Multi-frame ones play as a little animation.
const KAOMOJI: [(&[&str], &str); 20] = [
    (&["(╯°□°）╯︵ ┻━┻"], "Table flip"),
    (&["┬─┬ ノ( ゜-゜ノ)"], "Fixing the table"),
    (&["(☞ﾟヮﾟ)☞"], "Finger guns"),
    (&["┐(￣ヘ￣)┌"], "Not my problem"),
    (&["(づ￣ ³￣)づ"], "Aggressive affection"),
    (&["ᕕ( ᐛ )ᕗ"], "Running away"),
    (&["(ง'̀-'́)ง"], "Ready to fight"),
    (&["(¬‿¬)"], "Devious intentions"),
    (&["(ﾉ◕ヮ◕)ﾉ*:･ﾟ✧"], "Magical nonsense"),
    (&["ε=ε=ε=┌(;*´Д`)ﾉ"], "Panic escape"),
    (&["(」°ロ°)」"], "Screaming"),
    (&["(•_•)", "( •_•)>⌐■-■", "(⌐■_■)"], "Deal with it"),
    (&["ฅ(•ㅅ•❀)ฅ"], "Cute cat"),
    (&["ʕ •ᴥ•ʔ"], "Little bear"),
    (&["(っ˘ڡ˘ς)"], "Delicious"),
    (&["(。-ω-)zzz"], "Falling asleep"),
    (&["(⊙_⊙;)"], "Witnessing horrors"),
    (&["( ͡° ͜ʖ ͡°)"], "Suspicious intentions"),
    (&["(｡◕‿◕｡)"], "Definitely innocent"),
    (&["ヽ(｀Д´)ﾉ"], "Unreasonable outrage"),
];

/// Seconds each kaomoji stays (bubble / card).
const BUBBLE_PERIOD: f32 = 3.6;
const MOOD_PERIOD: f32 = 6.0;
/// Seconds of the swap transition.
const SWAP: f32 = 0.5;

/// The frame of kaomoji `idx` to show `local` seconds into its slot.
fn kao_frame(idx: usize, local: f32, period: f32) -> &'static str {
    let frames = KAOMOJI[idx].0;
    let n = frames.len();
    if n == 1 {
        return frames[0];
    }
    // play through the frames in the first ~70 % of the slot, then hold
    let f = ((local / (period * 0.7)) * n as f32) as usize;
    frames[f.min(n - 1)]
}

/// Two stacked layers (outgoing / incoming) that slide vertically on a swap.
fn kao_swap(old: &'static str, new: &'static str, t: f32, size: f32, h: f32, color: u32, align_center: bool) -> Div {
    let e = ease_in_out(t);
    let layer = |text: &'static str, y: f32, a: f32| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(y))
            .h(px(h))
            .flex()
            .items_center()
            .when(align_center, |d| d.justify_center())
            .whitespace_nowrap()
            .text_size(px(size))
            .text_color(theme::ca(color, a))
            .child(text)
    };
    div()
        .relative()
        .h(px(h))
        .overflow_hidden()
        .when(t < 1.0, |d| d.child(layer(old, -e * h * 0.7, 1.0 - e)))
        .child(layer(new, (1.0 - e) * h * 0.7, e))
}

// ------------------------------------------------------------------- helpers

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

fn fmt_uptime(d: std::time::Duration) -> String {
    let m = d.as_secs() / 60;
    let (days, hours, mins) = (m / 1440, m / 60 % 24, m % 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

fn greeting() -> &'static str {
    match chrono::Local::now().hour() {
        5..=10 => "Good morning",
        11..=16 => "Good afternoon",
        17..=22 => "Good evening",
        _ => "Up late again",
    }
}

/// The four-square Windows logo.
fn win_logo(size: f32, color: u32) -> Div {
    let gap = (size / 10.0).max(1.0);
    let sq = (size - gap) / 2.0;
    let row = || div().flex().gap(px(gap)).child(div().size(px(sq)).bg(theme::c(color))).child(div().size(px(sq)).bg(theme::c(color)));
    div().flex().flex_col().gap(px(gap)).child(row()).child(row())
}

/// Compact info row in the header: glyph tile, value and caption.
fn stat_chip(glyph: AnyElement, value: String, caption: String) -> Div {
    div()
        .w(px(214.))
        .h(px(46.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .rounded(px(theme::rad(13.)))
        .bg(theme::ca(theme::CONTAINER_HIGH(), 0.7))
        .map(super::border_1)
        .map(super::retro_edge)
        .border_color(theme::ca(theme::OUTLINE(), 0.25))
        .child(
            div()
                .size(px(30.))
                .flex_none()
                .rounded(px(theme::rad(9.)))
                .bg(theme::ca(theme::PRIMARY_CONT(), 0.75))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph),
        )
        .child(
            div()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(value))
                .child(div().text_size(px(10.5)).text_color(theme::c(theme::DIM())).whitespace_nowrap().child(caption)),
        )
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
        .child(
            div()
                .absolute()
                .top(px(4.))
                .left(px(4. + 18. * t))
                .size(px(16.))
                .rounded(px(theme::rad(8.)))
                .bg(mix(theme::DIM(), theme::ON_PRIMARY(), tc)),
        )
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
        let l = {
            let s = self.shell.read(cx);
            layout(s.tray.iter().filter(|i| !i.hidden).count(), s.keyboard.langs.len())
        };
        // each card glides in from its own side, staggered (like the dashboard)
        let header = enter(self.profile_header(cx), self.spawn(0.0), Dir::Top, CARD_DIST);
        let tray = enter(self.tray_card(cx).h(px(l.tray)), self.spawn(1.5), Dir::Left, CARD_DIST);
        let elements = enter(self.elements_card(monitor, cx).h(px(l.elements)), self.spawn(3.5), Dir::Left, CARD_DIST);
        let themes = enter(self.theme_card(cx).h(px(l.theme)), self.spawn(2.0), Dir::Right, CARD_DIST);
        let keyboard = enter(self.keyboard_card(cx).h(px(l.keyboard)), self.spawn(4.0), Dir::Right, CARD_DIST);
        let mood = enter(self.mood_card(cx).h(px(l.mood)), self.spawn(5.5), Dir::Bottom, CARD_DIST);
        let tray_menu = self.tray_menu_panel(cx);
        div()
            .id("taskbar-settings")
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| this.shell.update(cx, |s, cx| s.tray_menu_pick(None, cx))),
            )
            .children(tray_menu)
            .overflow_hidden()
            .p(px(OUTER_PAD))
            .flex()
            .flex_col()
            .gap(px(CARD_GAP))
            .child(header)
            .child(
                div()
                    .h(px(l.body))
                    .flex_none()
                    .flex()
                    .gap(px(CARD_GAP))
                    .child(
                        div()
                            .w(px(LEFT_W))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(CARD_GAP))
                            .child(tray)
                            .child(elements),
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

    fn profile_header(&mut self, cx: &mut Context<Self>) -> Div {
        let profile = self.shell.read(cx).profile.clone();
        let age = self.age();
        let uptime = fmt_uptime(crate::sys::profile::uptime());
        let handle = match (profile.user.is_empty(), profile.host.is_empty()) {
            (false, false) => format!("{}@{}", profile.user, profile.host),
            (false, true) => profile.user.clone(),
            _ => profile.host.clone(),
        };
        let (p_avatar, p_greet, p_name, p_handle, p_os, p_up) =
            (self.spawn(1.0), self.spawn(2.0), self.spawn(3.0), self.spawn(4.5), self.spawn(4.0), self.spawn(5.0));

        // Avatar: slowly rotating gradient ring with a breathing glow.
        let glow = 0.22 + 0.12 * (age * 1.6).sin();
        let avatar = div()
            .size(px(AVATAR + 2.0 * RING))
            .flex_none()
            .rounded_full()
            .p(px(RING))
            .bg(linear_gradient(
                (age * 45.0) % 360.0,
                linear_color_stop(theme::c(theme::PRIMARY()), 0.0),
                linear_color_stop(theme::c(theme::TERTIARY()), 1.0),
            ))
            .shadow(vec![BoxShadow {
                color: theme::ca(theme::PRIMARY(), glow),
                offset: point(px(0.), px(0.)),
                blur_radius: px(22.),
                spread_radius: px(1.),
            }])
            .child(
                div()
                    .size(px(AVATAR))
                    .rounded_full()
                    .bg(theme::c(theme::PRIMARY_CONT()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|d| match profile.avatar.clone() {
                        Some(a) => d.child(img(a).size(px(AVATAR)).rounded_full().object_fit(ObjectFit::Fill)),
                        None => d.child(icon("\u{E77B}", 34.0, theme::c(theme::PRIMARY()))),
                    }),
            );

        // Kaomoji bubble: swaps every few seconds with a vertical slide.
        let n = KAOMOJI.len();
        let slot = (age / BUBBLE_PERIOD) as usize;
        let local = age - slot as f32 * BUBBLE_PERIOD;
        let idx = (self.kao_seed + slot) % n;
        let prev = (idx + n - 1) % n;
        let t = if slot == 0 { 1.0 } else { local / SWAP };
        let bubble = div()
            .h(px(26.))
            .w(px(178.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(10.))
            .pr(px(6.))
            .rounded(px(theme::rad(13.)))
            .bg(theme::ca(theme::TERTIARY_CONT(), 0.55))
            .map(super::border_1)
            .border_color(theme::ca(theme::TERTIARY(), 0.25))
            .child(icon(ic::SPARKLE, 10.0, theme::ca(theme::TERTIARY(), 0.6 + 0.4 * (age * 3.0).sin().abs())))
            .child(
                div().flex_1().min_w(px(0.)).child(kao_swap(
                    kao_frame(prev, BUBBLE_PERIOD, BUBBLE_PERIOD),
                    kao_frame(idx, local, BUBBLE_PERIOD),
                    t,
                    12.5,
                    24.0,
                    theme::TERTIARY(),
                    false,
                )),
            );

        // twinkling sparkles scattered over the header
        let sparkles = [(0.40, 0.16, 11.0, 0.0), (0.53, 0.72, 8.0, 1.7), (0.47, 0.42, 6.0, 3.1), (0.60, 0.22, 7.0, 4.4)]
            .into_iter()
            .map(|(x, y, size, phase): (f32, f32, f32, f32)| {
                let tw = ((age * 1.8 + phase).sin() * 0.5 + 0.5).powi(2);
                div()
                    .absolute()
                    .left(relative(x))
                    .top(relative(y))
                    .text_size(px(size * (0.8 + 0.35 * tw)))
                    .text_color(theme::ca(theme::TERTIARY(), 0.15 + 0.55 * tw))
                    .child("✦")
            });

            div()
                .h(px(HEADER_H))
                .flex_none()
                .relative()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(px(20.))
                .px(px(24.))
                .rounded(px(theme::rad(CARD_RADIUS + 4.0)))
                .map(super::border_1)
                .border_color(theme::ca(theme::OUTLINE(), 0.3))
                .bg(linear_gradient(
                    100.,
                    linear_color_stop(mix(theme::CONTAINER(), theme::PRIMARY_CONT(), 0.5), 0.0),
                    linear_color_stop(theme::c(theme::CONTAINER()), 0.8),
                ))
                .map(super::retro_edge)
                .children(sparkles)
                .child(rise(div().flex_none(), p_avatar).child(avatar))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(rise(div(), p_greet).text_size(px(12.5)).text_color(theme::c(theme::ON_SURFACE_VAR())).child(format!("{},", greeting())))
                        .child(
                            rise(div(), p_name)
                                .font_family(theme::display())
                                .text_size(px(27.))
                                .line_height(px(34.))
                                .font_weight(FontWeight::BOLD)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(profile.full_name.clone()),
                        )
                        .child(
                            rise(div(), p_handle)
                                .mt(px(4.))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(div().text_size(px(12.)).text_color(theme::c(theme::DIM())).child(handle))
                                .child(bubble),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(rise(
                            stat_chip(win_logo(13.0, theme::PRIMARY()).into_any_element(), profile.os.clone(), profile.version.clone()),
                            p_os,
                        ))
                        .child(rise(
                            stat_chip(icon("\u{E823}", 14.0, theme::c(theme::PRIMARY())).into_any_element(), uptime, "Uptime".into()),
                            p_up,
                        )),
                )
    }

    // -------------------------------------------------------------------- tray

    /// A tray icon's own menu, floating where it was right-clicked.
    fn tray_menu_panel(&mut self, cx: &mut Context<Self>) -> Option<Deferred> {
        let m = self.shell.read(cx).tray_menu.clone()?;
        let (w, h) = super::menu::menu_size(&m.items);
        let rows = self.menu_rows(m.items, Vec::new(), "tray-menu", |this, id, cx| this.shell.update(cx, |s, cx| s.tray_menu_pick(Some(id), cx)), cx);
        let panel = div()
            .id("tray-menu")
            .w(px(w))
            .h(px(h.min(440.)))
            .overflow_y_scroll()
            .p(px(6.))
            .flex()
            .flex_col()
            .rounded(px(theme::rad(14.)))
            .bg(theme::c(theme::CONTAINER()))
            .map(super::border_1)
            .border_color(theme::ca(theme::OUTLINE(), 0.6))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .children(rows);
        Some(deferred(anchored().position(self.tray_menu_at).snap_to_window_with_margin(px(8.)).child(panel)).with_priority(1))
    }

    /// Apps' tray icons. Left click = the app's tray click, right click = its
    /// own menu, drawn by caelum (`tray_menu_panel`).
    fn tray_card(&mut self, cx: &mut Context<Self>) -> Div {
        let icons: Vec<crate::sys::tray::TrayIcon> = self.shell.read(cx).tray.iter().filter(|i| !i.hidden).cloned().collect();
        // header: the hovered icon's tooltip
        let tip = icons
            .iter()
            .find(|i| self.hover.get(&SharedString::from(format!("tray-{}", i.id))) > 0.5)
            .map(|i| i.tip.lines().next().unwrap_or("").to_string())
            .filter(|t| !t.is_empty());
        let empty = icons.is_empty();
        let cells: Vec<AnyElement> = icons
            .into_iter()
            .enumerate()
            .map(|(n, i)| {
                let key: SharedString = format!("tray-{}", i.id).into();
                let hv = self.hover.get(&key);
                let (id_l, id_r) = (i.id.clone(), i.id.clone());
                rise(div(), self.spawn(2.5 + n as f32 * 0.25))
                    .id(key.clone())
                    .size(px(TRAY_CELL))
                    .flex_none()
                    .rounded(px(theme::rad(12.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(theme::ca(theme::PRIMARY_CONT(), hv * 0.9))
                    .on_hover(self.hoverable(key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.read(cx).send(crate::sys::Cmd::TrayClick { id: id_l.clone(), right: false });
                        this.close(cx);
                    }))
                    .on_mouse_up(MouseButton::Right, cx.listener(move |this, ev: &MouseUpEvent, _w, cx| {
                        cx.stop_propagation();
                        // the app's menu is shown here, in caelum's style
                        this.tray_menu_at = ev.position;
                        this.shell.read(cx).send(crate::sys::Cmd::TrayClick { id: id_r.clone(), right: true });
                    }))
                    .child(match i.icon {
                        Some(img_src) => img(img_src).size(px(20. + hv * 3.0)).into_any_element(),
                        None => icon(ic::APPS, 16.0, theme::c(theme::ON_SURFACE_VAR())).into_any_element(),
                    })
                    .into_any_element()
            })
            .collect();

        card()
            .child(card_head("System tray", tip))
            .when(empty, |d| {
                d.child(
                    div()
                        .h(px(TRAY_CELL))
                        .flex()
                        .items_center()
                        .px(px(4.))
                        .text_size(px(12.))
                        .text_color(theme::c(theme::DIM()))
                        .child("No tray icons  (￣ω￣;)"),
                )
            })
            .child(div().w(px(GRID_W)).flex().flex_wrap().gap(px(TRAY_GAP)).children(cells))
    }

    // ---------------------------------------------------------------- elements

    fn elements_card(&mut self, monitor: usize, cx: &mut Context<Self>) -> Div {
        let (hidden, translucent, autostart) = {
            let shell = self.shell.read(cx);
            (shell.hidden_taskbar_elements(monitor).to_vec(), shell.is_translucent(monitor), shell.autostart)
        };
        let tiles: Vec<_> = TaskbarElement::ALL
            .into_iter()
            .enumerate()
            .map(|(n, element)| {
                let enabled = !hidden.contains(&element);
                let p = self.spawn(4.5 + n as f32 * 0.55);
                rise(self.element_tile(monitor, element, enabled, cx), p)
            })
            .collect();
        let translucent_row = self
            .switch_row("settings-translucent", format!("sw-translucent-{monitor}"), "\u{E790}", "Translucent bar", translucent, 10.0, cx)
            .mt(px(TOGGLE_GAP))
            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                this.shell.update(cx, |s, cx| s.toggle_translucent(monitor, cx));
            }));
        let autostart_row = self
            .switch_row("settings-autostart", "sw-autostart".into(), "\u{E7E8}", "Start with Windows", autostart, 11.0, cx)
            .mt(px(TOGGLE_ROW_GAP))
            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                this.shell.update(cx, |s, cx| s.toggle_autostart(cx));
            }));

        card()
            .child(card_head("Enabled UI elements", Some("This screen".into())))
            .child(div().w(px(GRID_W)).flex().flex_wrap().gap(px(ELEMENT_GAP)).children(tiles))
            .child(div().flex_grow())
            .child(translucent_row)
            .child(autostart_row)
    }

    /// A labeled row with an on/off switch (click handler added by the caller).
    #[allow(clippy::too_many_arguments)]
    fn switch_row(
        &mut self,
        id: &'static str,
        spring: String,
        glyph: &'static str,
        label: &'static str,
        on: bool,
        order: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hv = self.hover.get(&id.into());
        let knob = self.pop(spring, if on { 1.0 } else { 0.0 });
        rise(div(), self.spawn(order))
            .id(id)
            .h(px(TOGGLE_H))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.))
            .rounded(px(theme::rad(12.)))
            .cursor_pointer()
            .bg(theme::ca(theme::CONTAINER_HIGH(), 0.45 + hv * 0.55))
            .on_hover(self.hoverable(id, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon(glyph, 14.0, theme::c(theme::ON_SURFACE_VAR())))
                    .child(div().text_size(px(13.)).child(label)),
            )
            .child(switch(knob))
    }

    fn element_tile(&mut self, monitor: usize, element: TaskbarElement, enabled: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let glyph = match element {
            TaskbarElement::Launcher => ic::SEARCH,
            TaskbarElement::Workspaces => "\u{E7C4}",
            TaskbarElement::Dock => ic::APPS,
            TaskbarElement::Clock => ic::CALENDAR,
            TaskbarElement::Media => ic::MUSIC,
            TaskbarElement::Performance => "\u{E945}",
            TaskbarElement::Volume => ic::VOL_3,
            TaskbarElement::Network => ic::ETHERNET,
            TaskbarElement::Shell => ic::COMMAND,
        };
        let label = element.label();
        let hover = self.hover.get(&label.into());
        let on = self.glide(format!("el-{monitor}-{label}"), if enabled { 1.0 } else { 0.0 });
        let bump = self.pop(format!("el-pop-{monitor}-{label}"), if enabled { 1.0 } else { 0.0 });
        let off_bg = mix(theme::CONTAINER(), theme::CONTAINER_HIGH(), hover);
        let on_bg = mix(theme::CONTAINER_HIGH(), theme::CONTAINER_HIGHEST(), hover * 0.55);

        div()
            .id(label)
            .w(px(ELEMENT_W))
            .h(px(ELEMENT_H))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .rounded(px(theme::rad(14.)))
            .map(super::border_1)
            .border_color(mixa(theme::OUTLINE(), mix_hex(theme::OUTLINE(), theme::PRIMARY(), 0.25 + hover * 0.08), on, 0.55 + 0.45 * on))
            .bg(mix_h(off_bg, on_bg, on))
            // Retro: no solid tiles — a faint tint when enabled, a pixel "LED"
            // in the corner, and a one-line label
            .when(theme::retro(), |d| {
                d.relative()
                    .bg(mixa(theme::CONTAINER_HIGH(), theme::PRIMARY_CONT(), on * 0.6, 0.18 * on + 0.35 * hover))
                    .child(
                        div()
                            .absolute()
                            .top(px(7.))
                            .right(px(7.))
                            .size(px(6.))
                            .bg(mix(theme::OUTLINE(), theme::PRIMARY(), on)),
                    )
            })
            .cursor_pointer()
            .on_hover(self.hoverable(label, cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                this.shell.update(cx, |s, cx| s.toggle_taskbar_element(monitor, element, cx));
            }))
            .child(icon(glyph, 21.0 + 2.0 * (bump - on).abs().min(1.0) + hover * 1.5, mix(theme::DIM(), mix_hex(theme::ON_SURFACE_VAR(), theme::PRIMARY(), 0.3), on)))
            .child(
                div()
                    .max_w(px(ELEMENT_W - 10.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(if theme::retro() { 10.5 } else { 11.5 }))
                    .text_color(mix(theme::ON_SURFACE_VAR(), theme::ON_SURFACE(), on))
                    .child(if theme::retro() { element.short_label() } else { label }),
            )
    }

    // ------------------------------------------------------------------- theme

    /// One tile per color theme, previewing it as a miniature desktop.
    fn theme_card(&mut self, cx: &mut Context<Self>) -> Div {
        let active = theme::current();
        let tiles: Vec<_> = theme::Theme::ALL
            .into_iter()
            .enumerate()
            .map(|(n, t)| {
                let id: SharedString = format!("theme-{}", t.key()).into();
                let hover = self.hover.get(&id);
                let selected = t == active;
                let sel = self.glide(format!("theme-sel-{}", t.key()), if selected { 1.0 } else { 0.0 });
                let check = self.pop(format!("theme-chk-{}", t.key()), if selected { 1.0 } else { 0.0 });
                let p = t.palette();
                let pill = |w: f32| div().w(px(w)).h(px(6.)).rounded(px(theme::rad(3.))).bg(theme::c(p.bar_container));
                let inner_w = THEME_TILE_W - 12.0;
                // the Retro tile shows its dithered waves
                let waves = t.retro_effects().then(|| {
                    super::retro::dither(
                        super::retro::Shape { w: inner_w, h: 58.0, surface_h: 58.0, r_tl: 10.0, r_tr: 10.0 },
                        self.age(),
                        2.0,
                        theme::ca(p.primary, 0.3),
                        Default::default(),
                    )
                });
                let preview = div()
                    .w(px(inner_w))
                    .h(px(58.))
                    .flex_none()
                    .relative()
                    .rounded(px(theme::rad(10.)))
                    .overflow_hidden()
                    .children(waves)
                    .bg(linear_gradient(
                        160.,
                        linear_color_stop(theme::c(p.base), 0.0),
                        linear_color_stop(mix(p.base, p.primary_cont, 0.6), 1.0),
                    ))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .p(px(5.))
                    .child(
                        div()
                            .w(px(inner_w * 0.62))
                            .h(px(26.))
                            .rounded(px(theme::rad(5.)))
                            .bg(theme::c(p.container))
                            .p(px(4.))
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            // the window's lines "type" in on hover
                            .child(div().w(px(inner_w * (0.28 + 0.08 * hover))).h(px(4.)).rounded(px(theme::rad(2.))).bg(theme::c(p.primary)))
                            .child(div().w(px(inner_w * (0.2 + 0.12 * hover))).h(px(4.)).rounded(px(theme::rad(2.))).bg(theme::c(p.tertiary))),
                    )
                    .child(
                        div()
                            .h(px(12.))
                            .rounded(px(theme::rad(6.)))
                            .bg(theme::c(p.bar_surface))
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .px(px(3.))
                            .child(div().size(px(6.)).rounded_full().bg(theme::c(p.primary)))
                            .child(pill(14.))
                            .child(div().flex_1())
                            .child(pill(9.)),
                    );
                rise(div(), self.spawn(3.0 + n as f32 * 0.7))
                    .id(id.clone())
                    .w(px(THEME_TILE_W))
                    .h(px(THEME_TILE_H))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .p(px(6.))
                    .rounded(px(theme::rad(14.)))
                    .map(super::border_1)
                    .border_color(mixa(theme::OUTLINE(), theme::PRIMARY(), 0.15 + 0.7 * sel, 0.4 + 0.3 * hover + 0.3 * sel))
                    .bg(mixa(theme::CONTAINER_HIGH(), theme::PRIMARY_CONT(), sel * 0.35, 0.35 + 0.35 * hover + 0.3 * sel))
                    .cursor_pointer()
                    .on_hover(self.hoverable(id, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.update(cx, |s, cx| s.set_theme(t, cx));
                    }))
                    .child(div().relative().child(preview).when(check > 0.02, |d| {
                        let s = 18.0 * check.max(0.0);
                        d.child(
                            div()
                                .absolute()
                                .top(px(4.0 + (18.0 - s) / 2.0))
                                .right(px(4.0 + (18.0 - s) / 2.0))
                                .size(px(s))
                                .rounded_full()
                                .bg(theme::c(theme::PRIMARY()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(ic::CHECK, (9.0 * check).max(0.1), theme::c(theme::ON_PRIMARY()))),
                        )
                    }))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(mix(theme::ON_SURFACE_VAR(), theme::ON_SURFACE(), sel.max(hover)))
                            .child(t.label()),
                    )
            })
            .collect();

        card()
            .child(card_head("Theme", Some(format!("{}  ♪", active.label()))))
            .child(div().w(px(RIGHT_INNER)).flex().gap(px(THEME_GAP)).children(tiles))
    }

    // ---------------------------------------------------------------- keyboard

    /// The keyboard input languages installed in Windows (click = switch, like
    /// Win + Space), with an A / あ toggle on the Japanese one.
    fn keyboard_card(&mut self, cx: &mut Context<Self>) -> Div {
        let kb = self.shell.read(cx).keyboard.clone();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (n, lang) in kb.langs.iter().enumerate() {
            let hkl = lang.hkl;
            let selected = hkl == kb.current;
            // Same language with several layouts: say which layout.
            let shared = kb.langs.iter().filter(|l| l.name == lang.name).count() > 1;
            let id: SharedString = format!("kb-{hkl:x}").into();
            let hover = self.hover.get(&id);
            let sel = self.glide(format!("kb-sel-{hkl:x}"), if selected { 1.0 } else { 0.0 });
            let check = self.pop(format!("kb-chk-{hkl:x}"), if selected { 1.0 } else { 0.0 });
            let toggle = lang.ime.then(|| self.ime_toggle(hkl, selected, kb.ime_on, cx));
            let row = rise(div(), self.spawn(6.0 + n as f32 * 0.8))
                .id(id.clone())
                .h(px(LANG_ROW))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(12.))
                .pl(px(10.))
                .pr(px(8.))
                .rounded(px(theme::rad(12.)))
                .cursor_pointer()
                .bg(mixa(theme::CONTAINER_HIGH(), theme::PRIMARY_CONT(), sel * 0.4 + hover * 0.08, 0.45 + 0.3 * hover + 0.25 * sel))
                .map(super::border_1)
                .border_color(theme::ca(theme::PRIMARY(), 0.25 * sel))
                .on_hover(self.hoverable(id, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.shell.update(cx, |s, cx| s.set_keyboard_layout(hkl, cx));
                }))
                .child(
                    div()
                        .w(px(42.))
                        .h(px(24.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(theme::rad(7.)))
                        .bg(mix(theme::CONTAINER_HIGHEST(), theme::PRIMARY(), sel))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(mix(theme::ON_SURFACE_VAR(), theme::ON_PRIMARY(), sel))
                        .child(lang.code.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .items_baseline()
                        .gap(px(8.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(div().text_size(px(13.5)).child(lang.name.clone()))
                        .when(shared && !lang.layout.is_empty(), |d| {
                            d.child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(lang.layout.clone()))
                        }),
                )
                .children(toggle)
                .when(check > 0.02 && !lang.ime, |d| d.child(icon(ic::CHECK, (12.0 * check).max(0.1), theme::c(theme::PRIMARY())).w(px(16.))));
            rows.push(row.into_any_element());
        }
        let empty = rows.is_empty();

        card()
            .child(card_head("Keyboard language", Some("Win + Space".into())))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(LANG_GAP))
                    .children(rows)
                    .when(empty, |d| {
                        d.child(
                            div()
                                .h(px(LANG_ROW))
                                .flex()
                                .items_center()
                                .px(px(10.))
                                .text_size(px(12.))
                                .text_color(theme::c(theme::DIM()))
                                .child("No input languages found  (・・ )?"),
                        )
                    }),
            )
    }

    /// Segmented A / あ switch with a sliding thumb.
    fn ime_toggle(&mut self, hkl: isize, lang_active: bool, ime_on: bool, cx: &mut Context<Self>) -> AnyElement {
        let on = lang_active && ime_on;
        let x = self.pop(format!("ime-{hkl:x}"), if on { 1.0 } else { 0.0 });
        let live = self.glide(format!("ime-live-{hkl:x}"), if lang_active { 1.0 } else { 0.0 });
        let hover = self.hover.get(&"ime-toggle".into());
        const SEG: f32 = 38.0;
        let label = |text: &'static str, lit: f32| {
            div()
                .w(px(SEG))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .font_family("Yu Gothic UI")
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(mix(theme::ON_SURFACE_VAR(), theme::ON_PRIMARY(), lit))
                .child(text)
        };
        let lit_a = (1.0 - x).clamp(0.0, 1.0) * live;
        let lit_j = x.clamp(0.0, 1.0) * live;
        div()
            .id("ime-toggle")
            .w(px(2.0 * SEG + 6.0))
            .h(px(30.))
            .flex_none()
            .relative()
            .p(px(3.))
            .rounded(px(theme::rad(10.)))
            .bg(mix(theme::CONTAINER_HIGHEST(), theme::CONTAINER_HIGH(), 0.3 - hover * 0.3))
            .cursor_pointer()
            .on_hover(self.hoverable("ime-toggle", cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                cx.stop_propagation();
                this.shell.update(cx, |s, cx| {
                    let next = !(s.keyboard.current == hkl && s.keyboard.ime_on);
                    s.set_ime(hkl, next, cx)
                });
            }))
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3.0 + SEG * x))
                    .w(px(SEG))
                    .h(px(24.))
                    .rounded(px(theme::rad(8.)))
                    .bg(theme::ca(theme::PRIMARY(), 0.25 + 0.75 * live)),
            )
            .child(div().absolute().top(px(3.)).left(px(3.)).h(px(24.)).flex().child(label("A", lit_a)).child(label("あ", lit_j)))
            .into_any_element()
    }

    // -------------------------------------------------------------------- mood

    /// A big kaomoji that cycles on its own (click ↻ to shuffle), with a
    /// progress line until the next one.
    fn mood_card(&mut self, cx: &mut Context<Self>) -> Div {
        let age = self.age();
        let n = KAOMOJI.len();
        let slot = (age / MOOD_PERIOD) as usize;
        let local = age - slot as f32 * MOOD_PERIOD;
        let idx = (self.kao_seed + 7 + slot + self.kao_shift) % n;
        let prev = (idx + n - 1) % n;
        let since_shuffle = self.kao_changed.map(|t| t.elapsed().as_secs_f32()).unwrap_or(f32::MAX);
        let swap_t = if slot == 0 && since_shuffle == f32::MAX { 1.0 } else { (local.min(since_shuffle)) / SWAP };
        let frame_local = local.min(since_shuffle);
        let (frames, meaning) = KAOMOJI[idx];
        let progress = (local / MOOD_PERIOD).clamp(0.0, 1.0);
        let shuffle_hv = self.hover.get(&"kao-shuffle".into());
        let spin = self.pop("kao-spin", self.kao_shift as f32);
        let bob = (age * 2.2).sin() * 2.0;
        let _ = frames;

        card()
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .h(px(CARD_HEAD))
                    .flex_none()
                    .flex()
                    .items_start()
                    .justify_between()
                    .px(px(2.))
                    .child(section_title("Mood"))
                    .child(
                        div()
                            .id("kao-shuffle")
                            .size(px(26.))
                            .mt(px(-5.))
                            .rounded(px(theme::rad(8.)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(theme::ca(theme::CONTAINER_HIGH(), 0.4 + 0.6 * shuffle_hv))
                            .on_hover(self.hoverable("kao-shuffle", cx))
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                this.kao_shift += 1;
                                this.kao_changed = Some(std::time::Instant::now());
                                cx.notify();
                            }))
                            // the arrow nudges round on every shuffle
                            .child(icon(ic::RESTART, 12.0 + 1.5 * (spin - spin.round()).abs() * 2.0, theme::c(theme::ON_SURFACE_VAR()))),
                    ),
            )
            .child(
                rise(div(), self.spawn(8.0))
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(
                        div().w_full().relative().top(px(bob)).child(kao_swap(
                            kao_frame(prev, MOOD_PERIOD, MOOD_PERIOD),
                            kao_frame(idx, frame_local, MOOD_PERIOD),
                            swap_t,
                            28.0,
                            44.0,
                            theme::ON_SURFACE(),
                            true,
                        )),
                    )
                    .child(
                        div()
                            .w_full()
                            .opacity(ease_in_out(swap_t))
                            .flex()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(theme::c(theme::TERTIARY()))
                            .child(meaning),
                    ),
            )
            .child(
                // time until the next one
                rise(div(), self.spawn(9.0))
                    .h(px(3.))
                    .w_full()
                    .flex_none()
                    .rounded(px(theme::rad(2.)))
                    .bg(theme::ca(theme::OUTLINE(), 0.35))
                    .child(
                        div()
                            .h_full()
                            .w(relative(progress))
                            .rounded(px(theme::rad(2.)))
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(theme::c(theme::PRIMARY()), 0.0),
                                linear_color_stop(theme::c(theme::TERTIARY()), 1.0),
                            )),
                    ),
            )
    }
}

/// `mix` for two already-blended colors.
fn mix_h(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }.into()
}

/// `mix` returning a hex color (to feed into another `mix`).
fn mix_hex(a: u32, b: u32, t: f32) -> u32 {
    let c = Rgba::from(mix(a, b, t));
    ((c.r * 255.0).round() as u32) << 16 | ((c.g * 255.0).round() as u32) << 8 | (c.b * 255.0).round() as u32
}
