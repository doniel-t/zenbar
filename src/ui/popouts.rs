//! Popout contents. Each renders at the popout's final size (see `Popout::size`).

use super::overlay::{Overlay, PV_GAP, PV_HEAD, PV_PAD};
use super::{icon, mix, mixa};
use crate::sys::apps::{self, AppEntry};
use crate::sys::media::MediaCmd;
use crate::sys::power::PowerAction;
use crate::sys::Cmd;
use crate::theme::{self, icon as ic};
use chrono::{Datelike, Local, NaiveDate};
use gpui::prelude::FluentBuilder;
use gpui::*;

const ROW_H: f32 = 52.0;
pub(crate) const MASTER_H: f32 = 96.0;
pub(crate) const MIXER_ROW_H: f32 = 42.0;
pub(crate) const MIXER_MAX: usize = 6;
const ROWS: usize = 8;
pub(crate) const TRAY_COLS: usize = 6;
pub(crate) const TRAY_CELL: f32 = 40.0;
pub(crate) const TRAY_GAP: f32 = 4.0;
pub(crate) const TRAY_PAD: f32 = 12.0;
pub(crate) const TRAY_HEAD: f32 = 30.0;

pub(crate) fn fmt_time(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

fn section_title(t: &'static str) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme::c(theme::DIM))
        .child(t)
}

impl Overlay {
    // ================================================================ launcher

    fn results(&self, apps: &[AppEntry]) -> Vec<AppEntry> {
        let mut scored: Vec<(i32, &AppEntry)> = apps
            .iter()
            .filter_map(|a| apps::score(&self.query, &a.name).map(|s| (s + self.usage.get(&a.id).min(50) as i32 * 8, a)))
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
        scored.into_iter().map(|(_, a)| a.clone()).collect()
    }

    fn launch(&mut self, app: &AppEntry, cx: &mut Context<Self>) {
        self.usage.bump(&app.id);
        self.shell.read(cx).send(Cmd::Launch(app.id.clone()));
        self.close(cx);
    }

    pub(crate) fn launcher_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let count = {
            let apps = &self.shell.read(cx).apps;
            self.results(apps).len()
        };
        match ks.key.as_str() {
            "down" | "tab" if !ks.modifiers.shift => {
                if count > 0 {
                    self.selected = (self.selected + 1) % count;
                }
            }
            "up" | "tab" => {
                if count > 0 {
                    self.selected = (self.selected + count - 1) % count;
                }
            }
            "enter" => {
                let apps = self.shell.read(cx).apps.clone();
                if let Some(app) = self.results(&apps).get(self.selected).cloned() {
                    self.launch(&app, cx);
                }
                return;
            }
            "backspace" => {
                if ks.modifiers.control {
                    self.query.clear();
                } else {
                    self.query.pop();
                }
                self.selected = 0;
            }
            _ => {
                if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
                    return;
                }
                let typed = ks.key_char.clone().or_else(|| (ks.key == "space").then(|| " ".to_string()));
                if let Some(ch) = typed.filter(|c| !c.chars().any(char::is_control)) {
                    self.query.push_str(&ch);
                    self.selected = 0;
                } else {
                    return;
                }
            }
        }
        // keep selection visible
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + ROWS {
            self.scroll = self.selected + 1 - ROWS;
        }
        if self.query.is_empty() || ks.key == "backspace" || ks.key_char.is_some() {
            self.scroll = self.scroll.min(self.selected);
        }
        cx.notify();
    }

    pub(crate) fn launcher(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let apps = self.shell.read(cx).apps.clone();
        let results = self.results(&apps);
        if self.selected >= results.len() {
            self.selected = results.len().saturating_sub(1);
        }
        self.scroll = self.scroll.min(results.len().saturating_sub(ROWS));
        self.sel_y.set((self.selected.saturating_sub(self.scroll)) as f32 * ROW_H);

        let caret_on = (self.started.elapsed().as_secs_f32() * 2.2).sin() > -0.2;
        let query = self.query.clone();
        let scroll = self.scroll;
        let selected = self.selected;
        let has_results = !results.is_empty();

        let rows = results.into_iter().enumerate().skip(scroll).take(ROWS).map(|(i, app)| {
            let is_sel = i == selected;
            let icon_el = match &app.icon {
                Some(src) => img(src.clone()).size(px(30.)).into_any_element(),
                None => div()
                    .size(px(30.))
                    .rounded(px(9.))
                    .bg(theme::c(theme::PRIMARY_CONT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme::c(theme::PRIMARY))
                    .child(app.name.chars().next().unwrap_or('?').to_string())
                    .into_any_element(),
            };
            let name = app.name.clone();
            div()
                .id(("app-row", i))
                .h(px(ROW_H))
                .w_full()
                .flex()
                .items_center()
                .gap(px(14.))
                .px(px(14.))
                .cursor_pointer()
                .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _w, cx| {
                    if this.selected != i {
                        this.selected = i;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.launch(&app, cx);
                }))
                .child(icon_el)
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(14.5))
                        .font_weight(if is_sel { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .text_color(theme::c(if is_sel { theme::ON_SURFACE } else { theme::ON_SURFACE_VAR }))
                        .child(name),
                )
                .when(is_sel, |d| {
                    d.child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme::c(theme::PRIMARY))
                            .child("Enter ↵"),
                    )
                })
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(14.))
            .gap(px(10.))
            .child(
                // search field
                div()
                    .h(px(50.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .rounded(px(16.))
                    .bg(theme::c(theme::CONTAINER_HIGH))
                    .child(icon(ic::SEARCH, 15.0, theme::c(theme::PRIMARY)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .text_size(px(16.))
                            .when(query.is_empty(), |d| {
                                d.child(div().text_color(theme::c(theme::DIM)).child("Search apps…"))
                            })
                            .when(!query.is_empty(), |d| d.child(query.clone()))
                            .child(
                                div()
                                    .ml(px(1.))
                                    .w(px(2.))
                                    .h(px(19.))
                                    .rounded(px(1.))
                                    .bg(theme::ca(theme::PRIMARY, if caret_on { 1.0 } else { 0.0 })),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .w_full()
                    .id("launcher-list")
                    .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _w, cx| {
                        let dy = match ev.delta {
                            ScrollDelta::Lines(p) => p.y,
                            ScrollDelta::Pixels(p) => f32::from(p.y) / ROW_H,
                        };
                        let apps = this.shell.read(cx).apps.clone();
                        let n = this.results(&apps).len();
                        let max = n.saturating_sub(ROWS);
                        if dy < 0.0 {
                            this.scroll = (this.scroll + 1).min(max);
                        } else if dy > 0.0 {
                            this.scroll = this.scroll.saturating_sub(1);
                        }
                        this.selected = this.selected.clamp(this.scroll, this.scroll + ROWS - 1);
                        cx.notify();
                    }))
                    .when(has_results, |d| {
                        d.child(
                            // gliding selection highlight
                            div()
                                .absolute()
                                .left(px(0.))
                                .right(px(0.))
                                .top(px(self.sel_y.value))
                                .h(px(ROW_H))
                                .rounded(px(14.))
                                .bg(theme::ca(theme::PRIMARY_CONT, 0.75))
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(0.))
                                        .top(px(14.))
                                        .w(px(3.))
                                        .h(px(ROW_H - 28.))
                                        .rounded(px(2.))
                                        .bg(theme::c(theme::PRIMARY)),
                                ),
                        )
                    })
                    .when(!has_results, |d| {
                        d.child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(theme::c(theme::DIM))
                                .child(if apps.is_empty() { "Indexing apps…" } else { "No matches" }),
                        )
                    })
                    .child(div().absolute().top(px(0.)).left(px(0.)).right(px(0.)).flex().flex_col().children(rows)),
            )
    }

    // =============================================================== dashboard

    pub(crate) fn calendar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let today = Local::now().date_naive();
        let mut y = today.year();
        let mut m = today.month() as i32 + self.month_offset;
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
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme::c(theme::CONTAINER_HIGHEST)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.month_offset += delta;
                    cx.notify();
                }))
                .child(icon(glyph, 10.0, theme::c(theme::ON_SURFACE_VAR)))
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
                .rounded(px(9.))
                .text_size(px(12.))
                .when(is_today, |s| s.bg(theme::c(theme::PRIMARY)).text_color(theme::c(theme::ON_PRIMARY)).font_weight(FontWeight::BOLD))
                .when(!is_today, |s| s.text_color(theme::c(if in_month { theme::ON_SURFACE } else { theme::OUTLINE })))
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
                    .child(
                        div()
                            .flex()
                            .gap(px(2.))
                            .child(nav("cal-prev", ic::CHEVRON_L, -1, cx))
                            .child(nav("cal-next", ic::CHEVRON_R, 1, cx)),
                    ),
            )
            .child(div().flex().children(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].into_iter().map(|d| {
                div()
                    .w(px(30.))
                    .flex()
                    .justify_center()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::c(theme::DIM))
                    .child(d)
            })))
            .children(weeks)
    }

    fn stat_row(label: &'static str, value: f32, text: String, color: u32) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.5))
                    .child(div().text_color(theme::c(theme::ON_SURFACE_VAR)).child(label))
                    .child(div().text_color(theme::c(theme::ON_SURFACE)).child(text)),
            )
            .child(
                div()
                    .h(px(8.))
                    .w_full()
                    .rounded(px(4.))
                    .bg(theme::c(theme::CONTAINER_HIGHEST))
                    .child(div().h_full().w(relative(value.clamp(0.02, 1.0))).rounded(px(4.)).bg(theme::c(color))),
            )
    }

    pub(crate) fn dashboard(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (stats, media, h24) = {
            let s = self.shell.read(cx);
            (s.stats, s.media.clone(), s.cfg.clock_24h)
        };
        let now = Local::now();
        let time = if h24 { now.format("%H:%M").to_string() } else { now.format("%-I:%M").to_string() };
        let secs = now.format(":%S").to_string();
        let hour = now.hour_of_day();
        let greeting = match hour {
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            18..=22 => "Good evening",
            _ => "Good night",
        };
        let uptime = std::time::Duration::from_millis(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() });
        let up = format!("up {}h {:02}m", uptime.as_secs() / 3600, (uptime.as_secs() / 60) % 60);

        let left = div()
            .w(px(220.))
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .p(px(18.))
            .rounded(px(18.))
            .bg(theme::c(theme::CONTAINER))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(12.)).text_color(theme::c(theme::TERTIARY)).child(greeting))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .child(div().text_size(px(46.)).font_weight(FontWeight::BOLD).line_height(px(52.)).child(time))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .mb(px(8.))
                                    .text_color(theme::c(theme::DIM))
                                    .child(secs),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme::c(theme::ON_SURFACE_VAR))
                            .child(now.format("%A, %d %B").to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(Self::stat_row("CPU", stats.cpu, format!("{:.0}%", stats.cpu * 100.0), theme::PRIMARY))
                    .child(Self::stat_row(
                        "Memory",
                        stats.mem,
                        format!("{:.1} / {:.0} GB", stats.mem_used_gb, stats.mem_total_gb),
                        theme::SECONDARY,
                    ))
                    .when_some(stats.battery, |d, b| {
                        d.child(Self::stat_row(
                            "Battery",
                            b.percent,
                            format!("{:.0}%{}", b.percent * 100.0, if b.charging { " ⚡" } else { "" }),
                            if b.charging { theme::GREEN } else { theme::YELLOW },
                        ))
                    })
                    .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM)).child(up)),
            );

        let middle = div()
            .h_full()
            .p(px(16.))
            .rounded(px(18.))
            .bg(theme::c(theme::CONTAINER))
            .child(self.calendar(cx));

        let right = div()
            .flex_1()
            .h_full()
            .rounded(px(18.))
            .bg(theme::c(theme::CONTAINER))
            .overflow_hidden()
            .child(self.media_card(media, true, cx));

        div().size_full().flex().gap(px(10.)).p(px(10.)).child(left).child(middle).child(right)
    }

    // =================================================================== media

    pub(crate) fn media_controls(&self, playing: bool, big: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let btn = |id: &'static str, glyph: &'static str, cmd: MediaCmd, primary: bool, this: &Self, cx: &mut Context<Self>| {
            let hv = this.hover.get(&id.into());
            let size = if primary { if big { 40.0 } else { 36.0 } } else { 30.0 };
            div()
                .id(id)
                .size(px(size))
                .rounded(px(if primary { 14.0 } else { 10.0 }))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(if primary {
                    mix(theme::TERTIARY, 0xffffff, hv * 0.15)
                } else {
                    mixa(theme::CONTAINER_HIGH, theme::CONTAINER_HIGHEST, hv, hv)
                })
                .on_hover(this.hoverable(id, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.shell.read(cx).send(Cmd::Media(cmd));
                    this.shell.update(cx, |s, cx| {
                        if let (MediaCmd::PlayPause, Some(m)) = (cmd, s.media.as_mut()) {
                            m.playing = !m.playing;
                            m.sampled_at = std::time::Instant::now();
                        }
                        cx.notify();
                    });
                }))
                .child(icon(
                    glyph,
                    if primary { 14.0 } else { 12.0 },
                    theme::c(if primary { theme::TERTIARY_CONT } else { theme::ON_SURFACE }),
                ))
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(btn("m-prev", ic::PREV, MediaCmd::Prev, false, self, cx))
            .child(btn("m-pp", if playing { ic::PAUSE } else { ic::PLAY }, MediaCmd::PlayPause, true, self, cx))
            .child(btn("m-next", ic::NEXT, MediaCmd::Next, false, self, cx))
    }

    fn media_card(&self, media: Option<crate::sys::media::Media>, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(m) = media else {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(icon(ic::MUSIC, 26.0, theme::c(theme::OUTLINE)))
                .child(div().text_size(px(12.)).text_color(theme::c(theme::DIM)).child("Nothing playing"))
                .into_any_element();
        };
        let cover_size = if compact { 72.0 } else { 126.0 };
        let cover = match &m.cover {
            Some(c) => img(c.clone()).size(px(cover_size)).rounded(px(14.)).object_fit(ObjectFit::Cover).into_any_element(),
            None => div()
                .size(px(cover_size))
                .rounded(px(14.))
                .bg(theme::c(theme::TERTIARY_CONT))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(ic::MUSIC, 28.0, theme::c(theme::TERTIARY)))
                .into_any_element(),
        };
        let pos = m.position_now();
        let progress = if m.duration > 0.0 { pos / m.duration } else { 0.0 };
        let info = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(if compact { 14.0 } else { 16.0 }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(m.title.clone()),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme::c(theme::TERTIARY))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(m.artist.clone()),
            )
            .when(!compact && !m.album.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme::c(theme::DIM))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(m.album.clone()),
                )
            });

        let progress_bar = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .text_size(px(10.5))
            .text_color(theme::c(theme::DIM))
            .child(fmt_time(pos))
            .child(
                div()
                    .flex_1()
                    .h(px(5.))
                    .rounded(px(3.))
                    .bg(theme::c(theme::CONTAINER_HIGHEST))
                    .child(div().h_full().w(relative(progress.clamp(0.0, 1.0))).rounded(px(3.)).bg(theme::c(theme::TERTIARY))),
            )
            .child(fmt_time(m.duration));

        if compact {
            div()
                .size_full()
                .flex()
                .flex_col()
                .justify_between()
                .p(px(16.))
                .child(div().flex().gap(px(14.)).child(cover).child(info))
                .child(progress_bar)
                .child(div().flex().justify_center().child(self.media_controls(m.playing, false, cx)))
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .gap(px(16.))
                .p(px(18.))
                .child(cover)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(info)
                        .child(progress_bar)
                        .child(self.media_controls(m.playing, true, cx)),
                )
                .into_any_element()
        }
    }

    pub(crate) fn media(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let media = self.shell.read(cx).media.clone();
        self.media_card(media, false, cx)
    }

    // ================================================================= preview

    /// One card per window of the hovered app: title, close button and the
    /// area DWM draws the live thumbnail into. Click = focus, middle = close.
    pub(crate) fn preview_cards(&mut self, cards: Vec<(isize, f32, bool)>, sx: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let windows = self.shell.read(cx).windows.clone();
        let n = cards.len();
        div()
            .size_full()
            .flex()
            .gap(px(PV_GAP * sx))
            .children(cards.into_iter().enumerate().map(|(i, (hwnd, tw, has_thumb))| {
                let info = windows.iter().find(|w| w.hwnd == hwnd).cloned();
                let (title, icon_img, app) = match &info {
                    Some(w) => (w.title.clone(), w.icon.clone(), w.app_name.clone()),
                    None => (String::new(), None, String::new()),
                };
                let card_key: SharedString = format!("pv-card-{hwnd}").into();
                let close_key: SharedString = format!("pv-close-{hwnd}").into();
                let hv = self.hover.get(&card_key);
                let close_hv = self.hover.get(&close_key);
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
                    .rounded(px(14.))
                    .bg(theme::ca(theme::CONTAINER_HIGH, if n > 1 { hv * 0.9 } else { 0.0 }))
                    .cursor_pointer()
                    .on_hover(self.hoverable(card_key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.update(cx, |s, cx| {
                            s.send(Cmd::Focus(hwnd, false));
                            s.dismiss_preview(cx);
                        });
                    }))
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
                                    .rounded(px(8.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(theme::ca(theme::ERROR_CONT, close_hv))
                                    .on_hover(self.hoverable(close_key, cx))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.shell.update(cx, |s, cx| {
                                            s.send(Cmd::Close(hwnd));
                                            s.dismiss_preview(cx);
                                        });
                                    }))
                                    .child(icon(ic::CLOSE, 9.0, mix(theme::ON_SURFACE_VAR, theme::ERROR, close_hv))),
                            ),
                    )
                    .child(
                        // DWM draws the live thumbnail over this area.
                        div()
                            .flex_1()
                            .mx(px(PV_PAD))
                            .mb(px(PV_PAD))
                            .rounded(px(10.))
                            .bg(theme::c(theme::CONTAINER))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(6.))
                            .when(!has_thumb, |d| {
                                d.child(match &icon_img {
                                    Some(src) => img(src.clone()).size(px(36.)).into_any_element(),
                                    None => div().into_any_element(),
                                })
                                .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM)).child(format!("{app} · minimized")))
                            }),
                    )
            }))
    }

    // ================================================================== volume

    pub(crate) fn volume(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const SEGS: usize = 25;
        let vol = self.shell.read(cx).volume.unwrap_or_default();
        self.vol_drag.set(vol.level);
        let shown = self.vol_drag.value;
        let glyph = if vol.muted { ic::VOL_MUTE } else { ic::VOL_3 };
        let mute_hv = self.hover.get(&"mute".into());

        let master = div()
            .h(px(MASTER_H))
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .p(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .id("mute")
                                    .size(px(34.))
                                    .rounded(px(12.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(mix(
                                        if vol.muted { theme::ERROR_CONT } else { theme::PRIMARY_CONT },
                                        theme::CONTAINER_HIGHEST,
                                        mute_hv * 0.4,
                                    ))
                                    .on_hover(self.hoverable("mute", cx))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                        this.shell.update(cx, |s, cx| {
                                            if let Some(v) = s.volume.as_mut() {
                                                v.muted = !v.muted;
                                            }
                                            s.send(Cmd::ToggleMute);
                                            cx.notify();
                                        });
                                    }))
                                    .child(icon(glyph, 14.0, theme::c(if vol.muted { theme::ERROR } else { theme::PRIMARY }))),
                            )
                            .child(section_title("OUTPUT VOLUME")),
                    )
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::c(if vol.muted { theme::DIM } else { theme::ON_SURFACE }))
                            .child(format!("{:.0}%", shown * 100.0)),
                    ),
            )
            .child(
                div()
                    .id("vol-track")
                    .flex()
                    .items_end()
                    .justify_between()
                    .h(px(34.))
                    .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _w, cx| {
                        let dy = match ev.delta {
                            ScrollDelta::Lines(p) => p.y,
                            ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
                        };
                        this.shell.update(cx, |s, cx| {
                            let cur = s.volume.map(|v| v.level).unwrap_or(0.0);
                            let next = (((cur + dy * 0.02) * 50.0).round() / 50.0).clamp(0.0, 1.0);
                            if let Some(v) = s.volume.as_mut() {
                                v.level = next;
                            }
                            s.send(Cmd::SetVolume(next));
                            cx.notify();
                        });
                    }))
                    .children((0..SEGS).map(|i| {
                        let level = (i + 1) as f32 / SEGS as f32;
                        let fill = ((shown * SEGS as f32) - i as f32).clamp(0.0, 1.0);
                        let hk: SharedString = format!("seg{i}").into();
                        let hv = self.hover.get(&hk);
                        let height = 10.0 + 24.0 * (i as f32 / (SEGS - 1) as f32);
                        div()
                            .id(("seg", i))
                            .w(px(9.))
                            .h(px(height + hv * 3.0))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .bg(mix(
                                theme::CONTAINER_HIGHEST,
                                if vol.muted { theme::DIM } else { theme::PRIMARY },
                                fill.max(hv * 0.35),
                            ))
                            .on_hover(self.hoverable(hk, cx))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.shell.update(cx, |s, cx| {
                                    if let Some(v) = s.volume.as_mut() {
                                        v.level = level;
                                        v.muted = false;
                                    }
                                    s.send(Cmd::SetVolume(level));
                                    cx.notify();
                                });
                            }))
                    })),
            );

        let apps = self.shell.read(cx).mixer.clone();
        let rows: Vec<AnyElement> = apps.into_iter().take(MIXER_MAX).map(|a| self.mixer_row(a, cx)).collect();
        let has_rows = !rows.is_empty();
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(18.))
            .child(master)
            .when(has_rows, |d| {
                d.child(div().h(px(1.)).my(px(12.)).bg(theme::ca(theme::OUTLINE, 0.6)))
                    .child(div().mb(px(6.)).child(section_title("APPS")))
                    .children(rows)
            })
    }

    /// One app in the volume mixer: icon, name, segmented level, mute.
    fn mixer_row(&self, app: crate::sys::mixer::AppVolume, cx: &mut Context<Self>) -> AnyElement {
        const SEGS: usize = 16;
        let pid = app.pid;
        let level = app.level;
        let muted = app.muted;
        let mute_key: SharedString = format!("mx-mute-{pid}").into();
        let mute_hv = self.hover.get(&mute_key);
        let icon_el = match &app.icon {
            Some(src) => img(src.clone()).size(px(20.)).into_any_element(),
            None => div().size(px(20.)).rounded(px(6.)).bg(theme::c(theme::PRIMARY_CONT)).into_any_element(),
        };
        div()
            .id(("mixer-row", pid as u64))
            .h(px(MIXER_ROW_H))
            .flex()
            .items_center()
            .gap(px(10.))
            .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(p) => p.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
                };
                this.shell.update(cx, |s, cx| {
                    let mut next = None;
                    if let Some(a) = s.mixer.iter_mut().find(|a| a.pid == pid) {
                        a.level = (((a.level + dy * 0.04) * 25.0).round() / 25.0).clamp(0.0, 1.0);
                        next = Some(a.level);
                    }
                    if let Some(l) = next {
                        s.send(Cmd::SetAppVolume(pid, l));
                    }
                    cx.notify();
                });
            }))
            .child(
                div()
                    .id(("mixer-mute", pid as u64))
                    .size(px(30.))
                    .flex_none()
                    .rounded(px(9.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(theme::ca(if muted { theme::ERROR_CONT } else { theme::CONTAINER_HIGHEST }, 0.6 + 0.4 * mute_hv))
                    .on_hover(self.hoverable(mute_key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.update(cx, |s, cx| {
                            if let Some(a) = s.mixer.iter_mut().find(|a| a.pid == pid) {
                                a.muted = !a.muted;
                            }
                            s.send(Cmd::ToggleAppMute(pid));
                            cx.notify();
                        });
                    }))
                    .child(div().opacity(if muted { 0.35 } else { 1.0 }).child(icon_el)),
            )
            .child(
                div()
                    .w(px(96.))
                    .flex_none()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.5))
                    .text_color(theme::c(if app.active { theme::ON_SURFACE } else { theme::ON_SURFACE_VAR }))
                    .child(app.name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(16.))
                    .children((0..SEGS).map(move |i| {
                        let seg_level = (i + 1) as f32 / SEGS as f32;
                        let fill = ((level * SEGS as f32) - i as f32).clamp(0.0, 1.0);
                        div()
                            .id(SharedString::from(format!("mx-{pid}-{i}")))
                            .w(px(7.))
                            .h(px(14.))
                            .rounded(px(3.))
                            .cursor_pointer()
                            .bg(mix(theme::CONTAINER_HIGHEST, if muted { theme::DIM } else { theme::SECONDARY }, fill))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.shell.update(cx, |s, cx| {
                                    if let Some(a) = s.mixer.iter_mut().find(|a| a.pid == pid) {
                                        a.level = seg_level;
                                        a.muted = false;
                                    }
                                    s.send(Cmd::SetAppVolume(pid, seg_level));
                                    cx.notify();
                                });
                            }))
                    })),
            )
            .child(
                div()
                    .w(px(32.))
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(theme::c(theme::DIM))
                    .child(format!("{:.0}%", level * 100.0)),
            )
            .into_any_element()
    }

    // =================================================================== power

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
        let knob = self.hover.get(&"pw-knob".into());
        let _ = knob;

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
                .rounded(px(14.))
                .cursor_pointer()
                .bg(if is_armed {
                    theme::c(theme::ERROR).into()
                } else {
                    theme::ca(if danger { theme::ERROR_CONT } else { theme::PRIMARY_CONT }, hv * 0.9)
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
                        .rounded(px(10.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::ca(theme::CONTAINER_HIGHEST, if is_armed { 0.0 } else { 0.8 }))
                        .child(icon(
                            glyph,
                            15.0,
                            theme::c(if is_armed {
                                theme::ERROR_CONT
                            } else if danger {
                                theme::ERROR
                            } else {
                                theme::PRIMARY
                            }),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.5))
                        .text_color(theme::c(if is_armed { theme::ERROR_CONT } else { theme::ON_SURFACE }))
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
            .child(div().h(px(1.)).my(px(8.)).bg(theme::ca(theme::OUTLINE, 0.6)))
            .child(
                div()
                    .id("pw-translucent")
                    .h(px(50.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .px(px(14.))
                    .rounded(px(14.))
                    .cursor_pointer()
                    .bg(theme::ca(theme::CONTAINER_HIGH, tg_hv * 0.9))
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
                            .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM)).child("on this screen")),
                    )
                    .child(
                        // switch
                        div()
                            .w(px(40.))
                            .h(px(22.))
                            .rounded(px(11.))
                            .p(px(3.))
                            .bg(theme::c(if translucent { theme::PRIMARY } else { theme::CONTAINER_HIGHEST }))
                            .flex()
                            .when(translucent, |d| d.justify_end())
                            .child(div().size(px(16.)).rounded_full().bg(theme::c(if translucent { theme::ON_PRIMARY } else { theme::DIM }))),
                    ),
            )
    }
}

