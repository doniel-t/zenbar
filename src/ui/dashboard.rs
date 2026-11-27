//! The clock popout: a tabbed dashboard (Dashboard / Media / Performance).

use super::overlay::Overlay;
use super::popouts::fmt_time;
use super::{Dir, enter, icon, mix};
use crate::sys::audio;
use crate::sys::weather::WeatherKind;
use crate::theme::{self, icon as ic};
use chrono::{Local, Timelike};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::{Arc, LazyLock};

pub const TAB_H: f32 = 52.0;
const TABS: [(&str, &str); 3] = [("\u{E80F}", "Dashboard"), ("\u{E8D6}", "Media"), ("\u{E945}", "Performance")];

/// Popout size for each tab (the surface morphs between them).
pub fn tab_size(tab: usize) -> (f32, f32) {
    match tab {
        1 => (800.0, 340.0),
        2 => (780.0, 330.0),
        _ => (900.0, 440.0),
    }
}

/// Retro section heading: a small accent square and a pixel-font label.
fn hud_label(t: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().size(px(6.)).bg(theme::c(theme::PRIMARY())))
        .child(super::popouts::section_title(t))
}

/// A horizontal rule of pixel dots.
pub(crate) fn dots_h() -> impl IntoElement + Styled {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let color = theme::ca(theme::OUTLINE(), 0.9);
            let (x0, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let mut x = 0.0;
            while x + 2.0 <= f32::from(bounds.size.width) {
                window.paint_quad(fill(Bounds::new(point(px(x0 + x), px(y)), size(px(2.), px(2.))), color));
                x += 5.0;
            }
        },
    )
    .w_full()
    .h(px(2.))
    .flex_none()
}

/// A vertical rule of pixel dots.
fn dots_v() -> impl IntoElement + Styled {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let color = theme::ca(theme::OUTLINE(), 0.9);
            let (x, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let mut y = 0.0;
            while y + 2.0 <= f32::from(bounds.size.height) {
                window.paint_quad(fill(Bounds::new(point(px(x), px(y0 + y)), size(px(2.), px(2.))), color));
                y += 5.0;
            }
        },
    )
    .w(px(2.))
    .h_full()
    .flex_none()
}

fn card() -> Div {
    super::retro_edge(div().rounded(px(theme::rad(18.))).bg(theme::c(theme::CONTAINER())))
}

// ------------------------------------------------------------------ drawing

fn circle(b: &mut PathBuilder, cx: f32, cy: f32, r: f32) {
    b.move_to(point(px(cx + r), px(cy)));
    b.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(cx - r), px(cy)));
    b.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(cx + r), px(cy)));
    b.close();
}

fn polyline(b: &mut PathBuilder, pts: &[(f32, f32)], close: bool) {
    if let Some((x, y)) = pts.first() {
        b.move_to(point(px(*x), px(*y)));
        for (x, y) in &pts[1..] {
            b.line_to(point(px(*x), px(*y)));
        }
        if close {
            b.close();
        }
    }
}

fn arc_pts(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() * r) / 3.0).ceil().max(2.0) as usize;
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// Grid pitch and dot size of Retro's pixel graphics (one-pixel gap, like the waves).
pub(crate) const PIXEL_CELL: f32 = 5.0;
pub(crate) const PIXEL_DOT: f32 = 4.0;

fn paint(window: &mut Window, b: PathBuilder, color: impl Into<Background>) {
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

/// Weather glyph drawn with vector paths (sun / moon / cloud / rain / snow / storm).
fn weather_icon(kind: WeatherKind, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let u = size / 100.0;
            let p = |x: f32, y: f32| (ox + x * u, oy + y * u);
            let sun = theme::c(theme::YELLOW());
            let ink = theme::c(theme::ON_SURFACE_VAR());
            let cloud_col = theme::c(theme::SECONDARY());
            let draw_cloud = |window: &mut Window, dy: f32| {
                // each shape is its own path so overlaps never cancel out
                for (x, y, r) in [(36.0, 52.0, 17.0), (56.0, 44.0, 22.0), (74.0, 56.0, 14.0)] {
                    let mut b = PathBuilder::fill();
                    let (cx, cy) = p(x, y + dy);
                    circle(&mut b, cx, cy, r * u);
                    paint(window, b, cloud_col);
                }
                let mut b = PathBuilder::fill();
                let (x0, y0) = p(36.0, 54.0 + dy);
                let (x1, y1) = p(74.0, 70.0 + dy);
                polyline(&mut b, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], true);
                paint(window, b, cloud_col);
                let mut b = PathBuilder::fill();
                let (cx, cy) = p(36.0, 53.0 + dy);
                circle(&mut b, cx, cy + 0.0, 17.0 * u);
                paint(window, b, cloud_col);
            };
            match kind {
                WeatherKind::Sun => {
                    let mut b = PathBuilder::fill();
                    let (cx, cy) = p(50.0, 50.0);
                    circle(&mut b, cx, cy, 18.0 * u);
                    paint(window, b, sun);
                    let mut r = PathBuilder::stroke(px(5.0 * u));
                    for i in 0..8 {
                        let a = i as f32 * TAU / 8.0;
                        let (x0, y0) = (cx + a.cos() * 28.0 * u, cy + a.sin() * 28.0 * u);
                        let (x1, y1) = (cx + a.cos() * 40.0 * u, cy + a.sin() * 40.0 * u);
                        polyline(&mut r, &[(x0, y0), (x1, y1)], false);
                    }
                    paint(window, r, sun);
                }
                WeatherKind::Moon => {
                    // crescent: a moon disc with a card-colored disc biting into it
                    let (cx, cy) = p(50.0, 50.0);
                    let mut b = PathBuilder::fill();
                    circle(&mut b, cx, cy, 28.0 * u);
                    paint(window, b, sun);
                    let mut b = PathBuilder::fill();
                    circle(&mut b, cx + 14.0 * u, cy - 10.0 * u, 24.0 * u);
                    paint(window, b, theme::c(theme::CONTAINER()));
                }
                WeatherKind::Cloud => draw_cloud(window, 0.0),
                WeatherKind::Rain | WeatherKind::Snow | WeatherKind::Storm => {
                    draw_cloud(window, -10.0);
                    match kind {
                        WeatherKind::Rain => {
                            let mut r = PathBuilder::stroke(px(4.0 * u));
                            for x in [40.0, 54.0, 68.0] {
                                let (x0, y0) = p(x, 70.0);
                                let (x1, y1) = p(x - 5.0, 86.0);
                                polyline(&mut r, &[(x0, y0), (x1, y1)], false);
                            }
                            paint(window, r, theme::c(theme::PRIMARY()));
                        }
                        WeatherKind::Snow => {
                            let mut b = PathBuilder::fill();
                            for (x, y) in [(40.0, 76.0), (54.0, 84.0), (68.0, 76.0)] {
                                let (cx, cy) = p(x, y);
                                circle(&mut b, cx, cy, 4.0 * u);
                            }
                            paint(window, b, theme::c(theme::ON_SURFACE()));
                        }
                        _ => {
                            let mut b = PathBuilder::fill();
                            let pts = [p(54.0, 66.0), p(42.0, 82.0), p(52.0, 82.0), p(46.0, 96.0), p(64.0, 76.0), p(54.0, 76.0), p(60.0, 66.0)];
                            polyline(&mut b, &pts, true);
                            paint(window, b, sun);
                        }
                    }
                }
            }
            let _ = ink;
        },
    )
    .size(px(size))
}

