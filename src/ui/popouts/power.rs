//! The power popout: lock, sleep, sign out, restart, shut down (with a confirm click) and quit.

use super::*;

impl Overlay {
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
                    .child(switch(translucent)),
            )
    }
}

/// The on/off switch of the translucent-bar row.
fn switch(enabled: bool) -> Div {
    div()
        .w(px(40.))
        .h(px(22.))
        .rounded(px(theme::rad(11.)))
        .p(px(3.))
        .bg(theme::c(if enabled { theme::PRIMARY() } else { theme::CONTAINER_HIGHEST() }))
        .flex()
        .when(enabled, |d| d.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(theme::c(if enabled {
            theme::ON_PRIMARY()
        } else {
            theme::DIM()
        })))
}
