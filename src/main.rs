#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! caelum: a desktop shell for Windows 11 (bar, popouts, launcher, tray).
//!
//! `main` only decides between a command-line tool (`cli`) and the shell
//! itself (`app`).

mod anim;
mod app;
mod cli;
mod config;
mod logger;
mod prefs;
mod state;
mod sys;
mod theme;
mod ui;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if cli::run(&args) {
        return;
    }
    app::run(cli::wait_for_instance(&args));
}
