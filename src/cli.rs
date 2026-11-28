//! Command-line tools that run instead of the shell.
//!
//! * `--restore-taskbar`: give the native taskbar and tray icons back to
//!   Explorer (after zenbar was killed hard), then exit.
//! * `--dump-jumplist <exe>`: print what an app's right-click menu would show.
//! * `--wait-for-instance <pid>`: used by zenbar itself when it restarts.

use crate::sys;

/// Runs a command-line tool if `args` asks for one. Returns true when it did
/// (the shell must not start).
pub fn run(args: &[String]) -> bool {
    if let Some(i) = args.iter().position(|a| a == "--dump-jumplist") {
        let stem = args.get(i + 1).cloned().unwrap_or_default().to_lowercase();
        dump_jumplist(&stem);
        return true;
    }
    if args.iter().any(|a| a == "--restore-taskbar") {
        sys::taskband::release();
        // apps whose tray icons died with a crashed zenbar add them to Explorer again
        sys::tray::broadcast_created();
        sys::shell::restore_taskbar();
        return true;
    }
    false
}

/// The process id after `--wait-for-instance`, if given. A bare flag (as
/// older versions passed it) means "wait, but for no particular process".
pub fn wait_for_instance(args: &[String]) -> Option<u32> {
    let i = args.iter().position(|a| a == "--wait-for-instance")?;
    Some(args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or(0))
}

fn dump_jumplist(stem: &str) {
    sys::com::init_sta();
    let list = sys::jumplist::load(&[stem.to_string()], None);
    for t in &list.tasks {
        println!("task: {} (icon: {})", t.title, t.icon.is_some());
    }
    for r in &list.recent {
        println!("recent: {}", r.title);
    }
    println!("{} tasks, {} recent", list.tasks.len(), list.recent.len());
}
