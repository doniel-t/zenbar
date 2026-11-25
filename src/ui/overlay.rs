//! The overlay window (one per monitor) that hosts every popout. It is a
//! strip sitting right on top of the bar; it is shown only while a popout or
//! a window preview is open.
//!
//! There is a single popout "surface" that grows up out of the bar (joined to
//! it with concave fillets, so bar + popout read as one shape) and morphs its
//! position and size when you switch between popouts or hover other apps.

use super::Springs;
use crate::anim::{Clock, Spring, SpringCfg};
use crate::state::{Popout, Shell};
use crate::sys::Cmd;
use crate::sys::thumb::Thumb;
use crate::theme;
use gpui::*;
use std::time::Instant;

const OPEN_CFG: SpringCfg = SpringCfg { stiffness: 420.0, damping: 31.0 }; // ~4% overshoot
const CLOSE_CFG: SpringCfg = SpringCfg { stiffness: 700.0, damping: 54.0 };
const MORPH_CFG: SpringCfg = SpringCfg { stiffness: 460.0, damping: 36.0 };
const FILLET: f32 = 16.0;

// preview card layout
pub(crate) const PV_PAD: f32 = 8.0;
pub(crate) const PV_HEAD: f32 = 36.0;
pub(crate) const PV_GAP: f32 = 6.0;
const PV_MAX_W: f32 = 320.0;
const PV_MAX_H: f32 = 190.0;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub struct Overlay {
    pub(crate) shell: Entity<Shell>,
    monitor: usize,
    pub(crate) focus: FocusHandle,
    clock: Clock,
    pub(crate) started: Instant,

    open: Spring,
    x: Spring,
    w: Spring,
    h: Spring,
    pub(crate) content: Spring,
    shown: Option<Popout>,
    visible: bool,
    activated: bool,
    was_active: bool,
    /// One live thumbnail per window of the previewed app (None = minimized).
    thumbs: Vec<(isize, Option<Thumb>)>,
    blurred: Option<bool>,
    pub(crate) dash_tab: usize,
    pub(crate) wifi_page: usize,
    /// Entries of the menu being shown (kept while it animates closed).
    pub(crate) menu_items: Vec<crate::sys::menu::MenuItem>,
    pub(crate) menu_images: Vec<Option<std::sync::Arc<RenderImage>>>,
    pub(crate) tab_ind: Spring,
    pub(crate) gauges: [Spring; 3],
    mixer_rows: usize,
    tray_count: usize,

    pub(crate) hover: Springs<SharedString>,

    // launcher
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) sel_y: Spring,
    pub(crate) scroll: usize,
    pub(crate) launcher_epoch: u64,
    pub(crate) usage: crate::sys::apps::Usage,

    // power
    pub(crate) armed: Option<crate::sys::power::PowerAction>,

    // dashboard
    pub(crate) month_offset: i32,

    pub(crate) vol_drag: Spring,

    _subs: Vec<Subscription>,
}

