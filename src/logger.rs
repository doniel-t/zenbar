//! A small file logger behind the `log` macros.
//!
//! Writes to `caelum.log` in the data folder (the previous run's log is kept
//! as `caelum.old.log`), and to stderr in debug builds. The level comes from
//! `CAELUM_LOG` (`error`, `warn`, `info`, `debug`, `trace`); `CAELUM_DEBUG=1`
//! is a shortcut for `debug`. The default is `info`.

use log::{LevelFilter, Log, Metadata, Record};
use std::fs::File;
use std::io::Write;
use std::sync::Mutex;

struct Logger {
    file: Mutex<Option<File>>,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} {:<5} {}: {}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
            record.level(),
            record.target().trim_start_matches("caelum::"),
            record.args()
        );
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = file.as_mut() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Some(f) = self.file.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = f.flush();
        }
    }
}

fn level_from_env() -> LevelFilter {
    if let Some(level) = std::env::var("CAELUM_LOG").ok().and_then(|l| l.parse().ok()) {
        return level;
    }
    if std::env::var_os("CAELUM_DEBUG").is_some() { LevelFilter::Debug } else { LevelFilter::Info }
}

/// Start logging. Call once, first thing in `main`.
pub fn init() {
    let dir = crate::config::dir();
    let path = dir.join("caelum.log");
    let _ = std::fs::rename(&path, dir.join("caelum.old.log"));
    let file = File::create(&path).ok();
    let logger = Box::leak(Box::new(Logger { file: Mutex::new(file) }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level_from_env());
    }
}

/// True when debug logging is on (for diagnostics that are costly to build).
pub fn debug_enabled() -> bool {
    log::log_enabled!(log::Level::Debug)
}
