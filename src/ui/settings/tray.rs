//! The System tray card: apps' notification-area icons (left / right click go to the app).

use super::*;

impl Overlay {
    /// Apps' tray icons. Left click = the app's tray click, right click = its own menu.
    pub(super) fn tray_card(&mut self, cx: &mut Context<Self>) -> Div {
        let icons: Vec<crate::sys::tray::TrayIcon> =
            self.shell.read(cx).tray.iter().filter(|i| !i.hidden).cloned().collect();
        // header: the hovered icon's tooltip
        let tip = icons
            .iter()
            .find(|i| self.hover.get(&SharedString::from(format!("tray-{}", i.id))) > 0.5)
            .map(|i| i.tip.lines().next().unwrap_or("").to_string())
            .filter(|t| !t.is_empty());
        let empty = icons.is_empty();
        let cells: Vec<AnyElement> = icons
            .into_iter()
            .enumerate()
            .map(|(n, i)| {
                let key: SharedString = format!("tray-{}", i.id).into();
                let hv = self.hover.get(&key);
                let (id_l, id_r) = (i.id.clone(), i.id.clone());
                rise(div(), self.spawn(2.5 + n as f32 * 0.25))
                    .id(key.clone())
                    .size(px(TRAY_CELL))
                    .flex_none()
                    .rounded(px(theme::rad(12.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(theme::ca(theme::PRIMARY_CONT(), hv * 0.9))
                    .on_hover(self.hoverable(key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.read(cx).send(crate::sys::Cmd::TrayClick { id: id_l.clone(), right: false });
                        this.close(cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(move |this, _: &MouseUpEvent, _w, cx| {
                            cx.stop_propagation();
                            this.shell.read(cx).send(crate::sys::Cmd::TrayClick { id: id_r.clone(), right: true });
                        }),
                    )
                    .child(match i.icon {
                        Some(img_src) => img(img_src).size(px(20. + hv * 3.0)).into_any_element(),
                        None => icon(ic::APPS, 16.0, theme::c(theme::ON_SURFACE_VAR())).into_any_element(),
                    })
                    .into_any_element()
            })
            .collect();

        card()
            .child(card_head("System tray", tip))
            .when(empty, |d| {
                d.child(
                    div()
                        .h(px(TRAY_CELL))
                        .flex()
                        .items_center()
                        .px(px(4.))
                        .text_size(px(12.))
                        .text_color(theme::c(theme::DIM()))
                        .child("No tray icons  (￣ω￣;)"),
                )
            })
            .child(div().w(px(GRID_W)).flex().flex_wrap().gap(px(TRAY_GAP)).children(cells))
    }

    // ---------------------------------------------------------------- elements
}