const PET_FRAME_SIZE: u32 = 192;
const DANCE_COLUMNS: u32 = 4;
const DANCE_FRAMES: usize = 8;

// Decode each cel once so GPUI can reuse its cached image across renders.
static ASA_FRAMES: LazyLock<[Arc<RenderImage>; DANCE_FRAMES]> = LazyLock::new(|| {
    let sheet = image::load_from_memory_with_format(
        include_bytes!("assets/asa-caramelldansen.png"),
        image::ImageFormat::Png,
    )
    .expect("valid embedded Asa sprite sheet")
    .into_rgba8();

    std::array::from_fn(|index| {
        let x = index as u32 % DANCE_COLUMNS * PET_FRAME_SIZE;
        let y = index as u32 / DANCE_COLUMNS * PET_FRAME_SIZE;
        let mut frame =
            image::imageops::crop_imm(&sheet, x, y, PET_FRAME_SIZE, PET_FRAME_SIZE).to_image();
        // GPUI stores straight-alpha BGRA pixels.
        for pixel in frame.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(frame)]))
    })
});

/// Side of a stored pixel-Asa frame (px): the sheet's ~443 px cels are scaled
/// down once, so the frames stay small in memory and crisp at the sizes we draw.
const PIXEL_ASA_SIZE: u32 = 256;

/// Where the dance cels stand the figure, as fractions of the cel: feet on
/// this baseline, head to feet this tall. The idle pose is fitted to match.
const PIXEL_ASA_BASELINE: f32 = 0.951;
const PIXEL_ASA_HEIGHT: f32 = 0.904;

/// A finished RGBA frame as a GPUI image (which stores straight-alpha BGRA).
fn bgra_image(mut frame: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in frame.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(frame)]))
}

/// Resize a sprite without the colour hidden in its transparent pixels (the
/// pixel sheets store them as white) bleeding into her edges as a halo:
/// filter in premultiplied alpha, then convert back.
fn resize_sprite(sprite: &image::RgbaImage, w: u32, h: u32) -> image::RgbaImage {
    let mut pre = sprite.clone();
    for p in pre.pixels_mut() {
        let a = p.0[3] as u32;
        for c in 0..3 {
            p.0[c] = ((p.0[c] as u32 * a + 127) / 255) as u8;
        }
    }
    let mut out = image::imageops::resize(&pre, w, h, image::imageops::FilterType::Lanczos3);
    for p in out.pixels_mut() {
        let a = p.0[3] as u32;
        for c in 0..3 {
            p.0[c] = if a == 0 { 0 } else { ((p.0[c] as u32 * 255 + a / 2) / a).min(255) as u8 };
        }
    }
    out
}

// Retro theme's idle Asa (no music playing): one tall pose, fitted into a
// square frame so she stands exactly where the dance frames do.
static PIXEL_ASA_IDLE: LazyLock<Arc<RenderImage>> = LazyLock::new(|| {
    let pose = image::load_from_memory_with_format(include_bytes!("assets/asa-pixel-idle.png"), image::ImageFormat::Png)
        .expect("valid embedded idle Asa sprite")
        .into_rgba8();
    // crop to the figure (its opaque pixels), so margins in the file don't
    // shrink her or lift her off the baseline
    let (mut x0, mut y0, mut x1, mut y1) = (pose.width(), pose.height(), 0, 0);
    for (x, y, p) in pose.enumerate_pixels() {
        if p.0[3] > 8 {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        }
    }
    let pose = if x1 > x0 && y1 > y0 { image::imageops::crop_imm(&pose, x0, y0, x1 - x0, y1 - y0).to_image() } else { pose };
    let s = PIXEL_ASA_SIZE as f32;
    let scale = PIXEL_ASA_HEIGHT * s / pose.height() as f32;
    let (w, h) = ((pose.width() as f32 * scale).round() as u32, (pose.height() as f32 * scale).round() as u32);
    let pose = resize_sprite(&pose, w, h);
    let mut frame = image::RgbaImage::new(PIXEL_ASA_SIZE, PIXEL_ASA_SIZE);
    let x = (PIXEL_ASA_SIZE as i64 - w as i64) / 2;
    let y = (PIXEL_ASA_BASELINE * s).round() as i64 - h as i64;
    image::imageops::overlay(&mut frame, &pose, x, y);
    bgra_image(frame)
});

// Retro theme's dancing Asa: the pixel sheet (4 × 2 cels of ~443 px).
static PIXEL_ASA_DANCE: LazyLock<[Arc<RenderImage>; DANCE_FRAMES]> = LazyLock::new(|| {
    let sheet = image::load_from_memory_with_format(include_bytes!("assets/asa-pixel-dance.png"), image::ImageFormat::Png)
        .expect("valid embedded dancing Asa sprite sheet")
        .into_rgba8();
    let rows = (DANCE_FRAMES as u32).div_ceil(DANCE_COLUMNS);
    let (cw, ch) = (sheet.width() as f32 / DANCE_COLUMNS as f32, sheet.height() as f32 / rows as f32);

    std::array::from_fn(|index| {
        // the cels aren't whole pixels wide: round each one's edges
        let (col, row) = (index as u32 % DANCE_COLUMNS, index as u32 / DANCE_COLUMNS);
        let (x0, x1) = ((col as f32 * cw).round() as u32, (((col + 1) as f32 * cw).round() as u32).min(sheet.width()));
        let (y0, y1) = ((row as f32 * ch).round() as u32, (((row + 1) as f32 * ch).round() as u32).min(sheet.height()));
        let cel = image::imageops::crop_imm(&sheet, x0, y0, x1 - x0, y1 - y0).to_image();
        bgra_image(resize_sprite(&cel, PIXEL_ASA_SIZE, PIXEL_ASA_SIZE))
    })
});

