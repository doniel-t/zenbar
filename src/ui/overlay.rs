//! The overlay window (one per monitor) that hosts every popout. It is shown
//! only while a popout or a window preview is open. A blurred backdrop can
//! extend beneath a translucent bar.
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
/// Previews rise out of the bar quickly and settle with barely a bounce
/// (they appear on hover, so they mustn't feel slow or wobbly).
const PREVIEW_OPEN_CFG: SpringCfg = SpringCfg { stiffness: 560.0, damping: 42.0 };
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
    pub(crate) monitor: usize,
    popout_height_px: i32,
    full_backdrop: bool,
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
    /// Where each preview card is drawn (slides when the order changes).
    pub(crate) card_x: Springs<isize>,
    /// When the preview opened: the clock of its cards' cascade.
    pub(crate) cards_at: Instant,
    /// The preview card being dragged (set when the drag starts).
    pub(crate) drag_card: std::rc::Rc<std::cell::Cell<Option<isize>>>,
    /// Last seen frames of the previewed windows that are minimized.
    pub(crate) snaps: std::collections::HashMap<isize, crate::sys::snapshot::Snap>,
    /// The preview sits against the left screen edge: draw it as a corner panel.
    /// A preview or menu that would be pushed against the left screen edge:
    /// drawn as a corner panel growing out of that edge instead.
    left_corner: bool,
    /// Retro theme: the popout's current wave image.
    wave_image: super::retro::SharedWaveImage,
    blurred: Option<bool>,
    mixer_rows: usize,
    tray_count: usize,
    lang_count: usize,
    problem_count: usize,

    pub(crate) hover: Springs<SharedString>,
    /// Smooth state transitions (selection, toggles) and bouncy pops (check marks).
    pub(crate) springs: Springs<SharedString>,
    pub(crate) pops: Springs<SharedString>,
    /// When the current popout (or dashboard tab) appeared: the clock of
    /// every spawn-in animation. Restarts whenever `anim_key` changes.
    pub(crate) shown_at: std::time::Instant,
    anim_key: Option<(Popout, usize)>,

    // what each popout keeps while it's open
    pub(crate) launcher: super::launcher::LauncherState,
    pub(crate) dashboard: super::dashboard::DashboardState,
    pub(crate) kaomoji: super::settings::KaomojiState,
    pub(crate) menu: super::menu::MenuView,
    /// Power: the action waiting for its confirming second click.
    pub(crate) armed: Option<crate::sys::power::PowerAction>,
    /// Volume: the master slider while it's dragged.
    pub(crate) vol_drag: Spring,
    /// Network: the page of the Wi-Fi list.
    pub(crate) wifi_page: usize,

    _subs: Vec<Subscription>,
}

