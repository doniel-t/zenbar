//! What the worker does for each command from the UI. Most are one call;
//! some also make a periodic job run sooner, so the UI sees the effect
//! right away.

use super::Worker;
use crate::sys::*;
use std::time::Duration;

impl Worker {
    pub(super) fn on_command(&mut self, cmd: Cmd) {
        let ms = Duration::from_millis;
        let extras = &self.services.extras;
        match cmd {
            // media, volume, desktops
            Cmd::Media(c) => {
                self.watcher.command(c);
                self.media.again_in(ms(120));
            }
            Cmd::SetVolume(v) => {
                stats::set_volume(v);
                self.stats.again_in(Duration::ZERO);
            }
            Cmd::ToggleMute => {
                stats::toggle_mute();
                self.stats.again_in(Duration::ZERO);
            }
            Cmd::SetAppVolume(pid, v) => {
                mixer::set_level(pid, v);
                self.mixer.again_in(ms(60));
            }
            Cmd::ToggleAppMute(pid) => {
                mixer::toggle_mute(pid);
                self.mixer.again_in(Duration::ZERO);
            }
            Cmd::SwitchDesktop(i) => {
                desktops::switch_to(i);
                self.desktops.again_in(ms(30));
            }
            Cmd::DesktopDelta(d) => {
                let cur = desktops::query();
                let target = (cur.current as i32 + d).clamp(0, cur.count as i32 - 1);
                desktops::switch_by(target - cur.current as i32);
                self.desktops.again_in(ms(30));
            }

            // apps and windows
            Cmd::Focus(h, active) => {
                if active {
                    // about to be minimized: the snapshot thread keeps its last frame
                    // for the preview, then minimizes it (PrintWindow can block on a
                    // hung app, so it never runs here)
                    let _ = self.services.snapshots.send(snapshot::Request { hwnd: h, then_minimize: true });
                } else {
                    windows_list::activate_or_minimize(h, false);
                }
                self.windows_changed();
            }
            Cmd::Close(h) => windows_list::close(h),
            Cmd::Launch(id) => launch::open_app(&id),
            Cmd::LaunchPath(p) => launch::open(&p),
            Cmd::Reveal(p) => launch::reveal(&p),
            Cmd::RunAsAdmin(t) => launch::run_as_admin(&t),
            Cmd::OpenWith(p) => launch::open_with(&p),
            Cmd::Terminal(p) => launch::terminal(&p),
            Cmd::Power(a) => power::run(a),
            Cmd::TrayClick { id, right } => tray::click(&id, right),

            // launcher services (each on its own thread)
            Cmd::SearchFiles(q) => {
                let _ = self.services.file_search.send(q);
            }
            Cmd::Thumbs(paths) => {
                let _ = extras.thumbs.send(extras::ThumbReq::Thumbs(paths));
            }
            Cmd::ListReactions(dir) => {
                let _ = extras.thumbs.send(extras::ThumbReq::ListReactions(dir));
            }
            Cmd::ClipHistory => {
                let _ = extras.clip.send(extras::ClipReq::Load);
            }
            Cmd::ClipUse(id) => {
                let _ = extras.clip.send(extras::ClipReq::Use(id));
            }
            Cmd::ClipDelete(id) => {
                let _ = extras.clip.send(extras::ClipReq::Delete(id));
            }
            Cmd::CopyFile(p, owner) => {
                // decoding a big image takes a while: done on the clipboard thread
                let _ = extras.clip.send(extras::ClipReq::CopyFile(p, owner));
            }
            Cmd::Jisho(q, key) => {
                let _ = extras.jisho.send((q, key));
            }

            // network panel
            Cmd::WifiPanel(open) => {
                self.wifi_wanted = open;
                if open {
                    netstats::scan();
                    self.send(Update::Wifi(netstats::networks()));
                    self.wifi.again_in(ms(1800));
                }
            }
            Cmd::WifiConnect { profile } => {
                if !profile.as_deref().is_some_and(netstats::connect) {
                    launch::open("ms-availablenetworks:");
                }
                self.wifi.again_in(ms(2500));
            }

            // right-click menus (each built and run on its own thread)
            Cmd::TaskbarMenu { monitor } => menu::show(menu::MenuKind::Taskbar { monitor }, self.updates.clone()),
            Cmd::AppMenu { windows, lnk, exe, name, stems } => {
                menu::show(menu::MenuKind::App { windows, lnk, exe, name, stems }, self.updates.clone())
            }
            Cmd::QuickMenu(q) => menu::show(menu::MenuKind::Quick(q), self.updates.clone()),
            Cmd::MediaMenu { playing } => menu::show(menu::MenuKind::Media { playing }, self.updates.clone()),
            Cmd::MenuPick(token, id) => menu::pick(token, id),

            // input languages
            Cmd::SetKeyboardLayout(hkl) => {
                self.ime.switching_layout(hkl);
                keyboard::set(hkl);
                self.keyboard.again_in(ms(80));
            }
            Cmd::SetIme { hkl, on } => {
                if keyboard::current() != hkl {
                    keyboard::set(hkl);
                }
                self.ime.request(on, &self.own);
                self.keyboard.again_in(ms(80));
            }

            // caelum's own windows (moved from here so Win32 never re-enters
            // GPUI's window procedure mid-frame)
            Cmd::SetOwnWindows(v) => self.own = v,
            Cmd::ShowWindow(h, activate) => {
                shell::show(h, activate);
                log::debug!("show {h:#x} activate={activate} visible_now={}", shell::is_visible(h));
            }
            Cmd::HideWindow(h) => {
                log::debug!("hide {h:#x}");
                shell::hide(h)
            }
            Cmd::Place { hwnd, x, y, w, h, show } => self.placements.place(hwnd, x, y, w, h, show),
            Cmd::SetClientBounds(hwnd, rect) => self.placements.set_client_bounds(hwnd, rect),
            Cmd::BarRegion { hwnd, w, cw, ch, taper, bar } => self.placements.bar_region(hwnd, w, cw, ch, taper, bar),
            Cmd::RegisterAppbar(h, height, mon) => shell::register_appbar(h, height, mon),
            Cmd::Raise(h) => shell::raise(h),
            Cmd::Accent(h, blur) => shell::set_accent(h, blur),
        }
    }
}
