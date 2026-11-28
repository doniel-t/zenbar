//! The launcher hotkey.
//!
//! Ordinary combos use `RegisterHotKey`. Combos Windows keeps for itself
//! (Win + Space switches input languages, Explorer owns most Win + key
//! shortcuts) can't be registered, so those are taken with a low-level
//! keyboard hook that swallows the key before Windows sees it.
//!
//! The hook runs on its own thread: Windows silently removes a low-level hook
//! whose thread is slow to answer, so it must never share a message loop with
//! anything that can block.

use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static VK: AtomicU32 = AtomicU32::new(0);
static MODS: AtomicU32 = AtomicU32::new(0);
/// The hotkey's key while it is held (its auto-repeats and key-up are swallowed too).
static HELD: AtomicU32 = AtomicU32::new(0);
/// Time stamp of the last swallowed key-down, to tell auto-repeat from a new
/// press whose key-up was never seen.
static HELD_AT: AtomicU32 = AtomicU32::new(0);
/// An unassigned virtual key, pressed while Win / Alt is still held so their
/// release isn't taken as a tap (which opens Start / the app's menu bar).
const VK_MASK: u16 = 0xE8;
/// Longer than the slowest key-repeat delay Windows offers (1 s).
const REPEAT_GAP_MS: u32 = 1100;

/// Parses a hotkey like `"win+space"` or `"ctrl+shift+k"` into modifiers and
/// a virtual key. Exactly one key is allowed, plus any modifiers.
pub fn parse(spec: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut vk = None;
    for part in spec.split('+').map(|p| p.trim().to_lowercase()) {
        match part.as_str() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" => mods |= MOD_WIN,
            key => {
                if vk.is_some() {
                    return None; // two keys
                }
                vk = Some(key_code(key)?);
            }
        }
    }
    Some((mods, vk?))
}

/// The virtual key for a key name: a letter or digit, `f1`–`f24`, or a named key.
fn key_code(name: &str) -> Option<u32> {
    let named = match name {
        "space" => VK_SPACE,
        "enter" | "return" => VK_RETURN,
        "tab" => VK_TAB,
        "esc" | "escape" => VK_ESCAPE,
        "backspace" => VK_BACK,
        "insert" => VK_INSERT,
        "delete" | "del" => VK_DELETE,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        _ => VIRTUAL_KEY(0),
    };
    if named.0 != 0 {
        return Some(named.0 as u32);
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphanumeric()
    {
        // letters and digits are their own (upper-case) virtual-key codes
        return Some(c.to_ascii_uppercase() as u32);
    }
    let n: u32 = name.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then(|| VK_F1.0 as u32 + n - 1)
}

/// Set up the launcher hotkey. Call on a thread with a message loop: a
/// registered hotkey arrives there as `WM_HOTKEY` (id 1); a hooked one is
/// reported straight to `fire`.
pub fn install(spec: &str, fire: fn()) {
    let Some((mods, vk)) = parse(spec) else {
        log::error!("invalid hotkey '{spec}'");
        return;
    };
    if mods.0 & MOD_WIN.0 == 0 {
        if unsafe { RegisterHotKey(None, 1, mods, vk) }.is_ok() {
            return;
        }
        log::info!("hotkey '{spec}' is taken, intercepting it instead");
    }
    spawn_hook(mods, vk, fire);
}

static FIRE: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

fn spawn_hook(mods: HOT_KEY_MODIFIERS, vk: u32, fire: fn()) {
    MODS.store(mods.0, Ordering::Relaxed);
    VK.store(vk, Ordering::Relaxed);
    let _ = FIRE.set(fire);
    std::thread::Builder::new()
        .name("caelum-hotkey".into())
        .spawn(|| unsafe {
            let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
            if SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard), Some(hinst.into()), 0).is_err() {
                log::error!("could not install the hotkey hook");
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .expect("spawn hotkey thread");
}

fn pressed(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

/// Exactly the hotkey's modifiers are held (Win + Space must not also catch
/// Ctrl + Win + Space, which switches to the previous input language).
fn modifiers_match() -> bool {
    let mods = MODS.load(Ordering::Relaxed);
    let want = |m: HOT_KEY_MODIFIERS| mods & m.0 != 0;
    (pressed(VK_LWIN) || pressed(VK_RWIN)) == want(MOD_WIN)
        && pressed(VK_CONTROL) == want(MOD_CONTROL)
        && pressed(VK_SHIFT) == want(MOD_SHIFT)
        && pressed(VK_MENU) == want(MOD_ALT)
}

fn mask_modifier_release() {
    if !(pressed(VK_LWIN) || pressed(VK_RWIN) || pressed(VK_MENU)) {
        return;
    }
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(VK_MASK),
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], size_of::<INPUT>() as i32);
    }
}

/// The low-level keyboard hook. Must answer fast: Windows drops a slow hook.
unsafe extern "system" fn ll_keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this as a WH_KEYBOARD_LL hook; for HC_ACTION, `lp`
    // points to a KBDLLHOOKSTRUCT that is valid for the duration of the call.
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let vk = VK.load(Ordering::Relaxed);
            // Injected presses count too (remappers such as AutoHotkey send
            // them); the mask key we inject ourselves is never the hotkey's key.
            if k.vkCode == vk {
                let msg = wp.0 as u32;
                if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                    let repeat = HELD.load(Ordering::Relaxed) == vk
                        && k.time.wrapping_sub(HELD_AT.load(Ordering::Relaxed)) < REPEAT_GAP_MS;
                    if repeat && modifiers_match() {
                        HELD_AT.store(k.time, Ordering::Relaxed);
                        return LRESULT(1);
                    }
                    HELD.store(0, Ordering::Relaxed);
                    if modifiers_match() {
                        HELD.store(vk, Ordering::Relaxed);
                        HELD_AT.store(k.time, Ordering::Relaxed);
                        mask_modifier_release();
                        if let Some(fire) = FIRE.get() {
                            fire();
                        }
                        return LRESULT(1);
                    }
                } else if (msg == WM_KEYUP || msg == WM_SYSKEYUP) && HELD.swap(0, Ordering::Relaxed) == vk {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_ESCAPE, VK_F4, VK_F24, VK_SPACE,
    };

    #[test]
    fn parses_common_hotkeys() {
        assert_eq!(parse("win+space"), Some((MOD_NOREPEAT | MOD_WIN, VK_SPACE.0 as u32)));
        assert_eq!(parse(" Ctrl + Shift + K "), Some((MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT, 'K' as u32)));
        assert_eq!(parse("alt+f4"), Some((MOD_NOREPEAT | MOD_ALT, VK_F4.0 as u32)));
        assert_eq!(parse("ctrl+f24"), Some((MOD_NOREPEAT | MOD_CONTROL, VK_F24.0 as u32)));
        assert_eq!(parse("ctrl+1"), Some((MOD_NOREPEAT | MOD_CONTROL, '1' as u32)));
        assert_eq!(parse("win+esc"), Some((MOD_NOREPEAT | MOD_WIN, VK_ESCAPE.0 as u32)));
    }

    #[test]
    fn rejects_nonsense() {
        for spec in ["", "ctrl", "ctrl+f0", "ctrl+f25", "ctrl+,", "ctrl+a+b", "hyper+space", "ctrl+fx"] {
            assert_eq!(parse(spec), None, "{spec:?}");
        }
    }
}
