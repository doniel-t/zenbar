//! Windows virtual desktops as "workspaces".
//!
//! There's no public API to enumerate virtual desktops, but explorer mirrors
//! them in the registry. Switching is done by synthesizing Ctrl+Win+Arrow,
//! which keeps the native animation and never breaks across Windows builds.

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::w;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Desktops {
    pub count: usize,
    pub current: usize,
}

fn read_binary(value: windows::core::PCWSTR) -> Option<Vec<u8>> {
    unsafe {
        let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops");
        let mut len: u32 = 0;
        if RegGetValueW(HKEY_CURRENT_USER, key, value, RRF_RT_REG_BINARY, None, None, Some(&mut len)).is_err() {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            value,
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
        .ok()
        .ok()?;
        buf.truncate(len as usize);
        Some(buf)
    }
}

pub fn query() -> Desktops {
    let ids = read_binary(w!("VirtualDesktopIDs")).unwrap_or_default();
    let count = (ids.len() / 16).max(1);
    let current = read_binary(w!("CurrentVirtualDesktop"))
        .and_then(|cur| ids.as_chunks::<16>().0.iter().position(|id| id == cur.as_slice()))
        .unwrap_or(0);
    Desktops { count, current }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if matches!(vk, VK_LEFT | VK_RIGHT | VK_LWIN) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// Move `delta` desktops left (negative) or right (positive).
pub fn switch_by(delta: i32) {
    if delta == 0 {
        return;
    }
    let arrow = if delta > 0 { VK_RIGHT } else { VK_LEFT };
    let mut inputs = vec![key(VK_LCONTROL, false), key(VK_LWIN, false)];
    for _ in 0..delta.unsigned_abs() {
        inputs.push(key(arrow, false));
        inputs.push(key(arrow, true));
    }
    inputs.push(key(VK_LWIN, true));
    inputs.push(key(VK_LCONTROL, true));
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

pub fn switch_to(target: usize) {
    let d = query();
    switch_by(target as i32 - d.current as i32);
}
