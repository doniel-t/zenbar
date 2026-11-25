//! Network throughput (download / upload bytes per second) and the list of
//! available Wi-Fi networks for the network panel.

use std::time::Instant;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::core::PCWSTR;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Throughput {
    /// bytes per second
    pub down: f64,
    pub up: f64,
}

pub struct ThroughputMeter {
    last: Option<(Instant, u64, u64)>,
}

impl ThroughputMeter {
    pub fn new() -> Self {
        Self { last: None }
    }

    /// Bytes in / out over all physical interfaces that are up.
    fn totals() -> (u64, u64) {
        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut table).is_err() || table.is_null() {
                return (0, 0);
            }
            let n = (*table).NumEntries as usize;
            let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), n);
            let (mut down, mut up) = (0u64, 0u64);
            for r in rows {
                let hardware = r.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
                if hardware && r.OperStatus == IfOperStatusUp && r.Type != 24 {
                    down += r.InOctets;
                    up += r.OutOctets;
                }
            }
            FreeMibTable(table as *const _);
            (down, up)
        }
    }

    pub fn sample(&mut self) -> Throughput {
        let now = Instant::now();
        let (d, u) = Self::totals();
        let out = match self.last {
            Some((t, d0, u0)) => {
                let dt = now.duration_since(t).as_secs_f64().max(0.001);
                Throughput { down: d.saturating_sub(d0) as f64 / dt, up: u.saturating_sub(u0) as f64 / dt }
            }
            None => Throughput::default(),
        };
        self.last = Some((now, d, u));
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WifiNet {
    pub ssid: String,
    /// 0..100
    pub signal: u32,
    pub secured: bool,
    pub connected: bool,
    /// Saved profile name, if Windows knows this network.
    pub profile: Option<String>,
}

struct Wlan {
    handle: HANDLE,
    iface: windows::core::GUID,
}

fn open() -> Option<Wlan> {
    unsafe {
        let mut ver = 0u32;
        let mut handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut ver, &mut handle) != 0 {
            return None;
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut list) != 0 || list.is_null() || (*list).dwNumberOfItems == 0 {
            let _ = WlanCloseHandle(handle, None);
            return None;
        }
        let iface = (*list).InterfaceInfo[0].InterfaceGuid;
        WlanFreeMemory(list as *const _);
        Some(Wlan { handle, iface })
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            let _ = WlanCloseHandle(self.handle, None);
        }
    }
}

/// Ask the adapter for a fresh scan (results arrive a few seconds later).
pub fn scan() {
    if let Some(w) = open() {
        unsafe {
            let _ = WlanScan(w.handle, &w.iface, None, None, None);
        }
    }
}

/// None = no Wi-Fi adapter.
pub fn networks() -> Option<Vec<WifiNet>> {
    let w = open()?;
    let mut out: Vec<WifiNet> = Vec::new();
    unsafe {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        if WlanGetAvailableNetworkList(w.handle, &w.iface, 0, None, &mut list) != 0 || list.is_null() {
            return Some(out);
        }
        let n = (*list).dwNumberOfItems as usize;
        let items = std::slice::from_raw_parts((*list).Network.as_ptr(), n);
        for it in items {
            let len = (it.dot11Ssid.uSSIDLength as usize).min(32);
            let ssid = String::from_utf8_lossy(&it.dot11Ssid.ucSSID[..len]).into_owned();
            if ssid.is_empty() {
                continue;
            }
            let profile = {
                let p = &it.strProfileName;
                let end = p.iter().position(|c| *c == 0).unwrap_or(p.len());
                let s = String::from_utf16_lossy(&p[..end]);
                (!s.is_empty()).then_some(s)
            };
            let net = WifiNet {
                ssid: ssid.clone(),
                signal: it.wlanSignalQuality,
                secured: it.bSecurityEnabled.as_bool(),
                connected: it.dwFlags & 1 != 0,
                profile,
            };
            match out.iter_mut().find(|n| n.ssid == ssid) {
                Some(existing) => {
                    existing.signal = existing.signal.max(net.signal);
                    existing.connected |= net.connected;
                    if existing.profile.is_none() {
                        existing.profile = net.profile;
                    }
                }
                None => out.push(net),
            }
        }
        WlanFreeMemory(list as *const _);
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
    Some(out)
}

/// Connect using a saved profile. Returns false if that wasn't possible.
pub fn connect(profile: &str) -> bool {
    let Some(w) = open() else { return false };
    let wide: Vec<u16> = profile.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(wide.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_any,
            dwFlags: 0,
        };
        WlanConnect(w.handle, &w.iface, &params, None) == 0
    }
}
