//! Who's signed in and what's running: the header of the Settings dashboard.

use gpui::RenderImage;
use image::Frame;
use std::path::Path;
use std::sync::Arc;
use windows::Win32::NetworkManagement::NetManagement::{NetApiBufferFree, NetUserGetInfo, USER_INFO_10};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::core::{HSTRING, PCWSTR, w};

#[derive(Clone, Default)]
pub struct Profile {
    /// The account's full name ("Jane Doe"), or the user name.
    pub full_name: String,
    /// Windows user name.
    pub user: String,
    pub host: String,
    /// e.g. "Windows 11 Home".
    pub os: String,
    /// e.g. "25H2 · Build 26200.9974".
    pub version: String,
    /// Square-cropped profile picture.
    pub avatar: Option<Arc<RenderImage>>,
}

pub fn load(avatar: Option<&Path>) -> Profile {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let full_name = full_name(&user).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| user.clone());
    let build = reg_sz(w!("CurrentBuild")).unwrap_or_default();
    let build_no: u32 = build.parse().unwrap_or(0);
    let mut os = reg_sz(w!("ProductName")).unwrap_or_else(|| "Windows".into());
    // Windows 11 still reports "Windows 10" here.
    if build_no >= 22000 {
        os = os.replace("Windows 10", "Windows 11");
    }
    let mut version = String::new();
    if let Some(v) = reg_sz(w!("DisplayVersion")) {
        version.push_str(&v);
    }
    if !build.is_empty() {
        if !version.is_empty() {
            version.push_str(" · ");
        }
        version.push_str("Build ");
        version.push_str(&build);
        if let Some(ubr) = reg_dword(w!("UBR")) {
            version.push_str(&format!(".{ubr}"));
        }
    }
    Profile {
        full_name,
        user,
        host: std::env::var("COMPUTERNAME").unwrap_or_default(),
        os,
        version,
        avatar: avatar.and_then(load_avatar),
    }
}

/// Time since boot.
pub fn uptime() -> std::time::Duration {
    std::time::Duration::from_millis(unsafe { GetTickCount64() })
}

fn full_name(user: &str) -> Option<String> {
    unsafe {
        let mut buf: *mut u8 = std::ptr::null_mut();
        let name = HSTRING::from(user);
        if NetUserGetInfo(PCWSTR::null(), &name, 10, &mut buf) != 0 || buf.is_null() {
            return None;
        }
        let info = &*(buf as *const USER_INFO_10);
        let full = info.usri10_full_name.to_string().ok();
        let _ = NetApiBufferFree(Some(buf as *const _));
        full
    }
}

const CURRENT_VERSION: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");

fn reg_sz(value: PCWSTR) -> Option<String> {
    unsafe {
        let mut buf = [0u16; 256];
        let mut len = (buf.len() * 2) as u32;
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            CURRENT_VERSION,
            value,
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

fn reg_dword(value: PCWSTR) -> Option<u32> {
    unsafe {
        let mut v = 0u32;
        let mut len = 4u32;
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            CURRENT_VERSION,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut len),
        )
        .ok()
        .ok()?;
        Some(v)
    }
}

/// Decode, center-crop to a square (so a circular mask covers the actual
/// image) and downscale the profile picture.
fn load_avatar(path: &Path) -> Option<Arc<RenderImage>> {
    let img = image::open(path).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    let side = w.min(h);
    let square = image::imageops::crop_imm(&img, (w - side) / 2, (h - side) / 2, side, side).to_image();
    let mut square = if side > 256 {
        image::imageops::resize(&square, 256, 256, image::imageops::FilterType::Lanczos3)
    } else {
        square
    };
    // GPUI stores straight-alpha BGRA pixels.
    for pixel in square.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(square)])))
}
