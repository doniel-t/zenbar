//! The "Retro" theme's dithered waves, ported from the portfolio site:
//!
//! `Dither.tsx`'s fragment shaders (fbm of classic
//!   Perlin noise, domain-warped, quantized with an 8×8 Bayer matrix) drawn
//!   behind the bar and popout content as a grid of small squares.
//!
//! gpui has no custom shaders, so the waves are drawn as quads. The wave field is
//! evaluated on a coarse grid and interpolated, and recomputed only 15 times a
//! second; the cells are cached between frames.

use gpui::*;
use std::cell::RefCell;
use std::rc::Rc;

// ------------------------------------------------------------ shader port

fn mod289(x: f32) -> f32 {
    x - (x * (1.0 / 289.0)).floor() * 289.0
}

fn permute(x: f32) -> f32 {
    mod289(((x * 34.0) + 1.0) * x)
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Classic 2D Perlin noise (`cnoise` in the site's shader).
fn cnoise(px: f32, py: f32) -> f32 {
    let (ix0, iy0) = (mod289(px.floor()), mod289(py.floor()));
    let (ix1, iy1) = (mod289(ix0 + 1.0), mod289(iy0 + 1.0));
    let (fx0, fy0) = (px - px.floor(), py - py.floor());
    let (fx1, fy1) = (fx0 - 1.0, fy0 - 1.0);
    // corners in the shader's order: (x0,y0) (x1,y0) (x0,y1) (x1,y1)
    let corner = |ix: f32, iy: f32| {
        let i = permute(permute(ix) + iy);
        let gx = (i * (1.0 / 41.0)).fract() * 2.0 - 1.0;
        let gy = gx.abs() - 0.5;
        let gx = gx - (gx + 0.5).floor();
        let norm = 1.792_842_9 - 0.853_734_7 * (gx * gx + gy * gy);
        (gx * norm, gy * norm)
    };
    let g00 = corner(ix0, iy0);
    let g10 = corner(ix1, iy0);
    let g01 = corner(ix0, iy1);
    let g11 = corner(ix1, iy1);
    let n00 = g00.0 * fx0 + g00.1 * fy0;
    let n10 = g10.0 * fx1 + g10.1 * fy0;
    let n01 = g01.0 * fx0 + g01.1 * fy1;
    let n11 = g11.0 * fx1 + g11.1 * fy1;
    let (ux, uy) = (fade(fx0), fade(fy0));
    let nx0 = n00 + (n10 - n00) * ux;
    let nx1 = n01 + (n11 - n01) * ux;
    2.3 * (nx0 + (nx1 - nx0) * uy)
}

/// The hero's wave settings.
const WAVE_SPEED: f32 = 0.05;
const WAVE_FREQUENCY: f32 = 2.0;
const WAVE_AMPLITUDE: f32 = 0.5;

fn fbm(mut x: f32, mut y: f32) -> f32 {
    let mut value = 0.0;
    let mut amp = 1.0;
    for _ in 0..4 {
        value += amp * cnoise(x, y).abs();
        x *= WAVE_FREQUENCY;
        y *= WAVE_FREQUENCY;
        amp *= WAVE_AMPLITUDE;
    }
    value
}

fn pattern(x: f32, y: f32, time: f32) -> f32 {
    let warp = fbm(x - time * WAVE_SPEED, y - time * WAVE_SPEED);
    fbm(x + warp, y + warp)
}

const BAYER8: [u8; 64] = [
    0, 48, 12, 60, 3, 51, 15, 63, //
    32, 16, 44, 28, 35, 19, 47, 31, //
    8, 56, 4, 52, 11, 59, 7, 55, //
    40, 24, 36, 20, 43, 27, 39, 23, //
    2, 50, 14, 62, 1, 49, 13, 61, //
    34, 18, 46, 30, 33, 17, 45, 29, //
    10, 58, 6, 54, 9, 57, 5, 53, //
    42, 26, 38, 22, 41, 25, 37, 21,
];

/// Ordered-dither threshold in `[0, 1)` for grid cell (x, y).
pub(crate) fn bayer(x: i32, y: i32) -> f32 {
    BAYER8[(y.rem_euclid(8) * 8 + x.rem_euclid(8)) as usize] as f32 / 64.0
}

/// The hero's dither (`colorNum = 0.01`, `waveColor = 2`) collapses to a
/// binary threshold: a cell is lit when `2a > 0.705 + 1.01 (bayer − 0.25)`.
fn lit(a: f32, cx: usize, cy: usize) -> bool {
    let bayer = BAYER8[(cy % 8) * 8 + (cx % 8)] as f32 / 64.0;
    2.0 * a.clamp(0.0, 1.0) > 0.705 + 1.01 * (bayer - 0.25)
}

// ------------------------------------------------------------ geometry

/// The visible popout surface inside a content-sized canvas: the surface is
/// anchored to the bottom and `surface_h` tall, with rounded top corners.
#[derive(Clone, Copy)]
pub struct Shape {
    pub w: f32,
    pub h: f32,
    pub surface_h: f32,
    pub r_tl: f32,
    pub r_tr: f32,
}

impl Shape {
    /// Is the cell (x, y, size) fully inside the surface?
    fn contains(&self, x: f32, y: f32, s: f32) -> bool {
        let top = self.h - self.surface_h;
        if y < top || y + s > self.h || x < 0.0 || x + s > self.w {
            return false;
        }
        let corner = |cx: f32, cy: f32, r: f32, px: f32, py: f32| {
            let (dx, dy) = (px - cx, py - cy);
            dx * dx + dy * dy <= r * r
        };
        if self.r_tl > 0.0
            && x < self.r_tl
            && y < top + self.r_tl
            && !corner(self.r_tl, top + self.r_tl, self.r_tl, x, y)
        {
            return false;
        }
        let xr = x + s;
        !(self.r_tr > 0.0
            && xr > self.w - self.r_tr
            && y < top + self.r_tr
            && !corner(self.w - self.r_tr, top + self.r_tr, self.r_tr, xr, y))
    }
}

// ------------------------------------------------------------ dither waves

/// Size of one dither cell in device pixels on the reference monitor.
pub const DITHER_CELL: f32 = 4.0;
/// The wave field is evaluated every this many cells and interpolated.
const COARSE: usize = 4;
/// The waves advance 15 times a second (they drift slowly; the site uses 30).
const WAVE_FPS: f32 = 15.0;

#[derive(Default)]
pub struct DitherCache {
    key: (i64, u32, u32, u32),
    cells: Vec<(f32, f32)>,
}

pub type SharedDither = Rc<RefCell<DitherCache>>;

/// Cells to draw (top-left corners, canvas coords) of the waves at `time`.
pub(crate) fn dither_cells(w: f32, h: f32, cell: f32, time: f32) -> Vec<(f32, f32)> {
    let cols = (w / cell).ceil() as usize;
    let rows = (h / cell).ceil() as usize;
    if cols == 0 || rows == 0 {
        return Vec::new();
    }
    // coarse samples of the pattern (same uv mapping as the shader:
    // centered, normalized by height, aspect-corrected)
    let gc = cols / COARSE + 2;
    let gr = rows / COARSE + 2;
    let mut field = vec![0.0f32; gc * gr];
    for gy in 0..gr {
        for gx in 0..gc {
            let px = (gx * COARSE) as f32 * cell;
            // the shader's y axis points up
            let py = h - (gy * COARSE) as f32 * cell;
            let u = (px / w - 0.5) * (w / h);
            let v = py / h - 0.5;
            field[gy * gc + gx] = pattern(u, v, time);
        }
    }
    let mut out = Vec::with_capacity(cols * rows / 3);
    for cy in 0..rows {
        let gy = cy / COARSE;
        let ty = (cy % COARSE) as f32 / COARSE as f32;
        for cx in 0..cols {
            let gx = cx / COARSE;
            let tx = (cx % COARSE) as f32 / COARSE as f32;
            let f00 = field[gy * gc + gx];
            let f10 = field[gy * gc + gx + 1];
            let f01 = field[(gy + 1) * gc + gx];
            let f11 = field[(gy + 1) * gc + gx + 1];
            let top = f00 + (f10 - f00) * tx;
            let bottom = f01 + (f11 - f01) * tx;
            let a = top + (bottom - top) * ty;
            // the site shows the *unlit* cells as its dark squiggles
            if !lit(a, cx, cy) {
                out.push((cx as f32 * cell, cy as f32 * cell));
            }
        }
    }
    out
}

/// Animated dithered waves filling `shape`, in `color`.
pub fn dither(shape: Shape, time: f32, cell: f32, color: Hsla, cache: SharedDither) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if shape.surface_h < 1.0 || color.a <= 0.0 {
                return;
            }
            let tick = (time * WAVE_FPS).floor();
            let key = (tick as i64, shape.w.round() as u32, shape.h.round() as u32, cell.to_bits());
            let mut c = cache.borrow_mut();
            if c.key != key || c.cells.is_empty() {
                c.key = key;
                c.cells = dither_cells(shape.w, shape.h, cell, tick / WAVE_FPS);
            }
            let o = bounds.origin;
            let s = cell * 0.8;
            for &(x, y) in &c.cells {
                if shape.contains(x, y, cell) {
                    window.paint_quad(fill(Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(s), px(s))), color));
                }
            }
        },
    )
    .absolute()
    .left_0()
    .bottom_0()
    .w(px(shape.w))
    .h(px(shape.h))
}

