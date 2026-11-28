//! Right-click menus drawn in caelum's own style: they grow out of the bar
//! at the click position like every other popout.

use super::overlay::Overlay;
use super::{icon, mix};
use crate::sys::menu::MenuItem;
use crate::theme;
use gpui::prelude::FluentBuilder;
use gpui::*;

const ROW_H: f32 = 36.0;
const SEP_H: f32 = 11.0;
const HEADER_H: f32 = 26.0;
const PAD: f32 = 6.0;
const CHECK: &str = "\u{E73E}";

pub fn menu_size(items: &[MenuItem]) -> (f32, f32) {
    // (also used for the tray menus in Settings)
    let h: f32 = items
        .iter()
        .map(|i| {
            if i.separator {
                SEP_H
            } else if i.header {
                HEADER_H
            } else {
                ROW_H
            }
        })
        .sum();
    (290.0, h + PAD * 2.0)
}

/// The entries of the menu being shown (kept while it animates closed).
#[derive(Default)]
pub(crate) struct MenuView {
    pub items: Vec<MenuItem>,
    pub images: Vec<Option<std::sync::Arc<RenderImage>>>,
}

impl Overlay {
    pub(crate) fn menu_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.menu.items.clone();
        let images = self.menu.images.clone();
        let rows = self.menu_rows(
            items,
            images,
            "menu",
            |this, id, cx| this.shell.update(cx, |s, cx| s.menu_pick(id, cx)),
            cx,
        );
        div().id("context-menu-items").size_full().overflow_y_scroll().flex().flex_col().p(px(PAD)).children(rows)
    }

    /// The rows of a menu (shared by the right-click menus and tray menus):
    /// `pick` runs with the id of the entry clicked.
    pub(crate) fn menu_rows(
        &mut self,
        items: Vec<MenuItem>,
        images: Vec<Option<std::sync::Arc<RenderImage>>>,
        prefix: &'static str,
        pick: fn(&mut Overlay, u32, &mut Context<Overlay>),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let any_checkable = items.iter().any(|i| i.checked);
        items
            .into_iter()
            .enumerate()
            .map(|(i, it)| {
                if it.header {
                    return div()
                        .h(px(HEADER_H))
                        .flex_none()
                        .flex()
                        .items_end()
                        .pb(px(4.))
                        .px(px(12.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::c(theme::DIM()))
                        .child(it.label.to_uppercase())
                        .into_any_element();
                }
                let image = images.get(i).cloned().flatten();
                if it.separator {
                    return div()
                        .h(px(SEP_H))
                        .flex_none()
                        .flex()
                        .items_center()
                        .px(px(10.))
                        .child(div().h(px(1.)).w_full().bg(theme::ca(theme::OUTLINE(), 0.6)))
                        .into_any_element();
                }
                let key: SharedString = format!("{prefix}-{i}").into();
                let hv = if it.enabled { self.hover.get(&key) } else { 0.0 };
                let id = it.id;
                let fg = if !it.enabled {
                    theme::OUTLINE()
                } else if it.danger {
                    theme::ERROR()
                } else {
                    theme::ON_SURFACE()
                };
                div()
                    .id((prefix, i))
                    .h(px(ROW_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .rounded(px(10.))
                    .bg(theme::ca(if it.danger { theme::ERROR_CONT() } else { theme::PRIMARY_CONT() }, hv * 0.85))
                    .when(it.enabled, |d| {
                        d.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| pick(this, id, cx)))
                    })
                    .on_hover(self.hoverable(key, cx))
                    .child(
                        div()
                            .w(px(16.))
                            .flex()
                            .justify_center()
                            .when_some(image.clone(), |d, img_| d.child(img(img_).size(px(16.))))
                            .when(image.is_none() && !it.icon.is_empty(), |d| {
                                d.child(icon(
                                    it.icon,
                                    13.0,
                                    if !it.enabled {
                                        theme::ca(theme::OUTLINE(), 1.0)
                                    } else if it.danger {
                                        theme::ca(theme::ERROR(), 1.0)
                                    } else {
                                        theme::ca(0xffffff, 0.92)
                                    },
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(13.))
                            .text_color(mix(fg, if it.danger { theme::ERROR() } else { theme::PRIMARY() }, hv * 0.35))
                            .child(it.label.clone()),
                    )
                    .when(any_checkable, |d| {
                        d.child(
                            div()
                                .w(px(14.))
                                .flex()
                                .justify_center()
                                .when(it.checked, |d| d.child(icon(CHECK, 11.0, theme::c(theme::PRIMARY())))),
                        )
                    })
                    .into_any_element()
            })
            .collect()
    }
}
