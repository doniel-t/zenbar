//! Popout contents. Each renders at the popout's final size (see `Overlay::target_size`).

use super::overlay::{Overlay, PV_GAP, PV_HEAD, PV_PAD};
use super::{Dir, ease_out_cubic, enter, icon, mix, mixa};
use crate::sys::Cmd;
use crate::sys::media::MediaCmd;
use crate::sys::power::PowerAction;
use crate::theme::{self, icon as ic};
use chrono::{Datelike, Local, NaiveDate};
use gpui::prelude::FluentBuilder;
use gpui::*;

mod calendar;
mod power;
mod preview;
mod volume;

#[allow(unused_imports)]
pub(crate) use calendar::*;
#[allow(unused_imports)]
pub(crate) use power::*;
#[allow(unused_imports)]
pub(crate) use preview::*;
#[allow(unused_imports)]
pub(crate) use volume::*;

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

    pub(crate) fn media_controls(&self, playing: bool, big: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let btn = |id: &'static str,
                   glyph: &'static str,
                   cmd: MediaCmd,
                   primary: bool,
                   this: &Self,
                   cx: &mut Context<Self>| {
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

    // ================================================================= preview
}