// ------------------------------------------------------- shared screen field
//
// The bar and the popouts sample one dithered-wave field laid out in screen
// space, so a popout's waves continue seamlessly from the bar below it, and
// each band of the field is computed once per tick for every window of a
// monitor (all gpui windows live on the same thread).
//
// Coordinates: x from the monitor's left edge, y relative to the *top of the
// bar* (negative above it) — the seam between bar and popout is the grid's
// origin, so cells line up exactly across the two windows.

/// The monitor a field belongs to and its logical size.
#[derive(Clone, Copy, PartialEq)]
pub struct Screen {
    pub monitor: usize,
    /// Logical width and height of the monitor.
    pub w: f32,
    pub h: f32,
    /// Bar height (logical): where y = 0 sits, measured from the bottom.
    pub bar_h: f32,
    /// Dither cell size (logical px) on this monitor.
    pub cell: f32,
}

#[derive(Default)]
struct ScreenField {
    key: (i64, u32, u32, u32),
    /// Coarse pattern samples per coarse row.
    coarse: std::collections::HashMap<i64, Vec<f32>>,
    /// x positions of drawn cells per cell row.
    rows: std::collections::HashMap<i64, Rc<Vec<f32>>>,
}

thread_local! {
    static FIELDS: RefCell<std::collections::HashMap<usize, ScreenField>> = RefCell::new(Default::default());
}

