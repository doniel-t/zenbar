//! Running a result: opening it, its Tab actions, and zenbar's own commands.

use super::*;

impl Overlay {
    pub(crate) fn activate(&mut self, item: &Item, reveal: bool, cx: &mut Context<Self>) {
        if let Some(k) = &item.usage_key {
            self.shell.update(cx, |s, _| s.count_launch(k));
        }
        let owner = self.owner_hwnd(cx);
        let send = |this: &Self, cx: &mut Context<Self>, c: Cmd| this.shell.read(cx).send(c);
        match &item.action {
            Action::App(id) => send(self, cx, Cmd::Launch(id.clone())),
            Action::Open(p) => send(self, cx, Cmd::LaunchPath(p.clone())),
            Action::File(p) => send(self, cx, if reveal { Cmd::Reveal(p.clone()) } else { Cmd::LaunchPath(p.clone()) }),
            Action::Copy(t) => cx.write_to_clipboard(ClipboardItem::new_string(t.clone())),
            Action::Window(h) => send(self, cx, Cmd::Focus(*h, false)),
            Action::Reaction(p) => {
                send(self, cx, if reveal { Cmd::Reveal(p.clone()) } else { Cmd::CopyFile(p.clone(), owner) })
            }
            Action::Clip(id) => send(self, cx, Cmd::ClipUse(id.clone())),
            Action::Word { word, .. } => cx.write_to_clipboard(ClipboardItem::new_string(word.clone())),
            Action::Mode(m) => {
                self.set_mode(*m, "", cx);
                return;
            }
            Action::Run(c) => {
                self.run_command(*c, cx);
                return;
            }
        }
        self.close(cx);
    }

    /// Run one of the Tab actions on a result.
    pub(crate) fn run_act(&mut self, item: &Item, act: Act, cx: &mut Context<Self>) {
        self.launcher.actions = None;
        let owner = self.owner_hwnd(cx);
        let send = |this: &Self, cx: &mut Context<Self>, c: Cmd| this.shell.read(cx).send(c);
        let copy = |cx: &mut Context<Self>, t: &str| cx.write_to_clipboard(ClipboardItem::new_string(t.to_string()));
        match (act, &item.action) {
            (Act::Primary, _) => return self.activate(item, false, cx),
            (Act::Reveal, Action::File(p) | Action::Reaction(p)) => send(self, cx, Cmd::Reveal(p.clone())),
            (Act::CopyPath, Action::File(p) | Action::Reaction(p)) => copy(cx, p),
            (Act::CopyFile, Action::File(p)) => send(self, cx, Cmd::CopyFile(p.clone(), owner)),
            (Act::OpenWith, Action::File(p)) => send(self, cx, Cmd::OpenWith(p.clone())),
            (Act::Terminal, Action::File(p)) => send(self, cx, Cmd::Terminal(p.clone())),
            (Act::OpenFile, Action::Reaction(p)) => send(self, cx, Cmd::LaunchPath(p.clone())),
            (Act::Admin, Action::App(id)) => send(self, cx, Cmd::RunAsAdmin(format!("shell:AppsFolder\\{id}"))),
            (Act::Admin, Action::File(p)) => send(self, cx, Cmd::RunAsAdmin(p.clone())),
            (Act::Uninstall, _) => send(self, cx, Cmd::LaunchPath("ms-settings:appsfeatures".into())),
            (Act::CopyReading, Action::Word { reading, .. }) => copy(cx, reading),
            (Act::Jisho, Action::Word { word, .. }) => {
                let url = format!("https://jisho.org/search/{}", crate::sys::extras::url_encode(word));
                send(self, cx, Cmd::LaunchPath(url));
            }
            // these keep the launcher open: the list updates in place
            (Act::CloseWindow, Action::Window(h)) => {
                send(self, cx, Cmd::Close(*h));
                cx.notify();
                return;
            }
            (Act::DeleteClip, Action::Clip(id)) => {
                send(self, cx, Cmd::ClipDelete(id.clone()));
                cx.notify();
                return;
            }
            _ => {}
        }
        self.close(cx);
    }

    pub(super) fn run_command(&mut self, c: Command, cx: &mut Context<Self>) {
        let monitor = self.monitor;
        match c {
            Command::Open(p) => {
                self.shell.update(cx, |s, cx| {
                    let center = s.monitors.get(monitor).map(|m| m.logical_w / 2.0).unwrap_or(960.0);
                    s.open(p, monitor, center, cx);
                });
                return;
            }
            Command::RestartZenbar => {
                crate::app::relaunch(cx);
                return;
            }
            Command::QuitZenbar => {
                cx.quit();
                return;
            }
            _ => {}
        }
        self.close(cx);
        self.shell.update(cx, |s, cx| match c {
            Command::Power(a) => s.send(Cmd::Power(a)),
            Command::Media(m) => s.send(Cmd::Media(m)),
            Command::ToggleMute => s.send(Cmd::ToggleMute),
            Command::DesktopDelta(d) => s.send(Cmd::DesktopDelta(d)),
            Command::Desktop(i) => s.send(Cmd::SwitchDesktop(i)),
            Command::Theme(t) => s.set_theme(t, cx),
            Command::Language(hkl) => s.set_keyboard_layout(hkl, cx),
            Command::Ime { hkl, on } => s.set_ime(hkl, on, cx),
            Command::ToggleTranslucent => s.toggle_translucent(monitor, cx),
            Command::Open(_) | Command::RestartZenbar | Command::QuitZenbar => {}
        });
    }
}
