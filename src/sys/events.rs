//! A dedicated thread with a Win32 message loop that owns the global hotkey
//! and WinEvent hooks (focus changes, windows appearing / disappearing,
//! title changes). Events are forwarded to the worker immediately, so the
//! bar reacts within a frame instead of waiting for a poll.

use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub enum OsEvent {
    Hotkey,
    Foreground,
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
static SHELLHOOK_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const HSHELL_FLASH: usize = 0x8006;

fn emit(ev: OsEvent) {
    if let Some(tx) = SINK.get() {
        let _ = tx.send(ev);
    }
}

/// Window procedure of our hidden shell-hook window: receives the same
/// notifications explorer's taskbar gets (flashing, display changes).
unsafe extern "system" fn hook_wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let shell_msg = SHELLHOOK_MSG.load(std::sync::atomic::Ordering::Relaxed);
    if shell_msg != 0 && msg == shell_msg {
        if std::env::var_os("CAELUM_DEBUG").is_some() {
            eprintln!("shellhook code={:#x} hwnd={:#x}", wp.0, lp.0);
        }
        match wp.0 {
            HSHELL_FLASH => emit(OsEvent::Flash(lp.0)),
            _ => emit(OsEvent::WindowsChanged),
        }
        return LRESULT(0);
    }
    if msg == WM_DISPLAYCHANGE {
        emit(OsEvent::DisplayChanged);
    }
    // explorer (re)started: take the taskband role again
    let created = TASKBAR_CREATED.load(std::sync::atomic::Ordering::Relaxed);
    if created != 0 && msg == created && !super::tray::is_broadcasting() && !super::tray::shutting_down() {
        // explorer (re)started: get in front of its new taskbar again
        super::tray::reassert();
        super::taskband::claim();
        emit(OsEvent::WindowsChanged);
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

type TaskmanFn = unsafe extern "system" fn(HWND) -> windows::core::BOOL;
type GetTaskmanFn = unsafe extern "system" fn() -> HWND;
static PREV_TASKMAN: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

unsafe fn user32_fn(name: windows::core::PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe {
        let m = windows::Win32::System::LibraryLoader::GetModuleHandleW(windows::core::w!("user32.dll")).ok()?;
        windows::Win32::System::LibraryLoader::GetProcAddress(m, name)
    }
}

unsafe fn become_taskman(h: HWND) {
    unsafe {
        let (Some(get), Some(set)) = (user32_fn(windows::core::s!("GetTaskmanWindow")), user32_fn(windows::core::s!("SetTaskmanWindow"))) else {
            return;
        };
        let get: GetTaskmanFn = std::mem::transmute(get);
        let set: TaskmanFn = std::mem::transmute(set);
        PREV_TASKMAN.store(get().0 as isize, std::sync::atomic::Ordering::Relaxed);
        let _ = set(h);
    }
}

/// Give the taskman role back to Explorer (called on exit).
pub fn restore_taskman() {
    let prev = PREV_TASKMAN.swap(0, std::sync::atomic::Ordering::Relaxed);
    if prev == 0 {
        return;
    }
    unsafe {
        if let Some(set) = user32_fn(windows::core::s!("SetTaskmanWindow")) {
            let set: TaskmanFn = std::mem::transmute(set);
            let _ = set(HWND(prev as *mut _));
        }
    }
}

unsafe fn create_hook_window() {
    unsafe {
        let class = windows::core::w!("caelum-shellhook");
        let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(hook_wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(h) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            windows::core::w!("caelum shell hook"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return;
        };
        let m = RegisterWindowMessageW(windows::core::w!("SHELLHOOK"));
        SHELLHOOK_MSG.store(m, std::sync::atomic::Ordering::Relaxed);
        let _ = RegisterShellHookWindow(h);

    }
}

unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_invalid() || id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 {
        if event != EVENT_SYSTEM_FOREGROUND {
            return;
        }
    }
    // Only top-level windows matter.
    unsafe {
        if event != EVENT_SYSTEM_FOREGROUND && GetAncestor(hwnd, GA_ROOT) != hwnd {
            return;
        }
    }
    emit(if event == EVENT_SYSTEM_FOREGROUND { OsEvent::Foreground } else { OsEvent::WindowsChanged });
}

fn parse_hotkey(spec: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut vk = None;
    for part in spec.split('+').map(|p| p.trim().to_lowercase()) {
        match part.as_str() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" => mods |= MOD_WIN,
            "space" => vk = Some(VK_SPACE.0 as u32),
            "enter" => vk = Some(VK_RETURN.0 as u32),
            "tab" => vk = Some(VK_TAB.0 as u32),
            k if k.len() == 1 => vk = Some(k.to_ascii_uppercase().chars().next()? as u32),
            k if k.starts_with('f') => vk = Some(VK_F1.0 as u32 + k[1..].parse::<u32>().ok()? - 1),
            _ => return None,
        }
    }
    Some((mods, vk?))
}

pub fn spawn(tx: flume::Sender<OsEvent>, hotkey: String) {
    let _ = SINK.set(tx);
    std::thread::Builder::new()
        .name("caelum-events".into())
        .spawn(move || unsafe {
            create_hook_window();
            TASKBAR_CREATED.store(RegisterWindowMessageW(windows::core::w!("TaskbarCreated")), std::sync::atomic::Ordering::Relaxed);
            if let Some(tx) = SINK.get() {
                super::taskband::create(tx.clone());
                if std::env::var_os("CAELUM_NO_TRAY").is_none() {
                    super::tray::create(tx.clone());
                }
            }
            if let Some((mods, vk)) = parse_hotkey(&hotkey) {
                if RegisterHotKey(None, 1, mods, vk).is_err() {
                    eprintln!("caelum: could not register hotkey '{hotkey}' (in use?)");
                }
            } else {
                eprintln!("caelum: invalid hotkey '{hotkey}'");
            }
            let ranges = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            ];
            for (a, b) in ranges {
                SetWinEventHook(a, b, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY {
                    emit(OsEvent::Hotkey);
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .expect("spawn events thread");
}
