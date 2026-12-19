//! The dock part of the bar: the taskbar's pinned apps | the other windows
//! open on this monitor, in one row right on the bar. Icons only, drag & drop
//! to reorder (order is saved), and a dock-style magnification on hover.

use super::{Bar, CHIP_H, probe};
use crate::anim::{Spring, SpringCfg};
use crate::sys::Cmd;
use crate::sys::shell::Hwnd;
use crate::sys::windows_list::WinInfo;
use crate::theme;
use crate::ui::mix;
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::sync::Arc;

mod hover;

const SLOT: f32 = 38.0;
const ICON: f32 = 24.0;
/// The hover has two parts. The icon under the mouse *pops*: it grows and
/// lifts on its own fast, slightly springy curve, so it answers at once and
/// lands with a little bounce. Around it a *wave* follows the cursor across
/// the row: the next icon on each side rises clearly, the one after a little,
/// and the wave glides smoothly as the mouse moves along.
///
/// How far (px) the wave reaches from the cursor (a Gaussian: the direct
/// neighbours, one slot away, get ~70% of it, the next ones ~20%). With the
/// pop on top, the hovered icon ends up ~15% bigger than its neighbours.
const MAG_REACH: f32 = 62.0;
/// Extra icon scale from the wave, right under the cursor.
const MAG_SCALE: f32 = 0.29;
/// How much the wave lifts icons (px; capped so icons stay inside the bar).
const MAG_LIFT: f32 = 2.6;
/// The wave: fast and critically damped, so it never wobbles.
const MAG_CFG: SpringCfg = SpringCfg { stiffness: 520.0, damping: 45.0 };
/// Extra scale and lift (px) of the popped icon, on top of the wave: enough
/// to lead the wave (with its highlight and bounce), not to dwarf the rest.
const POP_SCALE: f32 = 0.09;
const POP_LIFT: f32 = 1.4;
/// The pop: quick, with a slight overshoot (~8%) so it lands with a bounce.
const POP_CFG: SpringCfg = SpringCfg { stiffness: 640.0, damping: 32.0 };
/// The cursor the wave follows is smoothed (very fast, critically damped)
/// so jittery mouse events never make the icons twitch.
pub(super) const CURSOR_CFG: SpringCfg = SpringCfg { stiffness: 1400.0, damping: 75.0 };
/// The line between pinned apps and other open windows.
const SEP_W: f32 = 1.0;
const SEP_MARGIN: f32 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Group {
    Pinned,
    Open,
}

pub(super) struct DockItem {
    /// Unique element id ("p:<name>" for pinned, "w:<hwnd>" for windows).
    id: String,
    /// Key used for the saved order ("p:<name>" / "o:<exe>").
    order_key: String,
    group: Group,
    windows: Vec<WinInfo>,
    icon: Option<Arc<RenderImage>>,
    /// Shown (crossfaded in) while the app is focused.
    icon_color: Option<Arc<RenderImage>>,
    name: String,
    lnk: Option<String>,
    appear: Spring,
    active: Spring,
    attention: Spring,
    mag: Spring,
    dying: bool,
    /// The app's own taskbar overlay badge image, if it set one.
    overlay: Option<Arc<RenderImage>>,
    /// The unread count in the app's window title, if any.
    badge: Option<u32>,
    /// 0..1 while the mouse button is held on the icon.
    press: Spring,
    /// Set when a pinned app is launched: it bounces until a window appears.
    launching: Option<std::time::Instant>,
    /// 0..1 while this app's preview is open: the icon stays highlighted.
    linked: Spring,
    /// 0..1 (overshooting a little) while the mouse is on this icon.
    pop: Spring,
}

/// An app's badge, gathered from its windows.
#[derive(Default)]
pub(super) struct Badges {
    overlay: Option<Arc<RenderImage>>,
    count: Option<u32>,
}

