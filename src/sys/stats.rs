//! CPU / memory / battery / volume.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub cpu: f32,
    pub mem: f32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub battery: Option<Battery>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    pub percent: f32,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Volume {
    pub level: f32,
    pub muted: bool,
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

pub struct StatsSampler {
    last: Option<(u64, u64, u64)>,
    smoothed_cpu: f32,
}

impl StatsSampler {
    pub fn new() -> Self {
        Self { last: None, smoothed_cpu: 0.0 }
    }

    pub fn sample(&mut self) -> Stats {
        let mut s = Stats::default();
        unsafe {
            let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
                let now = (ft(idle), ft(kernel), ft(user));
                if let Some((i0, k0, u0)) = self.last {
                    let di = now.0.saturating_sub(i0) as f64;
                    let total = (now.1.saturating_sub(k0) + now.2.saturating_sub(u0)) as f64;
                    if total > 0.0 {
                        let cpu = (1.0 - di / total).clamp(0.0, 1.0) as f32;
                        self.smoothed_cpu = self.smoothed_cpu * 0.4 + cpu * 0.6;
                    }
                }
                self.last = Some(now);
            }
            s.cpu = self.smoothed_cpu;

            let mut mem = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut mem).is_ok() {
                let total = mem.ullTotalPhys as f64;
                let used = total - mem.ullAvailPhys as f64;
                s.mem = (used / total) as f32;
                s.mem_used_gb = (used / 1073741824.0) as f32;
                s.mem_total_gb = (total / 1073741824.0) as f32;
            }

            let mut p = SYSTEM_POWER_STATUS::default();
            if GetSystemPowerStatus(&mut p).is_ok() && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100 {
                s.battery = Some(Battery {
                    percent: p.BatteryLifePercent as f32 / 100.0,
                    charging: p.ACLineStatus == 1,
                });
            }
        }
        s
    }
}

/// Requires COM on the calling thread.
fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = e.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

pub fn volume() -> Option<Volume> {
    unsafe {
        let ep = endpoint()?;
        Some(Volume { level: ep.GetMasterVolumeLevelScalar().ok()?, muted: ep.GetMute().ok()?.as_bool() })
    }
}

pub fn set_volume(level: f32) {
    if let Some(ep) = endpoint() {
        unsafe {
            let _ = ep.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
            if level > 0.0 {
                let _ = ep.SetMute(false, std::ptr::null());
            }
        }
    }
}

pub fn toggle_mute() {
    if let Some(ep) = endpoint() {
        unsafe {
            if let Ok(m) = ep.GetMute() {
                let _ = ep.SetMute(!m.as_bool(), std::ptr::null());
            }
        }
    }
}