/// Pixel Asa only fills this much of her square frames' width (the widest
/// pose, the kick, spans ~61%), so her box is this narrow and the frame
/// overhangs it on both sides.
const PIXEL_ASA_WIDTH: f32 = 0.62;

/// Beats played so far and the tempo, while the music has a steady one.
fn beat_clock(beat: f32) -> Option<(f64, f32)> {
    if beat <= 0.0 {
        return None;
    }
    crate::sys::tempo::beat().map(|b| (b.position(std::time::Instant::now()), b.bpm))
}

/// The dancing mascot: Asa, or pixel Asa in the Retro theme (standing idle
/// while nothing plays; `beat` is 0 exactly then). `size` is the box height;
/// it's square except for pixel Asa's narrower box. With a tempo she steps on
/// the beat and lands each bounce on it; without one, at a fixed pace.
fn dancing_asa(size: f32, beat: f32, t: f32) -> impl IntoElement {
    let retro = theme::retro();
    let (frame, lift) = match beat_clock(beat) {
        Some((pos, bpm)) => {
            // poses per beat: pixel Asa's eight read better at a slower step,
            // and fast songs take one step per beat
            let steps = if retro { 2.0 } else { 4.0 } / if bpm > 140.0 { 2.0 } else { 1.0 };
            let frame = ((pos * steps).floor() as i64).rem_euclid(DANCE_FRAMES as i64) as usize;
            let lift = (pos.fract() as f32 * PI).sin() * beat * size * 0.018;
            (frame, lift)
        }
        None if beat > 0.0 => {
            let phase = t * if retro { 5.0 } else { 10.0 };
            let frame = phase as usize % DANCE_FRAMES;
            let lift = (phase * PI / 4.0).sin().abs() * beat * size * 0.018;
            (frame, lift)
        }
        None => (0, 0.0),
    };
    let w = if retro { (size * PIXEL_ASA_WIDTH).round() } else { size };

    div().relative().w(px(w)).h(px(size)).flex_none().child(
        img(match (retro, beat > 0.0) {
            (true, true) => PIXEL_ASA_DANCE[frame].clone(),
            (true, false) => PIXEL_ASA_IDLE.clone(),
            (false, _) => ASA_FRAMES[frame].clone(),
        })
        .absolute()
        .left(px((w - size) / 2.0))
        .top(px(-lift))
        .size(px(size)),
    )
}

/// Rows of cells in pixel Asa's floor.
const FLOOR_ROWS: i32 = 4;

/// Pixel Asa standing on a dithered pixel floor (Retro theme; elsewhere just
/// Asa). The floor's top row sits on her feet's baseline.
fn asa_on_floor(size: f32, beat: f32, t: f32) -> impl IntoElement {
    let retro = theme::retro();
    let floor_w = (size * PIXEL_ASA_WIDTH).round() + 4.0 * PIXEL_CELL;
    let drop = ((1.0 - PIXEL_ASA_BASELINE) * size).round();
    // with a tempo the floor flashes on each beat and fades until the next
    let glow = match beat_clock(beat) {
        Some((pos, _)) => beat * (1.0 - pos.fract() as f32).powi(2),
        None => beat,
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .child(dancing_asa(size, beat, t))
        .when(retro, |d| {
            d.child(
                div()
                    .mt(px(-drop))
                    .w(px(floor_w))
                    .h(px(FLOOR_ROWS as f32 * PIXEL_CELL))
                    .child(canvas(|_, _, _| {}, move |bounds, _, window, _| paint_pixel_floor(window, bounds, glow)).size_full()),
            )
        })
}

/// The floor: a bright ground row under her feet, fading downward and toward
/// the sides through the Bayer dither. While she dances, the cells around her
/// feet glow with the beat.
fn paint_pixel_floor(window: &mut Window, bounds: Bounds<Pixels>, beat: f32) {
    let cx = (f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2.0).round();
    let top = f32::from(bounds.origin.y).round();
    let n = (f32::from(bounds.size.width) / 2.0 / PIXEL_CELL).floor() as i32;
    for k in 0..FLOOR_ROWS {
        let fy = k as f32 / FLOOR_ROWS as f32;
        for i in -n..=n {
            let fx = i.abs() as f32 / (n + 1) as f32;
            // the ground row only fades at its ends; rows below thin out too
            let density = if k == 0 { 1.0 - fx.powi(4) } else { (1.0 - fx * fx) * (1.0 - fy) * 0.85 };
            if density <= super::retro::bayer(i, k) {
                continue;
            }
            let glow = beat * (1.0 - fx * 2.2).max(0.0) * (1.0 - fy);
            let color = mix(theme::OUTLINE(), theme::TERTIARY(), glow * 0.8);
            let x = cx + i as f32 * PIXEL_CELL - PIXEL_DOT / 2.0;
            let y = top + k as f32 * PIXEL_CELL;
            window.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(PIXEL_DOT), px(PIXEL_DOT))), color));
        }
    }
}