/// One dock icon as the current windows / pins want it (before springs are attached).
struct Wanted {
    id: String,
    order_key: String,
    group: Group,
    windows: Vec<WinInfo>,
    icon: Option<Arc<RenderImage>>,
    icon_color: Option<Arc<RenderImage>>,
    name: String,
    lnk: Option<String>,
    badges: Badges,
}

/// What travels with the cursor while dragging an icon.
#[derive(Clone)]
pub(super) struct DragApp {
    order_key: String,
    group: Group,
    icon: Option<Arc<RenderImage>>,
}

impl Render for DragApp {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size(px(SLOT))
            .rounded(px(11.))
            .bg(theme::ca(theme::CONTAINER_HIGHEST(), 0.9))
            .flex()
            .items_center()
            .justify_center()
            .when_some(self.icon.clone(), |d, i| d.child(img(i).size(px(ICON * 1.2))))
    }
}

impl Bar {
    /// Rebuild the dock from the current windows / pins, keeping each item's
    /// springs so everything animates instead of popping.
    pub(super) fn sync_dock(&mut self, windows: &[WinInfo], active: Hwnd, flashing: &[Hwnd], cx: &App) {
        let shell = self.shell.read(cx);
        let mut pinned = shell.pinned.clone();
        let rank = |k: &str| shell.order_rank(k);
        pinned.sort_by_key(|p| rank(&p.key()));

        // An app's badge (its overlay image, or the count in its title) from
        // any of the given windows.
        let badges = |wins: &mut dyn Iterator<Item = &WinInfo>| -> Badges {
            let mut b = Badges::default();
            for w in wins {
                b.overlay = b.overlay.or_else(|| shell.overlays.get(&w.hwnd).and_then(|o| o.icon.clone()));
                b.count = b.count.or(w.badge);
            }
            b
        };
        let mut desired: Vec<Wanted> = Vec::new();
        let mut claimed: Vec<Hwnd> = Vec::new();
        for p in &pinned {
            let mut wins: Vec<WinInfo> = windows.iter().filter(|w| p.matches(&w.exe)).cloned().collect();
            // in the order the user dragged the preview cards into
            wins.sort_by_key(|w| shell.window_rank(w.hwnd));
            claimed.extend(wins.iter().map(|w| w.hwnd));
            let icon = p.icon.clone().or_else(|| wins.first().and_then(|w| w.icon.clone()));
            let icon_color = p.icon_color.clone().or_else(|| wins.first().and_then(|w| w.icon_color.clone()));
            // a pinned app shows its badge on every screen, also where it has no window
            let badges = badges(&mut shell.windows.iter().filter(|w| p.matches(&w.exe)));
            desired.push(Wanted {
                id: p.key(),
                order_key: p.key(),
                group: Group::Pinned,
                windows: wins,
                icon,
                icon_color,
                name: p.name.clone(),
                lnk: Some(p.lnk.clone()),
                badges,
            });
        }
        let mut open: Vec<&WinInfo> = windows.iter().filter(|w| !claimed.contains(&w.hwnd)).collect();
        open.sort_by(|a, b| {
            let (ka, kb) = (format!("o:{}", a.exe.to_lowercase()), format!("o:{}", b.exe.to_lowercase()));
            rank(&ka).cmp(&rank(&kb)).then_with(|| ka.cmp(&kb)).then(a.hwnd.cmp(&b.hwnd))
        });
        for w in open {
            desired.push(Wanted {
                id: format!("w:{}", w.hwnd),
                order_key: format!("o:{}", w.exe.to_lowercase()),
                group: Group::Open,
                windows: vec![w.clone()],
                icon: w.icon.clone(),
                icon_color: w.icon_color.clone(),
                name: w.app_name.clone(),
                lnk: None,
                badges: badges(&mut std::iter::once(w)),
            });
        }

        let previewed: Vec<Hwnd> = match shell.popout {
            Some(p) if p.is_preview() && shell.popout_monitor == self.monitor => shell.preview_group.clone(),
            _ => Vec::new(),
        };
        let mut old = std::mem::take(&mut self.dock);
        let mut next: Vec<DockItem> = Vec::with_capacity(desired.len());
        for want in desired {
            let Wanted { id, order_key, group, windows: wins, icon, icon_color, name, lnk, badges: badge } = want;
            let mut item = match old.iter().position(|i| i.id == id) {
                Some(p) => old.remove(p),
                None => {
                    let mut appear = Spring::new(0.0, SpringCfg::BOUNCY);
                    appear.set(1.0);
                    DockItem {
                        id: id.clone(),
                        order_key: order_key.clone(),
                        group,
                        windows: Vec::new(),
                        icon: None,
                        icon_color: None,
                        name: String::new(),
                        lnk: None,
                        appear,
                        active: Spring::new(0.0, SpringCfg::SMOOTH),
                        attention: Spring::new(0.0, SpringCfg::BOUNCY),
                        mag: Spring::new(0.0, MAG_CFG),
                        dying: false,
                        overlay: None,
                        badge: None,
                        press: Spring::new(0.0, SpringCfg::BOUNCY),
                        launching: None,
                        linked: Spring::new(0.0, SpringCfg::SMOOTH),
                        pop: Spring::new(0.0, POP_CFG),
                    }
                }
            };
            let is_active = wins.iter().any(|w| w.hwnd == active && !w.minimized);
            item.linked.set(if wins.iter().any(|w| previewed.contains(&w.hwnd)) { 1.0 } else { 0.0 });
            item.overlay = badge.overlay;
            item.badge = badge.count;
            let wants = item.badge.is_some() || wins.iter().any(|w| flashing.contains(&w.hwnd));
            item.active.set(if is_active { 1.0 } else { 0.0 });
            // an app's own badge is shown steadily (also while focused, like
            // Windows); only badge-less apps asking for attention blink
            item.attention.set(if item.overlay.is_some() || (wants && !is_active) { 1.0 } else { 0.0 });
            item.appear.set(1.0);
            item.dying = false;
            item.order_key = order_key;
            item.windows = wins;
            item.icon = icon;
            item.icon_color = icon_color;
            item.name = name;
            item.lnk = lnk;
            next.push(item);
        }
        // Closed windows shrink away where they were instead of vanishing.
        for (i, mut it) in old.into_iter().enumerate() {
            if !it.dying {
                it.dying = true;
                it.appear.set(0.0);
                it.active.set(0.0);
                it.attention.set(0.0);
                it.linked.set(0.0);
            }
            let at = i.min(next.len());
            next.insert(at, it);
        }
        self.dock = next;

        // magnification follows the smoothed cursor, across the whole row
        match self.dock_mouse {
            Some(mx) => {
                if !self.dock_cursor_live {
                    self.dock_cursor.snap(mx); // entering the dock: start right under the mouse
                    self.dock_cursor_live = true;
                } else {
                    self.dock_cursor.set(mx);
                }
            }
            None => self.dock_cursor_live = false,
        }
        let cursor = self.dock_cursor.value;
        // the pop follows the real mouse, not the smoothed one: it's instant
        let under = self.dock_mouse.and_then(|mx| self.dock_slot_at(mx, false));
        let anchors = self.anchors.borrow();
        for it in &mut self.dock {
            it.pop.set(if !it.dying && under.as_deref() == Some(it.id.as_str()) { 1.0 } else { 0.0 });
            if it.launching.is_some_and(|t| !it.windows.is_empty() || t.elapsed().as_secs_f32() > 4.0) {
                it.launching = None;
            }
            let target = match self.dock_mouse {
                Some(_) if !it.dying => anchors
                    .get(&SharedString::from(it.id.clone()))
                    .map(|b| {
                        let c = f32::from(b.origin.x) + f32::from(b.size.width) / 2.0;
                        let d = (cursor - c) / MAG_REACH;
                        (-d * d).exp()
                    })
                    .unwrap_or(0.0),
                _ => 0.0,
            };
            it.mag.set(target);
        }
    }

