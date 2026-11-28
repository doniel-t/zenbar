//! The Performance tab: CPU, memory and storage gauges.

use super::*;

/// Retro gauge: a full ring rasterized onto a square pixel grid, like the
/// dithered waves behind it. It fills clockwise from 12 o'clock, its leading
/// edge dissolves through the same Bayer matrix, and dim dots mark the quarters.
pub(super) fn paint_pixel_dial(window: &mut Window, cx: f32, cy: f32, dim: f32, v: f32, color: u32) {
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
            let lit = f < v + edge * (0.5 - crate::ui::retro::bayer(gx, gy));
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
        window.paint_quad(fill(
            Bounds::new(point(px(x.round()), px(y.round())), size(px(5.), px(5.))),
            theme::c(theme::ON_SURFACE()),
        ));
    }
}

/// 270° ring gauge with a value in the middle (a pixel dial in Retro).
pub(super) fn gauge(
    size: f32,
    value: f32,
    color: u32,
    big: String,
    label: &'static str,
    sub: String,
) -> impl IntoElement {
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
                .child(
                    div()
                        .font_family(theme::display())
                        .text_size(px(size * 0.17))
                        .font_weight(FontWeight::BOLD)
                        .child(big),
                )
                .child(div().text_size(px(13.)).text_color(theme::c(theme::ON_SURFACE_VAR())).child(label))
                .child(div().mt(px(4.)).text_size(px(11.5)).text_color(theme::c(theme::DIM())).child(sub)),
        )
}

// --------------------------------------------------------------------- tabs

impl Overlay {
    pub(crate) fn performance_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (stats, disk) = {
            let s = self.shell.read(cx);
            (s.stats, s.disk)
        };
        self.dashboard.gauges[0].set(stats.cpu);
        self.dashboard.gauges[1].set(stats.mem);
        self.dashboard.gauges[2].set(disk.fraction());
        let (g0, g1, g2) =
            (self.dashboard.gauges[0].value, self.dashboard.gauges[1].value, self.dashboard.gauges[2].value);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_around()
            .child(enter(
                div().flex_none().child(gauge(
                    200.0,
                    g0,
                    theme::PRIMARY(),
                    format!("{:.0}%", g0 * 100.0),
                    "CPU",
                    "usage".into(),
                )),
                self.spawn_p(0.04, 0.7),
                Dir::Left,
                70.0,
            ))
            .child(enter(
                div().flex_none().child(gauge(
                    236.0,
                    g1,
                    theme::SECONDARY(),
                    format!("{:.0}%", g1 * 100.0),
                    "Memory",
                    format!("{:.1} / {:.0} GB", stats.mem_used_gb, stats.mem_total_gb),
                )),
                self.spawn_p(0.12, 0.7),
                Dir::Bottom,
                50.0,
            ))
            .child(enter(
                div().flex_none().child(gauge(
                    200.0,
                    g2,
                    theme::TERTIARY(),
                    format!("{:.0}%", g2 * 100.0),
                    "Storage",
                    format!("{:.0} / {:.0} GB", disk.used_gb, disk.total_gb),
                )),
                self.spawn_p(0.20, 0.7),
                Dir::Right,
                70.0,
            ))
    }
}
