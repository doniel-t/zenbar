//! Starting apps, files and URIs the way Explorer does.
//!
//! `ShellExecute` may hand the job to shell extensions that need a
//! single-threaded COM apartment, so every launch runs on one long-lived STA
//! thread (`caelum-launch`). Callers never wait for it.

use std::os::windows::process::CommandExt;
use std::sync::OnceLock;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

/// `CREATE_NEW_CONSOLE` for the plain `cmd.exe` fallback.
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

type Job = Box<dyn FnOnce() + Send>;

fn jobs() -> &'static flume::Sender<Job> {
    static JOBS: OnceLock<flume::Sender<Job>> = OnceLock::new();
    JOBS.get_or_init(|| {
        let (tx, rx) = flume::unbounded::<Job>();
        std::thread::Builder::new()
            .name("caelum-launch".into())
            .spawn(move || {
                super::com::init_sta();
                for job in rx.iter() {
                    job();
                }
            })
            .expect("spawn launch thread");
        tx
    })
}

fn on_launch_thread(job: impl FnOnce() + Send + 'static) {
    let _ = jobs().send(Box::new(job));
}

fn shell_execute(verb: &'static str, target: String) {
    on_launch_thread(move || {
        let (verb_w, target_w) = (HSTRING::from(verb), HSTRING::from(target.as_str()));
        // SAFETY: both strings outlive the call; no window or parameters are passed.
        let result = unsafe { ShellExecuteW(None, &verb_w, &target_w, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        // values up to 32 are error codes
        if result.0 as usize <= 32 {
            log::warn!("could not {verb} {target:?} (ShellExecute error {})", result.0 as usize);
        }
    });
}

/// Open a file, folder, shortcut, program or URI (`ms-settings:…`) with its default handler.
pub fn open(target: &str) {
    shell_execute("open", target.to_string());
}

/// Start an app from the app index by its AppUserModelID / parsing name.
pub fn open_app(id: &str) {
    shell_execute("open", format!("shell:AppsFolder\\{id}"));
}

/// Start a program, app (`shell:AppsFolder\…`) or file elevated.
pub fn run_as_admin(target: &str) {
    shell_execute("runas", target.to_string());
}

/// Show a file in Explorer with it selected.
pub fn reveal(path: &str) {
    let arg = format!("/select,\"{path}\"");
    if let Err(e) = std::process::Command::new("explorer.exe").raw_arg(arg).spawn() {
        log::warn!("could not show {path:?} in Explorer: {e}");
    }
}

/// The "Open with" dialog for a file.
pub fn open_with(path: &str) {
    let arg = format!("shell32.dll,OpenAs_RunDLL {path}");
    if let Err(e) = std::process::Command::new("rundll32.exe").raw_arg(arg).spawn() {
        log::warn!("could not open the Open with dialog: {e}");
    }
}

/// Windows Terminal in a folder (plain cmd if Terminal is missing).
///
/// The folder is the new process's working directory rather than an
/// argument, so names with `&` or `;` can't be read as commands.
pub fn terminal(dir: &str) {
    if std::process::Command::new("wt.exe").args(["-d", "."]).current_dir(dir).spawn().is_ok() {
        return;
    }
    if let Err(e) = std::process::Command::new("cmd.exe").current_dir(dir).creation_flags(CREATE_NEW_CONSOLE).spawn() {
        log::warn!("could not open a terminal in {dir:?}: {e}");
    }
}
