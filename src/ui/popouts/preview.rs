//! Hover previews: one card per window of the hovered app, with the live DWM
//! thumbnail. Cards can be dragged into another order.

use super::*;
use crate::sys::shell::Hwnd;
use std::sync::Arc;

/// What travels with the cursor while a preview card is dragged.
#[derive(Clone)]
pub(crate) struct DragCard {
    hwnd: Hwnd,
    icon: Option<Arc<RenderImage>>,
    title: SharedString,
}

impl Render for DragCard {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(220.))
            .h(px(PV_HEAD))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(theme::rad(12.)))
            .bg(theme::ca(theme::CONTAINER_HIGHEST(), 0.95))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::c(theme::ON_SURFACE()))
            .when_some(self.icon.clone(), |d, i| d.child(img(i).size(px(16.)).flex_none()))
            .child(div().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(self.title.clone()))
    }
}

impl Overlay {
    /// One card per window of the hovered app: title, close button and the
    /// area DWM draws the live thumbnail into. Click = focus, middle = close.
    pub(crate) fn preview_cards(
        &mut self,
        cards: Vec<(isize, f32, bool)>,
        sx: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let windows = self.shell.read(cx).windows.clone();
        let snaps = self.snaps.clone();
        let n = cards.len();
        div().size_full().flex().gap(px(PV_GAP * sx)).children(cards.into_iter().enumerate().map(
            |(i, (hwnd, tw, has_thumb))| {
                let info = windows.iter().find(|w| w.hwnd == hwnd).cloned();
                let (title, icon_img, app) = match &info {
                    Some(w) => (w.title.clone(), w.icon.clone(), w.app_name.clone()),
                    None => (String::new(), None, String::new()),
                };
                let card_key: SharedString = format!("pv-card-{hwnd}").into();
                let close_key: SharedString = format!("pv-close-{hwnd}").into();
                let hv = self.hover.get(&card_key);
                let close_hv = self.hover.get(&close_key);
                let drag = DragCard { hwnd, icon: icon_img.clone(), title: title.clone().into() };
                let small_icon = match &icon_img {
                    Some(src) => img(src.clone()).size(px(16.)).into_any_element(),
                    None => div().size(px(16.)).into_any_element(),
                };
                div()
                    .id(("pv-card", i))
                    .w(px((tw + PV_PAD * 2.0) * sx))
                    .h_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .rounded(px(theme::rad(14.)))
                    .bg(theme::ca(theme::CONTAINER_HIGH(), if n > 1 { hv * 0.9 } else { 0.0 }))
                    .cursor_pointer()
                    .on_hover(self.hoverable(card_key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.update(cx, |s, cx| {
                            s.send(Cmd::Focus(hwnd, false));
                            s.dismiss_preview(cx);
                        });
                    }))
                    .when(n > 1, |d| {
                        d.on_drag(drag, |d, _offset, _w, cx| cx.new(|_| d.clone())).on_drag_move::<DragCard>(
                            cx.listener(move |this, ev: &DragMoveEvent<DragCard>, _w, cx| {
                                if !ev.bounds.contains(&ev.event.position) {
                                    return;
                                }
                                let dragged = ev.drag(cx).hwnd;
                                if dragged != hwnd {
                                    this.shell.update(cx, |s, cx| s.reorder_preview(dragged, hwnd, cx));
                                }
                            }),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                            this.shell.update(cx, |s, cx| {
                                s.send(Cmd::Close(hwnd));
                                s.dismiss_preview(cx);
                            });
                        }),
                    )
                    .child(
                        div()
                            .h(px(PV_HEAD))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .pl(px(PV_PAD + 4.0))
                            .pr(px(PV_PAD - 2.0))
                            .child(small_icon)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .id(("pv-close", i))
                                    .size(px(24.))
                                    .flex_none()
                                    .rounded(px(theme::rad(8.)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(theme::ca(theme::ERROR_CONT(), close_hv))
                                    .on_hover(self.hoverable(close_key, cx))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.shell.update(cx, |s, cx| {
                                            s.send(Cmd::Close(hwnd));
                                            s.dismiss_preview(cx);
                                        });
                                    }))
                                    .child(icon(
                                        ic::CLOSE,
                                        9.0,
                                        mix(theme::ON_SURFACE_VAR(), theme::ERROR(), close_hv),
                                    )),
                            ),
                    )
                    .child(
                        // DWM draws the live thumbnail over this area.
                        div()
                            .flex_1()
                            .mx(px(PV_PAD))
                            .mb(px(PV_PAD))
                            .rounded(px(theme::rad(10.)))
                            .bg(theme::c(theme::CONTAINER()))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(6.))
                            .when(!has_thumb, |d| match snaps.get(&hwnd) {
                                // minimized: the last frame we saw, with a small badge
                                Some(snap) => d
                                    .relative()
                                    .overflow_hidden()
                                    .child(
                                        img(snap.image.clone())
                                            .size_full()
                                            .rounded(px(theme::rad(10.)))
                                            .object_fit(ObjectFit::Fill)
                                            .opacity(0.85),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .bottom(px(6.))
                                            .right(px(6.))
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .px(px(7.))
                                            .py(px(2.))
                                            .rounded(px(theme::rad(8.)))
                                            .bg(theme::ca(theme::BAR_SURFACE(), 0.85))
                                            .text_size(px(10.))
                                            .text_color(theme::c(theme::ON_SURFACE_VAR()))
                                            .child(icon("\u{E921}", 9.0, theme::c(theme::ON_SURFACE_VAR())))
                                            .child("Minimized"),
                                    ),
                                None => d
                                    .child(match &icon_img {
                                        Some(src) => img(src.clone()).size(px(36.)).into_any_element(),
                                        None => div().into_any_element(),
                                    })
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(theme::c(theme::DIM()))
                                            .child(format!("{app} · minimized")),
                                    ),
                            }),
                    )
            },
        ))
    }

    // ================================================================== volume
}