impl Overlay {
    pub fn new(shell: Entity<Shell>, monitor: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = vec![
            cx.observe(&shell, |this: &mut Self, _, cx| this.on_shell_changed(cx)),
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if window.is_window_active() {
                    this.was_active = true;
                } else if this.was_active {
                    this.was_active = false;
                    let monitor = this.monitor;
                    this.shell.update(cx, |s, cx| {
                        if let Some(p) = s.popout.filter(|_| s.popout_monitor == monitor) {
                            s.closed_by_blur = Some((p, Instant::now()));
                            s.close_popout(cx);
                        }
                    });
                }
            }),
        ];
        Self {
            shell,
            monitor,
            focus: cx.focus_handle(),
            clock: Clock::new(),
            started: Instant::now(),
            open: Spring::new(0.0, OPEN_CFG),
            x: Spring::new(0.0, MORPH_CFG),
            w: Spring::new(0.0, MORPH_CFG),
            h: Spring::new(0.0, MORPH_CFG),
            content: Spring::new(1.0, SpringCfg::QUICK),
            shown: None,
            visible: false,
            activated: false,
            was_active: false,
            thumbs: Vec::new(),
            blurred: None,
            dash_tab: 0,
            wifi_page: 0,
            menu_items: Vec::new(),
            menu_images: Vec::new(),
            tab_ind: Spring::new(0.0, SpringCfg::BOUNCY),
            gauges: [Spring::new(0.0, SpringCfg::GENTLE); 3],
            mixer_rows: 0,
            tray_count: 0,
            hover: Springs::new(SpringCfg::QUICK),
            query: String::new(),
            selected: 0,
            sel_y: Spring::new(0.0, SpringCfg::BOUNCY),
            scroll: 0,
            launcher_epoch: 0,
            usage: crate::sys::apps::Usage::load(),
            armed: None,
            month_offset: 0,
            vol_drag: Spring::new(0.0, SpringCfg::SMOOTH),
            _subs: subs,
        }
    }

    fn my_hwnd(&self, s: &Shell) -> isize {
        s.monitors.get(self.monitor).map(|m| m.overlay_hwnd).unwrap_or(0)
    }

    fn on_shell_changed(&mut self, cx: &mut Context<Self>) {
        let s = self.shell.read(cx);
        let requested = s.popout.filter(|_| s.popout_monitor == self.monitor);
        let hwnd = self.my_hwnd(s);
        let epoch = s.launcher_epoch;
        if let Some(t) = s.dash_tab_request {
            self.dash_tab = t;
        }
        match requested {
            Some(p) => {
                if self.shown != Some(p) {
                    let fresh = !self.visible || self.open.value < 0.15;
                    if !fresh {
                        // morphing from another popout: crossfade the content
                        self.content.snap(0.0);
                        self.content.set(1.0);
                    } else {
                        self.content.snap(1.0);
                    }
                    self.shown = Some(p);
                    self.armed = None;
                }
                if p == Popout::Launcher && epoch != self.launcher_epoch {
                    self.launcher_epoch = epoch;
                    self.query.clear();
                    self.selected = 0;
                    self.scroll = 0;
                    self.sel_y.snap(0.0);
                }
                self.open.cfg = OPEN_CFG;
                self.open.set(1.0);
                // Previews never steal focus; real popouts take it (keyboard, Esc).
                let want_activate = !p.is_preview();
                // Blur only behind real popouts — previews keep the screen crisp.
                let want_blur = want_activate && s.cfg.blur;
                if self.blurred != Some(want_blur) {
                    self.blurred = Some(want_blur);
                    s.send(Cmd::Accent(hwnd, want_blur));
                }
                if !self.visible || (want_activate && !self.activated) {
                    self.visible = true;
                    self.activated = want_activate;
                    if want_activate {
                        self.was_active = false;
                    }
                    s.send(Cmd::ShowWindow(hwnd, want_activate));
                    // keep this monitor's bar (and its edge curves) above the blur
                    if let Some(m) = s.monitors.get(self.monitor) {
                        s.send(Cmd::Raise(m.bar_hwnd));
                    }
                }
            }
            None => {
                self.open.cfg = CLOSE_CFG;
                self.open.set(0.0);
            }
        }
        cx.notify();
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.shell.update(cx, |s, cx| s.close_popout(cx));
    }

    fn step(&mut self, dt: f32) -> bool {
        let mut m = false;
        for s in [&mut self.open, &mut self.x, &mut self.w, &mut self.h, &mut self.content, &mut self.sel_y, &mut self.vol_drag, &mut self.tab_ind] {
            m |= s.step(dt);
        }
        m |= self.hover.step(dt);
        for g in &mut self.gauges {
            m |= g.step(dt);
        }
        m
    }

    pub(crate) fn hoverable(&self, id: impl Into<SharedString>, cx: &mut Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let key: SharedString = id.into();
        cx.listener(move |this, hovered: &bool, _w, cx| {
            this.hover.set(key.clone(), if *hovered { 1.0 } else { 0.0 });
            cx.notify();
        })
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" {
            self.close(cx);
            return;
        }
        if self.shown == Some(Popout::Launcher) {
            self.launcher_key(ev, window, cx);
        }
    }

    /// Preview layout: each window's thumbnail width, and the shared height.
    pub(crate) fn preview_layout(&self) -> (Vec<(isize, f32, bool)>, f32) {
        let n = self.thumbs.len().max(1) as f32;
        let max_w = PV_MAX_W.min(1000.0 / n - PV_PAD * 2.0 - PV_GAP).max(110.0);
        let mut th = PV_MAX_H;
        for (_, t) in &self.thumbs {
            if let Some(t) = t {
                let (sw, sh) = t.size;
                th = th.min(max_w * sh / sw);
            }
        }
        let th = th.max(70.0);
        let cards = self
            .thumbs
            .iter()
            .map(|(h, t)| match t {
                Some(t) => (*h, (th * t.size.0 / t.size.1).clamp(110.0, max_w), true),
                None => (*h, 150.0f32.min(max_w), false),
            })
            .collect();
        (cards, th)
    }

    /// Target size of the current popout (previews follow the windows' aspect).
    fn target_size(&self, p: Popout) -> (f32, f32) {
        match p {
            Popout::Preview(_) => {
                let (cards, th) = self.preview_layout();
                if cards.is_empty() {
                    return (240.0, 110.0);
                }
                let w: f32 = cards.iter().map(|(_, tw, _)| tw + PV_PAD * 2.0).sum::<f32>() + PV_GAP * (cards.len() as f32 - 1.0);
                (w, th + PV_HEAD + PV_PAD)
            }
            Popout::Dashboard => super::dashboard::tab_size(self.dash_tab),
            Popout::Media => (800.0, 290.0),
            Popout::Menu => super::menu::menu_size(self.menu_items.as_slice()),
            Popout::Tray => {
                use super::popouts::{TRAY_CELL, TRAY_COLS, TRAY_GAP, TRAY_HEAD, TRAY_PAD};
                let n = self.tray_count.max(1);
                let rows = n.div_ceil(TRAY_COLS) as f32;
                let w = TRAY_PAD * 2.0 + TRAY_COLS as f32 * TRAY_CELL + (TRAY_COLS as f32 - 1.0) * TRAY_GAP;
                (w, TRAY_PAD * 2.0 + TRAY_HEAD + rows * TRAY_CELL + (rows - 1.0) * TRAY_GAP)
            }
            Popout::Volume => {
                // master volume + one row per app in the mixer
                use super::popouts::{MASTER_H, MIXER_MAX, MIXER_ROW_H};
                let n = self.mixer_rows.min(MIXER_MAX);
                let apps = if n > 0 { 25.0 + 22.0 + n as f32 * MIXER_ROW_H } else { 0.0 };
                (400.0, 36.0 + MASTER_H + apps)
            }
            _ => p.size(),
        }
    }

    fn sync_thumbs(&mut self, cx: &mut Context<Self>) {
        let s = self.shell.read(cx);
        let group: Vec<isize> = match self.shown {
            Some(Popout::Preview(_)) if self.visible => s.preview_group.clone(),
            _ => Vec::new(),
        };
        let dest = self.my_hwnd(s);
        let mut old = std::mem::take(&mut self.thumbs);
        for h in group {
            let minimized = s.windows.iter().find(|w| w.hwnd == h).is_none_or(|w| w.minimized);
            let existing = old.iter().position(|(x, _)| *x == h).map(|i| old.remove(i));
            let thumb = match existing {
                Some((_, Some(t))) if !minimized => Some(t),
                _ if minimized => None,
                _ => Thumb::new(dest, h),
            };
            self.thumbs.push((h, thumb));
        }
        // dropped thumbnails unregister themselves (Drop)
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dt = self.clock.tick();
        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let (radius, edge, dim) = {
            let c = &self.shell.read(cx).cfg;
            (c.radius, crate::sys::shell::edge_bulge(c.corner_width.max(0.0)), c.dim)
        };

        self.sync_thumbs(cx);
        self.mixer_rows = self.shell.read(cx).mixer.len();
        self.tray_count = self.shell.read(cx).tray.iter().filter(|i| !i.hidden).count();
        if let Some(m) = &self.shell.read(cx).menu {
            if self.menu_items != m.items {
                self.menu_items = m.items.clone();
                self.menu_images = m.images.clone();
            }
        }

        if let Some(p) = self.shown {
            let (tw, th) = self.target_size(p);
            let anchor = self.shell.read(cx).anchor_x;
            let margin = FILLET + edge + 6.0;
            let cxp = anchor.clamp(tw / 2.0 + margin, (vw - tw / 2.0 - margin).max(tw / 2.0));
            if self.open.value < 0.05 && self.open.target > 0.5 {
                // fresh open: start at the destination and grow out of the bar
                self.x.snap(cxp);
                self.w.snap(tw * 0.7);
                self.h.snap(th);
            }
            self.x.set(cxp);
            self.w.set(tw);
            self.h.set(th);
        }

        if self.open.target > 0.5 && self.activated && !self.focus.is_focused(window) {
            window.focus(&self.focus);
        }

        let moving = self.step(dt);
        let open = self.open.value.max(0.0);

        // Fully closed: hide the window so it doesn't eat clicks.
        if self.visible && self.open.target < 0.5 && self.open.value < 0.005 {
            self.visible = false;
            self.activated = false;
            self.shown = None;
            self.thumbs.clear();
            let s = self.shell.read(cx);
            s.send(Cmd::HideWindow(self.my_hwnd(s)));
        }

        // ---- geometry -------------------------------------------------------
        let (w, h) = (self.w.value.max(1.0), self.h.value.max(1.0));
        let sh = (h * open).max(0.0); // surface height grows out of the bar
        // The launcher lives in the bottom-left corner and the power panel in the
        // bottom-right one: flush with the screen edge, growing out of the corner.
        let corner_l = self.shown == Some(Popout::Launcher);
        let corner_r = matches!(self.shown, Some(Popout::Power | Popout::Network));
        let corner = corner_l || corner_r;
        let left = if corner_l {
            0.0
        } else if corner_r {
            vw - w
        } else {
            self.x.value - w / 2.0
        };
        let top = vh - sh;
        let r_top = radius.min(sh / 2.0).min(w / 2.0);
        let fillet = FILLET.min(sh);
        let edge_fillet = if corner { (FILLET * 1.5).min(top.max(0.0)).min(sh) } else { 0.0 };
        let content_alpha = smoothstep(0.45, 0.95, open.min(1.0)) * self.content.value.clamp(0.0, 1.0);

        // Live thumbnails follow the surface every frame.
        if matches!(self.shown, Some(Popout::Preview(_))) && !self.thumbs.is_empty() {
            let scale = window.scale_factor();
            let (cards, th) = self.preview_layout();
            let (tw_total, th_total) = self.target_size(Popout::Preview(0));
            let (sx, sy) = (w / tw_total.max(1.0), h / th_total.max(1.0));
            let mut x = left;
            for ((_, t), (_, tw, _)) in self.thumbs.iter().zip(cards.iter()) {
                if let Some(t) = t {
                    let tx = x + PV_PAD * sx;
                    let ty = vh - h + PV_HEAD * sy;
                    let (tww, thh) = ((tw * sx).max(1.0), (th * sy).max(1.0));
                    let crop = ((top - ty) / thh).max(0.0);
                    t.update((tx * scale, ty * scale, tww * scale, thh * scale), crop, content_alpha);
                }
                x += (tw + PV_PAD * 2.0 + PV_GAP) * sx;
            }
        }

        let content = match self.shown {
            Some(Popout::Launcher) => self.launcher(window, cx).into_any_element(),
            Some(Popout::Dashboard) => self.dashboard_tabs(window, cx).into_any_element(),
            Some(Popout::Media) => div().size_full().p(px(12.)).child(self.media_tab(window, cx)).into_any_element(),
            Some(Popout::Volume) => self.volume(window, cx).into_any_element(),
            Some(Popout::Power) => self.power(window, cx).into_any_element(),
            Some(Popout::Network) => self.network_panel(cx).into_any_element(),
            Some(Popout::Tray) => self.tray(cx).into_any_element(),
            Some(Popout::Menu) => self.menu_view(cx).into_any_element(),
            Some(Popout::Performance) => div().size_full().p(px(12.)).child(self.performance_tab(cx)).into_any_element(),
            Some(Popout::Preview(_)) => {
                let (cards, _) = self.preview_layout();
                let (tw_total, _) = self.target_size(Popout::Preview(0));
                self.preview_cards(cards, w / tw_total.max(1.0), cx).into_any_element()
            }
            None => div().into_any_element(),
        };

        // Continuous frames while open (caret, media progress, live preview).
        if moving || self.open.target > 0.5 {
            window.request_animation_frame();
        }

        let surface_color = theme::ca(theme::SURFACE, theme::SURFACE_ALPHA);
        let is_preview = self.shown.is_some_and(|p| p.is_preview());

        div()
            .id("overlay-root")
            .size_full()
            .relative()
            .font_family(theme::FONT)
            .text_color(theme::c(theme::ON_SURFACE))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| this.close(cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _: &MouseDownEvent, _w, cx| this.close(cx)))
            // darken the (blurred) screen behind the popout
            .bg(theme::ca(0x000000, if is_preview { 0.0 } else { dim * open.clamp(0.0, 1.0) }))
            .child(
                // concave fillets joining the surface to the bar
                canvas(
                    |_, _, _| {},
                    move |_bounds, _, window, _cx| {
                        if sh < 0.5 || fillet < 0.5 {
                            return;
                        }
                        let right = left + w;
                        let mut b = PathBuilder::fill();
                        let bottom_left = |b: &mut PathBuilder| {
                            b.move_to(point(px(left - fillet), px(vh)));
                            b.line_to(point(px(left), px(vh)));
                            b.line_to(point(px(left), px(vh - fillet)));
                            b.arc_to(point(px(fillet), px(fillet)), px(0.), false, true, point(px(left - fillet), px(vh)));
                            b.close();
                        };
                        let bottom_right = |b: &mut PathBuilder| {
                            b.move_to(point(px(right + fillet), px(vh)));
                            b.line_to(point(px(right), px(vh)));
                            b.line_to(point(px(right), px(vh - fillet)));
                            b.arc_to(point(px(fillet), px(fillet)), px(0.), false, false, point(px(right + fillet), px(vh)));
                            b.close();
                        };
                        let f = edge_fillet;
                        if corner_l {
                            // concave curve running up the left screen edge
                            if f > 0.5 {
                                b.move_to(point(px(0.), px(top - f)));
                                b.line_to(point(px(0.), px(top + 0.5)));
                                b.line_to(point(px(f), px(top + 0.5)));
                                b.line_to(point(px(f), px(top)));
                                b.arc_to(point(px(f), px(f)), px(0.), false, true, point(px(0.), px(top - f)));
                                b.close();
                            }
                            bottom_right(&mut b);
                        } else if corner_r {
                            // mirrored: up the right screen edge
                            if f > 0.5 {
                                b.move_to(point(px(vw), px(top - f)));
                                b.line_to(point(px(vw), px(top + 0.5)));
                                b.line_to(point(px(vw - f), px(top + 0.5)));
                                b.line_to(point(px(vw - f), px(top)));
                                b.arc_to(point(px(f), px(f)), px(0.), false, false, point(px(vw), px(top - f)));
                                b.close();
                            }
                            bottom_left(&mut b);
                        } else {
                            bottom_left(&mut b);
                            bottom_right(&mut b);
                        }
                        if let Ok(path) = b.build() {
                            window.paint_path(path, surface_color);
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(
                div()
                    .id("popout-surface")
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w))
                    .h(px(sh.max(0.0)))
                    .rounded_tl(px(if corner_l { 0.0 } else { r_top }))
                    .rounded_tr(px(if corner_r { 0.0 } else { r_top }))
                    .bg(surface_color)
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_hover(cx.listener(move |this, hovered: &bool, _w, cx| {
                        if is_preview {
                            this.shell.update(cx, |s, cx| s.card_hover(*hovered, cx));
                        }
                    }))
                    .child(
                        // content is laid out at its full size and anchored to the
                        // bottom, so the growing surface reveals it from the bar up.
                        div()
                            .absolute()
                            .left(px(0.))
                            .bottom(px(0.))
                            .w(px(w))
                            .h(px(h))
                            .opacity(content_alpha)
                            .child(content),
                    ),
            )
    }
}

