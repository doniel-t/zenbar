pub mod bar;
mod calc;
pub mod dashboard;
mod kana;
pub mod launcher;
mod launcher_view;
pub mod menu;
pub mod network;
pub mod overlay;
pub mod popouts;
pub mod retro;
pub mod settings;
mod text_field;

use crate::anim::{Spring, SpringCfg};
use crate::theme;
use gpui::*;
use std::collections::HashMap;
use std::hash::Hash;

/// An icon glyph from Segoe Fluent Icons.
pub fn icon(glyph: &'static str, size: f32, color: impl Into<Hsla>) -> Div {
    div()
        .font_family(theme::ICONS)
        .text_size(px(size))
        .line_height(px(size))
        .text_color(color.into())
        .flex()
        .items_center()
        .justify_center()
        .child(glyph)
}

pub fn text_width(window: &Window, text: &str, size: f32, weight: FontWeight) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut f = font(theme::font());
    f.weight = weight;
    let run = TextRun {
        len: text.len(),
        font: f,
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(text.to_string().into(), px(size), &[run], None);
    f32::from(line.width)
}

/// A bag of springs keyed by anything (hover states, per-item values…).
pub struct Springs<K: Hash + Eq + Clone> {
    map: HashMap<K, Spring>,
    cfg: SpringCfg,
}

impl<K: Hash + Eq + Clone> Springs<K> {
    pub fn new(cfg: SpringCfg) -> Self {
        Self { map: HashMap::new(), cfg }
    }

    pub fn get(&self, k: &K) -> f32 {
        self.map.get(k).map(|s| s.value).unwrap_or(0.0)
    }

    pub fn set(&mut self, k: K, target: f32) {
        let cfg = self.cfg;
        self.map.entry(k).or_insert_with(|| Spring::new(0.0, cfg)).set(target);
    }

    /// Set target, creating the spring at `initial` if new.
    pub fn set_from(&mut self, k: K, initial: f32, target: f32) {
        let cfg = self.cfg;
        self.map.entry(k).or_insert_with(|| Spring::new(initial, cfg)).set(target);
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let mut moving = false;
        for s in self.map.values_mut() {
            moving |= s.step(dt);
        }
        moving
    }

    pub fn retain(&mut self, f: impl Fn(&K) -> bool) {
        self.map.retain(|k, _| f(k));
    }
}

// ------------------------------------------------------------ entrances

/// Playback speed of every spawn-in animation (1 = as authored; higher = faster).
pub const ANIM_SPEED: f32 = 1.4;

/// Where a spawning element comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Top,
    Bottom,
}

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Ease out with a soft overshoot past the target before settling.
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (0.35, 1.35);
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Spawn-in: fade in while gliding `dist` px in from `from`, overshooting a
/// touch and settling. `p` is the linear progress (0..1).
pub fn enter<E: Styled>(e: E, p: f32, from: Dir, dist: f32) -> E {
    let fade = ease_out_cubic((p * 1.35).min(1.0));
    let off = (1.0 - ease_out_back(p)) * dist;
    let e = e.opacity(fade).relative();
    match from {
        Dir::Left => e.left(px(-off)),
        Dir::Right => e.left(px(off)),
        Dir::Top => e.top(px(-off)),
        Dir::Bottom => e.top(px(off)),
    }
}

/// The fonts the Retro theme uses (Geist, SIL Open Font License; see
/// `assets/fonts/OFL-Geist.txt`).
pub fn retro_fonts() -> Vec<std::borrow::Cow<'static, [u8]>> {
    vec![
        include_bytes!("assets/fonts/GeistPixel-Grid.ttf").as_slice().into(),
        include_bytes!("assets/fonts/GeistMono-Regular.ttf").as_slice().into(),
        include_bytes!("assets/fonts/GeistMono-Medium.ttf").as_slice().into(),
        include_bytes!("assets/fonts/GeistMono-SemiBold.ttf").as_slice().into(),
        include_bytes!("assets/fonts/GeistMono-Bold.ttf").as_slice().into(),
    ]
}

/// Retro: cards and panels lose their surface and border, so the content
/// sits directly on the dithered background. Other themes are unchanged.
pub fn retro_edge<E: Styled>(e: E) -> E {
    if theme::retro() {
        e.bg(transparent_black()).border_0()
    } else {
        e
    }
}

/// `border_1()`, except in Retro (which has no borders).
pub fn border_1<E: Styled>(e: E) -> E {
    if theme::retro() { e } else { e.border_1() }
}

/// Blend two hex colors.
pub fn mix(a: u32, b: u32, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let ch = |c: u32, s: u32| ((c >> s) & 0xff) as f32;
    let r = ch(a, 16) + (ch(b, 16) - ch(a, 16)) * t;
    let g = ch(a, 8) + (ch(b, 8) - ch(a, 8)) * t;
    let bl = ch(a, 0) + (ch(b, 0) - ch(a, 0)) * t;
    rgb(((r as u32) << 16) | ((g as u32) << 8) | bl as u32).into()
}

pub fn mixa(a: u32, b: u32, t: f32, alpha: f32) -> Hsla {
    let mut c = mix(a, b, t);
    c.a = alpha;
    c
}

pub fn surface_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.35),
            offset: point(px(0.), px(6.)),
            blur_radius: px(18.),
            spread_radius: px(-4.),
        },
    ]
}
