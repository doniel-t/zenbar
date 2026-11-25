//! The clock popout: a tabbed dashboard (Dashboard / Media / Performance).

use super::overlay::Overlay;
use super::popouts::fmt_time;
use super::{icon, mix};
use crate::sys::audio;
use crate::sys::weather::WeatherKind;
use crate::theme::{self, icon as ic};
use chrono::{Local, Timelike};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub const TAB_H: f32 = 52.0;
const TABS: [(&str, &str); 3] = [("\u{E80F}", "Dashboard"), ("\u{E8D6}", "Media"), ("\u{E945}", "Performance")];

/// Popout size for each tab (the surface morphs between them).
pub fn tab_size(tab: usize) -> (f32, f32) {
    match tab {
        1 => (800.0, 340.0),
        2 => (780.0, 330.0),
        _ => (900.0, 440.0),
    }
}

fn card() -> Div {
    div().rounded(px(18.)).bg(theme::c(theme::CONTAINER))
}

// ------------------------------------------------------------------ drawing

fn circle(b: &mut PathBuilder, cx: f32, cy: f32, r: f32) {
    b.move_to(point(px(cx + r), px(cy)));
    b.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(cx - r), px(cy)));
    b.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(cx + r), px(cy)));
    b.close();
}

fn polyline(b: &mut PathBuilder, pts: &[(f32, f32)], close: bool) {
    if let Some((x, y)) = pts.first() {
        b.move_to(point(px(*x), px(*y)));
        for (x, y) in &pts[1..] {
            b.line_to(point(px(*x), px(*y)));
        }
        if close {
            b.close();
        }
    }
}

fn arc_pts(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() * r) / 3.0).ceil().max(2.0) as usize;
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

fn paint(window: &mut Window, b: PathBuilder, color: impl Into<Background>) {
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

/// Weather glyph drawn with vector paths (sun / moon / cloud / rain / snow / storm).
fn weather_icon(kind: WeatherKind, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let u = size / 100.0;
            let p = |x: f32, y: f32| (ox + x * u, oy + y * u);
            let sun = theme::c(theme::YELLOW);
            let ink = theme::c(theme::ON_SURFACE_VAR);
            let cloud_col = theme::c(theme::SECONDARY);
            let draw_cloud = |window: &mut Window, dy: f32| {
                // each shape is its own path so overlaps never cancel out
                for (x, y, r) in [(36.0, 52.0, 17.0), (56.0, 44.0, 22.0), (74.0, 56.0, 14.0)] {
                    let mut b = PathBuilder::fill();
                    let (cx, cy) = p(x, y + dy);
                    circle(&mut b, cx, cy, r * u);
                    paint(window, b, cloud_col);
                }
                let mut b = PathBuilder::fill();
                let (x0, y0) = p(36.0, 54.0 + dy);
                let (x1, y1) = p(74.0, 70.0 + dy);
                polyline(&mut b, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], true);
                paint(window, b, cloud_col);
                let mut b = PathBuilder::fill();
                let (cx, cy) = p(36.0, 53.0 + dy);
                circle(&mut b, cx, cy + 0.0, 17.0 * u);
                paint(window, b, cloud_col);
            };
            match kind {
                WeatherKind::Sun => {
                    let mut b = PathBuilder::fill();
                    let (cx, cy) = p(50.0, 50.0);
                    circle(&mut b, cx, cy, 18.0 * u);
                    paint(window, b, sun);
                    let mut r = PathBuilder::stroke(px(5.0 * u));
                    for i in 0..8 {
                        let a = i as f32 * TAU / 8.0;
                        let (x0, y0) = (cx + a.cos() * 28.0 * u, cy + a.sin() * 28.0 * u);
                        let (x1, y1) = (cx + a.cos() * 40.0 * u, cy + a.sin() * 40.0 * u);
                        polyline(&mut r, &[(x0, y0), (x1, y1)], false);
                    }
                    paint(window, r, sun);
                }
                WeatherKind::Moon => {
                    // crescent: a moon disc with a card-colored disc biting into it
                    let (cx, cy) = p(50.0, 50.0);
                    let mut b = PathBuilder::fill();
                    circle(&mut b, cx, cy, 28.0 * u);
                    paint(window, b, sun);
                    let mut b = PathBuilder::fill();
                    circle(&mut b, cx + 14.0 * u, cy - 10.0 * u, 24.0 * u);
                    paint(window, b, theme::c(theme::CONTAINER));
                }
                WeatherKind::Cloud => draw_cloud(window, 0.0),
                WeatherKind::Rain | WeatherKind::Snow | WeatherKind::Storm => {
                    draw_cloud(window, -10.0);
                    match kind {
                        WeatherKind::Rain => {
                            let mut r = PathBuilder::stroke(px(4.0 * u));
                            for x in [40.0, 54.0, 68.0] {
                                let (x0, y0) = p(x, 70.0);
                                let (x1, y1) = p(x - 5.0, 86.0);
                                polyline(&mut r, &[(x0, y0), (x1, y1)], false);
                            }
                            paint(window, r, theme::c(theme::PRIMARY));
                        }
                        WeatherKind::Snow => {
                            let mut b = PathBuilder::fill();
                            for (x, y) in [(40.0, 76.0), (54.0, 84.0), (68.0, 76.0)] {
                                let (cx, cy) = p(x, y);
                                circle(&mut b, cx, cy, 4.0 * u);
                            }
                            paint(window, b, theme::c(theme::ON_SURFACE));
                        }
                        _ => {
                            let mut b = PathBuilder::fill();
                            let pts = [p(54.0, 66.0), p(42.0, 82.0), p(52.0, 82.0), p(46.0, 96.0), p(64.0, 76.0), p(54.0, 76.0), p(60.0, 66.0)];
                            polyline(&mut b, &pts, true);
                            paint(window, b, sun);
                        }
                    }
                }
            }
            let _ = ink;
        },
    )
    .size(px(size))
}

