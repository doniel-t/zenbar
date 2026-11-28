//! The Dashboard tab: weather, clock, calendar, system load and the mini player (plus its Retro layout).

use super::*;

impl Overlay {
    pub(super) fn overview_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (weather, stats, disk, media, cfg) = {
            let s = self.shell.read(cx);
            (s.weather.clone(), s.stats, s.disk, s.media.clone(), s.cfg.clone())
        };
        let now = Local::now();
        let uptime = crate::sys::profile::uptime();
        let (hours, mins) = (uptime.as_secs() / 3600, (uptime.as_secs() / 60) % 60);
        let up = match hours {
            0 => format!("up {mins} minutes"),
            1 => format!("up 1 hour, {mins} minutes"),
            h => format!("up {h} hours, {mins} minutes"),
        };

        let weather_card =
            card().w(px(250.)).h_full().flex().items_center().justify_center().gap(px(16.)).map(|d| match &weather {
                Some(w) => d.child(weather_icon(w.kind(), 64.0)).child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_family(theme::display())
                                .text_size(px(30.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::c(theme::PRIMARY()))
                                .child(format!("{:.0}°C", w.temp)),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(theme::c(theme::ON_SURFACE_VAR()))
                                .child(w.condition()),
                        )
                        .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(w.city.clone())),
                ),
                None => d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::c(theme::DIM()))
                        .child(format!("Loading weather for {}…", cfg.weather_city)),
                ),
            });

        let info_row = |glyph: AnyElement, text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().w(px(16.)).flex().justify_center().child(glyph))
                .child(div().text_size(px(13.5)).child(text))
        };
        let win_logo = div()
            .flex()
            .flex_col()
            .gap(px(1.5))
            .child(
                div()
                    .flex()
                    .gap(px(1.5))
                    .child(div().size(px(6.)).bg(theme::c(theme::PRIMARY())))
                    .child(div().size(px(6.)).bg(theme::c(theme::PRIMARY()))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(1.5))
                    .child(div().size(px(6.)).bg(theme::c(theme::PRIMARY())))
                    .child(div().size(px(6.)).bg(theme::c(theme::PRIMARY()))),
            )
            .into_any_element();
        let avatar = div()
            .size(px(78.))
            .flex_none()
            .rounded_full()
            .overflow_hidden()
            .bg(theme::c(theme::PRIMARY_CONT()))
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match self.shell.read(cx).profile.avatar.clone() {
                Some(p) => d.child(img(p).size(px(78.)).rounded_full().object_fit(ObjectFit::Fill)),
                None => d.child(icon("\u{E77B}", 30.0, theme::c(theme::PRIMARY()))),
            });
        let profile_card = card().flex_1().h_full().flex().items_center().gap(px(18.)).px(px(18.)).child(avatar).child(
            div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .child(info_row(win_logo, "Windows 11".into()))
                .child(info_row(
                    icon("\u{E77B}", 13.0, theme::c(theme::TERTIARY())).into_any_element(),
                    cfg.user_name.clone(),
                ))
                .child(info_row(icon("\u{E823}", 13.0, theme::c(theme::SECONDARY())).into_any_element(), up)),
        );

        let h24 = cfg.clock_24h;
        let hh = if h24 { now.format("%H").to_string() } else { now.format("%I").to_string() };
        let clock_card = card()
            .w(px(104.))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .child(
                div()
                    .font_family(theme::display())
                    .text_size(px(34.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::c(theme::PRIMARY()))
                    .child(hh),
            )
            .child(div().flex().gap(px(4.)).children((0..3).map(|i| {
                let on = (now.second() / 20) as usize == i;
                div().size(px(5.)).rounded_full().bg(theme::c(if on { theme::TERTIARY() } else { theme::OUTLINE() }))
            })))
            .child(
                div()
                    .font_family(theme::display())
                    .text_size(px(34.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::c(theme::PRIMARY()))
                    .child(now.format("%M").to_string()),
            )
            .child(
                div()
                    .mt(px(6.))
                    .text_size(px(12.))
                    .text_color(theme::c(theme::ON_SURFACE_VAR()))
                    .child(now.format("%a, %-d").to_string()),
            );

        let calendar_card = card().flex_1().h_full().p(px(14.)).flex().justify_center().child(self.calendar(cx));

        let bar = |value: f32, color: u32, label: &'static str| {
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(if theme::retro() {
                    // segmented, filling from the bottom like a level meter
                    const BLOCKS: usize = 14;
                    div().flex_1().w(px(12.)).flex().flex_col().gap(px(3.)).children((0..BLOCKS).map(move |i| {
                        let t0 = (BLOCKS - 1 - i) as f32 / BLOCKS as f32;
                        let lit = ((value - t0) * BLOCKS as f32).clamp(0.0, 1.0);
                        div().flex_1().w_full().bg(mix(theme::CONTAINER_HIGHEST(), color, lit))
                    }))
                } else {
                    div()
                        .flex_1()
                        .w(px(10.))
                        .rounded(px(theme::rad(5.)))
                        .bg(theme::c(theme::CONTAINER_HIGHEST()))
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(
                            div()
                                .w_full()
                                .h(relative(value.clamp(0.03, 1.0)))
                                .rounded(px(theme::rad(5.)))
                                .bg(theme::c(color)),
                        )
                })
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::c(theme::DIM()))
                        .child(label),
                )
        };
        let bars_card = card()
            .w(px(120.))
            .h_full()
            .flex()
            .gap(px(4.))
            .px(px(10.))
            .py(px(14.))
            .child(bar(self.dashboard.gauges[0].value, theme::PRIMARY(), "CPU"))
            .child(bar(self.dashboard.gauges[1].value, theme::SECONDARY(), "RAM"))
            .child(bar(self.dashboard.gauges[2].value, theme::TERTIARY(), "SSD"));
        self.dashboard.gauges[0].set(stats.cpu);
        self.dashboard.gauges[1].set(stats.mem);
        self.dashboard.gauges[2].set(disk.fraction());

        let media_card = self.mini_media(media, cx);

        // every card glides in from its own side, staggered
        const DUR: f32 = 0.62;
        let weather_card = enter(weather_card, self.spawn_p(0.04, DUR), Dir::Left, 36.0);
        let profile_card = enter(profile_card, self.spawn_p(0.10, DUR), Dir::Top, 30.0);
        let media_card = enter(div().h_full().flex_none().child(media_card), self.spawn_p(0.16, DUR), Dir::Right, 44.0);
        let clock_card = enter(clock_card, self.spawn_p(0.20, DUR), Dir::Left, 36.0);
        let calendar_card = enter(calendar_card, self.spawn_p(0.26, DUR), Dir::Bottom, 34.0);
        let bars_card = enter(bars_card, self.spawn_p(0.32, DUR), Dir::Bottom, 34.0);

        div()
            .size_full()
            .flex()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().h(px(108.)).flex_none().flex().gap(px(10.)).child(weather_card).child(profile_card))
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .flex()
                            .gap(px(10.))
                            .child(clock_card)
                            .child(calendar_card)
                            .child(bars_card),
                    ),
            )
            .child(media_card)
    }

    /// Retro has no cards, so the overview is laid out like a HUD instead:
    /// three columns split by dotted pixel rules, each section headed by a
    /// pixel-font label.
    pub(super) fn overview_retro(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (weather, stats, disk, media, cfg, profile) = {
            let s = self.shell.read(cx);
            (s.weather.clone(), s.stats, s.disk, s.media.clone(), s.cfg.clone(), s.profile.clone())
        };
        self.dashboard.gauges[0].set(stats.cpu);
        self.dashboard.gauges[1].set(stats.mem);
        self.dashboard.gauges[2].set(disk.fraction());
        let now = Local::now();
        let uptime = crate::sys::profile::uptime();
        let (hours, mins) = (uptime.as_secs() / 3600, (uptime.as_secs() / 60) % 60);
        let t = self.started.elapsed().as_secs_f32();
        const DUR: f32 = 0.6;

        // ---- left: time, weather, system
        let hm = if cfg.clock_24h { now.format("%H:%M").to_string() } else { now.format("%I:%M").to_string() };
        let time = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(hud_label("TIME"))
            .child(
                div()
                    .font_family(theme::display())
                    .text_size(px(46.))
                    .line_height(px(50.))
                    .text_color(theme::c(theme::PRIMARY()))
                    .child(hm),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::c(theme::ON_SURFACE_VAR()))
                    .child(now.format("%a %-d %b").to_string().to_uppercase()),
            );
        let weather_el = div().flex().flex_col().gap(px(6.)).child(hud_label("WEATHER")).child(match &weather {
            Some(w) => div().flex().items_center().gap(px(12.)).child(weather_icon(w.kind(), 36.0)).child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_family(theme::display())
                            .text_size(px(22.))
                            .text_color(theme::c(theme::PRIMARY()))
                            .child(format!("{:.0}°C", w.temp)),
                    )
                    .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(format!(
                        "{} · {}",
                        w.condition(),
                        w.city
                    ))),
            ),
            None => div()
                .text_size(px(11.))
                .text_color(theme::c(theme::DIM()))
                .child(format!("Loading {}…", cfg.weather_city)),
        });
        let system = div().flex().flex_col().gap(px(6.)).child(hud_label("SYSTEM")).child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(40.))
                        .flex_none()
                        .bg(theme::c(theme::PRIMARY_CONT()))
                        .when_some(profile.avatar.clone(), |d, a| {
                            d.child(img(a).size_full().object_fit(ObjectFit::Fill))
                        }),
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(cfg.user_name.clone()))
                        .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(profile.os.clone()))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme::c(theme::DIM()))
                                .child(format!("up {hours}h {mins:02}m")),
                        ),
                ),
        );
        let left = div()
            .w(px(232.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .child(enter(time, self.spawn_p(0.04, DUR), Dir::Left, 40.0))
            .child(enter(dots_h(), self.spawn_p(0.08, DUR), Dir::Left, 40.0))
            .child(enter(weather_el, self.spawn_p(0.12, DUR), Dir::Left, 40.0))
            .child(enter(dots_h(), self.spawn_p(0.16, DUR), Dir::Left, 40.0))
            .child(enter(system, self.spawn_p(0.20, DUR), Dir::Left, 40.0));

        // ---- middle: calendar
        let middle = enter(div(), self.spawn_p(0.10, DUR), Dir::Bottom, 40.0)
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(div().w_full().child(hud_label("CALENDAR")))
            .child(self.calendar(cx));

        // ---- right: load meters, now playing
        let meter = |label: &'static str, value: f32, color: u32| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .w(px(30.))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::c(theme::DIM()))
                        .child(label),
                )
                // the same dithered pixel strip as the volume mixer's app levels
                .child(div().relative().w(px(142.)).h(px(14.)).child(Self::pixel_strip(value.clamp(0.0, 1.0), color)))
                .child(
                    div()
                        .w(px(36.))
                        .text_size(px(11.))
                        .text_color(theme::c(theme::ON_SURFACE_VAR()))
                        .child(format!("{:>3.0}%", value * 100.0)),
                )
        };
        let load = div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .child(hud_label("LOAD"))
            .child(meter("CPU", self.dashboard.gauges[0].value, theme::PRIMARY()))
            .child(meter("RAM", self.dashboard.gauges[1].value, theme::SECONDARY()))
            .child(meter("SSD", self.dashboard.gauges[2].value, theme::TERTIARY()));
        let playing = div().flex_1().min_h(px(0.)).flex().flex_col().gap(px(8.)).child(hud_label("NOW PLAYING")).child(
            match media {
                Some(m) => {
                    let beat = self.beat(m.playing);
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .gap(px(12.))
                                .child(div().size(px(64.)).flex_none().bg(theme::c(theme::TERTIARY_CONT())).when_some(
                                    m.cover.as_ref(),
                                    |d, cover| {
                                        d.child(img(cover.square.clone()).size_full().object_fit(ObjectFit::Fill))
                                    },
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .flex()
                                        .flex_col()
                                        .justify_center()
                                        .gap(px(3.))
                                        .child(
                                            div()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(m.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .text_size(px(11.5))
                                                .text_color(theme::c(theme::TERTIARY()))
                                                .child(m.artist.clone()),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_end()
                                .justify_between()
                                .child(self.media_controls(m.playing, false, cx))
                                .child(dancing_asa(68.0, beat, t)),
                        )
                }
                None => div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(dancing_asa(68.0, 0.0, t))
                    .child(div().text_size(px(11.5)).text_color(theme::c(theme::DIM())).child("Nothing playing")),
            },
        );
        let right = div()
            .w(px(250.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(enter(load, self.spawn_p(0.14, DUR), Dir::Right, 40.0))
            .child(enter(dots_h(), self.spawn_p(0.18, DUR), Dir::Right, 40.0))
            .child(enter(playing, self.spawn_p(0.22, DUR), Dir::Right, 40.0));

        div()
            .size_full()
            .flex()
            .gap(px(18.))
            .px(px(8.))
            .py(px(4.))
            .child(left)
            .child(enter(dots_v(), self.spawn_p(0.06, DUR), Dir::Bottom, 20.0))
            .child(middle)
            .child(enter(dots_v(), self.spawn_p(0.12, DUR), Dir::Bottom, 20.0))
            .child(right)
    }

    // ------------------------------------------------------------- media tab
}
