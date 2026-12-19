//! Taking in the worker's updates.

use super::{Popout, Shell};
use crate::sys::menu::MenuData;
use crate::sys::shell::Hwnd;
use crate::sys::windows_list::WinInfo;
use crate::sys::{Cmd, Update};
use gpui::{Context, RenderImage};
use std::sync::Arc;

/// Launcher thumbnails kept in memory at most (oldest are dropped first).
const THUMBS_MAX: usize = 700;
/// Seconds of network throughput kept for the graph.
const THROUGHPUT_SECS: usize = 60;

impl Shell {
    /// Applies one update from the worker, then re-renders everything that
    /// observes the shell (unless nothing visible changed).
    pub fn apply(&mut self, u: Update, cx: &mut Context<Self>) {
        match u {
            Update::Windows(w) => self.set_windows(w, cx),
            Update::Active(h) => {
                log::debug!("active={h:#x}");
                self.active = h
            }
            Update::Flashing(f) => {
                log::debug!("flashing={f:?}");
                self.flashing = f
            }
            Update::Fullscreen(f) => self.fullscreen = f,
            Update::Desktops(d) => self.desktops = d,
            Update::Pinned(p) => self.pinned = p,
            Update::Snapshot(h, s) => {
                if let Some(old) = self.snapshots.insert(h, s) {
                    release(cx, Some(old.image));
                }
            }
            Update::OverlayIcon(h, icon) => {
                let old = match icon {
                    Some(icon) => self.overlays.entry(h).or_default().icon.replace(icon),
                    None => self.overlays.remove(&h).and_then(|o| o.icon),
                };
                release(cx, old);
            }
            Update::OverlayDescription(h, text) => {
                if let Some(o) = self.overlays.get_mut(&h) {
                    o.description = text;
                }
            }
            Update::Tray(t) => self.set_tray(t, cx),

            Update::Stats(s) => {
                if s == self.stats {
                    return;
                }
                self.stats = s
            }
            Update::Volume(v) => self.volume = v,
            Update::Mixer(m) => {
                log::debug!("mixer: {:?}", m.iter().map(|a| (&a.name, a.level, a.muted, a.active)).collect::<Vec<_>>());
                self.mixer = m
            }
            Update::Media(m) => self.set_media(m, cx),
            Update::Network(n) => {
                log::debug!("network: {n:?}");
                self.network = n
            }
            Update::Throughput(t) => {
                self.throughput.push_back(t);
                while self.throughput.len() > THROUGHPUT_SECS {
                    self.throughput.pop_front();
                }
                // only the open network panel shows this; don't re-render everything
                if self.popout != Some(Popout::Network) {
                    return;
                }
            }
            Update::Wifi(w) => self.wifi = w,
            Update::Disk(d) => self.disk = d,
            Update::Weather(w) => self.weather = Some(w),
            Update::Keyboard(k) => self.keyboard = k,

            Update::Apps(a) => self.apps = a,
            Update::Files(q, hits) => {
                if self.popout != Some(Popout::Launcher) {
                    return;
                }
                self.files = (q, hits);
            }
            Update::Thumbs(t) => self.add_thumbs(t, cx),
            Update::Reactions(r) => self.reactions = Some(r),
            Update::ClipHistory(h) => {
                self.clip_history = Some(h);
                self.clip_gen += 1;
            }
            Update::Jisho(q, words) => self.jisho = (q, words),
            Update::Translation(q, t) => self.translation = (q, Some(t)),

            // these open, close or end things themselves
            Update::Hotkey(monitor_handle) => return self.toggle_launcher(monitor_handle, cx),
            Update::Menu(m) => return self.show_menu(m, cx),
            Update::OpenTaskbarSettings(monitor) => return self.open(Popout::Settings, monitor, 0.0, cx),
            Update::DisplayChanged => return crate::app::relaunch(cx),
            Update::Quit => return cx.quit(),
        }
        cx.notify();
    }