/// An original little cat that bobs, sways and taps its paws to the music.
/// `beat` (0..1) is how much it is dancing; `t` is the animation time.
pub(crate) fn dancing_cat(size: f32, beat: f32, t: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let u = size / 100.0;
            let tempo = t * TAU * 1.9;
            let bob = beat * 6.0 * tempo.sin().abs();
            let sway = beat * 0.09 * (tempo * 0.5).sin();
            let (pcx, pcy) = (50.0, 90.0); // pivot at the bottom
            let tf = |x: f32, y: f32| -> (f32, f32) {
                let (dx, dy) = (x - pcx, y - pcy);
                let (s, c) = sway.sin_cos();
                let (rx, ry) = (dx * c - dy * s, dx * s + dy * c);
                (ox + (pcx + rx) * u, oy + (pcy + ry - bob) * u)
            };
            let ellipse = |cx: f32, cy: f32, rx: f32, ry: f32| -> Vec<(f32, f32)> {
                (0..40).map(|i| {
                    let a = i as f32 / 40.0 * TAU;
                    tf(cx + rx * a.cos(), cy + ry * a.sin())
                }).collect()
            };
            let fur = rgb(0xf3f0f7);
            let ink = rgb(0x24232c);
            let stroke = px((2.6 * u).max(1.2));

            // ears
            for (a, b, c) in [((24.0, 44.0), (30.0, 16.0), (46.0, 36.0)), ((54.0, 36.0), (70.0, 16.0), (76.0, 44.0))] {
                let pts = [tf(a.0, a.1), tf(b.0, b.1), tf(c.0, c.1)];
                let mut f = PathBuilder::fill();
                polyline(&mut f, &pts, true);
                paint(window, f, fur);
                let mut s = PathBuilder::stroke(stroke);
                polyline(&mut s, &pts, true);
                paint(window, s, ink);
                let inner = [tf(a.0 + 5.0, a.1 - 2.0), tf(b.0, b.1 + 9.0), tf(c.0 - 4.0, c.1 + 1.0)];
                let mut f = PathBuilder::fill();
                polyline(&mut f, &inner, true);
                paint(window, f, rgb(0xf2b8c6));
            }
            // body / head blob
            let body = ellipse(50.0, 63.0, 36.0, 28.0);
            let mut f = PathBuilder::fill();
            polyline(&mut f, &body, true);
            paint(window, f, fur);
            let mut s = PathBuilder::stroke(stroke);
            polyline(&mut s, &body, true);
            paint(window, s, ink);
            // eyes: dots, or happy ^ ^ on the beat
            let happy = beat > 0.25 && tempo.sin() > 0.3;
            if happy {
                let mut s = PathBuilder::stroke(stroke);
                for x in [38.0, 62.0] {
                    polyline(&mut s, &[tf(x - 4.0, 60.0), tf(x, 56.0), tf(x + 4.0, 60.0)], false);
                }
                paint(window, s, ink);
            } else {
                let mut f = PathBuilder::fill();
                for x in [38.0, 62.0] {
                    polyline(&mut f, &ellipse(x, 58.0, 3.2, 3.6), true);
                }
                paint(window, f, ink);
            }
            // blush
            let mut f = PathBuilder::fill();
            for x in [30.0, 70.0] {
                polyline(&mut f, &ellipse(x, 66.0, 5.0, 3.0), true);
            }
            paint(window, f, rgba(0xf29bb2aa));
            // mouth "ω"
            let mut s = PathBuilder::stroke(stroke);
            polyline(&mut s, &[tf(44.0, 64.0), tf(47.0, 68.0), tf(50.0, 65.0), tf(53.0, 68.0), tf(56.0, 64.0)], false);
            paint(window, s, ink);
            // paws tap alternately
            for (i, x) in [36.0f32, 64.0].iter().enumerate() {
                let phase = if i == 0 { tempo.sin() } else { -tempo.sin() };
                let lift = beat * 7.0 * phase.max(0.0);
                let paw = ellipse(*x, 88.0 - lift, 8.0, 5.5);
                let mut f = PathBuilder::fill();
                polyline(&mut f, &paw, true);
                paint(window, f, fur);
                let mut s = PathBuilder::stroke(stroke);
                polyline(&mut s, &paw, true);
                paint(window, s, ink);
            }
        },
    )
    .size(px(size))
}