trait HourExt {
    fn hour_of_day(&self) -> u32;
}
impl HourExt for chrono::DateTime<Local> {
    fn hour_of_day(&self) -> u32 {
        use chrono::Timelike;
        self.hour()
    }
}

impl Overlay {
    /// Apps' tray icons. Left click = the app's tray click, right click = its own menu.
    pub(crate) fn tray(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let icons: Vec<crate::sys::tray::TrayIcon> = self.shell.read(cx).tray.iter().filter(|i| !i.hidden).cloned().collect();
        // header: the hovered icon's tooltip
        let tip = icons
            .iter()
            .find(|i| self.hover.get(&SharedString::from(format!("tray-{}", i.id))) > 0.5)
            .map(|i| i.tip.lines().next().unwrap_or("").to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Tray".into());
        let empty = icons.is_empty();
        let cells: Vec<AnyElement> = icons
            .into_iter()
            .map(|i| {
                let key: SharedString = format!("tray-{}", i.id).into();
                let hv = self.hover.get(&key);
                let (id_l, id_r) = (i.id.clone(), i.id.clone());
                div()
                    .id(key.clone())
                    .size(px(TRAY_CELL))
                    .flex_none()
                    .rounded(px(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(theme::ca(theme::PRIMARY_CONT, hv * 0.9))
                    .on_hover(self.hoverable(key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.shell.read(cx).send(Cmd::TrayClick { id: id_l.clone(), right: false });
                        this.close(cx);
                    }))
                    .on_mouse_up(MouseButton::Right, cx.listener(move |this, _: &MouseUpEvent, _w, cx| {
                        cx.stop_propagation();
                        this.shell.read(cx).send(Cmd::TrayClick { id: id_r.clone(), right: true });
                    }))
                    .child(match i.icon {
                        Some(img_src) => img(img_src).size(px(20. + hv * 2.0)).into_any_element(),
                        None => icon(ic::APPS, 16.0, theme::c(theme::ON_SURFACE_VAR)).into_any_element(),
                    })
                    .into_any_element()
            })
            .collect();
        div()
            .size_full()
            .p(px(TRAY_PAD))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(TRAY_HEAD))
                    .flex_none()
                    .px(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::c(theme::ON_SURFACE_VAR))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(tip),
            )
            .when(empty, |d| {
                d.child(
                    div()
                        .h(px(TRAY_CELL))
                        .flex()
                        .items_center()
                        .px(px(4.))
                        .text_size(px(12.))
                        .text_color(theme::c(theme::DIM))
                        .child("No tray icons"),
                )
            })
            .child(div().flex().flex_wrap().gap(px(TRAY_GAP)).children(cells))
    }
}
