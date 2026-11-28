//! Network panel (right screen corner): current connection, live download /
//! upload with a 60s history graph, and available Wi-Fi networks (3 per page).

use super::overlay::Overlay;
use super::{Dir, enter, icon, mix};
use crate::sys::Cmd;
use crate::sys::netstats::Throughput;
use crate::sys::network::NetKind;
use crate::theme::{self, icon as ic};
use gpui::prelude::FluentBuilder;
use gpui::*;

const PER_PAGE: usize = 3;
const DOWN: &str = "\u{E896}";
const UP: &str = "\u{E898}";
const SETTINGS: &str = "\u{E713}";

fn rate(bps: f64) -> String {
    let (v, unit) = if bps >= 1024.0 * 1024.0 {
        (bps / 1024.0 / 1024.0, "MB/s")
    } else if bps >= 1024.0 {
        (bps / 1024.0, "KB/s")
    } else {
        (bps, "B/s")
    };
    if v >= 100.0 { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") }
}

fn section(t: &'static str) -> Div {
    div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(theme::c(theme::DIM())).child(t)
}

/// Wi-Fi strength as four ascending bars.
pub(crate) fn wifi_bars(signal: f32, color: u32, h: f32) -> Div {
    let lit = (signal.clamp(0.0, 1.0) * 4.0).ceil() as usize;
    div().flex().items_end().gap(px(h * 0.12)).h(px(h)).children((0..4).map(move |i| {
        div().w(px(h * 0.22)).h(px(h * (0.28 + i as f32 * 0.24))).rounded(px(theme::rad(1.))).bg(theme::c(if i < lit {
            color
        } else {
            theme::OUTLINE()
        }))
    }))
}

/// Filled area graph of the last minute.
fn sparkline(values: Vec<f64>, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if values.len() < 2 {
                return;
            }
            let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let max = values.iter().cloned().fold(1024.0, f64::max); // at least 1 KB/s scale
            let n = values.len();
            let pts: Vec<(f32, f32)> = values
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    (
                        x0 + w * i as f32 / (60 - 1) as f32 + w * (60 - n) as f32 / 59.0,
                        y0 + h - h * (*v / max) as f32 * 0.92,
                    )
                })
                .collect();
            let mut fill = PathBuilder::fill();
            fill.move_to(point(px(pts[0].0), px(y0 + h)));
            for (x, y) in &pts {
                fill.line_to(point(px(*x), px(*y)));
            }
            fill.line_to(point(px(pts[n - 1].0), px(y0 + h)));
            fill.close();
            if let Ok(p) = fill.build() {
                window.paint_path(p, theme::ca(color, 0.18));
            }
            let mut line = PathBuilder::stroke(px(2.));
            line.move_to(point(px(pts[0].0), px(pts[0].1)));
            for (x, y) in &pts[1..] {
                line.line_to(point(px(*x), px(*y)));
            }
            if let Ok(p) = line.build() {
                window.paint_path(p, theme::c(color));
            }
        },
    )
    .w_full()
    .h(px(34.))
}

impl Overlay {
    pub(crate) fn network_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (net, history, wifi) = {
            let s = self.shell.read(cx);
            (s.network.clone(), s.throughput.iter().cloned().collect::<Vec<Throughput>>(), s.wifi.clone())
        };
        let now = history.last().cloned().unwrap_or_default();

