//! Popout contents. Each renders at the popout's final size (see `Popout::size`).

use super::overlay::{Overlay, PV_GAP, PV_HEAD, PV_PAD};
use super::{Dir, ease_out_cubic, enter, icon, mix, mixa};
use crate::sys::media::MediaCmd;
use crate::sys::power::PowerAction;
use crate::sys::Cmd;
use crate::theme::{self, icon as ic};
use chrono::{Datelike, Local, NaiveDate};
use gpui::prelude::FluentBuilder;
use gpui::*;

pub(crate) const MASTER_H: f32 = 96.0;
pub(crate) const MIXER_ROW_H: f32 = 42.0;
pub(crate) const MIXER_MAX: usize = 6;

pub(crate) fn fmt_time(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

pub(crate) fn section_title(t: &'static str) -> Div {
    div()
        .font_family(theme::display())
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme::c(theme::DIM()))
        .child(t)
}

impl Overlay {
    // =============================================================== dashboard

    pub(crate) fn calendar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let today = Local::now().date_naive();
        let mut y = today.year();
        let mut m = today.month() as i32 + self.month_offset;
        while m < 1 {
            m += 12;
            y -= 1;
        }
        while m > 12 {
            m -= 12;
            y += 1;
        }
        let first = NaiveDate::from_ymd_opt(y, m as u32, 1).unwrap();
        let lead = first.weekday().num_days_from_monday() as i64;
        let start = first - chrono::Duration::days(lead);
        let title = first.format("%B %Y").to_string();

