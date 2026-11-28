//! The Keyboard card: input languages and the Japanese IME's A / あ toggle.

use super::*;

impl Overlay {
    /// The keyboard input languages installed in Windows (click = switch, like
    /// Win + Space), with an A / あ toggle on the Japanese one.
    pub(super) fn keyboard_card(&mut self, cx: &mut Context<Self>) -> Div {
        let kb = self.shell.read(cx).keyboard.clone();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (n, lang) in kb.langs.iter().enumerate() {
            let hkl = lang.hkl;
            let selected = hkl == kb.current;
            // Same language with several layouts: say which layout.
            let shared = kb.langs.iter().filter(|l| l.name == lang.name).count() > 1;
            let id: SharedString = format!("kb-{hkl:x}").into();
            let hover = self.hover.get(&id);
            let sel = self.glide(format!("kb-sel-{hkl:x}"), if selected { 1.0 } else { 0.0 });
            let check = self.pop(format!("kb-chk-{hkl:x}"), if selected { 1.0 } else { 0.0 });
            let toggle = lang.ime.then(|| self.ime_toggle(hkl, selected, kb.ime_on, cx));
            let row = rise(div(), self.spawn(6.0 + n as f32 * 0.8))
                .id(id.clone())
                .h(px(LANG_ROW))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(12.))
                .pl(px(10.))
                .pr(px(8.))
                .rounded(px(theme::rad(12.)))
                .cursor_pointer()
                .bg(mixa(
                    theme::CONTAINER_HIGH(),
                    theme::PRIMARY_CONT(),
                    sel * 0.4 + hover * 0.08,
                    0.45 + 0.3 * hover + 0.25 * sel,
                ))
                .map(super::super::border_1)
                .border_color(theme::ca(theme::PRIMARY(), 0.25 * sel))
                .on_hover(self.hoverable(id, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.shell.update(cx, |s, cx| s.set_keyboard_layout(hkl, cx));
                }))
                .child(
                    div()
                        .w(px(42.))
                        .h(px(24.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(theme::rad(7.)))
                        .bg(mix(theme::CONTAINER_HIGHEST(), theme::PRIMARY(), sel))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(mix(theme::ON_SURFACE_VAR(), theme::ON_PRIMARY(), sel))
                        .child(lang.code.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .items_baseline()
                        .gap(px(8.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(div().text_size(px(13.5)).child(lang.name.clone()))
                        .when(shared && !lang.layout.is_empty(), |d| {
                            d.child(
                                div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(lang.layout.clone()),
                            )
                        }),
                )
                .children(toggle)
                .when(check > 0.02 && !lang.ime, |d| {
                    d.child(icon(ic::CHECK, (12.0 * check).max(0.1), theme::c(theme::PRIMARY())).w(px(16.)))
                });
            rows.push(row.into_any_element());
        }
        let empty = rows.is_empty();

        card().child(card_head("Keyboard language", Some("Win + Space".into()))).child(
            div().flex().flex_col().gap(px(LANG_GAP)).children(rows).when(empty, |d| {
                d.child(
                    div()
                        .h(px(LANG_ROW))
                        .flex()
                        .items_center()
                        .px(px(10.))
                        .text_size(px(12.))
                        .text_color(theme::c(theme::DIM()))
                        .child("No input languages found  (・・ )?"),
                )
            }),
        )
    }

    /// Segmented A / あ switch with a sliding thumb.
    pub(super) fn ime_toggle(
        &mut self,
        hkl: isize,
        lang_active: bool,
        ime_on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = lang_active && ime_on;
        let x = self.pop(format!("ime-{hkl:x}"), if on { 1.0 } else { 0.0 });
        let live = self.glide(format!("ime-live-{hkl:x}"), if lang_active { 1.0 } else { 0.0 });
        let hover = self.hover.get(&"ime-toggle".into());
        const SEG: f32 = 38.0;
        let label = |text: &'static str, lit: f32| {
            div()
                .w(px(SEG))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .font_family("Yu Gothic UI")
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(mix(theme::ON_SURFACE_VAR(), theme::ON_PRIMARY(), lit))
                .child(text)
        };
        let lit_a = (1.0 - x).clamp(0.0, 1.0) * live;
        let lit_j = x.clamp(0.0, 1.0) * live;
        div()
            .id("ime-toggle")
            .w(px(2.0 * SEG + 6.0))
            .h(px(30.))
            .flex_none()
            .relative()
            .p(px(3.))
            .rounded(px(theme::rad(10.)))
            .bg(mix(theme::CONTAINER_HIGHEST(), theme::CONTAINER_HIGH(), 0.3 - hover * 0.3))
            .cursor_pointer()
            .on_hover(self.hoverable("ime-toggle", cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                cx.stop_propagation();
                this.shell.update(cx, |s, cx| {
                    let next = !(s.keyboard.current == hkl && s.keyboard.ime_on);
                    s.set_ime(hkl, next, cx)
                });
            }))
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3.0 + SEG * x))
                    .w(px(SEG))
                    .h(px(24.))
                    .rounded(px(theme::rad(8.)))
                    .bg(theme::ca(theme::PRIMARY(), 0.25 + 0.75 * live)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3.))
                    .h(px(24.))
                    .flex()
                    .child(label("A", lit_a))
                    .child(label("あ", lit_j)),
            )
            .into_any_element()
    }

    // -------------------------------------------------------------------- mood
}