        // ---- current connection
        let (kind_label, status, status_color) = match net.kind {
            NetKind::None => ("Not connected", "Offline", theme::ERROR()),
            NetKind::Ethernet => (
                "Ethernet",
                if net.internet { "Connected · Internet" } else { "Connected · No internet" },
                if net.internet { theme::GREEN() } else { theme::YELLOW() },
            ),
            NetKind::Wifi => (
                "Wi-Fi",
                if net.internet { "Connected · Internet" } else { "Connected · No internet" },
                if net.internet { theme::GREEN() } else { theme::YELLOW() },
            ),
            NetKind::Cellular => (
                "Cellular",
                if net.internet { "Connected · Internet" } else { "Connected · No internet" },
                if net.internet { theme::GREEN() } else { theme::YELLOW() },
            ),
        };
        let big_icon = match net.kind {
            NetKind::Ethernet => icon(ic::ETHERNET, 22.0, theme::c(theme::PRIMARY())).into_any_element(),
            NetKind::None => wifi_bars(0.0, theme::PRIMARY(), 20.0).into_any_element(),
            _ => wifi_bars(net.bars as f32 / 5.0, theme::PRIMARY(), 20.0).into_any_element(),
        };
        let connection = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .p(px(14.))
            .rounded(px(theme::rad(16.)))
            .bg(theme::c(theme::CONTAINER()))
            .child(
                div()
                    .size(px(46.))
                    .rounded(px(theme::rad(14.)))
                    .bg(theme::c(theme::PRIMARY_CONT()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(big_icon),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(kind_label))
                    .when(
                        !net.name.is_empty() && net.kind != NetKind::None && !net.name.eq_ignore_ascii_case(kind_label),
                        |d| {
                            d.child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(12.))
                                    .text_color(theme::c(theme::ON_SURFACE_VAR()))
                                    .child(net.name.clone()),
                            )
                        },
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().size(px(7.)).rounded_full().bg(theme::c(status_color)))
                            .child(div().text_size(px(11.5)).text_color(theme::c(theme::DIM())).child(status)),
                    ),
            );

        // ---- throughput
        let speed_row = |glyph: &'static str, label: &'static str, value: f64, color: u32, series: Vec<f64>| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icon(glyph, 12.0, theme::c(color)))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.))
                                .text_color(theme::c(theme::ON_SURFACE_VAR()))
                                .child(label),
                        )
                        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(rate(value))),
                )
                .child(sparkline(series, color))
        };
        let downs: Vec<f64> = history.iter().map(|t| t.down).collect();
        let ups: Vec<f64> = history.iter().map(|t| t.up).collect();
        let speeds = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(14.))
            .rounded(px(theme::rad(16.)))
            .bg(theme::c(theme::CONTAINER()))
            .child(speed_row(DOWN, "Download", now.down, theme::PRIMARY(), downs))
            .child(speed_row(UP, "Upload", now.up, theme::TERTIARY(), ups));

        // ---- Wi-Fi list
        let wifi_section = match wifi {
            None => div()
                .h(px(3.0 * 52.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(theme::c(theme::DIM()))
                .child("No Wi-Fi adapter")
                .into_any_element(),
            Some(list) if list.is_empty() => div()
                .h(px(3.0 * 52.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(theme::c(theme::DIM()))
                .child("Searching for networks…")
                .into_any_element(),
            Some(list) => {
                let pages = list.len().div_ceil(PER_PAGE).max(1);
                self.wifi_page = self.wifi_page.min(pages - 1);
                let page = self.wifi_page;
                let rows = list
                    .into_iter()
                    .skip(page * PER_PAGE)
                    .take(PER_PAGE)
                    .enumerate()
                    .map(|(i, n)| {
                        let key: SharedString = format!("wifi-{i}").into();
                        let hv = self.hover.get(&key);
                        let profile = n.profile.clone();
                        div()
                            .id(("wifi-row", i))
                            .h(px(48.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(12.))
                            .rounded(px(theme::rad(12.)))
                            .cursor_pointer()
                            .bg(if n.connected {
                                theme::ca(theme::PRIMARY_CONT(), 0.6 + 0.3 * hv)
                            } else {
                                theme::ca(theme::CONTAINER_HIGH(), hv)
                            })
                            .on_hover(self.hoverable(key, cx))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.shell.read(cx).send(Cmd::WifiConnect { profile: profile.clone() });
                            }))
                            .child(wifi_bars(
                                n.signal as f32 / 100.0,
                                if n.connected { theme::PRIMARY() } else { theme::ON_SURFACE() },
                                14.0,
                            ))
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
                                            .text_size(px(13.))
                                            .child(n.ssid.clone()),
                                    )
                                    .child(div().text_size(px(10.5)).text_color(theme::c(theme::DIM())).child(
                                        if n.connected {
                                            "Connected".to_string()
                                        } else if n.profile.is_some() {
                                            format!("Saved · {}%", n.signal)
                                        } else {
                                            format!("{}%", n.signal)
                                        },
                                    )),
                            )
                            .when(n.secured, |d| d.child(icon(ic::LOCK, 11.0, theme::c(theme::DIM()))))
                    })
                    .collect::<Vec<_>>();
                let nav = |id: &'static str,
                           glyph: &'static str,
                           enabled: bool,
                           delta: i32,
                           this: &Self,
                           cx: &mut Context<Self>| {
                    let hv = this.hover.get(&id.into());
                    div()
                        .id(id)
                        .size(px(26.))
                        .rounded(px(theme::rad(8.)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(enabled, |d| d.cursor_pointer().bg(theme::ca(theme::CONTAINER_HIGHEST(), hv)))
                        .on_hover(this.hoverable(id, cx))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            if enabled {
                                this.wifi_page = (this.wifi_page as i32 + delta).max(0) as usize;
                                cx.notify();
                            }
                        }))
                        .child(icon(
                            glyph,
                            10.0,
                            theme::c(if enabled { theme::ON_SURFACE() } else { theme::OUTLINE() }),
                        ))
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .mb(px(2.))
                            .child(section("WI-FI NETWORKS"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .child(nav("wifi-prev", ic::CHEVRON_L, page > 0, -1, self, cx))
                                    .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(format!(
                                        "{}/{}",
                                        page + 1,
                                        pages
                                    )))
                                    .child(nav("wifi-next", ic::CHEVRON_R, page + 1 < pages, 1, self, cx)),
                            ),
                    )
                    .child(div().h(px(3.0 * 52.0)).flex().flex_col().gap(px(4.)).children(rows))
                    .into_any_element()
            }
        };

        let settings_hv = self.hover.get(&"net-settings".into());
        // every card glides in from the right, staggered
        const DUR: f32 = 0.6;
        const DIST: f32 = 48.0;
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .child(
                enter(div(), self.spawn_p(0.02, DUR), Dir::Right, DIST).h(px(18.)).px(px(4.)).child(section("NETWORK")),
            )
            .child(enter(super::retro_edge(connection), self.spawn_p(0.08, DUR), Dir::Right, DIST))
            .child(enter(super::retro_edge(speeds), self.spawn_p(0.14, DUR), Dir::Right, DIST))
            .child(enter(div(), self.spawn_p(0.20, DUR), Dir::Right, DIST).child(wifi_section))
            .child(div().flex_1())
            .child(
                enter(div(), self.spawn_p(0.26, DUR), Dir::Right, DIST)
                    .id("net-settings")
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .rounded(px(theme::rad(12.)))
                    .cursor_pointer()
                    .bg(mix(theme::CONTAINER(), theme::CONTAINER_HIGHEST(), settings_hv))
                    .on_hover(self.hoverable("net-settings", cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        this.shell.read(cx).send(Cmd::LaunchPath("ms-settings:network".into()));
                        this.close(cx);
                    }))
                    .child(icon(SETTINGS, 12.0, theme::c(theme::ON_SURFACE_VAR())))
                    .child(div().text_size(px(12.5)).child("Network settings")),
            )
    }
}