        let nav = |id: &'static str, glyph: &'static str, delta: i32, cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(24.))
                .rounded(px(theme::rad(8.)))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme::c(theme::CONTAINER_HIGHEST())))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.month_offset += delta;
                    cx.notify();
                }))
                .child(icon(glyph, 10.0, theme::c(theme::ON_SURFACE_VAR())))
        };

        let days = (0..42).map(move |i| {
            let d = start + chrono::Duration::days(i);
            let in_month = d.month() as i32 == m;
            let is_today = d == today;
            div()
                .w(px(30.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::rad(9.)))
                .text_size(px(12.))
                .when(is_today, |s| s.bg(theme::c(theme::PRIMARY())).text_color(theme::c(theme::ON_PRIMARY())).font_weight(FontWeight::BOLD))
                .when(!is_today, |s| s.text_color(theme::c(if in_month { theme::ON_SURFACE() } else { theme::OUTLINE() })))
                .child(d.day().to_string())
        });
        let days: Vec<_> = days.collect();
        let mut weeks = Vec::new();
        let mut it = days.into_iter();
        for _ in 0..6 {
            weeks.push(div().flex().children(it.by_ref().take(7)));
        }

        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb(px(4.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        div()
                            .flex()
                            .gap(px(2.))
                            .child(nav("cal-prev", ic::CHEVRON_L, -1, cx))
                            .child(nav("cal-next", ic::CHEVRON_R, 1, cx)),
                    ),
            )
            .child(div().flex().children(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].into_iter().map(|d| {
                div()
                    .w(px(30.))
                    .flex()
                    .justify_center()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::c(theme::DIM()))
                    .child(d)
            })))
            .children(weeks)
    }

    fn stat_row(label: &'static str, value: f32, text: String, color: u32) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.5))
                    .child(div().text_color(theme::c(theme::ON_SURFACE_VAR())).child(label))
                    .child(div().text_color(theme::c(theme::ON_SURFACE())).child(text)),
            )
            .child(
                div()
                    .h(px(8.))
                    .w_full()
                    .rounded(px(theme::rad(4.)))
                    .bg(theme::c(theme::CONTAINER_HIGHEST()))
                    .child(div().h_full().w(relative(value.clamp(0.02, 1.0))).rounded(px(theme::rad(4.))).bg(theme::c(color))),
            )
    }

    pub(crate) fn dashboard(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (stats, media, h24) = {
            let s = self.shell.read(cx);
            (s.stats, s.media.clone(), s.cfg.clock_24h)
        };
        let now = Local::now();
        let time = if h24 { now.format("%H:%M").to_string() } else { now.format("%-I:%M").to_string() };
        let secs = now.format(":%S").to_string();
        let hour = now.hour_of_day();
        let greeting = match hour {
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            18..=22 => "Good evening",
            _ => "Good night",
        };
        let uptime = std::time::Duration::from_millis(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() });
        let up = format!("up {}h {:02}m", uptime.as_secs() / 3600, (uptime.as_secs() / 60) % 60);

        let left = div()
            .w(px(220.))
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .p(px(18.))
            .rounded(px(theme::rad(18.)))
            .bg(theme::c(theme::CONTAINER()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(12.)).text_color(theme::c(theme::TERTIARY())).child(greeting))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .child(div().text_size(px(46.)).font_weight(FontWeight::BOLD).line_height(px(52.)).child(time))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .mb(px(8.))
                                    .text_color(theme::c(theme::DIM()))
                                    .child(secs),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme::c(theme::ON_SURFACE_VAR()))
                            .child(now.format("%A, %d %B").to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(Self::stat_row("CPU", stats.cpu, format!("{:.0}%", stats.cpu * 100.0), theme::PRIMARY()))
                    .child(Self::stat_row(
                        "Memory",
                        stats.mem,
                        format!("{:.1} / {:.0} GB", stats.mem_used_gb, stats.mem_total_gb),
                        theme::SECONDARY(),
                    ))
                    .when_some(stats.battery, |d, b| {
                        d.child(Self::stat_row(
                            "Battery",
                            b.percent,
                            format!("{:.0}%{}", b.percent * 100.0, if b.charging { " ⚡" } else { "" }),
                            if b.charging { theme::GREEN() } else { theme::YELLOW() },
                        ))
                    })
                    .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(up)),
            );

        let middle = div()
            .h_full()
            .p(px(16.))
            .rounded(px(theme::rad(18.)))
            .bg(theme::c(theme::CONTAINER()))
            .child(self.calendar(cx));

        let right = div()
            .flex_1()
            .h_full()
            .rounded(px(theme::rad(18.)))
            .bg(theme::c(theme::CONTAINER()))
            .overflow_hidden()
            .child(self.media_card(media, true, cx));

        div().size_full().flex().gap(px(10.)).p(px(10.)).child(left).child(middle).child(right)
    }

    // =================================================================== media

    pub(crate) fn media_controls(&self, playing: bool, big: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let btn = |id: &'static str, glyph: &'static str, cmd: MediaCmd, primary: bool, this: &Self, cx: &mut Context<Self>| {
            let hv = this.hover.get(&id.into());
            let size = if primary { if big { 40.0 } else { 36.0 } } else { 30.0 };
            div()
                .id(id)
                .size(px(size))
                .rounded(px(theme::rad(if primary { 14.0 } else { 10.0 })))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(if primary {
                    mix(theme::TERTIARY(), 0xffffff, hv * 0.15)
                } else {
                    mixa(theme::CONTAINER_HIGH(), theme::CONTAINER_HIGHEST(), hv, hv)
                })
                .on_hover(this.hoverable(id, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.shell.read(cx).send(Cmd::Media(cmd));
                    this.shell.update(cx, |s, cx| {
                        if let (MediaCmd::PlayPause, Some(m)) = (cmd, s.media.as_mut()) {
                            m.playing = !m.playing;
                            m.sampled_at = std::time::Instant::now();
                        }
                        cx.notify();
                    });
                }))
                .child(icon(
                    glyph,
                    if primary { 14.0 } else { 12.0 },
                    theme::c(if primary { theme::TERTIARY_CONT() } else { theme::ON_SURFACE() }),
                ))
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(btn("m-prev", ic::PREV, MediaCmd::Prev, false, self, cx))
            .child(btn("m-pp", if playing { ic::PAUSE } else { ic::PLAY }, MediaCmd::PlayPause, true, self, cx))
            .child(btn("m-next", ic::NEXT, MediaCmd::Next, false, self, cx))
    }

    fn media_card(&self, media: Option<crate::sys::media::Media>, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(m) = media else {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(icon(ic::MUSIC, 26.0, theme::c(theme::OUTLINE())))
                .child(div().text_size(px(12.)).text_color(theme::c(theme::DIM())).child("Nothing playing"))
                .into_any_element();
        };
        let cover_size = if compact { 72.0 } else { 126.0 };
        let cover = match &m.cover {
            Some(c) => img(c.square.clone())
                .size(px(cover_size))
                .rounded_full()
                .object_fit(ObjectFit::Fill)
                .into_any_element(),
            None => div()
                .size(px(cover_size))
                .rounded_full()
                .bg(theme::c(theme::TERTIARY_CONT()))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(ic::MUSIC, 28.0, theme::c(theme::TERTIARY())))
                .into_any_element(),
        };
        let pos = m.position_now();
        let progress = if m.duration > 0.0 { pos / m.duration } else { 0.0 };
        let info = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(if compact { 14.0 } else { 16.0 }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(m.title.clone()),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme::c(theme::TERTIARY()))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(m.artist.clone()),
            )
            .when(!compact && !m.album.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme::c(theme::DIM()))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(m.album.clone()),
                )
            });

        let progress_bar = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .text_size(px(10.5))
            .text_color(theme::c(theme::DIM()))
            .child(fmt_time(pos))
            .child(
                div()
                    .flex_1()
                    .h(px(5.))
                    .rounded(px(theme::rad(3.)))
                    .bg(theme::c(theme::CONTAINER_HIGHEST()))
                    .child(div().h_full().w(relative(progress.clamp(0.0, 1.0))).rounded(px(theme::rad(3.))).bg(theme::c(theme::TERTIARY()))),
            )
            .child(fmt_time(m.duration));

        if compact {
            div()
                .size_full()
                .flex()
                .flex_col()
                .justify_between()
                .p(px(16.))
                .child(div().flex().gap(px(14.)).child(cover).child(info))
                .child(progress_bar)
                .child(div().flex().justify_center().child(self.media_controls(m.playing, false, cx)))
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .gap(px(16.))
                .p(px(18.))
                .child(cover)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(info)
                        .child(progress_bar)
                        .child(self.media_controls(m.playing, true, cx)),
                )
                .into_any_element()
        }
    }

    pub(crate) fn media(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let media = self.shell.read(cx).media.clone();
        self.media_card(media, false, cx)
    }

    // ================================================================= preview

    /// One card per window of the hovered app: title, close button and the
    /// area DWM draws the live thumbnail into. Click = focus, middle = close.
    pub(crate) fn preview_cards(&mut self, cards: Vec<(isize, f32, bool)>, sx: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let windows = self.shell.read(cx).windows.clone();
        let snaps = self.snaps.clone();
        let n = cards.len();
        div()
            .size_full()
            .flex()
            .gap(px(PV_GAP * sx))
            .children(cards.into_iter().enumerate().map(|(i, (hwnd, tw, has_thumb))| {
                let info = windows.iter().find(|w| w.hwnd == hwnd).cloned();
                let (title, icon_img, app) = match &info {
                    Some(w) => (w.title.clone(), w.icon.clone(), w.app_name.clone()),
                    None => (String::new(), None, String::new()),
                };
                let card_key: SharedString = format!("pv-card-{hwnd}").into();
                let close_key: SharedString = format!("pv-close-{hwnd}").into();
                let hv = self.hover.get(&card_key);
                let close_hv = self.hover.get(&close_key);
                let small_icon = match &icon_img {
                    Some(src) => img(src.clone()).size(px(16.)).into_any_element(),
                    None => div().size(px(16.)).into_any_element(),
                };
                div()
                    .id(("pv-card", i))
                    .w(px((tw + PV_PAD * 2.0) * sx))
                    .h_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .rounded(px(theme::rad(14.)))
                    .bg(theme::ca(theme::CONTAINER_HIGH(), if n > 1 { hv * 0.9 } else { 0.0 }))
                    .cursor_pointer()
                    .on_hover(self.hoverable(card_key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.update(cx, |s, cx| {
                            s.send(Cmd::Focus(hwnd, false));
                            s.dismiss_preview(cx);
                        });
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                            this.shell.update(cx, |s, cx| {
                                s.send(Cmd::Close(hwnd));
                                s.dismiss_preview(cx);
                            });
                        }),
                    )
                    .child(
                        div()
                            .h(px(PV_HEAD))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .pl(px(PV_PAD + 4.0))
                            .pr(px(PV_PAD - 2.0))
                            .child(small_icon)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .id(("pv-close", i))
                                    .size(px(24.))
                                    .flex_none()
                                    .rounded(px(theme::rad(8.)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(theme::ca(theme::ERROR_CONT(), close_hv))
                                    .on_hover(self.hoverable(close_key, cx))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.shell.update(cx, |s, cx| {
                                            s.send(Cmd::Close(hwnd));
                                            s.dismiss_preview(cx);
                                        });
                                    }))
                                    .child(icon(ic::CLOSE, 9.0, mix(theme::ON_SURFACE_VAR(), theme::ERROR(), close_hv))),
                            ),
                    )
                    .child(
                        // DWM draws the live thumbnail over this area.
                        div()
                            .flex_1()
                            .mx(px(PV_PAD))
                            .mb(px(PV_PAD))
                            .rounded(px(theme::rad(10.)))
                            .bg(theme::c(theme::CONTAINER()))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(6.))
                            .when(!has_thumb, |d| match snaps.get(&hwnd) {
                                // minimized: the last frame we saw, with a small badge
                                Some(snap) => d.relative().overflow_hidden().child(
                                    img(snap.image.clone()).size_full().rounded(px(theme::rad(10.))).object_fit(ObjectFit::Fill).opacity(0.85),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(6.))
                                        .right(px(6.))
                                        .flex()
                                        .items_center()
                                        .gap(px(4.))
                                        .px(px(7.))
                                        .py(px(2.))
                                        .rounded(px(theme::rad(8.)))
                                        .bg(theme::ca(theme::BAR_SURFACE(), 0.85))
                                        .text_size(px(10.))
                                        .text_color(theme::c(theme::ON_SURFACE_VAR()))
                                        .child(icon("\u{E921}", 9.0, theme::c(theme::ON_SURFACE_VAR())))
                                        .child("Minimized"),
                                ),
                                None => d
                                    .child(match &icon_img {
                                        Some(src) => img(src.clone()).size(px(36.)).into_any_element(),
                                        None => div().into_any_element(),
                                    })
                                    .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(format!("{app} · minimized"))),
                            }),
                    )
            }))
    }

    // ================================================================== volume

    /// Retro master volume: a rising ramp of pixel columns (two cells wide)
    /// whose lit edge dissolves through the Bayer matrix, like the gauges.
    /// `hover` brightens the unlit cells of each column under the pointer.
    fn pixel_ramp(level: f32, color: u32, hover: Vec<f32>) -> impl IntoElement {
        use super::dashboard::{PIXEL_CELL as CELL, PIXEL_DOT as DOT};
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let segs = hover.len();
                let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let slot = w / segs as f32;
                let max_rows = ((h + 1.0) / CELL).floor() as i32;
                let bottom = (y0 + h).round();
                let edge = 0.1f32.min(level * 2.0).min((1.0 - level) * 2.0);
                let on = theme::ca(color, 1.0);
                for (i, hv) in hover.iter().enumerate() {
                    let rows = 2 + ((max_rows - 2) as f32 * i as f32 / (segs - 1).max(1) as f32).round() as i32;
                    let x = (x0 + i as f32 * slot + (slot - (2.0 * CELL - 1.0)) / 2.0).round();
                    let off = mix(theme::CONTAINER_HIGHEST(), color, hv * 0.35);
                    for sub in 0..2 {
                        let t = (i as f32 + (sub as f32 + 0.5) / 2.0) / segs as f32;
                        let gx = i as i32 * 2 + sub;
                        for r in 0..rows {
                            let lit = t < level + edge * (0.5 - super::retro::bayer(gx, r));
                            let o = point(px(x + sub as f32 * CELL), px(bottom - DOT - r as f32 * CELL));
                            window.paint_quad(fill(Bounds::new(o, size(px(DOT), px(DOT))), if lit { on } else { off }));
                        }
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Retro app level: a strip of pixel cells, filled from the left with a
    /// dithered leading edge.
    pub(crate) fn pixel_strip(level: f32, color: u32) -> impl IntoElement {
        use super::dashboard::{PIXEL_CELL as CELL, PIXEL_DOT as DOT};
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let cols = ((w + 1.0) / CELL).floor() as i32;
                let rows = ((h + 1.0) / CELL).floor() as i32;
                let x0 = f32::from(bounds.origin.x).round();
                let y0 = (f32::from(bounds.origin.y) + (h - (rows as f32 * CELL - 1.0)) / 2.0).round();
                let edge = 0.14f32.min(level * 2.0).min((1.0 - level) * 2.0);
                let (on, off) = (theme::ca(color, 1.0), theme::ca(theme::CONTAINER_HIGHEST(), 1.0));
                for c in 0..cols {
                    let t = (c as f32 + 0.5) / cols as f32;
                    for r in 0..rows {
                        let lit = t < level + edge * (0.5 - super::retro::bayer(c, r));
                        let o = point(px(x0 + c as f32 * CELL), px(y0 + r as f32 * CELL));
                        window.paint_quad(fill(Bounds::new(o, size(px(DOT), px(DOT))), if lit { on } else { off }));
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub(crate) fn volume(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const SEGS: usize = 25;
        let vol = self.shell.read(cx).volume.unwrap_or_default();
        self.vol_drag.set(vol.level);
        let shown = self.vol_drag.value;
        // on open the bars fill up from empty to the real level
        let master_fill = ease_out_cubic(self.spawn_p(0.12, 0.9));
        let glyph = if vol.muted { ic::VOL_MUTE } else { ic::VOL_3 };
        let mute_hv = self.hover.get(&"mute".into());
        let retro = theme::retro();
        let seg_hover: Vec<f32> = (0..SEGS).map(|i| self.hover.get(&format!("seg{i}").into())).collect();
        let level_color = if vol.muted { theme::DIM() } else { theme::PRIMARY() };

        let master = div()
            .h(px(MASTER_H))
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .p(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .id("mute")
                                    .size(px(34.))
                                    .rounded(px(theme::rad(12.)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(mix(
                                        if vol.muted { theme::ERROR_CONT() } else { theme::PRIMARY_CONT() },
                                        theme::CONTAINER_HIGHEST(),
                                        mute_hv * 0.4,
                                    ))
                                    .on_hover(self.hoverable("mute", cx))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                        this.shell.update(cx, |s, cx| {
                                            if let Some(v) = s.volume.as_mut() {
                                                v.muted = !v.muted;
                                            }
                                            s.send(Cmd::ToggleMute);
                                            cx.notify();
                                        });
                                    }))
                                    .child(icon(glyph, 14.0, theme::c(if vol.muted { theme::ERROR() } else { theme::PRIMARY() }))),
                            )
                            .child(section_title("OUTPUT VOLUME")),
                    )
                    .child(
                        div()
                            .font_family(theme::display())
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::c(if vol.muted { theme::DIM() } else { theme::ON_SURFACE() }))
                            .child(format!("{:.0}%", shown * master_fill * 100.0)),
                    ),
            )
            .child(
                div()
                    .id("vol-track")
                    .flex()
                    .items_end()
                    .justify_between()
                    .h(px(34.))
                    .when(retro, |d| d.relative().child(Self::pixel_ramp(shown * master_fill, level_color, seg_hover)))
                    .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _w, cx| {
                        let dy = match ev.delta {
                            ScrollDelta::Lines(p) => p.y,
                            ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
                        };
                        this.shell.update(cx, |s, cx| {
                            let cur = s.volume.map(|v| v.level).unwrap_or(0.0);
                            let next = (((cur + dy * 0.02) * 50.0).round() / 50.0).clamp(0.0, 1.0);
                            if let Some(v) = s.volume.as_mut() {
                                v.level = next;
                            }
                            s.send(Cmd::SetVolume(next));
                            cx.notify();
                        });
                    }))
                    .children((0..SEGS).map(|i| {
                        let level = (i + 1) as f32 / SEGS as f32;
                        let fill = ((shown * master_fill * SEGS as f32) - i as f32).clamp(0.0, 1.0);
                        let hk: SharedString = format!("seg{i}").into();
                        let hv = self.hover.get(&hk);
                        let height = 10.0 + 24.0 * (i as f32 / (SEGS - 1) as f32);
                        div()
                            .id(("seg", i))
                            .cursor_pointer()
                            .map(|d| {
                                if retro {
                                    // invisible hit area over the pixel ramp
                                    d.flex_1().h_full()
                                } else {
                                    d.w(px(9.))
                                        .h(px(height + hv * 3.0))
                                        .rounded(px(theme::rad(4.)))
                                        .bg(mix(theme::CONTAINER_HIGHEST(), level_color, fill.max(hv * 0.35)))
                                }
                            })
                            .on_hover(self.hoverable(hk, cx))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.shell.update(cx, |s, cx| {
                                    if let Some(v) = s.volume.as_mut() {
                                        v.level = level;
                                        v.muted = false;
                                    }
                                    s.send(Cmd::SetVolume(level));
                                    cx.notify();
                                });
                            }))
                    })),
            );

        let apps = self.shell.read(cx).mixer.clone();
        // everything glides in from the left, staggered
        const DUR: f32 = 0.6;
        const DIST: f32 = 44.0;
        let rows: Vec<AnyElement> = apps
            .into_iter()
            .take(MIXER_MAX)
            .enumerate()
            .map(|(n, a)| {
                let delay = 0.16 + n as f32 * 0.05;
                let fill = ease_out_cubic(self.spawn_p(delay + 0.08, 0.9));
                enter(div(), self.spawn_p(delay, DUR), Dir::Left, DIST).child(self.mixer_row(a, fill, cx)).into_any_element()
            })
            .collect();
        let has_rows = !rows.is_empty();
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(18.))
            .child(enter(div(), self.spawn_p(0.02, DUR), Dir::Left, DIST).child(master))
            .when(has_rows, |d| {
                d.child(if retro {
                    enter(div(), self.spawn_p(0.08, DUR), Dir::Left, DIST).my(px(12.)).child(super::dashboard::dots_h())
                } else {
                    enter(div(), self.spawn_p(0.08, DUR), Dir::Left, DIST).h(px(1.)).my(px(12.)).bg(theme::ca(theme::OUTLINE(), 0.6))
                })
                    .child(enter(div(), self.spawn_p(0.11, DUR), Dir::Left, DIST).mb(px(6.)).child(section_title("APPS")))
                    .children(rows)
            })
    }

    /// One app in the volume mixer: icon, name, segmented level, mute.
    /// `fill` (0..1) scales the drawn level for the fill-up animation on open.
    fn mixer_row(&self, app: crate::sys::mixer::AppVolume, fill: f32, cx: &mut Context<Self>) -> AnyElement {
        const SEGS: usize = 16;
        let pid = app.pid;
        let level = app.level * fill;
        let muted = app.muted;
        let retro = theme::retro();
        let level_color = if muted { theme::DIM() } else { theme::SECONDARY() };
        let mute_key: SharedString = format!("mx-mute-{pid}").into();
        let mute_hv = self.hover.get(&mute_key);
        let icon_el = match &app.icon {
            Some(src) => img(src.clone()).size(px(20.)).into_any_element(),
            None => div().size(px(20.)).rounded(px(theme::rad(6.))).bg(theme::c(theme::PRIMARY_CONT())).into_any_element(),
        };
        div()
            .id(("mixer-row", pid as u64))
            .h(px(MIXER_ROW_H))
            .flex()
            .items_center()
            .gap(px(10.))
            .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(p) => p.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
                };
                this.shell.update(cx, |s, cx| {
                    let mut next = None;
                    if let Some(a) = s.mixer.iter_mut().find(|a| a.pid == pid) {
                        a.level = (((a.level + dy * 0.04) * 25.0).round() / 25.0).clamp(0.0, 1.0);
                        next = Some(a.level);
                    }
                    if let Some(l) = next {
                        s.send(Cmd::SetAppVolume(pid, l));
                    }
                    cx.notify();
                });
            }))
            .child(
                div()
                    .id(("mixer-mute", pid as u64))
                    .size(px(30.))
                    .flex_none()
                    .rounded(px(theme::rad(9.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(theme::ca(if muted { theme::ERROR_CONT() } else { theme::CONTAINER_HIGHEST() }, 0.6 + 0.4 * mute_hv))
                    .on_hover(self.hoverable(mute_key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.update(cx, |s, cx| {
                            if let Some(a) = s.mixer.iter_mut().find(|a| a.pid == pid) {
                                a.muted = !a.muted;
                            }
                            s.send(Cmd::ToggleAppMute(pid));
                            cx.notify();
                        });
                    }))
                    .child(div().opacity(if muted { 0.35 } else { 1.0 }).child(icon_el)),
            )
            .child(
                div()
                    .w(px(96.))
                    .flex_none()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.5))
                    .text_color(theme::c(if app.active { theme::ON_SURFACE() } else { theme::ON_SURFACE_VAR() }))
                    .child(app.name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(if retro { 14. } else { 16. }))
                    .when(retro, |d| d.relative().child(Self::pixel_strip(level, level_color)))
                    .children((0..SEGS).map(move |i| {
                        let seg_level = (i + 1) as f32 / SEGS as f32;
                        let fill = ((level * SEGS as f32) - i as f32).clamp(0.0, 1.0);
                        div()
                            .id(SharedString::from(format!("mx-{pid}-{i}")))
                            .cursor_pointer()
                            .map(|d| {
                                if retro {
                                    // invisible hit area over the pixel strip
                                    d.flex_1().h_full()
                                } else {
                                    d.w(px(7.))
                                        .h(px(14.))
                                        .rounded(px(theme::rad(3.)))
                                        .bg(mix(theme::CONTAINER_HIGHEST(), level_color, fill))
                                }
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.shell.update(cx, |s, cx| {
                                    if let Some(a) = s.mixer.iter_mut().find(|a| a.pid == pid) {
                                        a.level = seg_level;
                                        a.muted = false;
                                    }
                                    s.send(Cmd::SetAppVolume(pid, seg_level));
                                    cx.notify();
                                });
                            }))
                    })),
            )
            .child(
                div()
                    .w(px(32.))
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(theme::c(theme::DIM()))
                    .child(format!("{:.0}%", level * 100.0)),
            )
            .into_any_element()
    }

    // =================================================================== power

    /// Side panel flush with the right screen edge: one row per action, plus
    /// the per-screen translucent bar toggle.
    pub(crate) fn power(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items: [(&'static str, &'static str, Option<PowerAction>, bool); 6] = [
            ("Lock", ic::LOCK, Some(PowerAction::Lock), false),
            ("Sleep", ic::SLEEP, Some(PowerAction::Sleep), false),
            ("Sign out", ic::SIGN_OUT, Some(PowerAction::SignOut), true),
            ("Restart", ic::RESTART, Some(PowerAction::Restart), true),
            ("Shut down", ic::POWER, Some(PowerAction::Shutdown), true),
            ("Quit bar", ic::CLOSE, None, false),
        ];
        let armed = self.armed;
        let monitor = self.shell.read(cx).popout_monitor;
        let translucent = self.shell.read(cx).is_translucent(monitor);
        let tg_hv = self.hover.get(&"pw-translucent".into());
        let knob = self.hover.get(&"pw-knob".into());
        let _ = knob;

        let rows = items.into_iter().map(|(label, glyph, action, confirm)| {
            let id: SharedString = format!("pw-{label}").into();
            let hv = self.hover.get(&id);
            let is_armed = action.is_some() && armed == action;
            let danger = confirm || action.is_none();
            div()
                .id(id.clone())
                .h(px(50.))
                .flex()
                .items_center()
                .gap(px(14.))
                .px(px(14.))
                .rounded(px(theme::rad(14.)))
                .cursor_pointer()
                .bg(if is_armed {
                    theme::c(theme::ERROR()).into()
                } else {
                    theme::ca(if danger { theme::ERROR_CONT() } else { theme::PRIMARY_CONT() }, hv * 0.9)
                })
                .on_hover(self.hoverable(id, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| match action {
                    None => cx.quit(),
                    Some(a) if confirm && this.armed != Some(a) => {
                        this.armed = Some(a);
                        cx.notify();
                    }
                    Some(a) => {
                        this.armed = None;
                        this.close(cx);
                        this.shell.read(cx).send(Cmd::Power(a));
                    }
                }))
                .child(
                    div()
                        .size(px(32.))
                        .rounded(px(theme::rad(10.)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::ca(theme::CONTAINER_HIGHEST(), if is_armed { 0.0 } else { 0.8 }))
                        .child(icon(
                            glyph,
                            15.0,
                            theme::c(if is_armed {
                                theme::ERROR_CONT()
                            } else if danger {
                                theme::ERROR()
                            } else {
                                theme::PRIMARY()
                            }),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.5))
                        .text_color(theme::c(if is_armed { theme::ERROR_CONT() } else { theme::ON_SURFACE() }))
                        .child(if is_armed { "Click again to confirm" } else { label }),
                )
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(14.))
            .child(div().h(px(26.)).px(px(4.)).child(section_title("SESSION")))
            .children(rows)
            .child(div().h(px(1.)).my(px(8.)).bg(theme::ca(theme::OUTLINE(), 0.6)))
            .child(
                div()
                    .id("pw-translucent")
                    .h(px(50.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .px(px(14.))
                    .rounded(px(theme::rad(14.)))
                    .cursor_pointer()
                    .bg(theme::ca(theme::CONTAINER_HIGH(), tg_hv * 0.9))
                    .on_hover(self.hoverable("pw-translucent", cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.update(cx, |s, cx| s.toggle_translucent(monitor, cx));
                    }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.5)).child("Translucent bar"))
                            .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child("on this screen")),
                    )
                    .child(settings_switch(translucent)),
            )
    }
}

pub(crate) fn settings_switch(enabled: bool) -> Div {
    div()
        .w(px(40.))
        .h(px(22.))
        .rounded(px(theme::rad(11.)))
        .p(px(3.))
        .bg(theme::c(if enabled { theme::PRIMARY() } else { theme::CONTAINER_HIGHEST() }))
        .flex()
        .when(enabled, |d| d.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(theme::c(if enabled { theme::ON_PRIMARY() } else { theme::DIM() })))
}

trait HourExt {
    fn hour_of_day(&self) -> u32;
}
impl HourExt for chrono::DateTime<Local> {
    fn hour_of_day(&self) -> u32 {
        use chrono::Timelike;
        self.hour()
    }
}
