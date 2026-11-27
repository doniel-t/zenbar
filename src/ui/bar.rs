//! The bottom bar (one per monitor). Docked flush to the screen edge so
//! maximized windows end exactly at its top; popouts grow out of it.

use super::{Springs, icon, mix, mixa};
use crate::anim::{Clock, Spring, SpringCfg};
use crate::state::{Popout, Shell, TaskbarElement};
use crate::sys::windows_list::WinInfo;
use crate::sys::{Cmd, media::MediaCmd};
use crate::theme::{self, icon as ic};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

mod dock;

const CHIP_H: f32 = 32.0;
/// Width of the music pill — the CPU / RAM pill matches it.
const MEDIA_PILL_W: f32 = 176.0;

/// Element bounds captured during prepaint, so popouts / previews can be
/// centered exactly on the button that opened them.
type Anchors = Rc<RefCell<HashMap<SharedString, Bounds<Pixels>>>>;

fn probe(anchors: &Anchors, key: impl Into<SharedString>) -> impl IntoElement {
    let anchors = anchors.clone();
    let key = key.into();
    canvas(
        move |bounds, _, _| {
            anchors.borrow_mut().insert(key, bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Paints the bar color into the four corners of an element so content that
/// can't be clipped to rounded corners (cover-fit images) still looks rounded.
fn corner_masks(r: f32) -> impl IntoElement {
    let color = theme::ca(theme::BAR_SURFACE(), theme::SURFACE_ALPHA);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let mut b = PathBuilder::fill();
            let rad = point(px(r), px(r));
            // (corner, start on horizontal edge, end on vertical edge, sweep)
            let corners = [
                ((x0, y0), (x0 + r, y0), (x0, y0 + r), false),
                ((x0 + w, y0), (x0 + w - r, y0), (x0 + w, y0 + r), true),
                ((x0 + w, y0 + h), (x0 + w - r, y0 + h), (x0 + w, y0 + h - r), false),
                ((x0, y0 + h), (x0 + r, y0 + h), (x0, y0 + h - r), true),
            ];
            for ((cx, cy), (sx, sy), (ex, ey), sweep) in corners {
                b.move_to(point(px(cx), px(cy)));
                b.line_to(point(px(sx), px(sy)));
                b.arc_to(rad, px(0.), false, sweep, point(px(ex), px(ey)));
                b.close();
            }
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub struct Bar {
    shell: Entity<Shell>,
    monitor: usize,
    clock: Clock,
    started: Instant,
    dock: Vec<dock::DockItem>,
    /// Mouse x over the dock row (window coordinates), while hovered.
    dock_mouse: Option<f32>,
    dock_cursor: Spring,
    /// The cursor spring is following the mouse (snapped on entering the row).
    dock_cursor_live: bool,
    anchors: Anchors,
    hover: Springs<SharedString>,
    ws_width: Springs<usize>,
    ws_slide: Spring,
    reveal: Spring,
    cpu: Spring,
    mem: Spring,
    vol: Spring,
    /// 0 = solid bar, 1 = translucent (per screen).
    glass: Spring,
    scroll_accum: f32,
    _subs: Vec<Subscription>,
    _tick: Task<()>,
    _viz: Task<()>,
    /// 30 fps redraws: Retro waves (throttled per monitor) and attention blinking.
    _retro: Task<()>,
    /// Retro theme: the bar's current wave image.
    wave_image: super::retro::SharedWaveImage,
    frames: (u32, u32),
    frames_at: Instant,
}

impl Bar {
    pub fn new(shell: Entity<Shell>, monitor: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = vec![cx.observe(&shell, |_, _, cx| cx.notify())];
        // Low-frequency refresh for the clock and the media progress line.
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        // Continuous effects are redrawn at 30 fps, not at the display's rate:
        // the Retro theme's dithered waves (like the site) and the blinking of
        // apps that ask for attention.
        // The waves only run at full rate on the monitor you're looking at
        // (the one with the mouse, like the visualizer); the other bars step
        // twice a second, and a bar hidden behind a fullscreen app not at all.
        let retro = cx.spawn(async move |this, cx| {
            let mut tick: u32 = 0;
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(33)).await;
                tick = tick.wrapping_add(1);
                let alive = this.update(cx, |bar, cx| {
                    let waves = crate::theme::retro() && {
                        let s = bar.shell.read(cx);
                        let handle = s.monitors.get(bar.monitor).map(|m| m.info.handle);
                        let hidden = handle.is_some() && s.fullscreen == handle && s.cfg.hide_on_fullscreen;
                        let looked_at = handle == Some(crate::sys::shell::cursor_monitor());
                        !hidden && (if looked_at { tick % 2 == 0 } else { tick % 15 == 0 })
                    };
                    if waves || bar.dock_attention() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        // ~30fps redraws for the audio visualizer while something is audible.
        let viz_shell = shell.clone();
        let viz = cx.spawn(async move |this, cx| {
            loop {
                let active = crate::sys::audio::is_active();
                let ms = if active { 33 } else { 250 };
                cx.background_executor().timer(std::time::Duration::from_millis(ms)).await;
                if !active {
                    continue;
                }
                // only the bar on the monitor you're looking at (the one with the
                // mouse) animates at full rate; the others refresh twice a second
                let animate = this
                    .update(cx, |bar, cx| {
                        let s = viz_shell.read(cx);
                        s.media.is_some()
                            && s.monitors.get(bar.monitor).is_some_and(|m| m.info.handle == crate::sys::shell::cursor_monitor())
                    })
                    .unwrap_or(false);
                if !animate {
                    continue;
                }
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        let mut reveal = Spring::new(0.0, SpringCfg::SMOOTH);
        reveal.set(1.0);
        Self {
            shell,
            monitor,
            clock: Clock::new(),
            started: Instant::now(),
            dock: Vec::new(),
            dock_mouse: None,
            dock_cursor: Spring::new(0.0, dock::CURSOR_CFG),
            dock_cursor_live: false,
            anchors: Rc::new(RefCell::new(HashMap::new())),
            hover: Springs::new(SpringCfg::QUICK),
            ws_width: Springs::new(SpringCfg::BOUNCY),
            ws_slide: Spring::new(0.0, SpringCfg::BOUNCY),
            reveal,
            cpu: Spring::new(0.0, SpringCfg::QUICK),
            mem: Spring::new(0.0, SpringCfg::QUICK),
            vol: Spring::new(0.0, SpringCfg::SMOOTH),
            glass: Spring::new(0.0, SpringCfg::GENTLE),
            scroll_accum: 0.0,
            _subs: subs,
            _tick: tick,
            _viz: viz,
            _retro: retro,
            wave_image: Default::default(),
            frames: (0, 0),
            frames_at: Instant::now(),
        }
    }

    fn anchor_x(&self, key: &str, fallback: f32) -> f32 {
        self.anchors
            .borrow()
            .get(&SharedString::from(key.to_string()))
            .map(|b| f32::from(b.origin.x) + f32::from(b.size.width) / 2.0)
            .unwrap_or(fallback)
    }

    fn step(&mut self, dt: f32) -> bool {
        let mut moving = self.step_dock(dt);
        moving |= self.hover.step(dt);
        moving |= self.ws_width.step(dt);
        moving |= self.ws_slide.step(dt);
        moving |= self.reveal.step(dt);
        moving |= self.cpu.step(dt);
        moving |= self.mem.step(dt);
        moving |= self.vol.step(dt);
        moving |= self.glass.step(dt);
        moving
    }

    fn busy_springs(&self) -> Vec<String> {
        let mut v = Vec::new();
        for (n, sp) in [("ws", &self.ws_slide), ("reveal", &self.reveal), ("cpu", &self.cpu), ("mem", &self.mem), ("vol", &self.vol)] {
            if !sp.is_settled() {
                v.push(format!("{n}:{:.4}->{:.4}", sp.value, sp.target));
            }
        }
        v.extend(self.dock_busy());
        v
    }

    fn hoverable(&self, id: &str, cx: &mut Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let key: SharedString = id.to_string().into();
        cx.listener(move |this, hovered: &bool, _w, cx| {
            this.hover.set(key.clone(), if *hovered { 1.0 } else { 0.0 });
            cx.notify();
        })
    }

    fn toggle(&self, p: Popout, key: &'static str, cx: &mut Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, ev: &ClickEvent, _w, cx| {
            let x = this.anchor_x(key, f32::from(ev.position().x));
            let m = this.monitor;
            this.shell.update(cx, |s, cx| s.toggle(p, m, x, cx));
        })
    }

    fn chip(&self, id: &'static str) -> Stateful<Div> {
        div()
            .id(id)
            .relative()
            .flex()
            .items_center()
            .h(px(CHIP_H))
            .rounded(px(11.))
            .child(probe(&self.anchors, id))
    }

    // ------------------------------------------------------------------ parts

    /// Opens a new terminal (Windows Terminal with its default profile).
    fn shell_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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

    fn launcher_button(&self, cx: &mut Context<Self>, open: bool) -> impl IntoElement + use<> {
        let h = self.hover.get(&"launcher".into());
        let t = if open { 1.0 } else { h };
        let gap = 2.5 + h * 1.5 + if open { 1.0 } else { 0.0 };
        let dot = move |round: f32| div().size(px(6.)).rounded(px(round)).bg(mix(theme::PRIMARY(), theme::ON_PRIMARY(), t));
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

    fn workspaces(&mut self, cx: &mut Context<Self>, count: usize, current: usize) -> impl IntoElement + use<> {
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

    fn clock(&self, cx: &mut Context<Self>, h24: bool, open: bool) -> impl IntoElement + use<> {
        let now = chrono::Local::now();
        let time = if h24 { now.format("%H:%M").to_string() } else { now.format("%-I:%M %p").to_string() };
        let date = now.format("%a, %d %b").to_string();
        let hv = self.hover.get(&"clock".into());
        let t = if open { 1.0 } else { hv };
        self.chip("clock")
            .gap(px(10.))
            .px(px(14.))
            .bg(mixa(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t, 1.0))
            .cursor_pointer()
            .on_hover(self.hoverable("clock", cx))
            .on_click(self.toggle(Popout::Dashboard, "clock", cx))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(mix(theme::ON_SURFACE(), theme::PRIMARY(), t))
                    .child(time),
            )
            .child(div().size(px(4.)).rounded(px(2.)).bg(theme::c(theme::TERTIARY())))
            .child(div().text_size(px(12.5)).text_color(theme::c(theme::ON_SURFACE_VAR())).child(date))
    }

    /// Now-playing pill: album art as the background, live audio bars on top
    /// (50% opacity) and a play/pause button. Click opens the media popout.
    fn media_chip(&self, cx: &mut Context<Self>, media: Option<crate::sys::media::Media>, open: bool) -> Option<impl IntoElement + use<>> {
        use crate::sys::audio;
        let m = media?;
        let hv = self.hover.get(&"media".into());
        let pp_hv = self.hover.get(&"media-pp".into());
        let t = if open { 1.0 } else { hv };
        let playing = m.playing;
        let levels = audio::bands();
        let cover = m.cover.as_ref().map(|cover| cover.original.clone());

        Some(
            self.chip("media")
                .w(px(MEDIA_PILL_W))
                .overflow_hidden()
                .bg(mix(theme::BAR_CONTAINER(), theme::TERTIARY_CONT(), t))
                .cursor_pointer()
                .on_hover(self.hoverable("media", cx))
                .on_click(self.toggle(Popout::Media, "media", cx))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    let s = this.shell.read(cx);
                    if let Some(m) = &s.media {
                        s.send(Cmd::MediaMenu { playing: m.playing });
                    }
                }))
                .when_some(cover, |d, c| {
                    d.child(img(c).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Cover).opacity(0.5 + 0.15 * t))
                })
                .child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .bottom(px(0.))
                        .left(px(36.))
                        .right(px(8.))
                        .flex()
                        .items_end()
                        .gap(px(2.))
                        .opacity(0.5)
                        .children(levels.iter().map(|v| {
                            div()
                                .flex_1()
                                .h(relative(v.clamp(0.06, 1.0)))
                                .rounded_t(px(1.5))
                                .bg(gpui::white())
                        })),
                )
                .child(
                    div()
                        .id("media-pp")
                        .absolute()
                        .left(px(4.))
                        .top(px(4.))
                        .size(px(24.))
                        .rounded(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::ca(0x000000, 0.35 + 0.25 * pp_hv))
                        .on_hover(self.hoverable("media-pp", cx))
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            cx.stop_propagation();
                            this.shell.update(cx, |s, cx| {
                                if let Some(m) = s.media.as_mut() {
                                    m.playing = !m.playing;
                                }
                                s.send(Cmd::Media(MediaCmd::PlayPause));
                                cx.notify();
                            });
                        }))
                        .child(icon(if playing { ic::PAUSE } else { ic::PLAY }, 11.0, gpui::white())),
                )
                .child(corner_masks(11.0)),
        )
    }

    /// One compact meter: label and percent on top, a full-width bar below.
    fn meter(label: &'static str, value: f32, color: u32) -> impl IntoElement + use<> {
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_end()
                    .child(
                        div()
                            .text_size(px(9.5))
                            .line_height(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::c(theme::DIM()))
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .line_height(px(11.))
                            .text_color(theme::c(theme::ON_SURFACE_VAR()))
                            .child(format!("{:.0}%", value * 100.0)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(theme::c(theme::CONTAINER_HIGHEST()))
                    .child(div().h_full().w(relative(value.clamp(0.02, 1.0))).rounded(px(2.)).bg(theme::c(color))),
            )
    }

    fn stats(&self, cx: &mut Context<Self>, open: bool) -> impl IntoElement + use<> {
        let hv = self.hover.get(&"stats".into());
        let t = if open { 1.0 } else { hv };
        self.chip("stats")
            .cursor_pointer()
            .on_hover(self.hoverable("stats", cx))
            .on_click(self.toggle(Popout::Performance, "stats", cx))
            // same width as the music pill
            .w(px(MEDIA_PILL_W))
            .gap(px(12.))
            .px(px(12.))
            .bg(mix(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t * 0.6))
            .child(Self::meter("CPU", self.cpu.value, theme::PRIMARY()))
            .child(Self::meter("RAM", self.mem.value, theme::SECONDARY()))
    }

    fn status(
        &self,
        cx: &mut Context<Self>,
        volume: Option<crate::sys::stats::Volume>,
        net: crate::sys::network::Net,
        open: bool,
        net_open: bool,
        settings_open: bool,
        hidden: &[TaskbarElement],
    ) -> impl IntoElement + use<> {
        let network = self.network_chip(cx, net, net_open);
        let settings = self.settings_chip(cx, settings_open);
        let vol = volume.unwrap_or_default();
        let level = self.vol.value;
        let vglyph = if vol.muted {
            ic::VOL_MUTE
        } else if vol.level < 0.01 {
            ic::VOL_0
        } else if vol.level < 0.34 {
            ic::VOL_1
        } else if vol.level < 0.67 {
            ic::VOL_2
        } else {
            ic::VOL_3
        };
        let hv = self.hover.get(&"vol".into());
        let t = if open { 1.0 } else { hv };
        let shell_e = self.shell.clone();

        div()
            .flex()
            .items_center()
            .h(px(CHIP_H))
            .px(px(5.))
            .rounded(px(11.))
            .bg(theme::c(theme::BAR_CONTAINER()))
            .when(!hidden.contains(&TaskbarElement::Volume), |d| d.child(
                self.chip("vol")
                    .gap(px(6.))
                    .h(px(26.))
                    .px(px(6.))
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.shell.read(cx).send(Cmd::QuickMenu(crate::sys::menu::Quick::Sound));
                    }))
                    .rounded(px(8.))
                    .bg(mixa(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t, t))
                    .cursor_pointer()
                    .on_hover(self.hoverable("vol", cx))
                    .on_click(self.toggle(Popout::Volume, "vol", cx))
                    .on_scroll_wheel(cx.listener(move |_this, ev: &ScrollWheelEvent, _w, cx| {
                        let dy = match ev.delta {
                            ScrollDelta::Lines(p) => p.y,
                            ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
                        };
                        shell_e.update(cx, |s, cx| {
                            let cur = s.volume.map(|v| v.level).unwrap_or(0.0);
                            let next = (((cur + dy * 0.02) * 50.0).round() / 50.0).clamp(0.0, 1.0);
                            if let Some(v) = s.volume.as_mut() {
                                v.level = next;
                            }
                            s.send(Cmd::SetVolume(next));
                            cx.notify();
                        });
                    }))
                    .child(icon(vglyph, 14.0, theme::c(if vol.muted { theme::DIM() } else { theme::ON_SURFACE() })))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::c(theme::ON_SURFACE_VAR()))
                            .child(format!("{:.0}", level * 100.0)),
                    ),
            ))
            .when(!hidden.contains(&TaskbarElement::Network), |d| d.child(network))
            .child(settings)
    }

    /// Wi-Fi bars / Ethernet glyph. Click opens the network panel.
    fn network_chip(&self, cx: &mut Context<Self>, net: crate::sys::network::Net, open: bool) -> impl IntoElement + use<> {
        use crate::sys::network::NetKind;
        let hv = self.hover.get(&"net".into());
        let t = if open { 1.0 } else { hv };
        let color = match net.kind {
            NetKind::None => theme::DIM(),
            _ if !net.internet => theme::YELLOW(),
            _ => theme::ON_SURFACE(),
        };
        let glyph = match net.kind {
            NetKind::Ethernet => icon(ic::ETHERNET, 14.0, theme::c(color)).into_any_element(),
            NetKind::None => crate::ui::network::wifi_bars(0.0, color, 12.0).into_any_element(),
            _ => crate::ui::network::wifi_bars(net.bars as f32 / 5.0, color, 12.0).into_any_element(),
        };
        self.chip("net")
            .h(px(26.))
            .px(px(6.))
            .justify_center()
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                cx.stop_propagation();
                this.shell.read(cx).send(Cmd::QuickMenu(crate::sys::menu::Quick::Network));
            }))
            .rounded(px(8.))
            .bg(mixa(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t, t))
            .cursor_pointer()
            .on_hover(self.hoverable("net", cx))
            .on_click(self.toggle(Popout::Network, "net", cx))
            .child(glyph)
    }

    fn settings_chip(&self, cx: &mut Context<Self>, open: bool) -> impl IntoElement + use<> {
        let hv = self.hover.get(&"settings".into());
        let t = if open { 1.0 } else { hv };
        self.chip("settings")
            .h(px(26.))
            .px(px(6.))
            .justify_center()
            .rounded(px(8.))
            .bg(mixa(theme::BAR_CONTAINER(), theme::PRIMARY_CONT(), t, t))
            .cursor_pointer()
            .on_hover(self.hoverable("settings", cx))
            .on_click(self.toggle(Popout::Settings, "settings", cx))
            .child(icon(ic::SETTINGS, 14.0, theme::c(theme::ON_SURFACE())))
    }

    fn power_button(&self, cx: &mut Context<Self>, open: bool) -> impl IntoElement + use<> {
        let hv = self.hover.get(&"power".into());
        let t = if open { 1.0 } else { hv };
        self.chip("power")
            .w(px(CHIP_H))
            .justify_center()
            .bg(mix(theme::BAR_CONTAINER(), theme::ERROR_CONT(), t))
            .cursor_pointer()
            .on_hover(self.hoverable("power", cx))
            .on_click(self.toggle(Popout::Power, "power", cx))
            .child(icon(ic::POWER, 14.0, mix(theme::ON_SURFACE_VAR(), theme::ERROR(), t)))
    }
}