/// Retro visualizer: the spectrum radiating from the round cover, rasterized
/// onto the pixel grid. The base ring is always drawn; past it, each cell is
/// lit by its angle's band, and the fractional bar length is dithered through
/// the Bayer matrix, so the tips dissolve like the waves.
fn paint_pixel_spectrum(window: &mut Window, cx: f32, cy: f32, inner: f32, outer: f32, levels: &[f32; audio::BANDS], playing: bool) {
    let (cx, cy) = (cx.round(), cy.round());
    // first ring of cells starts one gap away from the cover
    let r0 = inner + 5.0;
    let rings = ((outer - r0) / PIXEL_CELL).floor() as i32;
    let n = (outer / PIXEL_CELL).ceil() as i32;
    let base = theme::ca(theme::TERTIARY(), 0.35);
    let on = theme::ca(theme::TERTIARY(), 1.0);
    for gy in -n..n {
        for gx in -n..n {
            let (dx, dy) = ((gx as f32 + 0.5) * PIXEL_CELL, (gy as f32 + 0.5) * PIXEL_CELL);
            let ring = (((dx * dx + dy * dy).sqrt() - r0) / PIXEL_CELL).floor() as i32;
            if ring < 0 || ring >= rings {
                continue;
            }
            // mirrored across both axes, so it stays balanced: bass at the
            // top and bottom, treble at the sides
            let f = (dx.atan2(-dy) / TAU).rem_euclid(1.0);
            let q = (f * 2.0).fract();
            let k = if q < 0.5 { q * 2.0 } else { (1.0 - q) * 2.0 };
            let band = if playing { levels[((k * audio::BANDS as f32) as usize).min(audio::BANDS - 1)] } else { 0.0 };
            let len = band * (rings - 1) as f32;
            let color = if ring == 0 {
                if band > 0.02 { on } else { base }
            } else if len - (ring - 1) as f32 > super::retro::bayer(gx, gy) {
                on
            } else {
                continue;
            };
            let o = point(px(cx + gx as f32 * PIXEL_CELL), px(cy + gy as f32 * PIXEL_CELL));
            window.paint_quad(fill(Bounds::new(o, gpui::size(px(PIXEL_DOT), px(PIXEL_DOT))), color));
        }
    }
}

/// Album art in a circle with audio bars radiating around it
/// (pixel bars in Retro).
fn radial_visualizer(size: f32, cover: Option<Arc<RenderImage>>, playing: bool) -> impl IntoElement {
    let levels = audio::bands();
    let retro = theme::retro();
    let inner = size * 0.32;
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let cx = f32::from(bounds.origin.x) + size / 2.0;
                    let cy = f32::from(bounds.origin.y) + size / 2.0;
                    if retro {
                        paint_pixel_spectrum(window, cx, cy, inner, size / 2.0, &levels, playing);
                        return;
                    }
                    let n = 72;
                    let r0 = inner + 8.0;
                    let max_len = size / 2.0 - r0 - 2.0;
                    let mut b = PathBuilder::stroke(px(3.2));
                    for i in 0..n {
                        // mirror the spectrum so the ring is symmetric
                        let half = n / 2;
                        let k = if i < half { i } else { n - 1 - i };
                        let band = levels[(k * audio::BANDS / half).min(audio::BANDS - 1)];
                        let len = 4.0 + max_len * if playing { band } else { 0.0 };
                        let a = -FRAC_PI_2 + i as f32 / n as f32 * TAU;
                        let (c, s) = (a.cos(), a.sin());
                        polyline(&mut b, &[(cx + c * r0, cy + s * r0), (cx + c * (r0 + len), cy + s * (r0 + len))], false);
                    }
                    paint(window, b, theme::ca(theme::TERTIARY(), 0.85));
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(px(size / 2.0 - inner))
                .top(px(size / 2.0 - inner))
                .size(px(inner * 2.0))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::c(theme::TERTIARY_CONT()))
                .flex()
                .items_center()
                .justify_center()
                .map(|d| match cover {
                    Some(c) => d.child(img(c).size(px(inner * 2.0)).rounded_full().object_fit(ObjectFit::Fill)),
                    None => d.child(icon(ic::MUSIC, 30.0, theme::c(theme::TERTIARY()))),
                }),
        )
}

/// Retro progress: the squiggle stepped onto a fine pixel grid, a dotted
/// track for the rest and a square block for a knob.
fn paint_pixel_squiggle(window: &mut Window, x0: f32, mid: f32, w: f32, played: f32, phase: f32, playing: bool) {
    const CELL: f32 = 4.0;
    const DOT: f32 = 3.0;
    let (x0, mid) = (x0.round(), mid.round());
    // tall enough to step through a few rows of cells (flat when paused)
    let amp = if playing { 8.0 } else { 1.0 };
    // the wave's row (in cells) at column x
    let row = |x: f32| ((x / 5.5 + phase).sin() * amp / CELL).round();
    let dot = |window: &mut Window, x: f32, y: f32, color: Hsla| {
        window.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(DOT), px(DOT))), color));
    };
    let on = theme::ca(theme::TERTIARY(), 1.0);
    let track = theme::ca(theme::CONTAINER_HIGHEST(), 1.0);
    let cols = (w / CELL).floor() as i32;
    let head = ((played / CELL).round() as i32).min(cols);
    let top = mid - DOT / 2.0;
    for i in 0..=cols {
        let x = x0 + i as f32 * CELL;
        if i < head {
            let r = row(i as f32 * CELL);
            dot(window, x, top + r * CELL, on);
            // fill the step to the next column so the line stays connected
            let next = row((i + 1) as f32 * CELL);
            if (next - r).abs() > 1.0 {
                dot(window, x, top + (r + (next - r).signum()) * CELL, on);
            }
        } else if i > head + 1 && i % 2 == 0 {
            dot(window, x, top, track);
        }
    }
    // knob: a 3×3 block of cells centered on the wave at the playhead
    let r = row(head as f32 * CELL);
    for (kx, ky) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
        dot(window, x0 + (head + kx) as f32 * CELL, top + (r + ky as f32) * CELL, on);
    }
}

/// Progress as a squiggly line that wiggles while playing.
fn squiggly_progress(width: f32, progress: f32, phase: f32, playing: bool) -> impl IntoElement {
    let retro = theme::retro();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x0 = f32::from(bounds.origin.x) + 8.0;
            let mid = f32::from(bounds.origin.y) + 12.0;
            let w = width - 16.0;
            let px_ = w * progress.clamp(0.0, 1.0);
            if retro {
                paint_pixel_squiggle(window, x0, mid, w, px_, phase, playing);
                return;
            }
            let amp = if playing { 3.2 } else { 1.2 };
            let wave = |x: f32| mid + (x / 5.5 + phase).sin() * amp;
            let pts: Vec<(f32, f32)> = (0..=((px_ / 2.0) as usize)).map(|i| {
                let x = (i as f32 * 2.0).min(px_);
                (x0 + x, wave(x))
            }).collect();
            if pts.len() > 1 {
                let mut b = PathBuilder::stroke(px(3.5));
                polyline(&mut b, &pts, false);
                paint(window, b, theme::c(theme::TERTIARY()));
            }
            if px_ < w - 4.0 {
                let mut b = PathBuilder::stroke(px(3.0));
                polyline(&mut b, &[(x0 + px_ + 7.0, mid), (x0 + w, mid)], false);
                paint(window, b, theme::c(theme::CONTAINER_HIGHEST()));
            }
            let mut k = PathBuilder::fill();
            circle(&mut k, x0 + px_, wave(px_), 6.5);
            paint(window, k, theme::c(theme::TERTIARY()));
        },
    )
    .w(px(width))
    .h(px(24.))
}

