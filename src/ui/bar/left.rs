//! The left end of the bar: shell button, launcher button and workspaces.

use super::*;

impl Bar {
    /// Opens a new terminal (Windows Terminal with its default profile).
    pub(super) fn shell_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let h = self.hover.get(&"shell".into());
        // the icon pack's terminal icon (the one the dock shows for Windows Terminal)
        let pack_icon = crate::sys::iconpack::lookup("WindowsTerminal.exe", "Terminal");
        let grayscale = self.shell.read(cx).cfg.icon_grayscale;
        self.chip("shell")
            .w(px(CHIP_H))
            .justify_center()
            .bg(theme::ca(theme::PRIMARY_CONT(), h * 0.9))
            .cursor_pointer()
            .on_hover(self.hoverable("shell", cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let home = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into());
                this.shell.read(cx).send(Cmd::Terminal(home));
            }))
            .child(match pack_icon {
                Some(src) => img(src).size(px(24.)).grayscale(grayscale).into_any_element(),
                None => icon(ic::COMMAND, 14.0, mix(theme::ON_SURFACE_VAR(), theme::PRIMARY(), h)).into_any_element(),
            })
    }

    pub(super) fn launcher_button(&self, cx: &mut Context<Self>, open: bool) -> impl IntoElement + use<> {
        let h = self.hover.get(&"launcher".into());
        let t = if open { 1.0 } else { h };
        let gap = 2.5 + h * 1.5 + if open { 1.0 } else { 0.0 };
        let dot =
            move |round: f32| div().size(px(6.)).rounded(px(round)).bg(mix(theme::PRIMARY(), theme::ON_PRIMARY(), t));
        self.chip("launcher")
            .w(px(CHIP_H))
            .justify_center()
            .bg(mix(theme::PRIMARY_CONT(), theme::PRIMARY(), t * 0.9))
            .cursor_pointer()
            .on_hover(self.hoverable("launcher", cx))
            .on_click(self.toggle(Popout::Launcher, "launcher", cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(gap))
                    .child(div().flex().gap(px(gap)).child(dot(3.0)).child(dot(1.5)))
                    .child(div().flex().gap(px(gap)).child(dot(1.5)).child(dot(3.0))),
            )
    }

    pub(super) fn workspaces(
        &mut self,
        cx: &mut Context<Self>,
        count: usize,
        current: usize,
    ) -> impl IntoElement + use<> {
        for i in 0..count.max(1) {
            self.ws_width.set_from(i, 8.0, if i == current { 28.0 } else { 8.0 });
        }
        self.ws_width.retain(|i| *i < count.max(1));
        self.ws_slide.set(current as f32);
        let slide = self.ws_slide.value;
        let shell = self.shell.clone();

        self.chip("workspaces")
            .gap(px(6.))
            .px(px(12.))
            .bg(theme::c(theme::BAR_CONTAINER()))
            .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(p) => p.y * 40.0,
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                };
                this.scroll_accum += dy;
                if this.scroll_accum.abs() >= 40.0 {
                    let d = if this.scroll_accum > 0.0 { -1 } else { 1 };
                    this.scroll_accum = 0.0;
                    shell.read(cx).send(Cmd::DesktopDelta(d));
                }
            }))
            .children((0..count.max(1)).map(|i| {
                let w = self.ws_width.get(&i);
                // Color follows the sliding position so the highlight glides between dots.
                let closeness = (1.0 - (slide - i as f32).abs()).clamp(0.0, 1.0);
                let hk: SharedString = format!("ws{i}").into();
                let hv = self.hover.get(&hk);
                div()
                    .id(("ws", i))
                    .h(px(8.0 + hv * 2.0))
                    .w(px(w))
                    .rounded(px(5.))
                    .bg(mix(theme::OUTLINE(), theme::PRIMARY(), closeness.max(hv * 0.45)))
                    .cursor_pointer()
                    .on_hover(self.hoverable(&hk, cx))
                    .on_click(cx.listener(move |this, _ev: &ClickEvent, _w, cx| {
                        this.shell.read(cx).send(Cmd::SwitchDesktop(i));
                    }))
            }))
    }
}