impl Render for Bar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dt = self.clock.tick();
        let shell_e = self.shell.clone();
        let shell = shell_e.read(cx);
        let cfg = shell.cfg.clone();
        let my_monitor = shell.monitors.get(self.monitor).map(|m| m.info.handle);
        let windows: Vec<WinInfo> = shell
            .windows
            .iter()
            .filter(|w| !cfg.apps_per_monitor || my_monitor.is_none_or(|m| w.monitor == m))
            .cloned()
            .collect();
        let active = shell.active;
        let flashing = shell.flashing.clone();
        let desktops = shell.desktops;
        let here = shell.popout_monitor == self.monitor;
        let popout = shell.popout.filter(|_| here);
        self.cpu.set(shell.stats.cpu);
        self.mem.set(shell.stats.mem);
        self.vol.set(shell.volume.map(|v| v.level).unwrap_or(0.0));
        self.glass.set(if shell.is_translucent(self.monitor) { 1.0 } else { 0.0 });
        let hidden = shell.hidden_taskbar_elements(self.monitor).to_vec();
        let enabled = |element| !hidden.contains(&element);
        let media_data = shell.media.clone();
        let volume = shell.volume;

        self.sync_dock(&windows, active, &flashing, cx);
        let attention = enabled(TaskbarElement::Dock) && self.dock_attention();

        let shell_btn = self.shell_button(cx);
        let launcher = self.launcher_button(cx, popout == Some(Popout::Launcher));
        let ws = self.workspaces(cx, desktops.count, desktops.current);
        let apps = self.dock_view(window.scale_factor(), cx);
        let clock = self.clock(cx, cfg.clock_24h, popout == Some(Popout::Dashboard));
        let media = self.media_chip(cx, media_data, popout == Some(Popout::Media));
        let net = shell_e.read(cx).network.clone();
        let status = self.status(
            cx, volume, net, popout == Some(Popout::Volume), popout == Some(Popout::Network),
            popout == Some(Popout::Settings), &hidden,
        );
        let stats = self.stats(cx, popout == Some(Popout::Performance));
        let power = self.power_button(cx, popout == Some(Popout::Power));

        // The media pill's visualizer is redrawn by a 30fps timer (see `new`),
        // not every display frame — that keeps three bars cheap while music plays.
        let moving = self.step(dt);
        if std::env::var_os("CAELUM_FRAMES").is_some() {
            self.frames.0 += 1;
            if moving {
                self.frames.1 += 1;
            }
            if self.frames_at.elapsed().as_secs_f32() >= 2.0 {
                let busy: Vec<String> = self.busy_springs();
                eprintln!("bar{} {} renders/2s, {} moving, attention={attention} busy={busy:?}", self.monitor, self.frames.0, self.frames.1);
                self.frames = (0, 0);
                self.frames_at = Instant::now();
            }
        }
        // (attention blinking is redrawn by the 30 fps timer in `new`)
        if moving {
            window.request_animation_frame();
        }

        // Intro: bar content slides up from the screen edge.
        let r = self.reveal.value;
        let lift = (1.0 - r) * cfg.bar_height;

        let cw = cfg.corner_width.max(0.0);
        let ch = if cw > 0.0 { cfg.corner_height.max(0.0) } else { 0.0 };
        let taper = cfg.corner_taper;
        // Fade the bar and its edge curves out completely on translucent screens.
        let glass = self.glass.value.clamp(0.0, 1.0);
        let surface = theme::ca(theme::BAR_SURFACE(), theme::SURFACE_ALPHA * (1.0 - glass));
        // Retro: the popouts' dithered waves run through the bar too
        // (not on translucent screens).
        // The bar's top edge is the field's origin (see `retro::screen_dither`).
        let bar_dither = (theme::retro() && glass < 0.99).then(|| {
            let w = f32::from(window.viewport_size().width);
            super::retro::screen_dither(
                super::retro::Screen::of(self.shell.read(cx), self.monitor),
                (0.0, 0.0),
                super::retro::Shape { w, h: cfg.bar_height, surface_h: cfg.bar_height, r_tl: 0.0, r_tr: 0.0 },
                theme::ca(theme::PRIMARY(), 0.06 * (1.0 - glass)),
                self.wave_image.clone(),
            )
        });
        let monitor = self.monitor;
        let menu_shell = self.shell.clone();

        div()
            .id("bar-root")
            .size_full()
            .relative()
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                menu_shell.read(cx).show_taskbar_menu(monitor);
            })
            .font_family(theme::font())
            .text_color(theme::c(theme::ON_SURFACE()))
            .child(
                // Curves where the bar meets the screen edges: they climb steeply up
                // the sides and wrap the corners of the windows above the bar.
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        if surface.a == 0.0 || cw < 0.5 || ch < 0.5 {
                            return;
                        }
                        let w = f32::from(bounds.size.width);
                        let curve = crate::sys::shell::edge_curve(cw, ch, taper, 160);
                        let mut b = PathBuilder::fill();
                        for mirror in [false, true] {
                            let fx = |x: f32| if mirror { w - x } else { x };
                            b.move_to(point(px(fx(0.0)), px(ch + 1.0)));
                            for (x, y) in &curve {
                                b.line_to(point(px(fx(*x)), px(*y)));
                            }
                            b.line_to(point(px(fx(0.0)), px(0.0)));
                            b.close();
                        }
                        if let Ok(path) = b.build() {
                            window.paint_path(path, surface);
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(ch + 1.0)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .w_full()
                    .h(px(cfg.bar_height))
                    .bg(surface)
                    .overflow_hidden()
                    .children(bar_dither)
                    .child(
                        div()
                            .relative()
                            .top(px(lift))
                            .opacity(r.clamp(0.0, 1.0))
                            .size_full()
                            .flex()
                            .items_center()
                            .px(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .gap(px(6.))
                                    .overflow_hidden()
                                    // the shell button sits apart, with some room before the rest
                                    // set apart by a separator like the one between pinned and open apps
                                    .when(enabled(TaskbarElement::Shell), |d| {
                                        d.child(shell_btn).child(div().flex_none().w(px(1.)).h(px(18.)).bg(theme::ca(theme::OUTLINE(), 0.8)))
                                    })
                                    .when(enabled(TaskbarElement::Launcher), |d| d.child(launcher))
                                    .when(enabled(TaskbarElement::Workspaces), |d| d.child(ws))
                                    .when(
                                        enabled(TaskbarElement::Dock)
                                            && (enabled(TaskbarElement::Launcher) || enabled(TaskbarElement::Workspaces)),
                                        |d| d.child(div().w(px(1.)).h(px(18.)).mx(px(2.)).bg(theme::ca(theme::OUTLINE(), 0.8))),
                                    )
                                    .when(enabled(TaskbarElement::Dock), |d| d.child(apps)),
                            )
                            .when(enabled(TaskbarElement::Clock), |d| {
                                d.child(div().flex().flex_none().items_center().child(clock))
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(6.))
                                    .when(enabled(TaskbarElement::Media), |d| d.children(media))
                                    .when(enabled(TaskbarElement::Performance), |d| d.child(stats))
                                    .child(status)
                                    .child(power),
                            ),
                    ),
            )
    }
}