impl ScreenField {
    fn coarse_row(&mut self, s: Screen, gy: i64, time: f32) -> &Vec<f32> {
        let cell = s.cell;
        self.coarse.entry(gy).or_insert_with(|| {
            let gc = (s.w / cell).ceil() as usize / COARSE + 2;
            // screen-space y (from the monitor top) of this coarse row
            let y = gy as f32 * COARSE as f32 * cell + (s.h - s.bar_h);
            let v = (s.h - y) / s.h - 0.5;
            (0..gc)
                .map(|gx| {
                    let u = ((gx * COARSE) as f32 * cell / s.w - 0.5) * (s.w / s.h);
                    pattern(u, v, time)
                })
                .collect()
        })
    }

    fn row(&mut self, s: Screen, cy: i64, time: f32) -> Rc<Vec<f32>> {
        if let Some(r) = self.rows.get(&cy) {
            return r.clone();
        }
        let cell = s.cell;
        let gy = cy.div_euclid(COARSE as i64);
        let ty = cy.rem_euclid(COARSE as i64) as f32 / COARSE as f32;
        let top = self.coarse_row(s, gy, time).clone();
        let bottom = self.coarse_row(s, gy + 1, time);
        let cols = (s.w / cell).ceil() as usize;
        let by = cy.rem_euclid(8) as usize;
        let mut out = Vec::new();
        for cx in 0..cols {
            let gx = cx / COARSE;
            let tx = (cx % COARSE) as f32 / COARSE as f32;
            let t = top[gx] + (top[gx + 1] - top[gx]) * tx;
            let b = bottom[gx] + (bottom[gx + 1] - bottom[gx]) * tx;
            let a = t + (b - t) * ty;
            if !lit(a, cx, by) {
                out.push(cx as f32 * cell);
            }
        }
        let r = Rc::new(out);
        self.rows.insert(cy, r.clone());
        r
    }
}

/// One clock for every window, so the waves stay in step across the seam.
fn clock() -> f32 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(std::time::Instant::now).elapsed().as_secs_f32()
}

/// Dots are `DITHER_CELL` device pixels on a panel of this density (the main
/// monitor) and scale with each panel's real density, so they look the same
/// size on every screen.
const REFERENCE_DPI: f32 = 93.0;

/// Cell size in device pixels for a panel of `raw_dpi` (0 = unknown).
fn cell_px(raw_dpi: f32) -> f32 {
    if raw_dpi <= 0.0 { DITHER_CELL } else { (DITHER_CELL * raw_dpi / REFERENCE_DPI).round().clamp(2.0, 8.0) }
}

impl Screen {
    pub fn of(shell: &crate::state::Shell, monitor: usize) -> Screen {
        let (w, h, cell) = shell
            .monitors
            .get(monitor)
            .map(|m| {
                let scale = m.info.scale.max(0.1);
                (m.logical_w, (m.info.rect.bottom - m.info.rect.top) as f32 / scale, cell_px(m.info.raw_dpi) / scale)
            })
            .unwrap_or((0.0, 0.0, DITHER_CELL));
        Screen { monitor, w, h, bar_h: shell.cfg.bar_height, cell }
    }
}

