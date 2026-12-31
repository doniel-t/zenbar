use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Sleep,
    SignOut,
    Restart,
    Shutdown,
}

pub fn run(a: PowerAction) {
    match a {
        PowerAction::Lock => unsafe {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
        },
        PowerAction::Sleep => unsafe {
            let _ = windows::Win32::System::Power::SetSuspendState(false, false, false);
        },
        PowerAction::SignOut => shutdown(&["/l"]),
        PowerAction::Restart => shutdown(&["/r", "/t", "0"]),
        // /hybrid: shut down like Windows itself does (Fast Startup, if it is on). A plain /s is a
        // full shutdown, after which some USB keyboards keep their lighting off until replugged.
        PowerAction::Shutdown => shutdown(&["/s", "/hybrid", "/t", "0"]),
    }
}

fn shutdown(args: &[&str]) {
    let _ = Command::new("shutdown").args(args).creation_flags(CREATE_NO_WINDOW).spawn();
}
