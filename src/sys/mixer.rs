//! Per-app volume mixer (the audio sessions of the default output device).

use super::windows_list;
use gpui::RenderImage;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::Interface;

#[derive(Clone)]
pub struct AppVolume {
    pub pid: u32,
    pub name: String,
    pub icon: Option<Arc<RenderImage>>,
    pub level: f32,
    pub muted: bool,
    /// Currently producing sound.
    pub active: bool,
}

impl PartialEq for AppVolume {
    fn eq(&self, o: &Self) -> bool {
        self.pid == o.pid
            && self.name == o.name
            && self.level == o.level
            && self.muted == o.muted
            && self.active == o.active
    }
}

pub struct Mixer {
    icons: HashMap<String, Option<Arc<RenderImage>>>,
}

fn for_each_session(mut f: impl FnMut(u32, &IAudioSessionControl2, &ISimpleAudioVolume)) {
    unsafe {
        let Ok(e) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return;
        };
        let Ok(dev) = e.GetDefaultAudioEndpoint(eRender, eConsole) else { return };
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return };
        let Ok(list) = mgr.GetSessionEnumerator() else { return };
        let n = list.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(ctl) = list.GetSession(i) else { continue };
            let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
            if ctl2.IsSystemSoundsSession().is_ok() && ctl2.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK
            {
                continue;
            }
            if ctl.GetState().map(|s| s == AudioSessionStateExpired).unwrap_or(true) {
                continue;
            }
            let pid = ctl2.GetProcessId().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() else { continue };
            f(pid, &ctl2, &vol);
        }
    }
}

impl Mixer {
    pub fn new() -> Self {
        Self { icons: HashMap::new() }
    }

    /// Requires COM on the calling thread.
    pub fn sessions(&mut self) -> Vec<AppVolume> {
        let mut out: Vec<AppVolume> = Vec::new();
        let mut found: Vec<(u32, f32, bool, bool)> = Vec::new();
        for_each_session(|pid, ctl, vol| unsafe {
            let level = vol.GetMasterVolume().unwrap_or(1.0);
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let active = ctl.GetState().map(|s| s == AudioSessionStateActive).unwrap_or(false);
            found.push((pid, level, muted, active));
        });
        let me = std::process::id();
        let mut exes: Vec<String> = Vec::new();
        for (pid, level, muted, active) in found {
            if pid == me {
                continue; // our own visualizer capture
            }
            let exe = windows_list::process_path(pid).unwrap_or_default();
            if exe.is_empty() {
                continue;
            }
            // one row per app, even if it plays from several processes
            if let Some(i) = exes.iter().position(|e| e.eq_ignore_ascii_case(&exe)) {
                out[i].active |= active;
                continue;
            }
            exes.push(exe.clone());
            let icon = self.icons.entry(exe.clone()).or_insert_with(|| windows_list::shell_image(&exe, 48)).clone();
            out.push(AppVolume { pid, name: windows_list::pretty_app_name(&exe), icon, level, muted, active });
        }
        // playing apps first, then by name
        out.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out
    }
}

/// True if `p` belongs to the same app (exe) as `pid`.
fn same_app(pid: u32) -> impl FnMut(u32) -> bool {
    let exe = windows_list::process_path(pid).unwrap_or_default();
    move |p: u32| {
        p == pid || (!exe.is_empty() && windows_list::process_path(p).is_some_and(|e| e.eq_ignore_ascii_case(&exe)))
    }
}

pub fn set_level(pid: u32, level: f32) {
    let mut same = same_app(pid);
    for_each_session(|p, _, vol| unsafe {
        if same(p) {
            let _ = vol.SetMasterVolume(level.clamp(0.0, 1.0), std::ptr::null());
            if level > 0.0 {
                let _ = vol.SetMute(false, std::ptr::null());
            }
        }
    });
}

pub fn toggle_mute(pid: u32) {
    let mut target: Option<bool> = None;
    let mut same = same_app(pid);
    for_each_session(|p, _, vol| unsafe {
        if same(p) {
            let m = *target.get_or_insert_with(|| !vol.GetMute().map(|b| b.as_bool()).unwrap_or(false));
            let _ = vol.SetMute(m, std::ptr::null());
        }
    });
}
