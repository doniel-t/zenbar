//! Now-playing info from the system media transport controls (Spotify,
//! browsers, media players… anything that shows up in the Windows media flyout).

use gpui::RenderImage;
use image::{Frame, ImageFormat};
use std::sync::Arc;
use std::time::Instant;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;

pub struct MediaCover {
    pub original: Arc<RenderImage>,
    pub square: Arc<RenderImage>,
}

#[derive(Clone)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position: f32,
    pub duration: f32,
    pub sampled_at: Instant,
    pub cover: Option<Arc<MediaCover>>,
}

impl Media {
    /// Position extrapolated to now, for a smoothly moving progress bar.
    pub fn position_now(&self) -> f32 {
        let p = if self.playing { self.position + self.sampled_at.elapsed().as_secs_f32() } else { self.position };
        if self.duration > 0.0 { p.min(self.duration) } else { p }
    }
}

/// Whether a new media poll is worth an update. While something plays it is
/// (the progress moves); otherwise only when anything changed, so an idle
/// player doesn't re-render every bar every second.
pub fn worth_sending(old: Option<&Media>, new: Option<&Media>) -> bool {
    match (old, new) {
        (None, None) => false,
        (Some(a), Some(b)) if !a.playing && !b.playing => {
            let same_cover = match (&a.cover, &b.cover) {
                (Some(x), Some(y)) => Arc::ptr_eq(x, y),
                (None, None) => true,
                _ => false,
            };
            !(same_cover
                && a.title == b.title
                && a.artist == b.artist
                && a.album == b.album
                && a.position == b.position
                && a.duration == b.duration)
        }
        _ => true,
    }
}

#[derive(Clone, Copy, Debug)]
pub enum MediaCmd {
    PlayPause,
    Next,
    Prev,
}

pub struct MediaWatcher {
    manager: Option<Manager>,
    last_key: String,
    last_cover: Option<Arc<MediaCover>>,
}

fn ticks_to_secs(t: i64) -> f32 {
    t as f32 / 10_000_000.0
}

impl MediaWatcher {
    pub fn new() -> Self {
        let manager = Manager::RequestAsync().and_then(|op| op.get()).ok();
        Self { manager, last_key: String::new(), last_cover: None }
    }

    fn session(&self) -> Option<Session> {
        self.manager.as_ref()?.GetCurrentSession().ok()
    }

    pub fn poll(&mut self) -> Option<Media> {
        let s = self.session()?;
        let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
        let title = props.Title().map(|h| h.to_string()).unwrap_or_default();
        if title.is_empty() {
            return None;
        }
        let artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
        let album = props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();
        let playing =
            s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|st| st == Status::Playing).unwrap_or(false);
        let (mut position, mut duration) = (0.0, 0.0);
        let mut sampled_at = Instant::now();
        if let Ok(tl) = s.GetTimelineProperties() {
            position = tl.Position().map(|d| ticks_to_secs(d.Duration)).unwrap_or(0.0);
            duration = tl.EndTime().map(|d| ticks_to_secs(d.Duration)).unwrap_or(0.0);
            // Apps only update the timeline every few seconds; extrapolate from the update time.
            if let (Ok(updated), true) = (tl.LastUpdatedTime(), playing) {
                let now_ft = windows_now_ticks();
                let age = ticks_to_secs(now_ft - updated.UniversalTime);
                if (0.0..30.0).contains(&age) {
                    sampled_at = Instant::now() - std::time::Duration::from_secs_f32(age);
                }
            }
        }
        let key = format!("{title}\u{1}{artist}\u{1}{album}");
        if key != self.last_key {
            self.last_key = key;
            self.last_cover = props.Thumbnail().ok().and_then(|t| read_thumbnail(&t));
        }

        Some(Media { title, artist, album, playing, position, duration, sampled_at, cover: self.last_cover.clone() })
    }

    pub fn command(&self, cmd: MediaCmd) {
        if let Some(s) = self.session() {
            let r = match cmd {
                MediaCmd::PlayPause => s.TryTogglePlayPauseAsync(),
                MediaCmd::Next => s.TrySkipNextAsync(),
                MediaCmd::Prev => s.TrySkipPreviousAsync(),
            };
            if let Ok(op) = r {
                let _ = op.get();
            }
        }
    }
}

fn windows_now_ticks() -> i64 {
    // FILETIME ticks (100ns since 1601) — same epoch as WinRT DateTime.
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    (((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64) as i64
}

fn read_thumbnail(r: &windows::Storage::Streams::IRandomAccessStreamReference) -> Option<Arc<MediaCover>> {
    let stream = r.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 32 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    let format = if buf.starts_with(&[0x89, b'P', b'N', b'G']) {
        ImageFormat::Png
    } else if buf.starts_with(&[0xFF, 0xD8]) {
        ImageFormat::Jpeg
    } else if buf.starts_with(b"RIFF") {
        ImageFormat::WebP
    } else if buf.starts_with(b"BM") {
        ImageFormat::Bmp
    } else {
        return None;
    };
    let mut pixels = image::load_from_memory_with_format(&buf, format).ok()?.into_rgba8();
    // GPUI stores straight-alpha BGRA pixels.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }

    let (width, height) = pixels.dimensions();
    let square = if width == height {
        None
    } else {
        // Crop before layout so the circular mask covers the actual image bounds.
        let side = width.min(height);
        let crop = image::imageops::crop_imm(&pixels, (width - side) / 2, (height - side) / 2, side, side).to_image();
        Some(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(crop)])))
    };
    let original = Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(pixels)]));
    let square = square.unwrap_or_else(|| original.clone());
    Some(Arc::new(MediaCover { original, square }))
}