/// Retro gauge: a full ring rasterized onto a square pixel grid, like the
/// dithered waves behind it. It fills clockwise from 12 o'clock, its leading
/// edge dissolves through the same Bayer matrix, and dim dots mark the quarters.
fn paint_pixel_dial(window: &mut Window, cx: f32, cy: f32, dim: f32, v: f32, color: u32) {
    const CELL: f32 = PIXEL_CELL;
    const DOT: f32 = PIXEL_DOT;
    /// Width (fraction of the ring) of the dithered leading edge.
    const EDGE: f32 = 0.07;
    // snap the grid to whole pixels so every dot is crisp
    let (cx, cy) = (cx.round(), cy.round());
    let r_out = dim / 2.0 - 12.0;
    let r_in = r_out - (dim * 0.1).max(18.0);
    // the edge narrows at both ends so 0% is empty and 100% is a full ring
    let edge = EDGE.min(v * 2.0).min((1.0 - v) * 2.0);
    let on = theme::c(color);
    let off = theme::c(theme::CONTAINER_HIGHEST());
    let n = (r_out / CELL).ceil() as i32;
    for gy in -n..n {
        for gx in -n..n {
            // cell centers sit half a cell off the center, so the ring is symmetric
            let (dx, dy) = ((gx as f32 + 0.5) * CELL, (gy as f32 + 0.5) * CELL);
            let d = (dx * dx + dy * dy).sqrt();
            if d < r_in || d > r_out {
                continue;
            }
            // clockwise from the top, 0..1
            let f = (dx.atan2(-dy) / TAU).rem_euclid(1.0);
            let lit = f < v + edge * (0.5 - super::retro::bayer(gx, gy));
            let o = point(px(cx + gx as f32 * CELL), px(cy + gy as f32 * CELL));
            window.paint_quad(fill(Bounds::new(o, size(px(DOT), px(DOT))), if lit { on } else { off }));
        }
    }
    // quarter marks: small dots just outside the ring
    let mark = theme::ca(theme::OUTLINE(), 0.9);
    let r = r_out + 6.0;
    for (mx, my) in [(0.0, -r), (r, 0.0), (0.0, r), (-r, 0.0)] {
        let o = point(px((cx + mx - 1.0).round()), px((cy + my - 1.0).round()));
        window.paint_quad(fill(Bounds::new(o, size(px(2.), px(2.))), mark));
    }
    // cursor: a solid block riding just outside the ring at the current value
    if v > 0.005 {
        let a = v * TAU;
        let r = r_out + 7.0;
        let (x, y) = (cx + r * a.sin() - 2.5, cy - r * a.cos() - 2.5);
        window.paint_quad(fill(Bounds::new(point(px(x.round()), px(y.round())), size(px(5.), px(5.))), theme::c(theme::ON_SURFACE())));
    }
}

/// 270° ring gauge with a value in the middle (a pixel dial in Retro).
fn gauge(size: f32, value: f32, color: u32, big: String, label: &'static str, sub: String) -> impl IntoElement {
    let v = value.clamp(0.0, 1.0);
    let retro = theme::retro();
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let cx = f32::from(bounds.origin.x) + size / 2.0;
                    let cy = f32::from(bounds.origin.y) + size / 2.0;
                    if retro {
                        paint_pixel_dial(window, cx, cy, size, v, color);
                        return;
                    }
                    let r = size / 2.0 - 10.0;
                    let a0 = PI * 0.75;
                    let sweep = PI * 1.5;
                    let thick = (size * 0.07).max(6.0);
                    let mut bg = PathBuilder::stroke(px(thick));
                    polyline(&mut bg, &arc_pts(cx, cy, r, a0, a0 + sweep), false);
                    paint(window, bg, theme::c(theme::CONTAINER_HIGHEST()));
                    if v > 0.005 {
                        let a1 = a0 + sweep * v;
                        let mut fg = PathBuilder::stroke(px(thick));
                        polyline(&mut fg, &arc_pts(cx, cy, r, a0, a1), false);
                        paint(window, fg, theme::c(color));
                        // round caps
                        let mut caps = PathBuilder::fill();
                        circle(&mut caps, cx + r * a0.cos(), cy + r * a0.sin(), thick / 2.0);
                        circle(&mut caps, cx + r * a1.cos(), cy + r * a1.sin(), thick / 2.0);
                        paint(window, caps, theme::c(color));
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(div().font_family(theme::display()).text_size(px(size * 0.17)).font_weight(FontWeight::BOLD).child(big))
                .child(div().text_size(px(13.)).text_color(theme::c(theme::ON_SURFACE_VAR())).child(label))
                .child(div().mt(px(4.)).text_size(px(11.5)).text_color(theme::c(theme::DIM())).child(sub)),
        )
}

// --------------------------------------------------------------------- tabs

