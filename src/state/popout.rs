//! Which popout is open and where, the hover previews of app icons, and
//! right-click menus.

use super::hover::{Action, Target};
use super::{Popout, Shell};
use crate::sys::Cmd;
use crate::sys::shell::Hwnd;
use gpui::Context;
use std::time::{Duration, Instant};

impl Shell {
    pub fn open(&mut self, p: Popout, monitor: usize, anchor_x: f32, cx: &mut Context<Self>) {
        if p == Popout::Launcher {
            self.launcher_epoch += 1;
        }
        if p == Popout::Network && self.popout != Some(Popout::Network) {
            self.send(Cmd::WifiPanel(true));
        }
        if p != Popout::Network && self.popout == Some(Popout::Network) {
            self.send(Cmd::WifiPanel(false));
        }
        if p != Popout::Menu {
            self.cancel_menu();
        }
        if !p.is_preview() {
            self.preview_hover.preview_gone();
        }
        self.popout = Some(p);
        self.popout_monitor = monitor;
        self.anchor_x = anchor_x;
        cx.notify();
    }

    pub fn toggle(&mut self, p: Popout, monitor: usize, anchor_x: f32, cx: &mut Context<Self>) {
        if self.popout == Some(p) && self.popout_monitor == monitor {
            self.close_popout(cx);
            return;
        }
        if let Some((closed, at)) = self.closed_by_blur
            && closed == p
            && at.elapsed().as_millis() < 250
        {
            self.closed_by_blur = None;
            return;
        }
        self.open(p, monitor, anchor_x, cx);
    }

    pub fn close_popout(&mut self, cx: &mut Context<Self>) {
        self.cancel_menu();
        self.preview_hover.preview_gone();
        if self.popout.is_some() {
            if self.popout == Some(Popout::Network) {
                self.send(Cmd::WifiPanel(false));
            }
            self.popout = None;
            cx.notify();
        }
    }

    // ---------------------------------------------------------------- previews

    fn preview_allowed(&self) -> bool {
        self.cfg.previews && self.popout.is_none_or(|p| p.is_preview())
    }

    fn preview_showing(&self) -> bool {
        self.popout.is_some_and(|p| p.is_preview())
    }

    /// The mouse moved onto a running app's icon (`group`: its windows;
    /// `aiming`: the mouse is heading up, towards an open preview).
    pub fn enter_icon(&mut self, group: Vec<Hwnd>, monitor: usize, x: f32, aiming: bool, cx: &mut Context<Self>) {
        let Some(&hwnd) = group.first() else {
            self.leave_icon(monitor, cx);
            return;
        };
        // an open preview keeps its own windows until it really switches
        self.hover_group = group;
        let delay = Duration::from_millis(self.cfg.preview_delay_ms);
        let target = Target { hwnd, monitor, anchor_x: x };
        let showing = match self.popout {
            Some(Popout::Preview(h)) => Some(h),
            _ => None,
        };
        let action = self.preview_hover.enter_icon(target, showing, aiming, Instant::now(), delay);
        if self.preview_allowed() {
            self.run_hover(action, cx);
        }
    }

    /// The mouse left the app icons of this monitor's dock.
    pub fn leave_icon(&mut self, monitor: usize, cx: &mut Context<Self>) {
        let action = self.preview_hover.leave_icon(monitor);
        self.run_hover(action, cx);
    }

    /// The mouse entered or left the preview.
    pub fn card_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let action = self.preview_hover.card(hovered);
        self.run_hover(action, cx);
    }

    pub fn preview_card_hovered(&self) -> bool {
        self.preview_hover.card_hovered()
    }

    /// The monitor whose dock icon the mouse is on.
    pub fn hovered_icon_monitor(&self) -> Option<usize> {
        self.preview_hover.icon_monitor()
    }

    fn open_preview(&mut self, t: Target, cx: &mut Context<Self>) {
        self.preview_group = self.hover_group.clone();
        self.open(Popout::Preview(t.hwnd), t.monitor, t.anchor_x, cx);
    }

    fn run_hover(&mut self, action: Action, cx: &mut Context<Self>) {
        match action {
            Action::Nothing => {}
            Action::Open(t) => self.open_preview(t, cx),
            Action::OpenAfter(delay, generation) => {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    let _ = this.update(cx, |s, cx| {
                        if let Some(t) = s.preview_hover.open_due(generation)
                            && s.preview_allowed()
                        {
                            s.open_preview(t, cx);
                        }
                    });
                })
                .detach();
            }
            Action::CloseAfter(delay, generation) => {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    let _ = this.update(cx, |s, cx| {
                        if s.preview_showing() && s.preview_hover.close_due(generation, Instant::now()) {
                            s.close_popout(cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    fn cancel_menu(&mut self) {
        if let Some(m) = self.menu.take() {
            log::debug!("menu {} dismissed", m.token);

            self.send(Cmd::MenuPick(m.token, None));
        }
    }

    /// The user picked a menu entry.
    pub fn menu_pick(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(m) = self.menu.take() {
            self.send(Cmd::MenuPick(m.token, Some(id)));
        }
        self.close_popout(cx);
    }

    pub fn show_taskbar_menu(&self, monitor: usize) {
        self.send(Cmd::TaskbarMenu { monitor });
    }

    /// Called when an icon is clicked: previews get out of the way.
    pub fn dismiss_preview(&mut self, cx: &mut Context<Self>) {
        self.preview_hover.dismiss();
        if self.preview_showing() {
            self.close_popout(cx);
        }
    }
}