    fn set_windows(&mut self, w: Vec<WinInfo>, cx: &mut Context<Self>) {
        if w.len() != self.windows.len() {
            log::debug!("windows: {:?}", w.iter().map(|x| (&x.app_name, &x.aumid)).collect::<Vec<_>>());
        }
        // forget what belonged to windows that are gone
        let alive = |h: &Hwnd| w.iter().any(|x| x.hwnd == *h);
        self.flashing.retain(alive);
        self.window_order.retain(alive);
        for (_, o) in self.overlays.extract_if(|h, _| !alive(h)) {
            release(cx, o.icon);
        }
        for (_, s) in self.snapshots.extract_if(|h, _| !alive(h)) {
            release(cx, Some(s.image));
        }
        if let Some(Popout::Preview(h)) = self.popout
            && !alive(&h)
        {
            self.popout = None;
            self.preview_hover.preview_gone();
        }
        self.windows = w
    }

    fn set_tray(&mut self, icons: Vec<crate::sys::tray::TrayIcon>, cx: &mut Context<Self>) {
        // icons that didn't change are the same images: only release the others
        for old in std::mem::replace(&mut self.tray, icons) {
            if let Some(icon) = old.icon
                && !self.tray.iter().any(|i| i.icon.as_ref().is_some_and(|n| Arc::ptr_eq(n, &icon)))
            {
                release(cx, Some(icon));
            }
        }
    }

    fn set_media(&mut self, m: Option<crate::sys::media::Media>, cx: &mut Context<Self>) {
        let next_cover = m.as_ref().and_then(|media| media.cover.as_ref());
        if let Some(old) = self.media.as_ref().and_then(|media| media.cover.as_ref())
            && !next_cover.is_some_and(|next| Arc::ptr_eq(old, next))
        {
            cx.drop_image(old.original.clone(), None);
            if old.square.id != old.original.id {
                cx.drop_image(old.square.clone(), None);
            }
        }
        self.media = m;
    }

    fn add_thumbs(&mut self, thumbs: Vec<(String, Arc<RenderImage>)>, cx: &mut Context<Self>) {
        for (path, image) in thumbs {
            if self.thumbs.insert(path.clone(), image).is_none() {
                self.thumbs_order.push_back(path);
            }
        }
        // a scroll through the whole gallery shouldn't keep every image in memory
        while self.thumbs.len() > THUMBS_MAX {
            let Some(old) = self.thumbs_order.pop_front() else { break };
            if let Some(image) = self.thumbs.remove(&old) {
                cx.drop_image(image, None);
                self.thumbs_evicted += 1;
            }
        }
    }

    /// The launcher hotkey: opens the launcher on the monitor under the
    /// mouse, or closes it.
    fn toggle_launcher(&mut self, monitor_handle: isize, cx: &mut Context<Self>) {
        if self.popout == Some(Popout::Launcher) {
            return self.close_popout(cx);
        }
        let m = self.monitors.iter().position(|m| m.info.handle == monitor_handle).unwrap_or(0);
        let center = self.monitors.get(m).map_or(960.0, |s| s.logical_w / 2.0);
        self.open(Popout::Launcher, m, center, cx);
    }

    /// A right-click menu is ready: open it on the monitor that was clicked,
    /// centered on the cursor.
    fn show_menu(&mut self, m: MenuData, cx: &mut Context<Self>) {
        let idx = m.monitor.filter(|&index| index < self.monitors.len()).unwrap_or_else(|| {
            let under_cursor = |s: &&super::MonitorSlot| {
                let r = s.info.rect;
                m.x >= r.left && m.x < r.right && m.y >= r.top && m.y < r.bottom
            };
            self.monitors.iter().position(|s| under_cursor(&s)).unwrap_or(0)
        });
        let x = self.monitors.get(idx).map_or(m.x as f32, |s| (m.x - s.info.rect.left) as f32 / s.info.scale.max(0.5));
        if let Some(old) = self.menu.take() {
            self.send(Cmd::MenuPick(old.token, None));
        }
        log::debug!(
            "menu: {} items on monitor {idx} at x={x:.0}: {:?}",
            m.items.len(),
            m.items.iter().map(|i| &i.label).collect::<Vec<_>>()
        );
        self.menu = Some(m);
        self.open(Popout::Menu, idx, x, cx);
    }
}

/// Frees an image's GPU texture. gpui keeps every image it has drawn until
/// told otherwise, so images that are replaced (tray icons, badges,
/// snapshots) must be released or memory grows for as long as zenbar runs.
pub(super) fn release(cx: &mut Context<Shell>, image: Option<Arc<RenderImage>>) {
    if let Some(image) = image {
        cx.drop_image(image, None);
    }
}
