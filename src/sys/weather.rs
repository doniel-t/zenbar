//! Current weather from Open-Meteo (free, no API key). Fetched with the
//! curl.exe that ships with Windows, every 15 minutes.

use std::os::windows::process::CommandExt;
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub city: String,
    pub temp: f32,
    pub code: u32,
    pub is_day: bool,
}

impl Weather {
    /// WMO weather code → short description.
    pub fn condition(&self) -> &'static str {
        match self.code {
            0 => "Clear",
            1 => "Mostly clear",
            2 => "Partly cloudy",
            3 => "Overcast",
            45 | 48 => "Fog",
            51 | 53 | 55 | 56 | 57 => "Drizzle",
            61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => "Rain",
            71 | 73 | 75 | 77 | 85 | 86 => "Snow",
            95 | 96 | 99 => "Thunderstorm",
            _ => "—",
        }
    }

    pub fn kind(&self) -> WeatherKind {
        match self.code {
            0 | 1 if self.is_day => WeatherKind::Sun,
            0 | 1 => WeatherKind::Moon,
            2 | 3 | 45 | 48 => WeatherKind::Cloud,
            71 | 73 | 75 | 77 | 85 | 86 => WeatherKind::Snow,
            95 | 96 | 99 => WeatherKind::Storm,
            _ => WeatherKind::Rain,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherKind {
    Sun,
    Moon,
    Cloud,
    Rain,
    Snow,
    Storm,
}

pub fn fetch(city: &str, lat: f32, lon: f32) -> Option<Weather> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,is_day"
    );
    let out = Command::new("curl.exe")
        .args(["-s", "--max-time", "10", &url])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let cur = v.get("current")?;
    Some(Weather {
        city: city.to_string(),
        temp: cur.get("temperature_2m")?.as_f64()? as f32,
        code: cur.get("weather_code")?.as_u64()? as u32,
        is_day: cur.get("is_day").and_then(|d| d.as_u64()).unwrap_or(1) == 1,
    })
}
