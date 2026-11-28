//! The month calendar shown on the dashboard (arrows switch months).

use super::*;

impl Overlay {
    pub(crate) fn calendar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let today = Local::now().date_naive();
        let mut y = today.year();
        let mut m = today.month() as i32 + self.dashboard.month_offset;
        while m < 1 {
            m += 12;
            y -= 1;
        }
        while m > 12 {
            m -= 12;
            y += 1;
        }
        let first = NaiveDate::from_ymd_opt(y, m as u32, 1).unwrap();
        let lead = first.weekday().num_days_from_monday() as i64;
        let start = first - chrono::Duration::days(lead);
        let title = first.format("%B %Y").to_string();

        let nav = |id: &'static str, glyph: &'static str, delta: i32, cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(24.))
                .rounded(px(theme::rad(8.)))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme::c(theme::CONTAINER_HIGHEST())))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.dashboard.month_offset += delta;
                    cx.notify();
                }))
                .child(icon(glyph, 10.0, theme::c(theme::ON_SURFACE_VAR())))
        };

        let days = (0..42).map(move |i| {
            let d = start + chrono::Duration::days(i);
            let in_month = d.month() as i32 == m;
            let is_today = d == today;
            div()
                .w(px(30.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::rad(9.)))
                .text_size(px(12.))
                .when(is_today, |s| {
                    s.bg(theme::c(theme::PRIMARY()))
                        .text_color(theme::c(theme::ON_PRIMARY()))
                        .font_weight(FontWeight::BOLD)
                })
                .when(!is_today, |s| {
                    s.text_color(theme::c(if in_month { theme::ON_SURFACE() } else { theme::OUTLINE() }))
                })
                .child(d.day().to_string())
        });
        let days: Vec<_> = days.collect();
        let mut weeks = Vec::new();
        let mut it = days.into_iter();
        for _ in 0..6 {
            weeks.push(div().flex().children(it.by_ref().take(7)));
        }

        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb(px(4.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().flex().gap(px(2.)).child(nav("cal-prev", ic::CHEVRON_L, -1, cx)).child(nav(
                        "cal-next",
                        ic::CHEVRON_R,
                        1,
                        cx,
                    ))),
            )
            .child(div().flex().children(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].into_iter().map(|d| {
                div()
                    .w(px(30.))
                    .flex()
                    .justify_center()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::c(theme::DIM()))
                    .child(d)
            })))
            .children(weeks)
    }

    // =================================================================== media
}
