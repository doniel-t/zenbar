//! Which popout is open and where, the hover previews of app icons, and
//! right-click menus.

use super::{Popout, Shell};
use crate::sys::Cmd;
use crate::sys::shell::Hwnd;
use gpui::Context;
use std::time::Duration;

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

    pub fn icon_hover(
        &mut self,
        group: Vec<Hwnd>,
        monitor: usize,
        anchor_x: f32,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(&hwnd) = group.first() else { return };
        if hovered {
            self.preview_group = group;
        }
        if !hovered {
            if self.hover_icon.is_some_and(|(h, _, _)| h == hwnd) {
                self.hover_icon = None;
                self.schedule_preview_close(cx);
            }
            return;
        }
        self.hover_icon = Some((hwnd, monitor, anchor_x));
        if !self.preview_allowed() {
            return;
        }
        if self.popout.is_some_and(|p| p.is_preview()) {
            // Already previewing: glide straight to this window.
            self.open(Popout::Preview(hwnd), monitor, anchor_x, cx);
            return;
        }
        self.hover_gen += 1;
        let generation = self.hover_gen;
        let delay = Duration::from_millis(self.cfg.preview_delay_ms);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |s, cx| {
                if s.hover_gen == generation
                    && s.preview_allowed()
                    && let Some((h, m, x)) = s.hover_icon
                    && h == hwnd
                {
                    s.open(Popout::Preview(h), m, x, cx);
                }
            });
        })
        .detach();
    }

    pub fn card_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.hover_card = hovered;
        if !hovered {
            self.schedule_preview_close(cx);
        }
    }

    fn schedule_preview_close(&mut self, cx: &mut Context<Self>) {
        self.hover_gen += 1;
        let generation = self.hover_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(180)).await;
            let _ = this.update(cx, |s, cx| {
                if s.hover_gen == generation
                    && s.hover_icon.is_none()
                    && !s.hover_card
                    && s.popout.is_some_and(|p| p.is_preview())
                {
                    s.close_popout(cx);
                }
            });
        })
        .detach();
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
        self.hover_gen += 1;
        self.hover_card = false;
        if self.popout.is_some_and(|p| p.is_preview()) {
            self.close_popout(cx);
        }
    }
}