    pub(super) fn step_dock(&mut self, dt: f32) -> bool {
        let mut moving = false;
        for it in &mut self.dock {
            moving |= it.appear.step(dt);
            moving |= it.active.step(dt);
            moving |= it.attention.step(dt);
            moving |= it.mag.step(dt);
            moving |= it.press.step(dt);
            moving |= it.linked.step(dt);
            moving |= it.pop.step(dt);
            moving |= it.launching.is_some();
        }
        moving |= self.dock_cursor.step(dt);
        self.dock.retain(|i| !(i.dying && i.appear.value < 0.01 && i.appear.is_settled()));
        moving
    }

    pub(super) fn dock_busy(&self) -> Vec<String> {
        let mut v = Vec::new();
        for it in &self.dock {
            for (n, sp) in [
                ("appear", &it.appear),
                ("active", &it.active),
                ("att", &it.attention),
                ("mag", &it.mag),
                ("link", &it.linked),
                ("pop", &it.pop),
            ] {
                if !sp.is_settled() {
                    v.push(format!("{}.{n}:{:.4}->{:.4}", it.id, sp.value, sp.target));
                }
            }
        }
        v
    }

    pub(super) fn dock_attention(&self) -> bool {
        // only the blinking needs continuous frames; badges are static
        self.dock.iter().any(|i| i.attention.target > 0.5 && i.overlay.is_none())
    }

