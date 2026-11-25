//! Network status for the bar (Wi-Fi / Ethernet / cellular, SSID, bars).

use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetKind {
    #[default]
    None,
    Wifi,
    Ethernet,
    Cellular,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Net {
    pub kind: NetKind,
    /// SSID for Wi-Fi, profile name otherwise.
    pub name: String,
    /// Signal strength 0..=5 (Wi-Fi / cellular).
    pub bars: u8,
    /// Connected to the internet (not just the local network).
    pub internet: bool,
}

pub fn query() -> Net {
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return Net::default();
    };
    let level = profile.GetNetworkConnectivityLevel().unwrap_or(NetworkConnectivityLevel::None);
    if level == NetworkConnectivityLevel::None {
        return Net::default();
    }
    let internet = level == NetworkConnectivityLevel::InternetAccess;
    let bars = profile.GetSignalBars().and_then(|r| r.Value()).unwrap_or(5).min(5);
    if profile.IsWlanConnectionProfile().unwrap_or(false) {
        let ssid = profile
            .WlanConnectionProfileDetails()
            .and_then(|d| d.GetConnectedSsid())
            .map(|s| s.to_string())
            .unwrap_or_default();
        Net { kind: NetKind::Wifi, name: ssid, bars, internet }
    } else if profile.IsWwanConnectionProfile().unwrap_or(false) {
        let name = profile.ProfileName().map(|s| s.to_string()).unwrap_or_default();
        Net { kind: NetKind::Cellular, name, bars, internet }
    } else {
        let name = profile.ProfileName().map(|s| s.to_string()).unwrap_or_default();
        Net { kind: NetKind::Ethernet, name, bars: 5, internet }
    }
}