impl Overlay {
    pub fn new(
        shell: Entity<Shell>,
        monitor: usize,
        popout_height_px: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| super::text_field::TextField::new(super::launcher::PLACEHOLDER, cx));
        let subs = vec![
            cx.observe(&shell, |this: &mut Self, _, cx| this.on_shell_changed(cx)),
            cx.subscribe(&field, |this: &mut Self, _, ev: &super::text_field::FieldEvent, cx| {
                this.on_field_event(ev, cx)
            }),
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
            popout_height_px,
            full_backdrop: false,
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
            card_x: Springs::new(MORPH_CFG),
            cards_at: Instant::now(),
            drag_card: Default::default(),
            snaps: std::collections::HashMap::new(),
            left_corner: false,
            wave_image: Default::default(),
            blurred: None,
            mixer_rows: 0,
            tray_count: 0,
            lang_count: 0,
            problem_count: 0,
            hover: Springs::new(SpringCfg::QUICK),
            springs: Springs::new(SpringCfg::SMOOTH),
            pops: Springs::new(SpringCfg { stiffness: 420.0, damping: 36.0 }),
            shown_at: std::time::Instant::now(),
            anim_key: None,
            launcher: super::launcher::LauncherState::new(field),
            dashboard: Default::default(),
            kaomoji: Default::default(),
            menu: Default::default(),
            armed: None,
            vol_drag: Spring::new(0.0, SpringCfg::SMOOTH),
            wifi_page: 0,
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
            self.dashboard.tab = t;
        }
        let mut reset_launcher = false;
        match requested {
            Some(p) => {
                if self.shown != Some(p) {
                    let fresh = !self.visible || self.open.value < 0.15;
                    if !fresh {
                        // morphing from another popout: crossfade the content.
                        // Between two apps' previews it only dips, so the
                        // cards don't blink while the panel glides over.
                        let between_previews = p.is_preview() && self.shown.is_some_and(|o| o.is_preview());
                        self.content.snap(if between_previews { self.content.value.min(0.55) } else { 0.0 });
                        self.content.set(1.0);
                    } else {
                        self.content.snap(1.0);
                        if p.is_preview() {
                            self.cards_at = Instant::now();
                        }
                    }
                    self.shown = Some(p);
                    self.kaomoji.seed = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.subsec_nanos() as usize / 1000)
                        .unwrap_or(0);
                    self.kaomoji.changed_at = None;
                    self.armed = None;
                }
                if p == Popout::Launcher && epoch != self.launcher.epoch {
                    self.launcher.epoch = epoch;
                    reset_launcher = true;
                }
                self.open.cfg = if p.is_preview() { PREVIEW_OPEN_CFG } else { OPEN_CFG };
                self.open.set(1.0);
                // Previews never steal focus; real popouts take it (keyboard, Esc).
                let want_activate = !p.is_preview();
                // Blur only behind real popouts — previews keep the screen crisp.
                let want_blur = want_activate && s.cfg.blur;
                let full_backdrop = want_blur && s.is_translucent(self.monitor);
                if self.full_backdrop != full_backdrop
                    && let Some(m) = s.monitors.get(self.monitor)
                {
                    let mut rect = m.info.rect;
                    if !full_backdrop {
                        rect.bottom = rect.top + self.popout_height_px;
                    }
                    s.send(Cmd::SetClientBounds(hwnd, rect));
                    self.full_backdrop = full_backdrop;
                }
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
        if reset_launcher {
            self.reset_launcher(cx);
        }
        cx.notify();
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.shell.update(cx, |s, cx| s.close_popout(cx));
    }

    fn step(&mut self, dt: f32) -> bool {
        let mut m = false;
        for s in [
            &mut self.open,
            &mut self.x,
            &mut self.w,
            &mut self.h,
            &mut self.content,
            &mut self.launcher.sel_y,
            &mut self.vol_drag,
            &mut self.dashboard.tab_indicator,
            &mut self.launcher.gallery_scroll,
        ] {
            m |= s.step(dt);
        }
        m |= self.hover.step(dt);
        m |= self.springs.step(dt);
        m |= self.pops.step(dt);
        m |= self.card_x.step(dt);
        for g in &mut self.dashboard.gauges {
            m |= g.step(dt);
        }
        m
    }

    /// Linear spawn-in progress (0..1) of an element that starts `delay` s
    /// after the popout appeared and takes `dur` s.
    pub(crate) fn spawn_p(&self, delay: f32, dur: f32) -> f32 {
        ((self.shown_at.elapsed().as_secs_f32() * super::ANIM_SPEED - delay) / dur).clamp(0.0, 1.0)
    }