    /// The dock: pinned apps | other open windows, in one row on the bar
    /// itself. One hover area for both, so the magnification glides across
    /// the separator instead of restarting.
    pub(super) fn dock_view(&self, scale: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pulse = ((self.started.elapsed().as_secs_f32() * 3.2).sin() * 0.5 + 0.5).powf(1.5);
        let grayscale = self.shell.read(cx).cfg.icon_grayscale;
        // order keys shown per group (deduped), for drag & drop
        let keys_of = |group: Group| {
            let mut keys: Vec<String> = Vec::new();
            for i in self.dock.iter().filter(|i| i.group == group && !i.dying) {
                if !keys.contains(&i.order_key) {
                    keys.push(i.order_key.clone());
                }
            }
            keys
        };
        let (pinned_keys, open_keys) = (keys_of(Group::Pinned), keys_of(Group::Open));
        // the separator fades and narrows with the last icon on either side
        let presence = |group: Group| {
            self.dock.iter().filter(|i| i.group == group).map(|i| i.appear.value.clamp(0.0, 1.0)).fold(0.0, f32::max)
        };
        let sep = presence(Group::Pinned).min(presence(Group::Open));

        let mut children: Vec<AnyElement> = Vec::new();
        for it in self.dock.iter().filter(|i| i.group == Group::Pinned) {
            children.push(self.dock_icon(it, &pinned_keys, pulse, grayscale, scale, cx));
        }
        if sep > 0.01 {
            children.push(
                div()
                    .flex_none()
                    .w(px(SEP_W))
                    .mx(px(SEP_MARGIN * sep))
                    .h(px(18. * sep))
                    .bg(theme::ca(theme::OUTLINE(), 0.8 * sep))
                    .into_any_element(),
            );
        }
        for it in self.dock.iter().filter(|i| i.group == Group::Open) {
            children.push(self.dock_icon(it, &open_keys, pulse, grayscale, scale, cx));
        }

        div()
            .id("dock")
            .flex()
            .items_center()
            .h(px(CHIP_H))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                let x = f32::from(ev.position.x);
                let aiming = this.note_motion(ev.position);
                this.dock_mouse = Some(x);
                // no previews while an icon is dragged
                let over = if cx.has_active_drag() { None } else { this.dock_item_at(x) };
                this.set_dock_hover(over, aiming, cx);
                cx.notify();
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _w, cx| {
                if !*hovered {
                    this.set_dock_hover(None, false, cx);
                }
                if !*hovered && this.dock_mouse.is_some() {
                    this.dock_mouse = None;
                    for it in &mut this.dock {
                        it.press.set(0.0); // released outside the icon
                    }
                    cx.notify();
                }
            }))
            .children(children)
    }

    fn dock_icon(
        &self,
        it: &DockItem,
        keys: &[String],
        pulse: f32,
        grayscale: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let a = it.appear.value.max(0.0);
        let act = it.active.value.clamp(0.0, 1.0);
        let att = it.attention.value.clamp(0.0, 1.3);
        let mag = it.mag.value.max(0.0);
        // the pop may overshoot on the way in, never undershoot on the way out
        let pop = it.pop.value.max(0.0);
        // the hover highlight belongs to the icon under the cursor only, not
        // to the neighbours that swell along with it, and to the app whose
        // preview is open, so the two read as one
        let hv = pop.min(1.0).max(it.linked.value.clamp(0.0, 1.0));
        let press = it.press.value;
        let grow = 1.0 + MAG_SCALE * mag + POP_SCALE * pop;
        // the bar window is cut to the bar's shape: a magnified icon must
        // fit in it (the dock row is centered in the bar)
        let bar_h = self.shell.read(cx).cfg.bar_height;
        let raw = (ICON * (0.6 + 0.4 * a.min(1.0)) * grow * (1.0 - 0.14 * press)).min(bar_h - 4.0);
        // GPUI floors an image's origin and ceils its size to device pixels
        // independently, so a growing icon would wobble unevenly. Grow it one
        // whole device pixel at a time with a rounded origin instead: the
        // finest steps that stay even (pixel pairs made the many icons of
        // the wave visibly jump; the tiny epsilons keep floor / ceil steady).
        let scale = scale.max(0.5);
        let size = (raw * scale).round().max(2.0) / scale - 0.01 / scale;
        let snap = |v: f32| (v * scale).round() / scale + 0.01 / scale;
        // launching: a few decaying hops until the app's window shows up
        let bounce = it
            .launching
            .map(|t| {
                let s = t.elapsed().as_secs_f32();
                (s * 9.0).sin().abs() * 7.0 * (-s * 0.9).exp()
            })
            .unwrap_or(0.0);
        let room = ((bar_h - size) / 2.0 - 1.5).max(0.0);
        let lift = (MAG_LIFT * mag + POP_LIFT * pop).min(room) + bounce;
        let running = it.windows.len();
        let first = it.windows.first().map(|w| w.hwnd);
        let id = it.id.clone();
        let order_key = it.order_key.clone();
        let group = it.group;
        let lnk = it.lnk.clone();
        let hwnds: Vec<Hwnd> = it.windows.iter().map(|w| w.hwnd).collect();
        let is_active = it.active.target > 0.5;
        let badge = it.badge;
        let overlay = it.overlay.clone();
        let keys_for_drag: Vec<String> = keys.to_vec();
        let drag = DragApp { order_key: order_key.clone(), group, icon: it.icon.clone() };

        let glyph = match &it.icon {
            // focused: crossfade from the grey/mono icon to the colour one
            Some(src) => match it.icon_color.clone().filter(|_| act > 0.01) {
                Some(color) => div()
                    .relative()
                    .size(px(size))
                    .child(img(src.clone()).absolute().size(px(size)).grayscale(grayscale).opacity(1.0 - act))
                    .child(img(color).absolute().size(px(size)).opacity(act))
                    .into_any_element(),
                None => img(src.clone()).size(px(size)).grayscale(grayscale).into_any_element(),
            },
            None => div()
                .size(px(size))
                .rounded(px(7.))
                .bg(theme::c(theme::PRIMARY_CONT()))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(theme::c(theme::PRIMARY()))
                .child(it.name.chars().next().unwrap_or('?').to_string())
                .into_any_element(),
        };

        div()
            .id(SharedString::from(id.clone()))
            .relative()
            .h(px(CHIP_H))
            .w(px(SLOT * a))
            .flex_none()
            .opacity(a.clamp(0.0, 1.0))
            .child(probe(&self.anchors, id.clone()))
            .child(
                // active / hover / attention background
                div().absolute().top(px(2.)).bottom(px(2.)).left(px(2.)).right(px(2.)).rounded(px(9.)).bg(
                    if att > 0.01 && it.overlay.is_none() {
                        theme::ca(theme::TERTIARY_CONT(), att.min(1.0) * (0.45 + 0.55 * pulse))
                    } else {
                        theme::ca(theme::CONTAINER_HIGHEST(), (act * 0.95 + hv * 0.35).clamp(0.0, 1.0))
                    },
                ),
            )
            .child({
                let icon_box = div()
                    .absolute()
                    .left(px(snap((SLOT * a - size) / 2.0)))
                    .top(px(snap((CHIP_H - size) / 2.0 - lift - 1.0)))
                    .child(glyph);
                // A magnified icon is painted in a later layer so the neighbouring
                // icons' bubbles never cut it off.
                if mag > 0.01 || pop > 0.01 {
                    deferred(icon_box).with_priority(1).into_any_element()
                } else {
                    icon_box.into_any_element()
                }
            })
            .when(running > 0, |d| {
                // running indicator: one dot per window (max 3); the active one stretches
                let dots = running.min(3);
                let w_active = 4.0 + act * 8.0;
                let total = (dots as f32 - 1.0) * 6.0 + w_active;
                let start = SLOT * a / 2.0 - total / 2.0;
                d.children((0..dots).map(move |i| {
                    let w = if i == 0 { w_active } else { 3.0 };
                    let x = start + if i == 0 { 0.0 } else { w_active + 3.0 + (i as f32 - 1.0) * 6.0 };
                    div().absolute().bottom(px(0.)).left(px(x)).w(px(w)).h(px(3.)).rounded(px(2.)).bg(mix(
                        theme::DIM(),
                        theme::PRIMARY(),
                        if i == 0 { act } else { 0.0 },
                    ))
                }))
            })
            .when_some(overlay.filter(|_| att > 0.01), |d, ov| {
                // the app's own badge image (Discord's dot, Outlook's envelope …),
                // bottom-right like Windows draws it, popping in with a bounce
                let s = att.min(1.3);
                let sz = 15.0 * s;
                d.child(
                    div()
                        .absolute()
                        .right(px(2.0 + (1.0 - s.min(1.0)) * 3.0))
                        .bottom(px(3.0 + (1.0 - s.min(1.0)) * 3.0))
                        .size(px(sz + 3.0))
                        .rounded_full()
                        .bg(theme::c(theme::BAR_SURFACE()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(img(ov).size(px(sz))),
                )
            })
            .when(att > 0.01 && it.overlay.is_none(), |d| {
                let s = att;
                let label = badge.map(|n| if n > 99 { "99+".to_string() } else { n.to_string() });
                let w = if label.is_some() { 15.0 } else { 8.0 };
                d.child(
                    div()
                        .absolute()
                        .top(px(1.0 + (1.0 - s.min(1.0)) * 4.0))
                        .right(px(1.))
                        .h(px(if label.is_some() { 14.0 } else { 8.0 } * s))
                        .min_w(px(w * s))
                        .px(px(if label.is_some() { 3.0 } else { 0.0 }))
                        .rounded(px(7.))
                        .bg(theme::c(theme::TERTIARY()))
                        .border_2()
                        .border_color(theme::c(theme::BAR_SURFACE()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::c(theme::TERTIARY_CONT()))
                        .when_some(label.filter(|_| s > 0.6), |d, l| d.child(l)),
                )
            })
            .cursor_pointer()
            .on_click({
                let lnk = lnk.clone();
                let hwnds = hwnds.clone();
                let id = it.id.clone();
                cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    if let Some(item) = this.dock.iter_mut().find(|i| i.id == id) {
                        item.press.set(0.0);
                        if hwnds.is_empty() && lnk.is_some() {
                            item.launching = Some(std::time::Instant::now());
                        }
                    }
                    let shell = this.shell.clone();
                    shell.update(cx, |s, cx| {
                        s.dismiss_preview(cx);
                        match (hwnds.len(), &lnk) {
                            (0, Some(l)) => s.send(Cmd::LaunchPath(l.clone())),
                            (0, None) => {}
                            (1, _) => s.send(Cmd::Focus(hwnds[0], is_active)),
                            (_, _) => {
                                // several windows: cycle through them
                                let cur = hwnds.iter().position(|h| *h == s.active);
                                match cur {
                                    Some(i) => s.send(Cmd::Focus(hwnds[(i + 1) % hwnds.len()], false)),
                                    None => s.send(Cmd::Focus(hwnds[0], false)),
                                }
                            }
                        }
                    });
                    cx.notify();
                })
            })
            .on_mouse_down(MouseButton::Left, {
                let id = it.id.clone();
                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                    if let Some(item) = this.dock.iter_mut().find(|i| i.id == id) {
                        item.press.set(1.0);
                    }
                    cx.notify();
                })
            })
            .on_mouse_up(MouseButton::Left, {
                let id = it.id.clone();
                cx.listener(move |this, _: &MouseUpEvent, _w, cx| {
                    if let Some(item) = this.dock.iter_mut().find(|i| i.id == id) {
                        item.press.set(0.0);
                    }
                    cx.notify();
                })
            })
            .on_mouse_down(MouseButton::Right, {
                let lnk = lnk.clone();
                let exe = it.windows.first().map(|w| w.exe.clone()).filter(|p| !p.is_empty());
                let name = it.name.clone();
                let hwnds = hwnds.clone();
                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    let shell = this.shell.clone();
                    shell.update(cx, |s, cx| {
                        // exe names that identify this app (to find its jump list)
                        let mut stems: Vec<String> = Vec::new();
                        if let Some(p) = lnk.as_ref().and_then(|l| s.pinned.iter().find(|p| p.lnk == *l)) {
                            stems.extend(p.stems.iter().cloned());
                        }
                        if let Some(e) = &exe
                            && let Some(st) = std::path::Path::new(e).file_stem()
                        {
                            stems.push(st.to_string_lossy().to_lowercase());
                        }
                        s.dismiss_preview(cx);
                        s.send(Cmd::AppMenu {
                            windows: hwnds.clone(),
                            lnk: lnk.clone(),
                            exe: exe.clone(),
                            name: name.clone(),
                            stems,
                        });
                    });
                })
            })
            .on_mouse_down(MouseButton::Middle, {
                let lnk = lnk.clone();
                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                    let shell = this.shell.clone();
                    shell.update(cx, |s, cx| {
                        s.dismiss_preview(cx);
                        match (&lnk, first) {
                            // pinned: middle click starts a new instance (like Windows)
                            (Some(l), _) => s.send(Cmd::LaunchPath(l.clone())),
                            (None, Some(h)) => s.send(Cmd::Close(h)),
                            _ => {}
                        }
                    });
                })
            })
            .on_drag(drag, {
                let shell = self.shell.clone();
                move |d, _offset, _w, cx| {
                    shell.update(cx, |s, cx| s.dismiss_preview(cx));
                    cx.new(|_| d.clone())
                }
            })
            .on_drag_move::<DragApp>({
                let my_key = order_key.clone();
                cx.listener(move |this, ev: &DragMoveEvent<DragApp>, _w, cx| {
                    if !ev.bounds.contains(&ev.event.position) {
                        return;
                    }
                    let dragged = ev.drag(cx).clone();
                    if dragged.group != group || dragged.order_key == my_key {
                        return;
                    }
                    let keys = keys_for_drag.clone();
                    let target = my_key.clone();
                    this.shell.update(cx, |s, cx| s.reorder(&keys, &dragged.order_key, &target, cx));
                })
            })
            .into_any_element()
    }
}