/// Album art in a circle with audio bars radiating around it.
fn radial_visualizer(size: f32, cover: Option<std::sync::Arc<Image>>, playing: bool) -> impl IntoElement {
    let levels = audio::bands();
    let inner = size * 0.32;
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let cx = f32::from(bounds.origin.x) + size / 2.0;
                    let cy = f32::from(bounds.origin.y) + size / 2.0;
                    let n = 72;
                    let r0 = inner + 8.0;
                    let max_len = size / 2.0 - r0 - 2.0;
                    let mut b = PathBuilder::stroke(px(3.2));
                    for i in 0..n {
                        // mirror the spectrum so the ring is symmetric
                        let half = n / 2;
                        let k = if i < half { i } else { n - 1 - i };
                        let band = levels[(k * audio::BANDS / half).min(audio::BANDS - 1)];
                        let len = 4.0 + max_len * if playing { band } else { 0.0 };
                        let a = -FRAC_PI_2 + i as f32 / n as f32 * TAU;
                        let (c, s) = (a.cos(), a.sin());
                        polyline(&mut b, &[(cx + c * r0, cy + s * r0), (cx + c * (r0 + len), cy + s * (r0 + len))], false);
                    }
                    paint(window, b, theme::ca(theme::TERTIARY, 0.85));
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(px(size / 2.0 - inner))
                .top(px(size / 2.0 - inner))
                .size(px(inner * 2.0))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::c(theme::TERTIARY_CONT))
                .flex()
                .items_center()
                .justify_center()
                .map(|d| match cover {
                    Some(c) => d.child(img(c).size(px(inner * 2.0)).rounded_full().object_fit(ObjectFit::Cover)),
                    None => d.child(icon(ic::MUSIC, 30.0, theme::c(theme::TERTIARY))),
                }),
        )
}

