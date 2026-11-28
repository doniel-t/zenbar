//! The Theme card: one tile per color theme.

use super::*;

impl Overlay {
    /// One tile per color theme, previewing it as a miniature desktop.
    pub(super) fn theme_card(&mut self, cx: &mut Context<Self>) -> Div {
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
                    super::super::retro::dither(
                        super::super::retro::Shape { w: inner_w, h: 58.0, surface_h: 58.0, r_tl: 10.0, r_tr: 10.0 },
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
                            .child(
                                div()
                                    .w(px(inner_w * (0.28 + 0.08 * hover)))
                                    .h(px(4.))
                                    .rounded(px(theme::rad(2.)))
                                    .bg(theme::c(p.primary)),
                            )
                            .child(
                                div()
                                    .w(px(inner_w * (0.2 + 0.12 * hover)))
                                    .h(px(4.))
                                    .rounded(px(theme::rad(2.)))
                                    .bg(theme::c(p.tertiary)),
                            ),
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
                    .map(super::super::border_1)
                    .border_color(mixa(
                        theme::OUTLINE(),
                        theme::PRIMARY(),
                        0.15 + 0.7 * sel,
                        0.4 + 0.3 * hover + 0.3 * sel,
                    ))
                    .bg(mixa(
                        theme::CONTAINER_HIGH(),
                        theme::PRIMARY_CONT(),
                        sel * 0.35,
                        0.35 + 0.35 * hover + 0.3 * sel,
                    ))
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
}
