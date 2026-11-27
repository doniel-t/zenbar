//! Installed keyboard input languages (Settings → Keyboard language) and
//! switching between them, like Windows' own input indicator — plus the
//! Japanese IME's A / あ toggle.
//!
//! Switching is done exactly like Win + Space: the request goes to the
//! *focused* window (our Settings flyout while it is open), and Windows'
//! "same input method for every app" default carries it to every app.
//! Sending it to a background window instead leaves the session half
//! switched (e.g. German selected but the Japanese IME's US key map active).

use super::shell::Hwnd;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SABBREVLANGNAME, LOCALE_SLOCALIZEDDISPLAYNAME};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardLayoutList, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_INPUTLANGCHANGEREQUEST,
};
use windows::core::{PCWSTR, w};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputLang {
    pub hkl: isize,
    /// e.g. "German (Germany)".
    pub name: String,
    /// e.g. "DEU".
    pub code: String,
    /// Keyboard layout, e.g. "German" or "United States-Dvorak".
    pub layout: String,
    /// Japanese: has the A / あ toggle.
    pub ime: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keyboard {
    pub langs: Vec<InputLang>,
    /// HKL of the active input language.
    pub current: isize,
    /// Japanese IME on (あ) / off (A), as last set from caelum. Windows offers
    /// no way to read another app's IME state, so this is what we asked for.
    pub ime_on: bool,
}

const LANG_JAPANESE: u32 = 0x11;
const VK_IME_ON: u16 = 0x16;
const VK_IME_OFF: u16 = 0x1A;

pub fn is_japanese(hkl: isize) -> bool {
    (hkl as usize & 0x3ff) as u32 == LANG_JAPANESE
}

/// Installed input languages and the one active in the foreground window.
pub fn query(ime_on: bool) -> Keyboard {
    unsafe {
        let n = GetKeyboardLayoutList(None);
        let mut list = vec![HKL::default(); n.max(0) as usize];
        let n = GetKeyboardLayoutList(Some(&mut list));
        list.truncate(n.max(0) as usize);
        let langs = list.into_iter().map(|h| describe(h.0 as isize)).collect();
        Keyboard { langs, current: current(), ime_on }
    }
}

/// The input language of the foreground window's thread.
pub fn current() -> isize {
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        GetKeyboardLayout(thread).0 as isize
    }
}

/// Switch to input language `hkl` through the focused window (see module docs).
pub fn set(hkl: isize) {
    unsafe {
        let fg: HWND = GetForegroundWindow();
        let _ = PostMessageW(Some(fg), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl));
    }
}

/// Turn the Japanese IME of the focused window on (あ) or off (A).
pub fn send_ime(on: bool) {
    let vk = VIRTUAL_KEY(if on { VK_IME_ON } else { VK_IME_OFF });
    let input = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } },
    };
    unsafe {
        SendInput(&[input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Is `hwnd` one of ours (or nothing)?
pub fn foreground_is(own: &[Hwnd]) -> bool {
    let fg = unsafe { GetForegroundWindow().0 as Hwnd };
    fg == 0 || own.contains(&fg)
}

fn describe(hkl: isize) -> InputLang {
    let langid = (hkl as usize & 0xffff) as u32;
    let mut locale = [0u16; 85];
    let len = unsafe { LCIDToLocaleName(langid, Some(&mut locale), 0) };
    let (name, code) = if len > 0 {
        let p = PCWSTR(locale.as_ptr());
        (locale_info(p, LOCALE_SLOCALIZEDDISPLAYNAME), locale_info(p, LOCALE_SABBREVLANGNAME))
    } else {
        (String::new(), String::new())
    };
    InputLang {
        hkl,
        name: if name.is_empty() { format!("{langid:04X}") } else { name },
        code: if code.is_empty() { format!("{langid:04X}") } else { code },
        layout: layout_text(hkl).unwrap_or_default(),
        ime: is_japanese(hkl),
    }
}

fn locale_info(locale: PCWSTR, kind: u32) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetLocaleInfoEx(locale, kind, Some(&mut buf)) };
    if len <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize - 1])
}

const LAYOUTS: PCWSTR = w!("SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts");

/// Display name of the keyboard layout behind an HKL. The high word is
/// either a layout language (KLID `0000xxxx`) or `Fxxx`, where `xxx` is the
/// "Layout Id" of a layout variant in the registry.
fn layout_text(hkl: isize) -> Option<String> {
    let device = ((hkl as usize) >> 16) as u32 & 0xffff;
    let klid = if device & 0xf000 == 0xf000 {
        find_layout_id(device & 0x0fff)?
    } else {
        format!("{device:08X}")
    };
    reg_string(&format!("SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts\\{klid}"), "Layout Text")
}

fn find_layout_id(id: u32) -> Option<String> {
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, LAYOUTS, None, KEY_READ, &mut key).ok().ok()?;
        let mut found = None;
        for i in 0.. {
            let mut name = [0u16; 64];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None)
                .is_err()
            {
                break;
            }
            let klid = String::from_utf16_lossy(&name[..len as usize]);
            let lid = reg_string(&format!("SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts\\{klid}"), "Layout Id");
            if lid.and_then(|s| u32::from_str_radix(s.trim(), 16).ok()) == Some(id) {
                found = Some(klid);
                break;
            }
        }
        let _ = RegCloseKey(key);
        found
    }
}

fn reg_string(subkey: &str, value: &str) -> Option<String> {
    let subkey: Vec<u16> = subkey.encode_utf16().chain([0]).collect();
    let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe {
        let mut buf = [0u16; 256];
        let mut len = (buf.len() * 2) as u32;
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
        .ok()
        .ok()?;
        let chars = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..chars]))
    }
}