/// Progress as a squiggly line that wiggles while playing.
fn squiggly_progress(width: f32, progress: f32, phase: f32, playing: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x0 = f32::from(bounds.origin.x) + 8.0;
            let mid = f32::from(bounds.origin.y) + 12.0;
            let w = width - 16.0;
            let px_ = w * progress.clamp(0.0, 1.0);
            let amp = if playing { 3.2 } else { 1.2 };
            let wave = |x: f32| mid + (x / 5.5 + phase).sin() * amp;
            let pts: Vec<(f32, f32)> = (0..=((px_ / 2.0) as usize)).map(|i| {
                let x = (i as f32 * 2.0).min(px_);
                (x0 + x, wave(x))
            }).collect();
            if pts.len() > 1 {
                let mut b = PathBuilder::stroke(px(3.5));
                polyline(&mut b, &pts, false);
                paint(window, b, theme::c(theme::TERTIARY));
            }
            if px_ < w - 4.0 {
                let mut b = PathBuilder::stroke(px(3.0));
                polyline(&mut b, &[(x0 + px_ + 7.0, mid), (x0 + w, mid)], false);
                paint(window, b, theme::c(theme::CONTAINER_HIGHEST));
            }
            let mut k = PathBuilder::fill();
            circle(&mut k, x0 + px_, wave(px_), 6.5);
            paint(window, k, theme::c(theme::TERTIARY));
        },
    )
    .w(px(width))
    .h(px(24.))
}

/// 270° ring gauge with a value in the middle.
fn gauge(size: f32, value: f32, color: u32, big: String, label: &'static str, sub: String) -> impl IntoElement {
    let v = value.clamp(0.0, 1.0);
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let cx = f32::from(bounds.origin.x) + size / 2.0;
                    let cy = f32::from(bounds.origin.y) + size / 2.0;
                    let r = size / 2.0 - 10.0;
                    let a0 = PI * 0.75;
                    let sweep = PI * 1.5;
                    let thick = (size * 0.07).max(6.0);
                    let mut bg = PathBuilder::stroke(px(thick));
                    polyline(&mut bg, &arc_pts(cx, cy, r, a0, a0 + sweep), false);
                    paint(window, bg, theme::c(theme::CONTAINER_HIGHEST));
                    if v > 0.005 {
                        let a1 = a0 + sweep * v;
                        let mut fg = PathBuilder::stroke(px(thick));
                        polyline(&mut fg, &arc_pts(cx, cy, r, a0, a1), false);
                        paint(window, fg, theme::c(color));
                        // round caps
                        let mut caps = PathBuilder::fill();
                        circle(&mut caps, cx + r * a0.cos(), cy + r * a0.sin(), thick / 2.0);
                        circle(&mut caps, cx + r * a1.cos(), cy + r * a1.sin(), thick / 2.0);
                        paint(window, caps, theme::c(color));
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(div().text_size(px(size * 0.17)).font_weight(FontWeight::BOLD).child(big))
                .child(div().text_size(px(13.)).text_color(theme::c(theme::ON_SURFACE_VAR)).child(label))
                .child(div().mt(px(4.)).text_size(px(11.5)).text_color(theme::c(theme::DIM)).child(sub)),
        )
}

// --------------------------------------------------------------------- tabs