    pub(crate) fn hoverable(
        &self,
        id: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let key: SharedString = id.into();
        cx.listener(move |this, hovered: &bool, _w, cx| {
            this.hover.set(key.clone(), if *hovered { 1.0 } else { 0.0 });
            cx.notify();
        })
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" {
            cx.stop_propagation();
            if self.shown == Some(Popout::Launcher) && self.launcher_escape(cx) {
                return;
            }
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
        let size_of = |h: &isize, t: &Option<Thumb>| match t {
            Some(t) => Some(t.size),
            None => self.snaps.get(h).map(|s| s.size),
        };
        for (h, t) in &self.thumbs {
            if let Some((sw, sh)) = size_of(h, t) {
                th = th.min(max_w * sh / sw);
            }
        }
        let th = th.max(70.0);
        let cards = self
            .thumbs
            .iter()
            .map(|(h, t)| match size_of(h, t) {
                Some((sw, sh)) => (*h, (th * sw / sh).clamp(110.0, max_w), t.is_some()),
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
                let w: f32 =
                    cards.iter().map(|(_, tw, _)| tw + PV_PAD * 2.0).sum::<f32>() + PV_GAP * (cards.len() as f32 - 1.0);
                (w, th + PV_HEAD + PV_PAD)
            }
            Popout::Dashboard => super::dashboard::tab_size(self.dashboard.tab),
            Popout::Launcher => super::launcher_view::size(),
            Popout::Media => (800.0, 290.0),
            Popout::Menu => super::menu::menu_size(self.menu.items.as_slice()),
            Popout::Settings => super::settings::settings_size(self.tray_count, self.lang_count, self.problem_count),
            Popout::Volume => {
                // master volume + one row per app in the mixer
                use super::popouts::{MASTER_H, MIXER_MAX, MIXER_ROW_H};
                let n = self.mixer_rows.min(MIXER_MAX);
                let apps = if n > 0 { 25.0 + 22.0 + n as f32 * MIXER_ROW_H } else { 0.0 };
                (400.0, 36.0 + MASTER_H + apps)
            }
            Popout::Power => (320.0, 470.0),
            Popout::Network => (340.0, 560.0),
            Popout::Performance => (760.0, 290.0),
        }
    }

