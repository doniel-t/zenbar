//! The profile header: avatar with a kaomoji bubble, greeting, name, Windows version, uptime.

use super::*;

pub(super) fn fmt_uptime(d: std::time::Duration) -> String {
    let m = d.as_secs() / 60;
    let (days, hours, mins) = (m / 1440, m / 60 % 24, m % 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

pub(super) fn greeting() -> &'static str {
    match chrono::Local::now().hour() {
        5..=10 => "Good morning",
        11..=16 => "Good afternoon",
        17..=22 => "Good evening",
        _ => "Up late again",
    }
}

/// The four-square Windows logo.
pub(super) fn win_logo(size: f32, color: u32) -> Div {
    let gap = (size / 10.0).max(1.0);
    let sq = (size - gap) / 2.0;
    let row = || {
        div()
            .flex()
            .gap(px(gap))
            .child(div().size(px(sq)).bg(theme::c(color)))
            .child(div().size(px(sq)).bg(theme::c(color)))
    };
    div().flex().flex_col().gap(px(gap)).child(row()).child(row())
}

/// Compact info row in the header: glyph tile, value and caption.
pub(super) fn stat_chip(glyph: AnyElement, value: String, caption: String) -> Div {
    div()
        .w(px(214.))
        .h(px(46.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .rounded(px(theme::rad(13.)))
        .bg(theme::ca(theme::CONTAINER_HIGH(), 0.7))
        .map(super::super::border_1)
        .map(super::super::retro_edge)
        .border_color(theme::ca(theme::OUTLINE(), 0.25))
        .child(
            div()
                .size(px(30.))
                .flex_none()
                .rounded(px(theme::rad(9.)))
                .bg(theme::ca(theme::PRIMARY_CONT(), 0.75))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph),
        )
        .child(
            div()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(value))
                .child(div().text_size(px(10.5)).text_color(theme::c(theme::DIM())).whitespace_nowrap().child(caption)),
        )
}

impl Overlay {
    pub(super) fn profile_header(&mut self, cx: &mut Context<Self>) -> Div {
        let profile = self.shell.read(cx).profile.clone();
        let age = self.age();
        let uptime = fmt_uptime(crate::sys::profile::uptime());
        let handle = match (profile.user.is_empty(), profile.host.is_empty()) {
            (false, false) => format!("{}@{}", profile.user, profile.host),
            (false, true) => profile.user.clone(),
            _ => profile.host.clone(),
        };
        let (p_avatar, p_greet, p_name, p_handle, p_os, p_up) =
            (self.spawn(1.0), self.spawn(2.0), self.spawn(3.0), self.spawn(4.5), self.spawn(4.0), self.spawn(5.0));

        // Avatar: slowly rotating gradient ring with a breathing glow.
        let glow = 0.22 + 0.12 * (age * 1.6).sin();
        let avatar = div()
            .size(px(AVATAR + 2.0 * RING))
            .flex_none()
            .rounded_full()
            .p(px(RING))
            .bg(linear_gradient(
                (age * 45.0) % 360.0,
                linear_color_stop(theme::c(theme::PRIMARY()), 0.0),
                linear_color_stop(theme::c(theme::TERTIARY()), 1.0),
            ))
            .shadow(vec![BoxShadow {
                color: theme::ca(theme::PRIMARY(), glow),
                offset: point(px(0.), px(0.)),
                blur_radius: px(22.),
                spread_radius: px(1.),
            }])
            .child(
                div()
                    .size(px(AVATAR))
                    .rounded_full()
                    .bg(theme::c(theme::PRIMARY_CONT()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|d| match profile.avatar.clone() {
                        Some(a) => d.child(img(a).size(px(AVATAR)).rounded_full().object_fit(ObjectFit::Fill)),
                        None => d.child(icon("\u{E77B}", 34.0, theme::c(theme::PRIMARY()))),
                    }),
            );

        // Kaomoji bubble: swaps every few seconds with a vertical slide.
        let n = KAOMOJI.len();
        let slot = (age / BUBBLE_PERIOD) as usize;
        let local = age - slot as f32 * BUBBLE_PERIOD;
        let idx = (self.kaomoji.seed + slot) % n;
        let prev = (idx + n - 1) % n;
        let t = if slot == 0 { 1.0 } else { local / SWAP };
        let bubble = div()
            .h(px(26.))
            .w(px(178.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(10.))
            .pr(px(6.))
            .rounded(px(theme::rad(13.)))
            .bg(theme::ca(theme::TERTIARY_CONT(), 0.55))
            .map(super::super::border_1)
            .border_color(theme::ca(theme::TERTIARY(), 0.25))
            .child(icon(ic::SPARKLE, 10.0, theme::ca(theme::TERTIARY(), 0.6 + 0.4 * (age * 3.0).sin().abs())))
            .child(div().flex_1().min_w(px(0.)).child(kao_swap(
                kao_frame(prev, BUBBLE_PERIOD, BUBBLE_PERIOD),
                kao_frame(idx, local, BUBBLE_PERIOD),
                t,
                12.5,
                24.0,
                theme::TERTIARY(),
                false,
            )));

        // twinkling sparkles scattered over the header
        let sparkles =
            [(0.40, 0.16, 11.0, 0.0), (0.53, 0.72, 8.0, 1.7), (0.47, 0.42, 6.0, 3.1), (0.60, 0.22, 7.0, 4.4)]
                .into_iter()
                .map(|(x, y, size, phase): (f32, f32, f32, f32)| {
                    let tw = ((age * 1.8 + phase).sin() * 0.5 + 0.5).powi(2);
                    div()
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .text_size(px(size * (0.8 + 0.35 * tw)))
                        .text_color(theme::ca(theme::TERTIARY(), 0.15 + 0.55 * tw))
                        .child("✦")
                });

        div()
            .h(px(HEADER_H))
            .flex_none()
            .relative()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(20.))
            .px(px(24.))
            .rounded(px(theme::rad(CARD_RADIUS + 4.0)))
            .map(super::super::border_1)
            .border_color(theme::ca(theme::OUTLINE(), 0.3))
            .bg(linear_gradient(
                100.,
                linear_color_stop(mix(theme::CONTAINER(), theme::PRIMARY_CONT(), 0.5), 0.0),
                linear_color_stop(theme::c(theme::CONTAINER()), 0.8),
            ))
            .map(super::super::retro_edge)
            .children(sparkles)
            .child(rise(div().flex_none(), p_avatar).child(avatar))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        rise(div(), p_greet)
                            .text_size(px(12.5))
                            .text_color(theme::c(theme::ON_SURFACE_VAR()))
                            .child(format!("{},", greeting())),
                    )
                    .child(
                        rise(div(), p_name)
                            .font_family(theme::display())
                            .text_size(px(27.))
                            .line_height(px(34.))
                            .font_weight(FontWeight::BOLD)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(profile.full_name.clone()),
                    )
                    .child(
                        rise(div(), p_handle)
                            .mt(px(4.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(div().text_size(px(12.)).text_color(theme::c(theme::DIM())).child(handle))
                            .child(bubble),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(rise(
                        stat_chip(
                            win_logo(13.0, theme::PRIMARY()).into_any_element(),
                            profile.os.clone(),
                            profile.version.clone(),
                        ),
                        p_os,
                    ))
                    .child(rise(
                        stat_chip(
                            icon("\u{E823}", 14.0, theme::c(theme::PRIMARY())).into_any_element(),
                            uptime,
                            "Uptime".into(),
                        ),
                        p_up,
                    ))
                    .child(rise(self.config_link(cx), p_up)),
            )
    }

    /// "Open config folder": shows zenbar's data folder (config.toml, state.toml,
    /// the log, icons) in Explorer.
    fn config_link(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        const ID: &str = "settings-config-link";
        let hv = self.hover.get(&ID.into());
        let color = mix(theme::ON_SURFACE_VAR(), theme::PRIMARY(), 0.4 + 0.6 * hv);
        div()
            .id(ID)
            .h(px(20.))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(6.))
            .px(px(4.))
            .cursor_pointer()
            .text_size(px(11.5))
            .text_color(color)
            .on_hover(self.hoverable(ID, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let dir = crate::config::dir().to_string_lossy().into_owned();
                this.shell.read(cx).send(crate::sys::Cmd::LaunchPath(dir));
            }))
            .child(icon(ic::FOLDER_OPEN, 11.0, color))
            .child("Open config folder")
    }

    // -------------------------------------------------------------------- tray
}
