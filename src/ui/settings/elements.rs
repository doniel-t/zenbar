//! The Enabled UI elements card (bar elements per screen) and the translucent / autostart switches.

use super::*;

impl Overlay {
    pub(super) fn elements_card(&mut self, monitor: usize, cx: &mut Context<Self>) -> Div {
        let (hidden, translucent, autostart) = {
            let shell = self.shell.read(cx);
            (shell.hidden_taskbar_elements(monitor), shell.is_translucent(monitor), shell.autostart)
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
            .switch_row(
                "settings-translucent",
                format!("sw-translucent-{monitor}"),
                "\u{E790}",
                "Translucent bar",
                translucent,
                10.0,
                cx,
            )
            .mt(px(TOGGLE_GAP))
            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                this.shell.update(cx, |s, cx| s.toggle_translucent(monitor, cx));
            }));
        let autostart_row = self
            .switch_row(
                "settings-autostart",
                "sw-autostart".into(),
                "\u{E7E8}",
                "Start with Windows",
                autostart,
                11.0,
                cx,
            )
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
    pub(super) fn switch_row(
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

    pub(super) fn element_tile(
        &mut self,
        monitor: usize,
        element: TaskbarElement,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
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
            .map(super::super::border_1)
            .border_color(mixa(
                theme::OUTLINE(),
                mix_hex(theme::OUTLINE(), theme::PRIMARY(), 0.25 + hover * 0.08),
                on,
                0.55 + 0.45 * on,
            ))
            .bg(mix_h(off_bg, on_bg, on))
            // Retro: no solid tiles — a faint tint when enabled, a pixel "LED"
            // in the corner, and a one-line label
            .when(theme::retro(), |d| {
                d.relative()
                    .bg(mixa(theme::CONTAINER_HIGH(), theme::PRIMARY_CONT(), on * 0.6, 0.18 * on + 0.35 * hover))
                    .child(div().absolute().top(px(7.)).right(px(7.)).size(px(6.)).bg(mix(
                        theme::OUTLINE(),
                        theme::PRIMARY(),
                        on,
                    )))
            })
            .cursor_pointer()
            .on_hover(self.hoverable(label, cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                this.shell.update(cx, |s, cx| s.toggle_taskbar_element(monitor, element, cx));
            }))
            .child(icon(
                glyph,
                21.0 + 2.0 * (bump - on).abs().min(1.0) + hover * 1.5,
                mix(theme::DIM(), mix_hex(theme::ON_SURFACE_VAR(), theme::PRIMARY(), 0.3), on),
            ))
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
}
