pub mod bar;
pub mod dashboard;
pub mod menu;
pub mod network;
pub mod overlay;
pub mod popouts;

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
    let mut f = font(theme::FONT);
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
