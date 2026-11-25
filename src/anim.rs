//! Spring physics. Everything that moves in caelum moves through a spring:
//! they can be interrupted mid-flight and always continue with their current
//! velocity, which is what makes motion feel fluid instead of "tweened".

use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct SpringCfg {
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringCfg {
    /// Snappy, no overshoot. Good for sizes / layout.
    pub const SMOOTH: SpringCfg = SpringCfg { stiffness: 320.0, damping: 34.0 };
    /// A little bit of overshoot. Good for things that "pop".
    pub const BOUNCY: SpringCfg = SpringCfg { stiffness: 420.0, damping: 26.0 };
    /// Slow and soft. Good for fades and scrims.
    pub const GENTLE: SpringCfg = SpringCfg { stiffness: 180.0, damping: 26.0 };
    /// Fast, for hover feedback.
    pub const QUICK: SpringCfg = SpringCfg { stiffness: 700.0, damping: 52.0 };
}

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub cfg: SpringCfg,
}

impl Spring {
    pub fn new(value: f32, cfg: SpringCfg) -> Self {
        Self { value, target: value, velocity: 0.0, cfg }
    }

    pub fn set(&mut self, target: f32) {
        self.target = target;
    }

    /// Jump to a value without animating.
    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.001 * self.scale() && self.velocity.abs() < 0.01 * self.scale()
    }

    fn scale(&self) -> f32 {
        // Make the settle threshold relative for large values (pixels) while
        // keeping it tight for 0..1 values.
        self.target.abs().max(1.0).min(100.0)
    }

    /// Advance the simulation. Returns true while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        // Fixed sub-steps keep stiff springs stable even on frame hitches.
        let dt = dt.min(0.064);
        let steps = (dt / (1.0 / 480.0)).ceil().max(1.0) as usize;
        let h = dt / steps as f32;
        for _ in 0..steps {
            let force = -self.cfg.stiffness * (self.value - self.target) - self.cfg.damping * self.velocity;
            self.velocity += force * h;
            self.value += self.velocity * h;
        }
        true
    }
}

/// Measures frame delta time for a view.
///
/// Two things make naive `now - last` deltas look janky:
/// * after idling, the first animated frame sees a huge gap and the
///   animation visibly jumps — we treat that frame as one nominal frame;
/// * render calls aren't perfectly aligned with presentation, so raw deltas
///   jitter (1ms, 15ms, 7ms…) — we feed the springs a smoothed delta.
pub struct Clock {
    last: Instant,
    avg: f32,
}

impl Clock {
    pub fn new() -> Self {
        Self { last: Instant::now(), avg: 1.0 / 120.0 }
    }

    pub fn tick(&mut self) -> f32 {
        let now = Instant::now();
        let raw = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        if raw > 0.1 {
            // Coming out of idle: this is the first frame of a new animation.
            return self.avg;
        }
        let raw = raw.clamp(1.0 / 360.0, 1.0 / 24.0);
        self.avg = self.avg * 0.75 + raw * 0.25;
        self.avg
    }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