impl Overlay {
    pub(crate) fn dashboard_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tab_ind.set(self.dash_tab as f32);
        let tab = self.dash_tab;
        let ind = self.tab_ind.value;
        let body = match tab {
            1 => self.media_tab(window, cx).into_any_element(),
            2 => self.performance_tab(cx).into_any_element(),
            _ => self.overview_tab(cx).into_any_element(),
        };
        let header = div()
            .h(px(TAB_H))
            .flex_none()
            .relative()
            .flex()
            .mx(px(14.))
            .border_b_1()
            .border_color(theme::ca(theme::OUTLINE, 0.6))
            .children(TABS.iter().enumerate().map(|(i, (glyph, label))| {
                let key: SharedString = format!("tab{i}").into();
                let hv = self.hover.get(&key);
                let sel = (1.0 - (ind - i as f32).abs()).clamp(0.0, 1.0);
                div()
                    .id(("dash-tab", i))
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(3.))
                    .rounded_t(px(12.))
                    .cursor_pointer()
                    .bg(theme::ca(theme::CONTAINER_HIGH, hv * 0.7))
                    .on_hover(self.hoverable(key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        if this.dash_tab != i {
                            this.dash_tab = i;
                            this.content.snap(0.0);
                            this.content.set(1.0);
                            cx.notify();
                        }
                    }))
                    .child(icon(glyph, 14.0, mix(theme::ON_SURFACE_VAR, theme::PRIMARY, sel)))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(mix(theme::ON_SURFACE_VAR, theme::PRIMARY, sel))
                            .child(*label),
                    )
            }))
            .child(
                // gliding underline
                div()
                    .absolute()
                    .bottom(px(-1.))
                    .left(relative((ind + 0.5) / 3.0))
                    .ml(px(-28.))
                    .w(px(56.))
                    .h(px(3.))
                    .rounded_t(px(2.))
                    .bg(theme::c(theme::PRIMARY)),
            );
        div().size_full().flex().flex_col().child(header).child(div().flex_1().min_h(px(0.)).p(px(12.)).child(body))
    }

    // ---------------------------------------------------------- overview tab

    fn overview_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (weather, stats, disk, media, cfg) = {
            let s = self.shell.read(cx);
            (s.weather.clone(), s.stats, s.disk, s.media.clone(), s.cfg.clone())
        };
        let now = Local::now();
        let uptime = std::time::Duration::from_millis(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() });
        let (hours, mins) = (uptime.as_secs() / 3600, (uptime.as_secs() / 60) % 60);
        let up = match hours {
            0 => format!("up {mins} minutes"),
            1 => format!("up 1 hour, {mins} minutes"),
            h => format!("up {h} hours, {mins} minutes"),
        };

        let weather_card = card()
            .w(px(250.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .map(|d| match &weather {
                Some(w) => d
                    .child(weather_icon(w.kind(), 64.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(30.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::c(theme::PRIMARY))
                                    .child(format!("{:.0}°C", w.temp)),
                            )
                            .child(div().text_size(px(12.5)).text_color(theme::c(theme::ON_SURFACE_VAR)).child(w.condition()))
                            .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM)).child(w.city.clone())),
                    ),
                None => d.child(div().text_size(px(12.)).text_color(theme::c(theme::DIM)).child(format!("Loading weather for {}…", cfg.weather_city))),
            });

        let info_row = |glyph: AnyElement, text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().w(px(16.)).flex().justify_center().child(glyph))
                .child(div().text_size(px(13.5)).child(text))
        };
        let win_logo = div()
            .flex()
            .flex_col()
            .gap(px(1.5))
            .child(div().flex().gap(px(1.5)).child(div().size(px(6.)).bg(theme::c(theme::PRIMARY))).child(div().size(px(6.)).bg(theme::c(theme::PRIMARY))))
            .child(div().flex().gap(px(1.5)).child(div().size(px(6.)).bg(theme::c(theme::PRIMARY))).child(div().size(px(6.)).bg(theme::c(theme::PRIMARY))))
            .into_any_element();
        let avatar = div()
            .size(px(78.))
            .flex_none()
            .rounded_full()
            .overflow_hidden()
            .bg(theme::c(theme::PRIMARY_CONT))
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match cfg.avatar_path() {
                Some(p) => d.child(img(p).size(px(78.)).rounded_full().object_fit(ObjectFit::Cover)),
                None => d.child(icon("\u{E77B}", 30.0, theme::c(theme::PRIMARY))),
            });
        let profile_card = card()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .gap(px(18.))
            .px(px(18.))
            .child(avatar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .child(info_row(win_logo, "Windows 11".into()))
                    .child(info_row(icon("\u{E77B}", 13.0, theme::c(theme::TERTIARY)).into_any_element(), cfg.user_name.clone()))
                    .child(info_row(icon("\u{E823}", 13.0, theme::c(theme::SECONDARY)).into_any_element(), up)),
            );

        let h24 = cfg.clock_24h;
        let hh = if h24 { now.format("%H").to_string() } else { now.format("%I").to_string() };
        let clock_card = card()
            .w(px(104.))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .child(div().text_size(px(34.)).font_weight(FontWeight::BOLD).text_color(theme::c(theme::PRIMARY)).child(hh))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .children((0..3).map(|i| {
                        let on = (now.second() / 20) as usize == i;
                        div().size(px(5.)).rounded_full().bg(theme::c(if on { theme::TERTIARY } else { theme::OUTLINE }))
                    })),
            )
            .child(div().text_size(px(34.)).font_weight(FontWeight::BOLD).text_color(theme::c(theme::PRIMARY)).child(now.format("%M").to_string()))
            .child(div().mt(px(6.)).text_size(px(12.)).text_color(theme::c(theme::ON_SURFACE_VAR)).child(now.format("%a, %-d").to_string()));

        let calendar_card = card().flex_1().h_full().p(px(14.)).flex().justify_center().child(self.calendar(cx));

        let bar = |value: f32, color: u32, label: &'static str| {
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .w(px(10.))
                        .rounded(px(5.))
                        .bg(theme::c(theme::CONTAINER_HIGHEST))
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(div().w_full().h(relative(value.clamp(0.03, 1.0))).rounded(px(5.)).bg(theme::c(color))),
                )
                .child(div().text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(theme::c(theme::DIM)).child(label))
        };
        let bars_card = card()
            .w(px(120.))
            .h_full()
            .flex()
            .gap(px(4.))
            .px(px(10.))
            .py(px(14.))
            .child(bar(self.gauges[0].value, theme::PRIMARY, "CPU"))
            .child(bar(self.gauges[1].value, theme::SECONDARY, "RAM"))
            .child(bar(self.gauges[2].value, theme::TERTIARY, "SSD"));
        self.gauges[0].set(stats.cpu);
        self.gauges[1].set(stats.mem);
        self.gauges[2].set(disk.fraction());

        let media_card = self.mini_media(media, cx);

        div()
            .size_full()
            .flex()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().h(px(108.)).flex_none().flex().gap(px(10.)).child(weather_card).child(profile_card))
                    .child(div().flex_1().min_h(px(0.)).flex().gap(px(10.)).child(clock_card).child(calendar_card).child(bars_card)),
            )
            .child(media_card)
    }

    fn beat(&self, playing: bool) -> f32 {
        if !playing {
            return 0.0;
        }
        let b = audio::bands();
        ((b[0] + b[1] + b[2] + b[3] + b[4]) / 5.0 * 1.4).clamp(0.15, 1.0)
    }

    fn mini_media(&self, media: Option<crate::sys::media::Media>, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.started.elapsed().as_secs_f32();
        let c = card().w(px(250.)).h_full().flex().flex_col().items_center().p(px(14.)).gap(px(4.));
        let Some(m) = media else {
            return c
                .justify_center()
                .child(dancing_cat(90.0, 0.0, t))
                .child(div().text_size(px(12.)).text_color(theme::c(theme::DIM)).child("Nothing playing"));
        };
        let beat = self.beat(m.playing);
        c.child(
            div()
                .size(px(112.))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::c(theme::TERTIARY_CONT))
                .flex_none()
                .when_some(m.cover.clone(), |d, img_| d.child(img(img_).size(px(112.)).rounded_full().object_fit(ObjectFit::Cover))),
        )
        .child(div().h(px(8.)))
        .child(
            div()
                .w_full()
                .text_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(m.title.clone()),
        )
        .when(!m.album.is_empty(), |d| {
            d.child(
                div()
                    .w_full()
                    .text_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(11.5))
                    .text_color(theme::c(theme::DIM))
                    .child(m.album.clone()),
            )
        })
        .child(
            div()
                .w_full()
                .text_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(12.5))
                .text_color(theme::c(theme::TERTIARY))
                .child(m.artist.clone()),
        )
        .child(div().mt(px(6.)).child(self.media_controls(m.playing, false, cx)))
        .child(div().flex_1())
        .child(dancing_cat(72.0, beat, t))
    }

    // ------------------------------------------------------------- media tab

    pub(crate) fn media_tab(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let media = self.shell.read(cx).media.clone();
        let t = self.started.elapsed().as_secs_f32();
        let Some(m) = media else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(24.))
                .child(dancing_cat(150.0, 0.0, t))
                .child(div().text_size(px(14.)).text_color(theme::c(theme::DIM)).child("Nothing playing"));
        };
        let beat = self.beat(m.playing);
        let pos = m.position_now();
        let progress = if m.duration > 0.0 { pos / m.duration } else { 0.0 };
        let centered = |s: String, size: f32, color: u32, bold: bool| {
            div()
                .w_full()
                .text_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(size))
                .when(bold, |d| d.font_weight(FontWeight::SEMIBOLD))
                .text_color(theme::c(color))
                .child(s)
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(18.))
            .px(px(8.))
            .child(radial_visualizer(250.0, m.cover.clone(), m.playing))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .child(centered(m.title.clone(), 17.0, theme::ON_SURFACE, true))
                    .when(!m.album.is_empty(), |d| d.child(centered(m.album.clone(), 12.5, theme::DIM, false)))
                    .child(centered(m.artist.clone(), 13.5, theme::TERTIARY, false))
                    .child(div().mt(px(10.)).child(self.media_controls(m.playing, true, cx)))
                    .child(div().mt(px(14.)).child(squiggly_progress(270.0, progress, t * 5.0, m.playing)))
                    .child(
                        div()
                            .w(px(270.))
                            .flex()
                            .justify_between()
                            .text_size(px(11.))
                            .text_color(theme::c(theme::DIM))
                            .child(fmt_time(pos))
                            .child(fmt_time(m.duration)),
                    ),
            )
            .child(dancing_cat(170.0, beat, t))
    }

    // ------------------------------------------------------- performance tab

    pub(crate) fn performance_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (stats, disk) = {
            let s = self.shell.read(cx);
            (s.stats, s.disk)
        };
        self.gauges[0].set(stats.cpu);
        self.gauges[1].set(stats.mem);
        self.gauges[2].set(disk.fraction());
        let (g0, g1, g2) = (self.gauges[0].value, self.gauges[1].value, self.gauges[2].value);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_around()
            .child(gauge(200.0, g0, theme::PRIMARY, format!("{:.0}%", g0 * 100.0), "CPU", "usage".into()))
            .child(gauge(236.0, g1, theme::SECONDARY, format!("{:.0}%", g1 * 100.0), "Memory", format!("{:.1} / {:.0} GB", stats.mem_used_gb, stats.mem_total_gb)))
            .child(gauge(200.0, g2, theme::TERTIARY, format!("{:.0}%", g2 * 100.0), "Storage", format!("{:.0} / {:.0} GB", disk.used_gb, disk.total_gb)))
    }
}
