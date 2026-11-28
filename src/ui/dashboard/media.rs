//! The Media tab (cover in a radial visualizer, squiggly progress) and the mini player.

use super::*;

/// Retro visualizer: the spectrum radiating from the round cover, rasterized
/// onto the pixel grid. The base ring is always drawn; past it, each cell is
/// lit by its angle's band, and the fractional bar length is dithered through
/// the Bayer matrix, so the tips dissolve like the waves.
pub(super) fn paint_pixel_spectrum(
    window: &mut Window,
    cx: f32,
    cy: f32,
    inner: f32,
    outer: f32,
    levels: &[f32; audio::BANDS],
    playing: bool,
) {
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
            } else if len - (ring - 1) as f32 > crate::ui::retro::bayer(gx, gy) {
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
pub(super) fn radial_visualizer(size: f32, cover: Option<Arc<RenderImage>>, playing: bool) -> impl IntoElement {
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
                        polyline(
                            &mut b,
                            &[(cx + c * r0, cy + s * r0), (cx + c * (r0 + len), cy + s * (r0 + len))],
                            false,
                        );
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
pub(super) fn paint_pixel_squiggle(
    window: &mut Window,
    x0: f32,
    mid: f32,
    w: f32,
    played: f32,
    phase: f32,
    playing: bool,
) {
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
pub(super) fn squiggly_progress(width: f32, progress: f32, phase: f32, playing: bool) -> impl IntoElement {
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
            let pts: Vec<(f32, f32)> = (0..=((px_ / 2.0) as usize))
                .map(|i| {
                    let x = (i as f32 * 2.0).min(px_);
                    (x0 + x, wave(x))
                })
                .collect();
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

impl Overlay {
    pub(super) fn beat(&self, playing: bool) -> f32 {
        if !playing {
            return 0.0;
        }
        let b = audio::bands();
        ((b[0] + b[1] + b[2] + b[3] + b[4]) / 5.0 * 1.4).clamp(0.15, 1.0)
    }

    pub(super) fn mini_media(
        &self,
        media: Option<crate::sys::media::Media>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                .child(enter(
                    div().flex_none().child(asa_on_floor(if theme::retro() { 230.0 } else { 150.0 }, 0.0, t)),
                    self.spawn_p(0.04, 0.5),
                    Dir::Right,
                    220.0,
                ))
                .child(
                    enter(div(), self.spawn_p(0.04, 0.6), Dir::Bottom, 30.0)
                        .text_size(px(14.))
                        .text_color(theme::c(theme::DIM()))
                        .child("Nothing playing"),
                );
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
                div().flex_none().child(radial_visualizer(
                    250.0,
                    m.cover.as_ref().map(|cover| cover.square.clone()),
                    m.playing,
                )),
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
            .child(enter(
                div().flex_none().child(asa_on_floor(if theme::retro() { 250.0 } else { 170.0 }, beat, t)),
                self.spawn_p(0.08, 0.5),
                Dir::Right,
                240.0,
            ))
    }

    // ------------------------------------------------------- performance tab
}
