//! The clock and the now-playing chip.

use super::*;

impl Bar {
    pub(super) fn clock(&self, cx: &mut Context<Self>, h24: bool, open: bool) -> impl IntoElement + use<> {
        let now = chrono::Local::now();
        let time = if h24 { now.format("%H:%M").to_string() } else { now.format("%-I:%M %p").to_string() };
        let date = now.format("%a, %d %b").to_string();
        let hv = self.hover.get(&"clock".into());
        let t = if open { 1.0 } else { hv };
        self.chip("clock")
            .gap(px(10.))
            .px(px(14.))
            .bg(mixa(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t, 1.0))
            .cursor_pointer()
            .on_hover(self.hoverable("clock", cx))
            .on_click(self.toggle(Popout::Dashboard, "clock", cx))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(mix(theme::ON_SURFACE(), theme::PRIMARY(), t))
                    .child(time),
            )
            .child(div().size(px(4.)).rounded(px(2.)).bg(theme::c(theme::TERTIARY())))
            .child(div().text_size(px(12.5)).text_color(theme::c(theme::ON_SURFACE_VAR())).child(date))
    }

    /// Now-playing pill: album art as the background, live audio bars on top
    /// (50% opacity) and a play/pause button. Click opens the media popout.
    pub(super) fn media_chip(
        &self,
        cx: &mut Context<Self>,
        media: Option<crate::sys::media::Media>,
        open: bool,
    ) -> Option<impl IntoElement + use<>> {
        use crate::sys::audio;
        let m = media?;
        let hv = self.hover.get(&"media".into());
        let pp_hv = self.hover.get(&"media-pp".into());
        let t = if open { 1.0 } else { hv };
        let playing = m.playing;
        let levels = audio::bands();
        let cover = m.cover.as_ref().map(|cover| cover.original.clone());

        Some(
            self.chip("media")
                .w(px(MEDIA_PILL_W))
                .overflow_hidden()
                .bg(mix(theme::BAR_CONTAINER(), theme::TERTIARY_CONT(), t))
                .cursor_pointer()
                .on_hover(self.hoverable("media", cx))
                .on_click(self.toggle(Popout::Media, "media", cx))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        let s = this.shell.read(cx);
                        if let Some(m) = &s.media {
                            s.send(Cmd::MediaMenu { playing: m.playing });
                        }
                    }),
                )
                .when_some(cover, |d, c| {
                    d.child(
                        img(c)
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .opacity(0.5 + 0.15 * t),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .bottom(px(0.))
                        .left(px(36.))
                        .right(px(8.))
                        .flex()
                        .items_end()
                        .gap(px(2.))
                        .opacity(0.5)
                        .children(levels.iter().map(|v| {
                            div().flex_1().h(relative(v.clamp(0.06, 1.0))).rounded_t(px(1.5)).bg(gpui::white())
                        })),
                )
                .child(
                    div()
                        .id("media-pp")
                        .absolute()
                        .left(px(4.))
                        .top(px(4.))
                        .size(px(24.))
                        .rounded(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::ca(0x000000, 0.35 + 0.25 * pp_hv))
                        .on_hover(self.hoverable("media-pp", cx))
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            cx.stop_propagation();
                            this.shell.update(cx, |s, cx| {
                                if let Some(m) = s.media.as_mut() {
                                    m.playing = !m.playing;
                                }
                                s.send(Cmd::Media(MediaCmd::PlayPause));
                                cx.notify();
                            });
                        }))
                        .child(icon(if playing { ic::PAUSE } else { ic::PLAY }, 11.0, gpui::white())),
                )
                .child(corner_masks(11.0)),
        )
    }
}
