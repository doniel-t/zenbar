//! Drawing helpers shared by the dashboard tabs: paths, pixel dots, weather icons.

use super::*;

pub(super) fn circle(b: &mut PathBuilder, cx: f32, cy: f32, r: f32) {
    b.move_to(point(px(cx + r), px(cy)));
    b.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(cx - r), px(cy)));
    b.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(cx + r), px(cy)));
    b.close();
}

pub(super) fn polyline(b: &mut PathBuilder, pts: &[(f32, f32)], close: bool) {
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

pub(super) fn arc_pts(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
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

pub(super) fn paint(window: &mut Window, b: PathBuilder, color: impl Into<Background>) {
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

/// Weather glyph drawn with vector paths (sun / moon / cloud / rain / snow / storm).
pub(super) fn weather_icon(kind: WeatherKind, size: f32) -> impl IntoElement {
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
                            let pts = [
                                p(54.0, 66.0),
                                p(42.0, 82.0),
                                p(52.0, 82.0),
                                p(46.0, 96.0),
                                p(64.0, 76.0),
                                p(54.0, 76.0),
                                p(60.0, 66.0),
                            ];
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
