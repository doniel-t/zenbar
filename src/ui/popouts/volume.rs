//! The volume popout: master volume and one slider per app that plays sound.

use super::*;

pub(crate) const MASTER_H: f32 = 96.0;

pub(crate) const MIXER_ROW_H: f32 = 42.0;

pub(crate) const MIXER_MAX: usize = 6;

impl Overlay {
    /// Retro master volume: a rising ramp of pixel columns (two cells wide)
    /// whose lit edge dissolves through the Bayer matrix, like the gauges.
    /// `hover` brightens the unlit cells of each column under the pointer.
    pub(super) fn pixel_ramp(level: f32, color: u32, hover: Vec<f32>) -> impl IntoElement {
        use super::super::dashboard::{PIXEL_CELL as CELL, PIXEL_DOT as DOT};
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
                            let lit = t < level + edge * (0.5 - super::super::retro::bayer(gx, r));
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
        use super::super::dashboard::{PIXEL_CELL as CELL, PIXEL_DOT as DOT};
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
                        let lit = t < level + edge * (0.5 - super::super::retro::bayer(c, r));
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
                                    .child(icon(
                                        glyph,
                                        14.0,
                                        theme::c(if vol.muted { theme::ERROR() } else { theme::PRIMARY() }),
                                    )),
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
                                    d.w(px(9.)).h(px(height + hv * 3.0)).rounded(px(theme::rad(4.))).bg(mix(
                                        theme::CONTAINER_HIGHEST(),
                                        level_color,
                                        fill.max(hv * 0.35),
                                    ))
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
                enter(div(), self.spawn_p(delay, DUR), Dir::Left, DIST)
                    .child(self.mixer_row(a, fill, cx))
                    .into_any_element()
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
                    enter(div(), self.spawn_p(0.08, DUR), Dir::Left, DIST)
                        .my(px(12.))
                        .child(super::super::dashboard::dots_h())
                } else {
                    enter(div(), self.spawn_p(0.08, DUR), Dir::Left, DIST)
                        .h(px(1.))
                        .my(px(12.))
                        .bg(theme::ca(theme::OUTLINE(), 0.6))
                })
                .child(enter(div(), self.spawn_p(0.11, DUR), Dir::Left, DIST).mb(px(6.)).child(section_title("APPS")))
                .children(rows)
            })
    }

    /// One app in the volume mixer: icon, name, segmented level, mute.
    /// `fill` (0..1) scales the drawn level for the fill-up animation on open.
    pub(super) fn mixer_row(&self, app: crate::sys::mixer::AppVolume, fill: f32, cx: &mut Context<Self>) -> AnyElement {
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
            None => {
                div().size(px(20.)).rounded(px(theme::rad(6.))).bg(theme::c(theme::PRIMARY_CONT())).into_any_element()
            }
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
                    .bg(theme::ca(
                        if muted { theme::ERROR_CONT() } else { theme::CONTAINER_HIGHEST() },
                        0.6 + 0.4 * mute_hv,
                    ))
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
                                    d.w(px(7.)).h(px(14.)).rounded(px(theme::rad(3.))).bg(mix(
                                        theme::CONTAINER_HIGHEST(),
                                        level_color,
                                        fill,
                                    ))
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
}
