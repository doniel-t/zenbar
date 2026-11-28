//! The Mood card and the kaomoji it (and the profile bubble) cycle through.

use super::*;

/// (frames, meaning). Multi-frame ones play as a little animation.
pub(super) const KAOMOJI: [(&[&str], &str); 20] = [
    (&["(╯°□°）╯︵ ┻━┻"], "Table flip"),
    (&["┬─┬ ノ( ゜-゜ノ)"], "Fixing the table"),
    (&["(☞ﾟヮﾟ)☞"], "Finger guns"),
    (&["┐(￣ヘ￣)┌"], "Not my problem"),
    (&["(づ￣ ³￣)づ"], "Aggressive affection"),
    (&["ᕕ( ᐛ )ᕗ"], "Running away"),
    (&["(ง'̀-'́)ง"], "Ready to fight"),
    (&["(¬‿¬)"], "Devious intentions"),
    (&["(ﾉ◕ヮ◕)ﾉ*:･ﾟ✧"], "Magical nonsense"),
    (&["ε=ε=ε=┌(;*´Д`)ﾉ"], "Panic escape"),
    (&["(」°ロ°)」"], "Screaming"),
    (&["(•_•)", "( •_•)>⌐■-■", "(⌐■_■)"], "Deal with it"),
    (&["ฅ(•ㅅ•❀)ฅ"], "Cute cat"),
    (&["ʕ •ᴥ•ʔ"], "Little bear"),
    (&["(っ˘ڡ˘ς)"], "Delicious"),
    (&["(。-ω-)zzz"], "Falling asleep"),
    (&["(⊙_⊙;)"], "Witnessing horrors"),
    (&["( ͡° ͜ʖ ͡°)"], "Suspicious intentions"),
    (&["(｡◕‿◕｡)"], "Definitely innocent"),
    (&["ヽ(｀Д´)ﾉ"], "Unreasonable outrage"),
];

/// Seconds each kaomoji stays (bubble / card).
pub(super) const BUBBLE_PERIOD: f32 = 3.6;

pub(super) const MOOD_PERIOD: f32 = 6.0;

/// Seconds of the swap transition.
pub(super) const SWAP: f32 = 0.5;

/// The frame of kaomoji `idx` to show `local` seconds into its slot.
pub(super) fn kao_frame(idx: usize, local: f32, period: f32) -> &'static str {
    let frames = KAOMOJI[idx].0;
    let n = frames.len();
    if n == 1 {
        return frames[0];
    }
    // play through the frames in the first ~70 % of the slot, then hold
    let f = ((local / (period * 0.7)) * n as f32) as usize;
    frames[f.min(n - 1)]
}

/// Two stacked layers (outgoing / incoming) that slide vertically on a swap.
pub(super) fn kao_swap(
    old: &'static str,
    new: &'static str,
    t: f32,
    size: f32,
    h: f32,
    color: u32,
    align_center: bool,
) -> Div {
    let e = ease_in_out(t);
    let layer = |text: &'static str, y: f32, a: f32| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(y))
            .h(px(h))
            .flex()
            .items_center()
            .when(align_center, |d| d.justify_center())
            .whitespace_nowrap()
            .text_size(px(size))
            .text_color(theme::ca(color, a))
            .child(text)
    };
    div()
        .relative()
        .h(px(h))
        .overflow_hidden()
        .when(t < 1.0, |d| d.child(layer(old, -e * h * 0.7, 1.0 - e)))
        .child(layer(new, (1.0 - e) * h * 0.7, e))
}

// ------------------------------------------------------------------- helpers

impl Overlay {
    /// A big kaomoji that cycles on its own (click ↻ to shuffle), with a
    /// progress line until the next one.
    pub(super) fn mood_card(&mut self, cx: &mut Context<Self>) -> Div {
        let age = self.age();
        let n = KAOMOJI.len();
        let slot = (age / MOOD_PERIOD) as usize;
        let local = age - slot as f32 * MOOD_PERIOD;
        let idx = (self.kaomoji.seed + 7 + slot + self.kaomoji.shift) % n;
        let prev = (idx + n - 1) % n;
        let since_shuffle = self.kaomoji.changed_at.map(|t| t.elapsed().as_secs_f32()).unwrap_or(f32::MAX);
        let swap_t = if slot == 0 && since_shuffle == f32::MAX { 1.0 } else { (local.min(since_shuffle)) / SWAP };
        let frame_local = local.min(since_shuffle);
        let (frames, meaning) = KAOMOJI[idx];
        let progress = (local / MOOD_PERIOD).clamp(0.0, 1.0);
        let shuffle_hv = self.hover.get(&"kao-shuffle".into());
        let spin = self.pop("kao-spin", self.kaomoji.shift as f32);
        let bob = (age * 2.2).sin() * 2.0;
        let _ = frames;

        card()
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .h(px(CARD_HEAD))
                    .flex_none()
                    .flex()
                    .items_start()
                    .justify_between()
                    .px(px(2.))
                    .child(section_title("Mood"))
                    .child(
                        div()
                            .id("kao-shuffle")
                            .size(px(26.))
                            .mt(px(-5.))
                            .rounded(px(theme::rad(8.)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(theme::ca(theme::CONTAINER_HIGH(), 0.4 + 0.6 * shuffle_hv))
                            .on_hover(self.hoverable("kao-shuffle", cx))
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                this.kaomoji.shift += 1;
                                this.kaomoji.changed_at = Some(std::time::Instant::now());
                                cx.notify();
                            }))
                            // the arrow nudges round on every shuffle
                            .child(icon(
                                ic::RESTART,
                                12.0 + 1.5 * (spin - spin.round()).abs() * 2.0,
                                theme::c(theme::ON_SURFACE_VAR()),
                            )),
                    ),
            )
            .child(
                rise(div(), self.spawn(8.0))
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(div().w_full().relative().top(px(bob)).child(kao_swap(
                        kao_frame(prev, MOOD_PERIOD, MOOD_PERIOD),
                        kao_frame(idx, frame_local, MOOD_PERIOD),
                        swap_t,
                        28.0,
                        44.0,
                        theme::ON_SURFACE(),
                        true,
                    )))
                    .child(
                        div()
                            .w_full()
                            .opacity(ease_in_out(swap_t))
                            .flex()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(theme::c(theme::TERTIARY()))
                            .child(meaning),
                    ),
            )
            .child(
                // time until the next one
                rise(div(), self.spawn(9.0))
                    .h(px(3.))
                    .w_full()
                    .flex_none()
                    .rounded(px(theme::rad(2.)))
                    .bg(theme::ca(theme::OUTLINE(), 0.35))
                    .child(div().h_full().w(relative(progress)).rounded(px(theme::rad(2.))).bg(linear_gradient(
                        90.,
                        linear_color_stop(theme::c(theme::PRIMARY()), 0.0),
                        linear_color_stop(theme::c(theme::TERTIARY()), 1.0),
                    ))),
            )
    }
}
