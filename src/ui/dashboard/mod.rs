//! The clock popout: a tabbed dashboard (Dashboard / Media / Performance).

use super::overlay::Overlay;
use super::popouts::fmt_time;
use super::{Dir, enter, icon, mix};
use crate::sys::audio;
use crate::sys::weather::WeatherKind;
use crate::theme::{self, icon as ic};
use chrono::{Local, Timelike};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::{Arc, LazyLock};

mod asa;
mod media;
mod overview;
mod paint;
mod performance;

#[allow(unused_imports)]
pub(crate) use asa::*;
#[allow(unused_imports)]
pub(crate) use media::*;
#[allow(unused_imports)]
pub(crate) use overview::*;
#[allow(unused_imports)]
pub(crate) use paint::*;
#[allow(unused_imports)]
pub(crate) use performance::*;

/// The dashboard's own state, kept by each monitor's overlay.
pub(crate) struct DashboardState {
    /// The open tab (0 Dashboard, 1 Media, 2 Performance) and its sliding indicator.
    pub tab: usize,
    pub tab_indicator: crate::anim::Spring,
    /// CPU, memory and storage gauges (smooth).
    pub gauges: [crate::anim::Spring; 3],
    /// The calendar's month, relative to this month.
    pub month_offset: i32,
}

impl Default for DashboardState {
    fn default() -> Self {
        use crate::anim::{Spring, SpringCfg};
        DashboardState {
            tab: 0,
            tab_indicator: Spring::new(0.0, SpringCfg::BOUNCY),
            gauges: [Spring::new(0.0, SpringCfg::GENTLE); 3],
            month_offset: 0,
        }
    }
}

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

/// Retro section heading: a small accent square and a pixel-font label.
fn hud_label(t: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().size(px(6.)).bg(theme::c(theme::PRIMARY())))
        .child(super::popouts::section_title(t))
}

/// A horizontal rule of pixel dots.
pub(crate) fn dots_h() -> impl IntoElement + Styled {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let color = theme::ca(theme::OUTLINE(), 0.9);
            let (x0, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let mut x = 0.0;
            while x + 2.0 <= f32::from(bounds.size.width) {
                window.paint_quad(fill(Bounds::new(point(px(x0 + x), px(y)), size(px(2.), px(2.))), color));
                x += 5.0;
            }
        },
    )
    .w_full()
    .h(px(2.))
    .flex_none()
}

/// A vertical rule of pixel dots.
fn dots_v() -> impl IntoElement + Styled {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let color = theme::ca(theme::OUTLINE(), 0.9);
            let (x, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let mut y = 0.0;
            while y + 2.0 <= f32::from(bounds.size.height) {
                window.paint_quad(fill(Bounds::new(point(px(x), px(y0 + y)), size(px(2.), px(2.))), color));
                y += 5.0;
            }
        },
    )
    .w(px(2.))
    .h_full()
    .flex_none()
}

fn card() -> Div {
    super::retro_edge(div().rounded(px(theme::rad(18.))).bg(theme::c(theme::CONTAINER())))
}

// ------------------------------------------------------------------ drawing

impl Overlay {
    pub(crate) fn dashboard_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.dashboard.tab_indicator.set(self.dashboard.tab as f32);
        let tab = self.dashboard.tab;
        let ind = self.dashboard.tab_indicator.value;
        let body = match tab {
            1 => self.media_tab(window, cx).into_any_element(),
            2 => self.performance_tab(cx).into_any_element(),
            _ if theme::retro() => self.overview_retro(cx).into_any_element(),
            _ => self.overview_tab(cx).into_any_element(),
        };
        let header = div()
            .h(px(TAB_H))
            .flex_none()
            .relative()
            .flex()
            .mx(px(14.))
            .when(!theme::retro(), |d| d.border_b_1())
            .border_color(theme::ca(theme::OUTLINE(), 0.6))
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
                    .rounded_t(px(theme::rad(12.)))
                    .cursor_pointer()
                    .bg(theme::ca(theme::CONTAINER_HIGH(), hv * 0.7))
                    .on_hover(self.hoverable(key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        if this.dashboard.tab != i {
                            this.dashboard.tab = i;
                            this.content.snap(0.0);
                            this.content.set(1.0);
                            cx.notify();
                        }
                    }))
                    .child(icon(glyph, 14.0, mix(theme::ON_SURFACE_VAR(), theme::PRIMARY(), sel)))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(mix(theme::ON_SURFACE_VAR(), theme::PRIMARY(), sel))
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
                    .rounded_t(px(theme::rad(2.)))
                    .bg(theme::c(theme::PRIMARY())),
            );
        div().size_full().flex().flex_col().child(header).child(div().flex_1().min_h(px(0.)).p(px(12.)).child(body))
    }

    // ---------------------------------------------------------- overview tab
}