/// What a wave image depends on: (time step, size, origin, shape and colour bits).
type WaveKey = (i64, u32, u32, i32, u32, u32, u32, u32);

/// The last rendered wave image of one window, reused until the waves step.
#[derive(Default)]
pub struct WaveImage {
    key: Option<WaveKey>,
    image: Option<std::sync::Arc<RenderImage>>,
}

pub type SharedWaveImage = Rc<RefCell<WaveImage>>;

/// Rasterize the shared field's cells inside `shape` into a BGRA bitmap at
/// device resolution (`scale` px per logical px), so it draws 1:1 and crisp.
fn rasterize(
    screen: Screen,
    origin: (f32, f32),
    shape: Shape,
    color: Hsla,
    scale: f32,
    tick: f32,
) -> Option<std::sync::Arc<RenderImage>> {
    let (iw, ih) = ((shape.w * scale).ceil() as u32, (shape.h * scale).ceil() as u32);
    if iw == 0 || ih == 0 {
        return None;
    }
    let c = Rgba::from(color);
    let px_bgra = [(c.b * 255.0) as u8, (c.g * 255.0) as u8, (c.r * 255.0) as u8, (c.a * 255.0) as u8];
    let mut buf = vec![0u8; (iw * ih * 4) as usize];

    let cell = screen.cell;
    // whole device pixels: the dot, then a one-pixel gap
    let dot = ((cell * scale).round() - 1.0).max(1.0) / scale;
    let (ox, oy) = origin;
    let y0 = oy + (shape.h - shape.surface_h);
    let y1 = oy + shape.h;
    let (cy0, cy1) = ((y0 / cell).floor() as i64, (y1 / cell).ceil() as i64);
    let key = (tick as i64, screen.w.to_bits(), screen.h.to_bits(), screen.bar_h.to_bits() ^ screen.cell.to_bits());
    FIELDS.with(|f| {
        let mut fields = f.borrow_mut();
        let field = fields.entry(screen.monitor).or_default();
        if field.key != key {
            field.key = key;
            field.coarse.clear();
            field.rows.clear();
        }
        for cy in cy0..cy1 {
            let row = field.row(screen, cy, tick / WAVE_FPS);
            let ly = cy as f32 * cell - oy;
            let (py0, py1) = (((ly * scale).round().max(0.0)) as u32, (((ly + dot) * scale).round() as u32).min(ih));
            for &x in row.iter() {
                let lx = x - ox;
                if !shape.contains(lx, ly, cell) {
                    continue;
                }
                let (px0, px1) =
                    (((lx * scale).round().max(0.0)) as u32, (((lx + dot) * scale).round() as u32).min(iw));
                for py in py0..py1 {
                    let rowi = (py * iw) as usize * 4;
                    for pxx in px0..px1 {
                        let i = rowi + pxx as usize * 4;
                        buf[i..i + 4].copy_from_slice(&px_bgra);
                    }
                }
            }
        }
    });
    let img = image::RgbaImage::from_raw(iw, ih, buf)?;
    Some(std::sync::Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(img)])))
}

/// The shared waves, clipped to `shape`. `origin` is where the canvas's
/// top-left sits in field coordinates (see above).
///
/// Each wave step is rendered once into an image (per window) and every
/// redraw in between just shows that image: one sprite instead of thousands
/// of quads.
pub fn screen_dither(
    screen: Screen,
    origin: (f32, f32),
    shape: Shape,
    color: Hsla,
    cache: SharedWaveImage,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if shape.surface_h < 1.0 || color.a <= 0.0 || screen.w < 1.0 || screen.h < 1.0 {
                return;
            }
            let tick = (clock() * WAVE_FPS).floor();
            let scale = window.scale_factor();
            let key = (
                tick as i64,
                shape.w.to_bits(),
                shape.h.to_bits(),
                shape.surface_h.round() as i32,
                origin.0.to_bits(),
                origin.1.to_bits(),
                scale.to_bits(),
                Rgba::from(color).a.to_bits() ^ screen.monitor as u32,
            );
            let mut c = cache.borrow_mut();
            if c.key != Some(key) {
                let fresh = rasterize(screen, origin, shape, color, scale, tick);
                if let Some(old) = std::mem::replace(&mut c.image, fresh) {
                    let _ = window.drop_image(old);
                }
                c.key = Some(key);
            }
            if let Some(img) = c.image.clone() {
                let _ = window.paint_image(bounds, Corners::default(), img, 0, false);
            }
        },
    )
    .absolute()
    .left_0()
    .bottom_0()
    .w(px(shape.w))
    .h(px(shape.h))
}