impl Overlay {
    pub(crate) fn dashboard_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tab_ind.set(self.dash_tab as f32);
        let tab = self.dash_tab;
        let ind = self.tab_ind.value;
        let body = match tab {
            1 => self.media_tab(window, cx).into_any_element(),
            2 => self.performance_tab(cx).into_any_element(),
            _ if theme::retro() => self.overview_retro(cx).into_any_element(),
            _ => self.overview_tab(cx).into_any_element(),
        };
        let header = div()
            .h(px(TAB_H))
            .flex_none()
            .relative()
            .flex()
            .mx(px(14.))
            .when(!theme::retro(), |d| d.border_b_1())
            .border_color(theme::ca(theme::OUTLINE(), 0.6))
            .children(TABS.iter().enumerate().map(|(i, (glyph, label))| {
                let key: SharedString = format!("tab{i}").into();
                let hv = self.hover.get(&key);
                let sel = (1.0 - (ind - i as f32).abs()).clamp(0.0, 1.0);
                div()
                    .id(("dash-tab", i))
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(3.))
                    .rounded_t(px(theme::rad(12.)))
                    .cursor_pointer()
                    .bg(theme::ca(theme::CONTAINER_HIGH(), hv * 0.7))
                    .on_hover(self.hoverable(key, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        if this.dash_tab != i {
                            this.dash_tab = i;
                            this.content.snap(0.0);
                            this.content.set(1.0);
                            cx.notify();
                        }
                    }))
                    .child(icon(glyph, 14.0, mix(theme::ON_SURFACE_VAR(), theme::PRIMARY(), sel)))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(mix(theme::ON_SURFACE_VAR(), theme::PRIMARY(), sel))
                            .child(*label),
                    )
            }))
            .child(
                // gliding underline
                div()
                    .absolute()
                    .bottom(px(-1.))
                    .left(relative((ind + 0.5) / 3.0))
                    .ml(px(-28.))
                    .w(px(56.))
                    .h(px(3.))
                    .rounded_t(px(theme::rad(2.)))
                    .bg(theme::c(theme::PRIMARY())),
            );
        div().size_full().flex().flex_col().child(header).child(div().flex_1().min_h(px(0.)).p(px(12.)).child(body))
    }

    // ---------------------------------------------------------- overview tab

    fn overview_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (weather, stats, disk, media, cfg) = {
            let s = self.shell.read(cx);
            (s.weather.clone(), s.stats, s.disk, s.media.clone(), s.cfg.clone())
        };
        let now = Local::now();
        let uptime = std::time::Duration::from_millis(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() });
        let (hours, mins) = (uptime.as_secs() / 3600, (uptime.as_secs() / 60) % 60);
        let up = match hours {
            0 => format!("up {mins} minutes"),
            1 => format!("up 1 hour, {mins} minutes"),
            h => format!("up {h} hours, {mins} minutes"),
        };

        let weather_card = card()
            .w(px(250.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .map(|d| match &weather {
                Some(w) => d
                    .child(weather_icon(w.kind(), 64.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_family(theme::display())
                                    .text_size(px(30.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::c(theme::PRIMARY()))
                                    .child(format!("{:.0}°C", w.temp)),
                            )
                            .child(div().text_size(px(12.5)).text_color(theme::c(theme::ON_SURFACE_VAR())).child(w.condition()))
                            .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(w.city.clone())),
                    ),
                None => d.child(div().text_size(px(12.)).text_color(theme::c(theme::DIM())).child(format!("Loading weather for {}…", cfg.weather_city))),
            });

        let info_row = |glyph: AnyElement, text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().w(px(16.)).flex().justify_center().child(glyph))
                .child(div().text_size(px(13.5)).child(text))
        };
        let win_logo = div()
            .flex()
            .flex_col()
            .gap(px(1.5))
            .child(div().flex().gap(px(1.5)).child(div().size(px(6.)).bg(theme::c(theme::PRIMARY()))).child(div().size(px(6.)).bg(theme::c(theme::PRIMARY()))))
            .child(div().flex().gap(px(1.5)).child(div().size(px(6.)).bg(theme::c(theme::PRIMARY()))).child(div().size(px(6.)).bg(theme::c(theme::PRIMARY()))))
            .into_any_element();
        let avatar = div()
            .size(px(78.))
            .flex_none()
            .rounded_full()
            .overflow_hidden()
            .bg(theme::c(theme::PRIMARY_CONT()))
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match self.shell.read(cx).profile.avatar.clone() {
                Some(p) => d.child(img(p).size(px(78.)).rounded_full().object_fit(ObjectFit::Fill)),
                None => d.child(icon("\u{E77B}", 30.0, theme::c(theme::PRIMARY()))),
            });
        let profile_card = card()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .gap(px(18.))
            .px(px(18.))
            .child(avatar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .child(info_row(win_logo, "Windows 11".into()))
                    .child(info_row(icon("\u{E77B}", 13.0, theme::c(theme::TERTIARY())).into_any_element(), cfg.user_name.clone()))
                    .child(info_row(icon("\u{E823}", 13.0, theme::c(theme::SECONDARY())).into_any_element(), up)),
            );

        let h24 = cfg.clock_24h;
        let hh = if h24 { now.format("%H").to_string() } else { now.format("%I").to_string() };
        let clock_card = card()
            .w(px(104.))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .child(div().font_family(theme::display()).text_size(px(34.)).font_weight(FontWeight::BOLD).text_color(theme::c(theme::PRIMARY())).child(hh))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .children((0..3).map(|i| {
                        let on = (now.second() / 20) as usize == i;
                        div().size(px(5.)).rounded_full().bg(theme::c(if on { theme::TERTIARY() } else { theme::OUTLINE() }))
                    })),
            )
            .child(div().font_family(theme::display()).text_size(px(34.)).font_weight(FontWeight::BOLD).text_color(theme::c(theme::PRIMARY())).child(now.format("%M").to_string()))
            .child(div().mt(px(6.)).text_size(px(12.)).text_color(theme::c(theme::ON_SURFACE_VAR())).child(now.format("%a, %-d").to_string()));

        let calendar_card = card().flex_1().h_full().p(px(14.)).flex().justify_center().child(self.calendar(cx));

        let bar = |value: f32, color: u32, label: &'static str| {
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(if theme::retro() {
                    // segmented, filling from the bottom like a level meter
                    const BLOCKS: usize = 14;
                    div()
                        .flex_1()
                        .w(px(12.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .children((0..BLOCKS).map(move |i| {
                            let t0 = (BLOCKS - 1 - i) as f32 / BLOCKS as f32;
                            let lit = ((value - t0) * BLOCKS as f32).clamp(0.0, 1.0);
                            div().flex_1().w_full().bg(mix(theme::CONTAINER_HIGHEST(), color, lit))
                        }))
                } else {
                    div()
                        .flex_1()
                        .w(px(10.))
                        .rounded(px(theme::rad(5.)))
                        .bg(theme::c(theme::CONTAINER_HIGHEST()))
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(div().w_full().h(relative(value.clamp(0.03, 1.0))).rounded(px(theme::rad(5.))).bg(theme::c(color)))
                })
                .child(div().text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(theme::c(theme::DIM())).child(label))
        };
        let bars_card = card()
            .w(px(120.))
            .h_full()
            .flex()
            .gap(px(4.))
            .px(px(10.))
            .py(px(14.))
            .child(bar(self.gauges[0].value, theme::PRIMARY(), "CPU"))
            .child(bar(self.gauges[1].value, theme::SECONDARY(), "RAM"))
            .child(bar(self.gauges[2].value, theme::TERTIARY(), "SSD"));
        self.gauges[0].set(stats.cpu);
        self.gauges[1].set(stats.mem);
        self.gauges[2].set(disk.fraction());

        let media_card = self.mini_media(media, cx);

        // every card glides in from its own side, staggered
        const DUR: f32 = 0.62;
        let weather_card = enter(weather_card, self.spawn_p(0.04, DUR), Dir::Left, 36.0);
        let profile_card = enter(profile_card, self.spawn_p(0.10, DUR), Dir::Top, 30.0);
        let media_card = enter(div().h_full().flex_none().child(media_card), self.spawn_p(0.16, DUR), Dir::Right, 44.0);
        let clock_card = enter(clock_card, self.spawn_p(0.20, DUR), Dir::Left, 36.0);
        let calendar_card = enter(calendar_card, self.spawn_p(0.26, DUR), Dir::Bottom, 34.0);
        let bars_card = enter(bars_card, self.spawn_p(0.32, DUR), Dir::Bottom, 34.0);

        div()
            .size_full()
            .flex()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().h(px(108.)).flex_none().flex().gap(px(10.)).child(weather_card).child(profile_card))
                    .child(div().flex_1().min_h(px(0.)).flex().gap(px(10.)).child(clock_card).child(calendar_card).child(bars_card)),
            )
            .child(media_card)
    }

    fn beat(&self, playing: bool) -> f32 {
        if !playing {
            return 0.0;
        }
        let b = audio::bands();
        ((b[0] + b[1] + b[2] + b[3] + b[4]) / 5.0 * 1.4).clamp(0.15, 1.0)
    }

    fn mini_media(&self, media: Option<crate::sys::media::Media>, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.started.elapsed().as_secs_f32();
        let c = card().w(px(250.)).h_full().flex().flex_col().items_center().p(px(14.)).gap(px(4.));
        let Some(m) = media else {
            return c
                .justify_center()
                .child(dancing_asa(90.0, 0.0, t))
                .child(div().text_size(px(12.)).text_color(theme::c(theme::DIM())).child("Nothing playing"));
        };
        let beat = self.beat(m.playing);
        c.child(
            div()
                .size(px(112.))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::c(theme::TERTIARY_CONT()))
                .flex_none()
                .when_some(m.cover.as_ref(), |d, cover| {
                    d.child(img(cover.square.clone()).size_full().rounded_full().object_fit(ObjectFit::Fill))
                }),
        )
        .child(div().h(px(8.)))
        .child(
            div()
                .w_full()
                .text_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(m.title.clone()),
        )
        .when(!m.album.is_empty(), |d| {
            d.child(
                div()
                    .w_full()
                    .text_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(11.5))
                    .text_color(theme::c(theme::DIM()))
                    .child(m.album.clone()),
            )
        })
        .child(
            div()
                .w_full()
                .text_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(12.5))
                .text_color(theme::c(theme::TERTIARY()))
                .child(m.artist.clone()),
        )
        .child(div().mt(px(6.)).child(self.media_controls(m.playing, false, cx)))
        .child(div().flex_1())
        .child(dancing_asa(72.0, beat, t))
    }

    // ------------------------------------------------- overview tab (Retro)

    /// Retro has no cards, so the overview is laid out like a HUD instead:
    /// three columns split by dotted pixel rules, each section headed by a
    /// pixel-font label.
    fn overview_retro(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (weather, stats, disk, media, cfg, profile) = {
            let s = self.shell.read(cx);
            (s.weather.clone(), s.stats, s.disk, s.media.clone(), s.cfg.clone(), s.profile.clone())
        };
        self.gauges[0].set(stats.cpu);
        self.gauges[1].set(stats.mem);
        self.gauges[2].set(disk.fraction());
        let now = Local::now();
        let uptime = std::time::Duration::from_millis(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() });
        let (hours, mins) = (uptime.as_secs() / 3600, (uptime.as_secs() / 60) % 60);
        let t = self.started.elapsed().as_secs_f32();
        const DUR: f32 = 0.6;

        // ---- left: time, weather, system
        let hm = if cfg.clock_24h { now.format("%H:%M").to_string() } else { now.format("%I:%M").to_string() };
        let time = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(hud_label("TIME"))
            .child(
                div()
                    .font_family(theme::display())
                    .text_size(px(46.))
                    .line_height(px(50.))
                    .text_color(theme::c(theme::PRIMARY()))
                    .child(hm),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::c(theme::ON_SURFACE_VAR()))
                    .child(now.format("%a %-d %b").to_string().to_uppercase()),
            );
        let weather_el = div().flex().flex_col().gap(px(6.)).child(hud_label("WEATHER")).child(match &weather {
            Some(w) => div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(weather_icon(w.kind(), 36.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_family(theme::display())
                                .text_size(px(22.))
                                .text_color(theme::c(theme::PRIMARY()))
                                .child(format!("{:.0}°C", w.temp)),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme::c(theme::DIM()))
                                .child(format!("{} · {}", w.condition(), w.city)),
                        ),
                ),
            None => div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(format!("Loading {}…", cfg.weather_city)),
        });
        let system = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(hud_label("SYSTEM"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(40.))
                            .flex_none()
                            .bg(theme::c(theme::PRIMARY_CONT()))
                            .when_some(profile.avatar.clone(), |d, a| d.child(img(a).size_full().object_fit(ObjectFit::Fill))),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(cfg.user_name.clone()))
                            .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(profile.os.clone()))
                            .child(div().text_size(px(11.)).text_color(theme::c(theme::DIM())).child(format!("up {hours}h {mins:02}m"))),
                    ),
            );
        let left = div()
            .w(px(232.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .child(enter(time, self.spawn_p(0.04, DUR), Dir::Left, 40.0))
            .child(enter(dots_h(), self.spawn_p(0.08, DUR), Dir::Left, 40.0))
            .child(enter(weather_el, self.spawn_p(0.12, DUR), Dir::Left, 40.0))
            .child(enter(dots_h(), self.spawn_p(0.16, DUR), Dir::Left, 40.0))
            .child(enter(system, self.spawn_p(0.20, DUR), Dir::Left, 40.0));

        // ---- middle: calendar
        let middle = enter(div(), self.spawn_p(0.10, DUR), Dir::Bottom, 40.0)
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(div().w_full().child(hud_label("CALENDAR")))
            .child(self.calendar(cx));

        // ---- right: load meters, now playing
        let meter = |label: &'static str, value: f32, color: u32| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().w(px(30.)).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(theme::c(theme::DIM())).child(label))
                // the same dithered pixel strip as the volume mixer's app levels
                .child(div().relative().w(px(142.)).h(px(14.)).child(Self::pixel_strip(value.clamp(0.0, 1.0), color)))
                .child(
                    div()
                        .w(px(36.))
                        .text_size(px(11.))
                        .text_color(theme::c(theme::ON_SURFACE_VAR()))
                        .child(format!("{:>3.0}%", value * 100.0)),
                )
        };
        let load = div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .child(hud_label("LOAD"))
            .child(meter("CPU", self.gauges[0].value, theme::PRIMARY()))
            .child(meter("RAM", self.gauges[1].value, theme::SECONDARY()))
            .child(meter("SSD", self.gauges[2].value, theme::TERTIARY()));
        let playing = div().flex_1().min_h(px(0.)).flex().flex_col().gap(px(8.)).child(hud_label("NOW PLAYING")).child(match media {
            Some(m) => {
                let beat = self.beat(m.playing);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(
                                div()
                                    .size(px(64.))
                                    .flex_none()
                                    .bg(theme::c(theme::TERTIARY_CONT()))
                                    .when_some(m.cover.as_ref(), |d, cover| d.child(img(cover.square.clone()).size_full().object_fit(ObjectFit::Fill))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .justify_center()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(m.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_size(px(11.5))
                                            .text_color(theme::c(theme::TERTIARY()))
                                            .child(m.artist.clone()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .justify_between()
                            .child(self.media_controls(m.playing, false, cx))
                            .child(dancing_asa(68.0, beat, t)),
                    )
            }
            None => div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(dancing_asa(68.0, 0.0, t))
                .child(div().text_size(px(11.5)).text_color(theme::c(theme::DIM())).child("Nothing playing")),
        });
        let right = div()
            .w(px(250.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(enter(load, self.spawn_p(0.14, DUR), Dir::Right, 40.0))
            .child(enter(dots_h(), self.spawn_p(0.18, DUR), Dir::Right, 40.0))
            .child(enter(playing, self.spawn_p(0.22, DUR), Dir::Right, 40.0));

        div()
            .size_full()
            .flex()
            .gap(px(18.))
            .px(px(8.))
            .py(px(4.))
            .child(left)
            .child(enter(dots_v(), self.spawn_p(0.06, DUR), Dir::Bottom, 20.0))
            .child(middle)
            .child(enter(dots_v(), self.spawn_p(0.12, DUR), Dir::Bottom, 20.0))
            .child(right)
    }

    // ------------------------------------------------------------- media tab

    pub(crate) fn media_tab(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let media = self.shell.read(cx).media.clone();
        let t = self.started.elapsed().as_secs_f32();
        let Some(m) = media else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(24.))
                .child(enter(div().flex_none().child(asa_on_floor(if theme::retro() { 230.0 } else { 150.0 }, 0.0, t)), self.spawn_p(0.04, 0.5), Dir::Right, 220.0))
                .child(enter(div(), self.spawn_p(0.04, 0.6), Dir::Bottom, 30.0).text_size(px(14.)).text_color(theme::c(theme::DIM())).child("Nothing playing"));
        };
        let beat = self.beat(m.playing);
        let pos = m.position_now();
        let progress = if m.duration > 0.0 { pos / m.duration } else { 0.0 };
        let centered = |s: String, size: f32, color: u32, bold: bool| {
            div()
                .w_full()
                .text_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(size))
                .when(bold, |d| d.font_weight(FontWeight::SEMIBOLD))
                .text_color(theme::c(color))
                .child(s)
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(18.))
            .px(px(8.))
            .child(enter(
                div().flex_none().child(radial_visualizer(250.0, m.cover.as_ref().map(|cover| cover.square.clone()), m.playing)),
                self.spawn_p(0.04, 0.7),
                Dir::Left,
                70.0,
            ))
            .child(
                enter(div(), self.spawn_p(0.14, 0.65), Dir::Bottom, 44.0)
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .child(centered(m.title.clone(), 17.0, theme::ON_SURFACE(), true))
                    .when(!m.album.is_empty(), |d| d.child(centered(m.album.clone(), 12.5, theme::DIM(), false)))
                    .child(centered(m.artist.clone(), 13.5, theme::TERTIARY(), false))
                    .child(div().mt(px(10.)).child(self.media_controls(m.playing, true, cx)))
                    .child(div().mt(px(14.)).child(squiggly_progress(270.0, progress, t * 5.0, m.playing)))
                    .child(
                        div()
                            .w(px(270.))
                            .flex()
                            .justify_between()
                            .text_size(px(11.))
                            .text_color(theme::c(theme::DIM()))
                            .child(fmt_time(pos))
                            .child(fmt_time(m.duration)),
                    ),
            )
            // pixel Asa's box is narrow, so she can stand as tall as the visualizer
            .child(enter(div().flex_none().child(asa_on_floor(if theme::retro() { 250.0 } else { 170.0 }, beat, t)), self.spawn_p(0.08, 0.5), Dir::Right, 240.0))
    }

    // ------------------------------------------------------- performance tab

    pub(crate) fn performance_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (stats, disk) = {
            let s = self.shell.read(cx);
            (s.stats, s.disk)
        };
        self.gauges[0].set(stats.cpu);
        self.gauges[1].set(stats.mem);
        self.gauges[2].set(disk.fraction());
        let (g0, g1, g2) = (self.gauges[0].value, self.gauges[1].value, self.gauges[2].value);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_around()
            .child(enter(
                div().flex_none().child(gauge(200.0, g0, theme::PRIMARY(), format!("{:.0}%", g0 * 100.0), "CPU", "usage".into())),
                self.spawn_p(0.04, 0.7),
                Dir::Left,
                70.0,
            ))
            .child(enter(
                div().flex_none().child(gauge(236.0, g1, theme::SECONDARY(), format!("{:.0}%", g1 * 100.0), "Memory", format!("{:.1} / {:.0} GB", stats.mem_used_gb, stats.mem_total_gb))),
                self.spawn_p(0.12, 0.7),
                Dir::Bottom,
                50.0,
            ))
            .child(enter(
                div().flex_none().child(gauge(200.0, g2, theme::TERTIARY(), format!("{:.0}%", g2 * 100.0), "Storage", format!("{:.0} / {:.0} GB", disk.used_gb, disk.total_gb))),
                self.spawn_p(0.20, 0.7),
                Dir::Right,
                70.0,
            ))
    }
}
