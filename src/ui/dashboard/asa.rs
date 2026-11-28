//! Asa, the little pixel character who dances to the music (sprites and the beat clock).

use super::*;

pub(super) const PET_FRAME_SIZE: u32 = 192;

pub(super) const DANCE_COLUMNS: u32 = 4;

pub(super) const DANCE_FRAMES: usize = 8;

// Decode each cel once so GPUI can reuse its cached image across renders.
pub(super) static ASA_FRAMES: LazyLock<[Arc<RenderImage>; DANCE_FRAMES]> = LazyLock::new(|| {
    let sheet = image::load_from_memory_with_format(
        include_bytes!("../assets/asa-caramelldansen.png"),
        image::ImageFormat::Png,
    )
    .expect("valid embedded Asa sprite sheet")
    .into_rgba8();

    std::array::from_fn(|index| {
        let x = index as u32 % DANCE_COLUMNS * PET_FRAME_SIZE;
        let y = index as u32 / DANCE_COLUMNS * PET_FRAME_SIZE;
        let mut frame = image::imageops::crop_imm(&sheet, x, y, PET_FRAME_SIZE, PET_FRAME_SIZE).to_image();
        // GPUI stores straight-alpha BGRA pixels.
        for pixel in frame.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(frame)]))
    })
});

/// Side of a stored pixel-Asa frame (px): the sheet's ~443 px cels are scaled
/// down once, so the frames stay small in memory and crisp at the sizes we draw.
pub(super) const PIXEL_ASA_SIZE: u32 = 256;

/// Where the dance cels stand the figure, as fractions of the cel: feet on
/// this baseline, head to feet this tall. The idle pose is fitted to match.
pub(super) const PIXEL_ASA_BASELINE: f32 = 0.951;

pub(super) const PIXEL_ASA_HEIGHT: f32 = 0.904;

/// A finished RGBA frame as a GPUI image (which stores straight-alpha BGRA).
pub(super) fn bgra_image(mut frame: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in frame.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(frame)]))
}

/// Resize a sprite without the colour hidden in its transparent pixels (the
/// pixel sheets store them as white) bleeding into her edges as a halo:
/// filter in premultiplied alpha, then convert back.
pub(super) fn resize_sprite(sprite: &image::RgbaImage, w: u32, h: u32) -> image::RgbaImage {
    let mut pre = sprite.clone();
    for p in pre.pixels_mut() {
        let a = p.0[3] as u32;
        for c in &mut p.0[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    let mut out = image::imageops::resize(&pre, w, h, image::imageops::FilterType::Lanczos3);
    for p in out.pixels_mut() {
        let a = p.0[3] as u32;
        for c in &mut p.0[..3] {
            *c = match (*c as u32 * 255 + a / 2).checked_div(a) {
                Some(v) => v.min(255) as u8,
                None => 0,
            };
        }
    }
    out
}

// Retro theme's idle Asa (no music playing): one tall pose, fitted into a
// square frame so she stands exactly where the dance frames do.
pub(super) static PIXEL_ASA_IDLE: LazyLock<Arc<RenderImage>> = LazyLock::new(|| {
    let pose =
        image::load_from_memory_with_format(include_bytes!("../assets/asa-pixel-idle.png"), image::ImageFormat::Png)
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
    let pose =
        if x1 > x0 && y1 > y0 { image::imageops::crop_imm(&pose, x0, y0, x1 - x0, y1 - y0).to_image() } else { pose };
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
pub(super) static PIXEL_ASA_DANCE: LazyLock<[Arc<RenderImage>; DANCE_FRAMES]> = LazyLock::new(|| {
    let sheet =
        image::load_from_memory_with_format(include_bytes!("../assets/asa-pixel-dance.png"), image::ImageFormat::Png)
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
pub(super) const PIXEL_ASA_WIDTH: f32 = 0.62;

/// Beats played so far and the tempo, while the music has a steady one.
pub(super) fn beat_clock(beat: f32) -> Option<(f64, f32)> {
    if beat <= 0.0 {
        return None;
    }
    crate::sys::tempo::beat().map(|b| (b.position(std::time::Instant::now()), b.bpm))
}

/// The dancing mascot: Asa, or pixel Asa in the Retro theme (standing idle
/// while nothing plays; `beat` is 0 exactly then). `size` is the box height;
/// it's square except for pixel Asa's narrower box. With a tempo she steps on
/// the beat and lands each bounce on it; without one, at a fixed pace.
pub(super) fn dancing_asa(size: f32, beat: f32, t: f32) -> impl IntoElement {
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
pub(super) const FLOOR_ROWS: i32 = 4;

/// Pixel Asa standing on a dithered pixel floor (Retro theme; elsewhere just
/// Asa). The floor's top row sits on her feet's baseline.
pub(super) fn asa_on_floor(size: f32, beat: f32, t: f32) -> impl IntoElement {
    let retro = theme::retro();
    let floor_w = (size * PIXEL_ASA_WIDTH).round() + 4.0 * PIXEL_CELL;
    let drop = ((1.0 - PIXEL_ASA_BASELINE) * size).round();
    // with a tempo the floor flashes on each beat and fades until the next
    let glow = match beat_clock(beat) {
        Some((pos, _)) => beat * (1.0 - pos.fract() as f32).powi(2),
        None => beat,
    };
    div().flex().flex_col().items_center().child(dancing_asa(size, beat, t)).when(retro, |d| {
        d.child(div().mt(px(-drop)).w(px(floor_w)).h(px(FLOOR_ROWS as f32 * PIXEL_CELL)).child(
            canvas(|_, _, _| {}, move |bounds, _, window, _| paint_pixel_floor(window, bounds, glow)).size_full(),
        ))
    })
}

/// The floor: a bright ground row under her feet, fading downward and toward
/// the sides through the Bayer dither. While she dances, the cells around her
/// feet glow with the beat.
pub(super) fn paint_pixel_floor(window: &mut Window, bounds: Bounds<Pixels>, beat: f32) {
    let cx = (f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2.0).round();
    let top = f32::from(bounds.origin.y).round();
    let n = (f32::from(bounds.size.width) / 2.0 / PIXEL_CELL).floor() as i32;
    for k in 0..FLOOR_ROWS {
        let fy = k as f32 / FLOOR_ROWS as f32;
        for i in -n..=n {
            let fx = i.abs() as f32 / (n + 1) as f32;
            // the ground row only fades at its ends; rows below thin out too
            let density = if k == 0 { 1.0 - fx.powi(4) } else { (1.0 - fx * fx) * (1.0 - fy) * 0.85 };
            if density <= crate::ui::retro::bayer(i, k) {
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