    /// Run every frame: once the mouse has left the overlay window, the
    /// preview is no longer hovered (no element hears about it).
    fn check_pointer_left(&mut self, window: &Window, cx: &mut Context<Self>) {
        if window.is_window_hovered() || !self.shown.is_some_and(|p| p.is_preview()) {
            return;
        }
        for (h, _) in &self.thumbs {
            for key in [format!("pv-card-{h}"), format!("pv-close-{h}")] {
                self.hover.set(key.into(), 0.0);
            }
        }
        if self.shell.read(cx).preview_card_hovered() {
            let shell = self.shell.clone();
            // not while rendering: the shell notifies every window
            cx.defer(move |cx| shell.update(cx, |s, cx| s.card_hover(false, cx)));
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
        self.snaps.clear();
        for h in group {
            let minimized = s.windows.iter().find(|w| w.hwnd == h).is_none_or(|w| w.minimized);
            if minimized && let Some(snap) = s.snapshots.get(&h) {
                self.snaps.insert(h, snap.clone());
            }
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
        self.check_pointer_left(window, cx);
        if !cx.has_active_drag() {
            self.drag_card.set(None);
        }
        let vw = f32::from(window.viewport_size().width);
        // The surface and thumbnails stay anchored to the top of the bar,
        // even when the overlay window stretches behind it.
        let vh = self.popout_height_px as f32 / window.scale_factor();
        let (radius, edge, dim) = {
            let c = &self.shell.read(cx).cfg;
            (c.radius, crate::sys::shell::edge_bulge(c.corner_width.max(0.0)), c.dim)
        };

        self.sync_thumbs(cx);
        self.mixer_rows = self.shell.read(cx).mixer.len();
        self.tray_count = self.shell.read(cx).tray.iter().filter(|i| !i.hidden).count();
        self.lang_count = self.shell.read(cx).keyboard.langs.len();
        self.problem_count = self.shell.read(cx).problems.len();
        if let Some(m) = &self.shell.read(cx).menu
            && self.menu.items != m.items
        {
            self.menu.items = m.items.clone();
            self.menu.images = m.images.clone();
        }

        if let Some(p) = self.shown {
            let (tw, mut th) = self.target_size(p);
            if matches!(p, Popout::Menu | Popout::Settings) {
                th = th.min(vh);
            }
            // the launcher always flies out of the middle of the bar
            let anchor = if p == Popout::Launcher { vw / 2.0 } else { self.shell.read(cx).anchor_x };
            let margin = FILLET + edge + 6.0;
            let cxp = anchor.clamp(tw / 2.0 + margin, (vw - tw / 2.0 - margin).max(tw / 2.0));
            // a preview or menu that would be pushed against the left edge hugs it instead
            self.left_corner = (p.is_preview() || p == Popout::Menu) && anchor < tw / 2.0 + margin;
            if self.open.value < 0.05 && self.open.target > 0.5 {
                // fresh open: start at the destination and grow out of the bar
                self.x.snap(cxp);
                // previews rise at their full width; the rest also grow wider
                self.w.snap(if p.is_preview() { tw } else { tw * 0.7 });
                self.h.snap(th);
            }
            self.x.set(cxp);
            self.w.set(tw);
            self.h.set(th);
        }

        if self.open.target > 0.5 && self.activated {
            // the launcher's text field takes the keyboard, everything else the overlay
            let want = if self.shown == Some(Popout::Launcher) {
                self.launcher.field.read(cx).focus.clone()
            } else {
                self.focus.clone()
            };
            if !want.is_focused(window) {
                window.focus(&want);
            }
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
        // Corner panels grow out of the matching screen edge.
        let corner_l = self.shown.is_some_and(|p| p.is_preview() || p == Popout::Menu) && self.left_corner;
        let corner_r = matches!(self.shown, Some(Popout::Power | Popout::Network | Popout::Settings));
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
        let is_preview_shown = self.shown.is_some_and(|p| p.is_preview());
        // a preview's cards fade in with their own cascade, so it shows early
        let (fade_from, fade_to) = if is_preview_shown { (0.1, 0.55) } else { (0.45, 0.95) };
        let content_alpha = smoothstep(fade_from, fade_to, open.min(1.0)) * self.content.value.clamp(0.0, 1.0);
        // Previews are laid out at their final size (never stretched while the
        // surface morphs), centered in it; the surface clips them.
        let (pv_w, pv_h) = if is_preview_shown { self.target_size(Popout::Preview(0)) } else { (w, h) };
        let pv_left = if is_preview_shown && !corner_l { (w - pv_w) / 2.0 } else { 0.0 };

        // Live thumbnails follow the surface every frame.
        if matches!(self.shown, Some(Popout::Preview(_))) && !self.thumbs.is_empty() {
            let scale = window.scale_factor();
            let (cards, th) = self.preview_layout();
            let offsets = self.card_offsets(&cards);
            let dragged = self.dragged_card();
            let clip = (left * scale, top * scale, (left + w) * scale, vh * scale);
            for (i, (((hwnd, t), (_, tw, _)), offset)) in self.thumbs.iter().zip(cards.iter()).zip(offsets).enumerate()
            {
                if let Some(t) = t {
                    let (reveal, rise) = self.card_reveal(i);
                    let tx = left + pv_left + offset + PV_PAD;
                    let ty = vh - pv_h + PV_HEAD + rise;
                    // while a card is dragged the others fade back, like their cards
                    let alpha = if dragged.is_some_and(|d| d != *hwnd) { 0.6 } else { 1.0 };
                    let dest = (tx * scale, ty * scale, tw * scale, th * scale);
                    t.update(dest, clip, content_alpha * alpha * reveal);
                }
            }
        }

        // Restart the spawn-in animations whenever a popout / tab appears.
        let anim_key = self.shown.map(|p| (p, if p == Popout::Dashboard { self.dashboard.tab } else { 0 }));
        if anim_key != self.anim_key {
            self.anim_key = anim_key;
            self.shown_at = std::time::Instant::now();
            // gauges sweep up from empty
            if matches!(anim_key, Some((Popout::Performance, _)) | Some((Popout::Dashboard, 0 | 2))) {
                for g in &mut self.dashboard.gauges {
                    g.snap(0.0);
                }
            }
        }

        let content = match self.shown {
            Some(Popout::Launcher) => self.launcher(window, cx).into_any_element(),
            Some(Popout::Dashboard) => self.dashboard_tabs(window, cx).into_any_element(),
            Some(Popout::Media) => div().size_full().p(px(12.)).child(self.media_tab(window, cx)).into_any_element(),
            Some(Popout::Volume) => self.volume(window, cx).into_any_element(),
            Some(Popout::Power) => self.power(window, cx).into_any_element(),
            Some(Popout::Network) => self.network_panel(cx).into_any_element(),
            Some(Popout::Settings) => self.settings(self.monitor, cx).into_any_element(),
            Some(Popout::Menu) => self.menu_view(cx).into_any_element(),
            Some(Popout::Performance) => {
                div().size_full().p(px(12.)).child(self.performance_tab(cx)).into_any_element()
            }
            Some(Popout::Preview(_)) => {
                let (cards, _) = self.preview_layout();
                self.preview_cards(cards, cx).into_any_element()
            }
            None => div().into_any_element(),
        };

        // Continuous frames while open (caret, media progress, live preview).
        if moving || self.open.target > 0.5 {
            window.request_animation_frame();
        }

        let surface_color = theme::ca(theme::BAR_SURFACE(), theme::SURFACE_ALPHA);
        let is_preview = self.shown.is_some_and(|p| p.is_preview());

        // Retro theme: the shared dithered waves behind the content.
        let retro_dither = (theme::current().retro_effects() && !is_preview && self.shown.is_some()).then(|| {
            let shape = super::retro::Shape {
                w,
                h,
                surface_h: sh,
                r_tl: if corner_l { 0.0 } else { r_top },
                r_tr: if corner_r { 0.0 } else { r_top },
            };
            // the content canvas's top-left, relative to the bar's top edge
            super::retro::screen_dither(
                super::retro::Screen::of(self.shell.read(cx), self.monitor),
                (left, -h),
                shape,
                theme::ca(theme::PRIMARY(), 0.06),
                self.wave_image.clone(),
            )
        });

        div()
            .id("overlay-root")
            .size_full()
            .relative()
            .font_family(theme::font())
            .text_color(theme::c(theme::ON_SURFACE()))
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
                            b.arc_to(
                                point(px(fillet), px(fillet)),
                                px(0.),
                                false,
                                true,
                                point(px(left - fillet), px(vh)),
                            );
                            b.close();
                        };
                        let bottom_right = |b: &mut PathBuilder| {
                            b.move_to(point(px(right + fillet), px(vh)));
                            b.line_to(point(px(right), px(vh)));
                            b.line_to(point(px(right), px(vh - fillet)));
                            b.arc_to(
                                point(px(fillet), px(fillet)),
                                px(0.),
                                false,
                                false,
                                point(px(right + fillet), px(vh)),
                            );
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
                    // GPUI's hover goes stale once the mouse leaves the window,
                    // so moving over the surface claims it too (see `check_pointer_left`)
                    .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _w, cx| {
                        if is_preview && !this.shell.read(cx).preview_card_hovered() {
                            this.shell.update(cx, |s, cx| s.card_hover(true, cx));
                        }
                    }))
                    .on_hover(cx.listener(move |this, hovered: &bool, _w, cx| {
                        // dragging a card reports "not hovered": the preview stays
                        if is_preview && (*hovered || !cx.has_active_drag()) {
                            this.shell.update(cx, |s, cx| s.card_hover(*hovered, cx));
                        }
                    }))
                    .children(retro_dither)
                    .child(
                        // content is laid out at its full size and anchored to the
                        // bottom, so the growing surface reveals it from the bar up.
                        div()
                            .absolute()
                            .left(px(pv_left))
                            .bottom(px(0.))
                            .w(px(pv_w))
                            .h(px(pv_h))
                            .opacity(content_alpha)
                            .child(content),
                    ),
            )
    }
}
