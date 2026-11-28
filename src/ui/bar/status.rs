//! The right end of the bar: CPU / RAM, volume, network, settings and power.

use super::*;

impl Bar {
    /// One compact meter: label and percent on top, a full-width bar below.
    pub(super) fn meter(label: &'static str, value: f32, color: u32) -> impl IntoElement + use<> {
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_end()
                    .child(
                        div()
                            .text_size(px(9.5))
                            .line_height(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::c(theme::DIM()))
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .line_height(px(11.))
                            .text_color(theme::c(theme::ON_SURFACE_VAR()))
                            .child(format!("{:.0}%", value * 100.0)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(theme::c(theme::CONTAINER_HIGHEST()))
                    .child(div().h_full().w(relative(value.clamp(0.02, 1.0))).rounded(px(2.)).bg(theme::c(color))),
            )
    }

    pub(super) fn stats(&self, cx: &mut Context<Self>, open: bool) -> impl IntoElement + use<> {
        let hv = self.hover.get(&"stats".into());
        let t = if open { 1.0 } else { hv };
        self.chip("stats")
            .cursor_pointer()
            .on_hover(self.hoverable("stats", cx))
            .on_click(self.toggle(Popout::Performance, "stats", cx))
            // same width as the music pill
            .w(px(MEDIA_PILL_W))
            .gap(px(12.))
            .px(px(12.))
            .bg(mix(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t * 0.6))
            .child(Self::meter("CPU", self.cpu.value, theme::PRIMARY()))
            .child(Self::meter("RAM", self.mem.value, theme::SECONDARY()))
    }

    pub(super) fn status(
        &self,
        cx: &mut Context<Self>,
        volume: Option<crate::sys::stats::Volume>,
        net: crate::sys::network::Net,
        popout: Option<Popout>,
        hidden: &[TaskbarElement],
    ) -> impl IntoElement + use<> {
        let open = popout == Some(Popout::Volume);
        let network = self.network_chip(cx, net, popout == Some(Popout::Network));
        let settings = self.settings_chip(cx, popout == Some(Popout::Settings));
        let vol = volume.unwrap_or_default();
        let level = self.vol.value;
        let vglyph = if vol.muted {
            ic::VOL_MUTE
        } else if vol.level < 0.01 {
            ic::VOL_0
        } else if vol.level < 0.34 {
            ic::VOL_1
        } else if vol.level < 0.67 {
            ic::VOL_2
        } else {
            ic::VOL_3
        };
        let hv = self.hover.get(&"vol".into());
        let t = if open { 1.0 } else { hv };
        let shell_e = self.shell.clone();

        div()
            .flex()
            .items_center()
            .h(px(CHIP_H))
            .px(px(5.))
            .rounded(px(11.))
            .bg(theme::c(theme::BAR_CONTAINER()))
            .when(!hidden.contains(&TaskbarElement::Volume), |d| {
                d.child(
                    self.chip("vol")
                        .gap(px(6.))
                        .h(px(26.))
                        .px(px(6.))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.shell.read(cx).send(Cmd::QuickMenu(crate::sys::menu::Quick::Sound));
                            }),
                        )
                        .rounded(px(8.))
                        .bg(mixa(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t, t))
                        .cursor_pointer()
                        .on_hover(self.hoverable("vol", cx))
                        .on_click(self.toggle(Popout::Volume, "vol", cx))
                        .on_scroll_wheel(cx.listener(move |_this, ev: &ScrollWheelEvent, _w, cx| {
                            let dy = match ev.delta {
                                ScrollDelta::Lines(p) => p.y,
                                ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
                            };
                            shell_e.update(cx, |s, cx| {
                                let cur = s.volume.map(|v| v.level).unwrap_or(0.0);
                                let next = (((cur + dy * 0.02) * 50.0).round() / 50.0).clamp(0.0, 1.0);
                                if let Some(v) = s.volume.as_mut() {
                                    v.level = next;
                                }
                                s.send(Cmd::SetVolume(next));
                                cx.notify();
                            });
                        }))
                        .child(icon(vglyph, 14.0, theme::c(if vol.muted { theme::DIM() } else { theme::ON_SURFACE() })))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme::c(theme::ON_SURFACE_VAR()))
                                .child(format!("{:.0}", level * 100.0)),
                        ),
                )
            })
            .when(!hidden.contains(&TaskbarElement::Network), |d| d.child(network))
            .child(settings)
    }

    /// Wi-Fi bars / Ethernet glyph. Click opens the network panel.
    pub(super) fn network_chip(
        &self,
        cx: &mut Context<Self>,
        net: crate::sys::network::Net,
        open: bool,
    ) -> impl IntoElement + use<> {
        use crate::sys::network::NetKind;
        let hv = self.hover.get(&"net".into());
        let t = if open { 1.0 } else { hv };
        let color = match net.kind {
            NetKind::None => theme::DIM(),
            _ if !net.internet => theme::YELLOW(),
            _ => theme::ON_SURFACE(),
        };
        let glyph = match net.kind {
            NetKind::Ethernet => icon(ic::ETHERNET, 14.0, theme::c(color)).into_any_element(),
            NetKind::None => crate::ui::network::wifi_bars(0.0, color, 12.0).into_any_element(),
            _ => crate::ui::network::wifi_bars(net.bars as f32 / 5.0, color, 12.0).into_any_element(),
        };
        self.chip("net")
            .h(px(26.))
            .px(px(6.))
            .justify_center()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    this.shell.read(cx).send(Cmd::QuickMenu(crate::sys::menu::Quick::Network));
                }),
            )
            .rounded(px(8.))
            .bg(mixa(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t, t))
            .cursor_pointer()
            .on_hover(self.hoverable("net", cx))
            .on_click(self.toggle(Popout::Network, "net", cx))
            .child(glyph)
    }

    pub(super) fn settings_chip(&self, cx: &mut Context<Self>, open: bool) -> impl IntoElement + use<> {
        let hv = self.hover.get(&"settings".into());
        let t = if open { 1.0 } else { hv };
        self.chip("settings")
            .h(px(26.))
            .px(px(6.))
            .justify_center()
            .rounded(px(8.))
            .bg(mixa(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t, t))
            .cursor_pointer()
            .on_hover(self.hoverable("settings", cx))
            .on_click(self.toggle(Popout::Settings, "settings", cx))
            .child(icon(ic::SETTINGS, 14.0, theme::c(theme::ON_SURFACE())))
    }

    pub(super) fn power_button(&self, cx: &mut Context<Self>, open: bool) -> impl IntoElement + use<> {
        let hv = self.hover.get(&"power".into());
        let t = if open { 1.0 } else { hv };
        self.chip("power")
            .w(px(CHIP_H))
            .justify_center()
            .bg(mix(theme::BAR_CONTAINER(), theme::ERROR_CONT(), t))
            .cursor_pointer()
            .on_hover(self.hoverable("power", cx))
            .on_click(self.toggle(Popout::Power, "power", cx))
            .child(icon(ic::POWER, 14.0, mix(theme::ON_SURFACE_VAR(), theme::ERROR(), t)))
    }
}
