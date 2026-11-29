//! A dedicated thread with a Win32 message loop that owns the global hotkey
//! and WinEvent hooks (focus changes, windows appearing / disappearing,
//! title changes). Events are forwarded to the worker immediately, so the
//! bar reacts within a frame instead of waiting for a poll.

use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub enum OsEvent {
    Foreground,
    /// The foreground window moved or resized (e.g. left fullscreen).
    ForegroundMoved,
    WindowsChanged,
    /// A window asked for attention (FlashWindowEx) — e.g. a Discord DM.
    Flash(isize),
    /// Monitors were added / removed / changed resolution.
    DisplayChanged,
    /// An app set (Some) or removed (None) its taskbar overlay badge.
    OverlayIcon(isize, Option<std::sync::Arc<gpui::RenderImage>>),
    /// The overlay badge's accessible description ("3 unread messages").
    OverlayDescription(isize, String),
    /// Apps added / changed / removed tray icons.
    TrayChanged,
}

static SINK: OnceLock<flume::Sender<OsEvent>> = OnceLock::new();
/// Where a hotkey press goes: straight to the UI, so the launcher opens even
/// while the worker is busy with something slow.
static HOTKEY: OnceLock<flume::Sender<super::Update>> = OnceLock::new();
static SHELLHOOK_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const HSHELL_FLASH: usize = 0x8006;

fn fire_hotkey() {
    if let Some(tx) = HOTKEY.get() {
        let _ = tx.send(super::Update::Hotkey(super::shell::cursor_monitor()));
    }
}

fn emit(ev: OsEvent) {
    if let Some(tx) = SINK.get() {
        let _ = tx.send(ev);
    }
}

/// Window procedure of our hidden shell-hook window: receives the same
/// notifications explorer's taskbar gets (flashing, display changes).
/// Only reads its arguments as numbers, so nothing here can be unsound.
unsafe extern "system" fn hook_wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let shell_msg = SHELLHOOK_MSG.load(std::sync::atomic::Ordering::Relaxed);
    if shell_msg != 0 && msg == shell_msg {
        log::debug!("shellhook code={:#x} hwnd={:#x}", wp.0, lp.0);

        match wp.0 {
            HSHELL_FLASH => emit(OsEvent::Flash(lp.0)),
            _ => emit(OsEvent::WindowsChanged),
        }
        return LRESULT(0);
    }
    if msg == WM_DISPLAYCHANGE {
        emit(OsEvent::DisplayChanged);
    }
    let created = TASKBAR_CREATED.load(std::sync::atomic::Ordering::Relaxed);
    if created != 0 && msg == created && !super::tray::is_broadcasting() && !super::tray::shutting_down() {
        // explorer (re)started: get in front of its new taskbar again
        super::tray::reassert();
        super::taskband::claim();
        emit(OsEvent::WindowsChanged);
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// The hidden window that receives shell-hook messages (flashing windows,
/// display changes, Explorer restarts).
fn create_hook_window() {
    let Some(h) = super::window::create(super::window::Spec {
        class: windows::core::w!("zenbar-shellhook"),
        title: windows::core::w!("zenbar shell hook"),
        wndproc: Some(hook_wndproc),
        ex_style: WS_EX_TOOLWINDOW,
        style: WS_POPUP,
        parent: None,
    }) else {
        log::error!("no shell hook window: flashing windows and display changes won't be noticed");
        return;
    };
    // SAFETY: plain FFI calls with a window we just created.
    unsafe {
        let m = RegisterWindowMessageW(windows::core::w!("SHELLHOOK"));
        SHELLHOOK_MSG.store(m, std::sync::atomic::Ordering::Relaxed);
        if !RegisterShellHookWindow(h).as_bool() {
            log::warn!("RegisterShellHookWindow failed");
        }
    }
}

/// WinEvent callback (out of context): only reads its arguments as handles
/// and numbers.
unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if (hwnd.is_invalid() || id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32)
        && event != EVENT_SYSTEM_FOREGROUND
    {
        return;
    }
    // Only top-level windows matter.
    unsafe {
        if event != EVENT_SYSTEM_FOREGROUND && GetAncestor(hwnd, GA_ROOT) != hwnd {
            return;
        }
        // Moves fire constantly; only the foreground window's matter (fullscreen).
        if event == EVENT_OBJECT_LOCATIONCHANGE {
            if hwnd == GetForegroundWindow() {
                emit(OsEvent::ForegroundMoved);
            }
            return;
        }
    }
    emit(if event == EVENT_SYSTEM_FOREGROUND { OsEvent::Foreground } else { OsEvent::WindowsChanged });
}

/// Starts the events thread. OS events go to `tx` (the worker); hotkey
/// presses go to `updates` (the UI) directly.
pub fn spawn(tx: flume::Sender<OsEvent>, updates: flume::Sender<super::Update>, hotkey: String) {
    let _ = SINK.set(tx);
    let _ = HOTKEY.set(updates);
    std::thread::Builder::new()
        .name("zenbar-events".into())
        .spawn(move || unsafe {
            create_hook_window();
            TASKBAR_CREATED.store(
                RegisterWindowMessageW(windows::core::w!("TaskbarCreated")),
                std::sync::atomic::Ordering::Relaxed,
            );
            if let Some(tx) = SINK.get() {
                super::taskband::create(tx.clone());
                if std::env::var_os("ZENBAR_NO_TRAY").is_none() {
                    super::tray::create(tx.clone());
                }
            }
            super::hotkey::install(&hotkey, fire_hotkey);
            let ranges = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
                (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            ];
            for (a, b) in ranges {
                let hook =
                    SetWinEventHook(a, b, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
                if hook.is_invalid() {
                    log::error!("could not hook window events {a:#x}..{b:#x}: the bar may react late");
                }
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY {
                    fire_hotkey();
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .expect("spawn events thread");
}
