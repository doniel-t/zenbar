//! Audio visualizer source: captures what the speakers are playing (WASAPI
//! loopback), runs an FFT and publishes smoothed, log-spaced frequency bands.
//! The UI reads `bands()` every frame; nothing goes through the update
//! channel, so a 60fps visualizer doesn't re-render the rest of the shell.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};

pub const BANDS: usize = 28;
const N: usize = 2048;

static SPECTRUM: Mutex<[f32; BANDS]> = Mutex::new([0.0; BANDS]);
static LOUD: AtomicBool = AtomicBool::new(false);

/// Current band levels (0..1), low → high frequency.
pub fn bands() -> [f32; BANDS] {
    *SPECTRUM.lock().unwrap()
}

/// True while there is audible output (so the UI knows to animate).
pub fn is_active() -> bool {
    LOUD.load(Ordering::Relaxed)
}

pub fn spawn() {
    std::thread::Builder::new()
        .name("caelum-audio".into())
        .spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            loop {
                if let Err(e) = capture_loop() {
                    if std::env::var_os("CAELUM_DEBUG").is_some() {
                        eprintln!("audio capture: {e:?}");
                    }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        })
        .unwrap();
}

fn default_device_id(e: &IMMDeviceEnumerator) -> Option<String> {
    unsafe {
        let dev = e.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let id = dev.GetId().ok()?;
        let s = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const _));
        s
    }
}

unsafe fn capture_loop() -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let device_id = default_device_id(&enumerator);
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let fmt = client.GetMixFormat()?;
        let channels = (*fmt).nChannels.max(1) as usize;
        let bits = (*fmt).wBitsPerSample;
        let rate = (*fmt).nSamplesPerSec as f32;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt, None)?;
        CoTaskMemFree(Some(fmt as *const _));
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;

        let mut ring = vec![0f32; N];
        let mut pos = 0usize;
        let mut smooth = [0f32; BANDS];
        // auto-gain: loudest recent band level in dB (decays slowly)
        let mut ref_db = -40.0f32;
        let mut last_data = Instant::now();
        let mut last_device_check = Instant::now();
        let window: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).collect();
        let edges = band_edges(rate);
        let mut tempo = super::tempo::Tracker::new(rate);
        let debug = std::env::var_os("CAELUM_DEBUG").is_some();
        if debug {
            eprintln!("audio: device={device_id:?} channels={channels} bits={bits} rate={rate}");
        }
        let mut dbg_t = Instant::now();
        let mut dbg_frames = 0u64;
        let mut dbg_peak = 0f32;

        loop {
            std::thread::sleep(Duration::from_millis(15));

            loop {
                let frames = capture.GetNextPacketSize()?;
                if frames == 0 {
                    break;
                }
                let mut data: *mut u8 = std::ptr::null_mut();
                let mut n: u32 = 0;
                let mut flags: u32 = 0;
                capture.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                let silent = flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                for f in 0..n as usize {
                    let mut sum = 0.0f32;
                    // front left/right only: surround layouts (e.g. 7.1 virtual
                    // devices) are mostly empty channels that would dilute the mix
                    let used = channels.min(2);
                    if !silent && !data.is_null() {
                        for c in 0..used {
                            let i = f * channels + c;
                            sum += match bits {
                                32 => *(data as *const f32).add(i),
                                16 => *(data as *const i16).add(i) as f32 / 32768.0,
                                _ => 0.0,
                            };
                        }
                    }
                    ring[pos] = sum / used as f32;
                    tempo.push(ring[pos]);
                    dbg_peak = dbg_peak.max(ring[pos].abs());
                    pos = (pos + 1) % N;
                }
                capture.ReleaseBuffer(n)?;
                dbg_frames += n as u64;
                if n > 0 && !silent {
                    last_data = Instant::now();
                }
            }

            // Loopback delivers nothing while nothing plays: let the bars fall.
            let idle = last_data.elapsed() > Duration::from_millis(250);
            if idle {
                // a pause or a gap between songs: start the tempo over
                if !tempo.is_empty() {
                    tempo.reset();
                    super::tempo::publish(None);
                }
            } else {
                tempo.update(Instant::now());
                super::tempo::publish(tempo.published);
            }
            let mut target = [0f32; BANDS];
            if !idle {
                let db = spectrum(&ring, pos, &window, &edges);
                let loudest = db.iter().cloned().fold(-200.0f32, f32::max);
                ref_db = (ref_db - 0.12).max(loudest).max(-75.0);
                const RANGE: f32 = 40.0;
                for i in 0..BANDS {
                    target[i] = ((db[i] - (ref_db - RANGE)) / RANGE).clamp(0.0, 1.0).powf(1.3);
                }
            }
            let mut loud = false;
            for i in 0..BANDS {
                let k = if target[i] > smooth[i] { 0.55 } else { 0.12 };
                smooth[i] += (target[i] - smooth[i]) * k;
                loud |= smooth[i] > 0.01;
            }
            *SPECTRUM.lock().unwrap() = smooth;
            if debug && dbg_t.elapsed() > Duration::from_secs(2) {
                eprintln!("audio: frames={dbg_frames} peak={dbg_peak:.3} bands={:?} bpm={:?}", &smooth[..6], tempo.published.map(|b| b.bpm));
                dbg_t = Instant::now();
                dbg_frames = 0;
                dbg_peak = 0.0;
            }
            LOUD.store(loud, Ordering::Relaxed);

            // Follow default-device changes (headphones plugged in, etc.).
            if last_device_check.elapsed() > Duration::from_secs(3) {
                last_device_check = Instant::now();
                if default_device_id(&enumerator) != device_id {
                    let _ = client.Stop();
                    return Ok(());
                }
            }
        }
    }
}

/// FFT bin edges for log-spaced bands between 40 Hz and 14 kHz.
fn band_edges(rate: f32) -> Vec<usize> {
    let (lo, hi) = (40.0f32, 14000.0f32.min(rate / 2.0 - 1.0));
    let mut edges: Vec<usize> = (0..=BANDS)
        .map(|i| {
            let f = lo * (hi / lo).powf(i as f32 / BANDS as f32);
            ((f / rate * N as f32).round() as usize).clamp(1, N / 2 - 1)
        })
        .collect();
    // every band gets at least one bin
    for i in 1..edges.len() {
        if edges[i] <= edges[i - 1] {
            edges[i] = edges[i - 1] + 1;
        }
    }
    edges
}

fn spectrum(ring: &[f32], pos: usize, window: &[f32], edges: &[usize]) -> [f32; BANDS] {
    let mut re = vec![0f32; N];
    let mut im = vec![0f32; N];
    for i in 0..N {
        re[i] = ring[(pos + i) % N] * window[i];
    }
    fft(&mut re, &mut im);
    let mut out = [0f32; BANDS];
    for b in 0..BANDS {
        let (a, z) = (edges[b], edges[b + 1].max(edges[b] + 1).min(N / 2));
        let mut peak = 0f32;
        for k in a..z {
            peak = peak.max((re[k] * re[k] + im[k] * im[k]).sqrt());
        }
        // amplitude → dB, with a gentle tilt so the highs show up too
        let amp = peak / (N as f32 / 4.0);
        out[b] = 20.0 * amp.max(1e-9).log10() + 9.0 * (b as f32 / BANDS as f32);
    }
    out
}

/// In-place iterative radix-2 FFT.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}
