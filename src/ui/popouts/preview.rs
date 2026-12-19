//! Hover previews: one card per window of the hovered app, with the live DWM
//! thumbnail. Cards can be dragged into another order.

use super::*;
use crate::sys::shell::Hwnd;

/// A preview card being dragged. Nothing travels with the cursor: the card
/// itself is highlighted and the others slide out of its way.
#[derive(Clone)]
pub(crate) struct DragCard {
    hwnd: Hwnd,
}

impl Render for DragCard {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Left edge of each card in the row (unscaled), from the cards' widths.
pub(crate) fn card_slots(cards: &[(isize, f32, bool)]) -> Vec<f32> {
    let mut x = 0.0;
    cards
        .iter()
        .map(|(_, tw, _)| {
            let at = x;
            x += tw + PV_PAD * 2.0 + PV_GAP;
            at
        })
        .collect()
}

/// The preview's cards cascade in: each starts a little after the one
/// before it (s), takes `CARD_IN` s, and rises `CARD_RISE` px as it fades in.
const CARD_STAGGER: f32 = 0.045;
const CARD_IN: f32 = 0.26;
const CARD_RISE: f32 = 12.0;

/// The card whose slot (by the final layout, not the sliding one) holds `x`.
fn slot_at(cards: &[(isize, f32, bool)], x: f32) -> Option<isize> {
    let slots = card_slots(cards);
    cards.iter().zip(slots).rev().find(|(_, left)| x >= *left).map(|((h, _, _), _)| *h)
}

impl Overlay {
    /// Where each card is drawn right now (unscaled): its slot, reached with
    /// a slide when the order changes. New cards start in place.
    pub(crate) fn card_offsets(&mut self, cards: &[(isize, f32, bool)]) -> Vec<f32> {
        self.card_x.retain(|h| cards.iter().any(|(c, _, _)| c == h));
        cards
            .iter()
            .zip(card_slots(cards))
            .map(|((h, _, _), slot)| {
                self.card_x.set_from(*h, slot, slot);
                self.card_x.get(h)
            })
            .collect()
    }

    /// How far card `i` is into its entrance: (opacity 0..1, px still below
    /// its place).
    pub(crate) fn card_reveal(&self, i: usize) -> (f32, f32) {
        let t = self.cards_at.elapsed().as_secs_f32() - 0.03 - CARD_STAGGER * i as f32;
        let p = (t / CARD_IN).clamp(0.0, 1.0);
        (ease_out_cubic(p), CARD_RISE * (1.0 - ease_out_cubic(p)))
    }

    /// The card being dragged, if any.
    pub(crate) fn dragged_card(&self) -> Option<isize> {
        self.drag_card.get()
    }

    /// One card per window of the hovered app: title, close button and the
    /// area DWM draws the live thumbnail into. Click = focus, middle = close,
    /// drag = reorder.
    pub(crate) fn preview_cards(&mut self, cards: Vec<(isize, f32, bool)>, cx: &mut Context<Self>) -> impl IntoElement {
        let windows = self.shell.read(cx).windows.clone();
        let snaps = self.snaps.clone();
        let n = cards.len();
        let offsets = self.card_offsets(&cards);
        let dragged = self.dragged_card();
        let layout = cards.clone();
        div()
            .id("pv-row")
            .relative()
            .size_full()
            // the slot under the cursor comes from the final layout, so cards
            // sliding past it never swap back and forth
            .on_drag_move::<DragCard>(cx.listener(move |this, ev: &DragMoveEvent<DragCard>, _w, cx| {
                if !ev.bounds.contains(&ev.event.position) {
                    return;
                }
                let x = f32::from(ev.event.position.x - ev.bounds.origin.x);
                let moving = ev.drag(cx).hwnd;
                if let Some(target) = slot_at(&layout, x)
                    && target != moving
                {
                    this.shell.update(cx, |s, cx| s.reorder_preview(moving, target, cx));
                }
            }))
            .children(cards.into_iter().zip(offsets).enumerate().map(|(i, ((hwnd, tw, has_thumb), offset))| {
                let info = windows.iter().find(|w| w.hwnd == hwnd).cloned();
                let (title, icon_img, app) = match &info {
                    Some(w) => (w.title.clone(), w.icon.clone(), w.app_name.clone()),
                    None => (String::new(), None, String::new()),
                };
                let card_key: SharedString = format!("pv-card-{hwnd}").into();
                let close_key: SharedString = format!("pv-close-{hwnd}").into();
                let hv = self.hover.get(&card_key);
                let close_hv = self.hover.get(&close_key);
                let drag_card = self.drag_card.clone();
                let lifted = dragged == Some(hwnd);
                let faded = dragged.is_some() && !lifted;
                let (reveal, rise) = self.card_reveal(i);
                let small_icon = match &icon_img {
                    Some(src) => img(src.clone()).size(px(16.)).into_any_element(),
                    None => div().size(px(16.)).into_any_element(),
                };
                div()
                    .id(SharedString::from(format!("pv-card-{hwnd}")))
                    .absolute()
                    .top(px(rise))
                    .bottom(px(-rise))
                    .left(px(offset))
                    .w(px(tw + PV_PAD * 2.0))
                    .flex()
                    .flex_col()
                    .rounded(px(theme::rad(14.)))
                    .border_2()
                    .border_color(theme::ca(theme::PRIMARY(), if lifted { 1.0 } else { 0.0 }))
                    .opacity(reveal * if faded { 0.6 } else { 1.0 })
                    .bg(theme::ca(
                        if lifted { theme::CONTAINER_HIGHEST() } else { theme::CONTAINER_HIGH() },
                        if lifted {
                            1.0
                        } else if n > 1 {
                            hv * 0.9
                        } else {
                            0.0
                        },
                    ))
                    .cursor_pointer()
                    .on_hover(self.hoverable(card_key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.update(cx, |s, cx| {
                            s.send(Cmd::Focus(hwnd, false));
                            s.dismiss_preview(cx);
                        });
                    }))
                    .when(n > 1, |d| {
                        d.on_drag(DragCard { hwnd }, move |d, _offset, _w, cx| {
                            drag_card.set(Some(d.hwnd));
                            cx.new(|_| d.clone())
                        })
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
                                    .id(SharedString::from(format!("pv-close-{hwnd}")))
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
            }))
    }

    // ================================================================== volume
}

#[cfg(test)]
mod tests {
    use super::{PV_GAP, PV_PAD, card_slots, slot_at};

    #[test]
    fn slots_follow_the_card_widths() {
        let cards = [(1, 100.0, true), (2, 200.0, true), (3, 50.0, false)];
        let step = PV_PAD * 2.0 + PV_GAP;
        assert_eq!(card_slots(&cards), [0.0, 100.0 + step, 300.0 + step * 2.0]);
        assert_eq!(slot_at(&cards, 10.0), Some(1));
        assert_eq!(slot_at(&cards, 100.0 + step + 1.0), Some(2));
        assert_eq!(slot_at(&cards, 10_000.0), Some(3), "past the end: the last card");
        assert_eq!(slot_at(&cards, -5.0), None);
    }
}
