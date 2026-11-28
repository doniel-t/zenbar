//! A single-line text field: caret, selection, mouse, clipboard and IME.
//!
//! Typed text arrives through the platform input handler (`WM_CHAR` / IME
//! composition), not from key-down events, so dead keys (`^`, `´`) and
//! Japanese input work like in any other Windows text box. Key-downs only
//! handle editing keys; everything else (Enter, arrows up / down, Esc)
//! bubbles on to whoever hosts the field.

use crate::anim::{Clock, Spring, SpringCfg};
use crate::theme;
use gpui::*;
use std::ops::Range;
use std::time::Instant;

/// The caret glides to its new spot (fast and without overshoot), which is
/// what makes typing feel smooth rather than steppy.
const CARET_CFG: SpringCfg = SpringCfg { stiffness: 2200.0, damping: 94.0 };
/// After a keystroke the caret stays solid this long before it blinks.
const SOLID_S: f32 = 0.55;
const BLINK_S: f32 = 1.06;
const CARET_W: f32 = 2.0;

pub enum FieldEvent {
    Changed,
    /// Backspace with the caret at the very start (leaves the command mode).
    BackspaceAtStart,
}

pub struct TextField {
    pub focus: FocusHandle,
    text: String,
    placeholder: SharedString,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    selecting: bool,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// Last edit or caret move.
    touched: Instant,
    caret_x: Spring,
    scroll_x: f32,
    clock: Clock,
}

impl EventEmitter<FieldEvent> for TextField {}

impl TextField {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            text: String::new(),
            placeholder: placeholder.into(),
            selected: 0..0,
            reversed: false,
            marked: None,
            selecting: false,
            last_layout: None,
            last_bounds: None,
            touched: Instant::now(),
            caret_x: Spring::new(0.0, CARET_CFG),
            scroll_x: 0.0,
            clock: Clock::new(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_placeholder(&mut self, p: impl Into<SharedString>) {
        self.placeholder = p.into();
    }

    /// Replace the text (caret at the end) without emitting `Changed`.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_string();
        self.selected = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        self.touched = Instant::now();
        cx.notify();
    }

    /// Empty the field for a fresh open (the caret jumps, it doesn't glide).
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.set_text("", cx);
        self.caret_x.snap(0.0);
        self.scroll_x = 0.0;
    }

    fn cursor(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        self.touched = Instant::now();
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        self.touched = Instant::now();
        cx.notify();
    }

    fn replace(&mut self, range: Range<usize>, new: &str, cx: &mut Context<Self>) {
        // single-line: pasted line breaks become spaces
        let new = new.replace(['\r', '\n', '\t'], " ");
        self.text.replace_range(range.clone(), &new);
        let end = range.start + new.len();
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
        self.touched = Instant::now();
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn prev(&self, offset: usize) -> usize {
        self.text[..offset].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }

    fn next(&self, offset: usize) -> usize {
        self.text[offset..].chars().next().map(|c| offset + c.len_utf8()).unwrap_or(self.text.len())
    }

    /// Start of the word before `offset` (Ctrl + ← / Ctrl + Backspace).
    fn word_start(&self, offset: usize) -> usize {
        let before: Vec<(usize, char)> = self.text[..offset].char_indices().collect();
        let mut i = before.len();
        while i > 0 && !before[i - 1].1.is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && before[i - 1].1.is_alphanumeric() {
            i -= 1;
        }
        before.get(i).map(|(b, _)| *b).unwrap_or(offset)
    }

    /// End of the word after `offset` (Ctrl + → / Ctrl + Delete).
    fn word_end(&self, offset: usize) -> usize {
        let mut it = self.text[offset..].char_indices().peekable();
        while it.next_if(|(_, c)| !c.is_alphanumeric()).is_some() {}
        while it.next_if(|(_, c)| c.is_alphanumeric()).is_some() {}
        it.peek().map(|(i, _)| offset + i).unwrap_or(self.text.len())
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let m = ev.keystroke.modifiers;
        let (ctrl, shift) = (m.control, m.shift);
        let cur = self.cursor();
        let empty = self.selected.is_empty();
        match ev.keystroke.key.as_str() {
            "backspace" => {
                if empty && cur == 0 {
                    cx.emit(FieldEvent::BackspaceAtStart);
                } else {
                    let range = if empty {
                        (if ctrl { self.word_start(cur) } else { self.prev(cur) })..cur
                    } else {
                        self.selected.clone()
                    };
                    self.replace(range, "", cx);
                }
            }
            "delete" => {
                let range = if empty {
                    cur..(if ctrl { self.word_end(cur) } else { self.next(cur) })
                } else {
                    self.selected.clone()
                };
                if !range.is_empty() {
                    self.replace(range, "", cx);
                }
            }
            "left" => {
                let to = if ctrl { self.word_start(cur) } else { self.prev(cur) };
                match (shift, empty) {
                    (true, _) => self.select_to(to, cx),
                    (false, false) if !ctrl => self.move_to(self.selected.start, cx),
                    _ => self.move_to(to, cx),
                }
            }
            "right" => {
                let to = if ctrl { self.word_end(cur) } else { self.next(cur) };
                match (shift, empty) {
                    (true, _) => self.select_to(to, cx),
                    (false, false) if !ctrl => self.move_to(self.selected.end, cx),
                    _ => self.move_to(to, cx),
                }
            }
            "home" if shift => self.select_to(0, cx),
            "home" => self.move_to(0, cx),
            "end" if shift => self.select_to(self.text.len(), cx),
            "end" => self.move_to(self.text.len(), cx),
            "a" if ctrl => {
                self.selected = 0..self.text.len();
                self.reversed = false;
                cx.notify();
            }
            "c" | "x" if ctrl && !empty => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_string()));
                if ev.keystroke.key == "x" {
                    self.replace(self.selected.clone(), "", cx);
                }
            }
            "v" if ctrl => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.replace(self.selected.clone(), &t, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn index_at(&self, pos: Point<Pixels>) -> usize {
        let (Some(b), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref()) else {
            return 0;
        };
        if self.text.is_empty() {
            return 0;
        }
        line.closest_index_for_x(pos.x - b.left() + px(self.scroll_x))
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        if ev.click_count >= 2 {
            self.selected = 0..self.text.len();
            self.reversed = false;
            cx.notify();
            return;
        }
        self.selecting = true;
        let i = self.index_at(ev.position);
        if ev.modifiers.shift { self.select_to(i, cx) } else { self.move_to(i, cx) }
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            let i = self.index_at(ev.position);
            self.select_to(i, cx);
        }
    }

    // ---- UTF-16 offsets (what the platform input handler speaks) ----------

    fn byte_of_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        for (i, c) in self.text.char_indices() {
            if utf16 >= offset {
                return i;
            }
            utf16 += c.len_utf16();
        }
        self.text.len()
    }

    fn to_utf16(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())].chars().map(char::len_utf16).sum()
    }

    fn byte_range_of_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.byte_of_utf16(r.start)..self.byte_of_utf16(r.end)
    }

    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.to_utf16(r.start)..self.to_utf16(r.end)
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.byte_range_of_utf16(&r);
        adjusted.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected), reversed: self.reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        if text.chars().any(|c| c.is_control()) && text.chars().all(|c| c.is_control()) {
            return;
        }
        let range = r.map(|r| self.byte_range_of_utf16(&r)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.replace(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        new_selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = r.map(|r| self.byte_range_of_utf16(&r)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.text.replace_range(range.clone(), text);
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        self.selected = new_selected
            .map(|s| {
                let s = range.start + s.start..range.start + s.end;
                // the selection is in UTF-16 units of the marked text; clamp to it
                s.start.min(self.text.len())..s.end.min(self.text.len())
            })
            .unwrap_or(range.start + text.len()..range.start + text.len());
        self.reversed = false;
        self.touched = Instant::now();
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_layout.as_ref()?;
        let range = self.byte_range_of_utf16(&r);
        let x = |i| bounds.left() + line.x_for_index(i) - px(self.scroll_x);
        Some(Bounds::from_corners(point(x(range.start), bounds.top()), point(x(range.end), bounds.bottom())))
    }

    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let b = self.last_bounds?;
        let line = self.last_layout.as_ref()?;
        let i = line.index_for_x(p.x - b.left() + px(self.scroll_x))?;
        Some(self.to_utf16(i))
    }
}

impl Render for TextField {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("text-field")
            .flex_1()
            .min_w(px(0.))
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.selecting = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.selecting = false))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(FieldElement { field: cx.entity() })
    }
}

struct FieldElement {
    field: Entity<TextField>,
}

struct Prepaint {
    line: ShapedLine,
    placeholder: Option<ShapedLine>,
    selection: Option<PaintQuad>,
    caret: Option<PaintQuad>,
}

impl IntoElement for FieldElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for FieldElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let focused = self.field.read(cx).focus.is_focused(window);
        self.field.update(cx, |f, _| {
            let run = |len: usize, color: Hsla, underline: bool| TextRun {
                len,
                font: style.font(),
                color,
                background_color: None,
                underline: underline.then(|| UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false }),
                strikethrough: None,
            };
            let color = style.color;
            let runs: Vec<TextRun> = match &f.marked {
                Some(m) => [
                    run(m.start, color, false),
                    run(m.end - m.start, color, true),
                    run(f.text.len() - m.end, color, false),
                ]
                .into_iter()
                .filter(|r| r.len > 0)
                .collect(),
                None => vec![run(f.text.len(), color, false)],
            };
            let text: SharedString = f.text.clone().into();
            let line = window.text_system().shape_line(text, font_size, &runs, None);
            let placeholder = f.text.is_empty().then(|| {
                let p = f.placeholder.clone();
                window.text_system().shape_line(
                    p.clone(),
                    font_size,
                    &[run(p.len(), theme::c(theme::DIM()).into(), false)],
                    None,
                )
            });

            // caret position, and keep it in view when the text overflows
            let width = f32::from(bounds.size.width);
            let target = f32::from(line.x_for_index(f.cursor()));
            let max_scroll = (f32::from(line.width) + CARET_W - width).max(0.0);
            if target - f.scroll_x > width - CARET_W {
                f.scroll_x = target - width + CARET_W;
            } else if target < f.scroll_x {
                f.scroll_x = target;
            }
            f.scroll_x = f.scroll_x.clamp(0.0, max_scroll);
            f.caret_x.set(target);
            let dt = f.clock.tick();
            f.caret_x.step(dt);

            let since = f.touched.elapsed().as_secs_f32();
            let alpha = if since < SOLID_S {
                1.0
            } else {
                // soft blink: mostly on / off, with eased edges
                let t = (since - SOLID_S) / BLINK_S;
                ((t * std::f32::consts::TAU).cos() * 1.8 + 0.5).clamp(0.0, 1.0)
            };
            if focused {
                window.request_animation_frame();
            }
            let h = bounds.size.height;
            let x0 = bounds.left() - px(f.scroll_x);
            let caret = (focused && f.selected.is_empty()).then(|| {
                fill(
                    Bounds::new(point(x0 + px(f.caret_x.value), bounds.top() + h * 0.1), size(px(CARET_W), h * 0.8)),
                    theme::ca(theme::PRIMARY(), alpha),
                )
            });
            let selection = (!f.selected.is_empty()).then(|| {
                fill(
                    Bounds::from_corners(
                        point(x0 + line.x_for_index(f.selected.start), bounds.top()),
                        point(x0 + line.x_for_index(f.selected.end), bounds.bottom()),
                    ),
                    theme::ca(theme::PRIMARY(), 0.28),
                )
            });
            Prepaint { line, placeholder, selection, caret }
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        p: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.field.clone()), cx);
        let scroll = px(self.field.read(cx).scroll_x);
        let line_height = window.line_height();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(sel) = p.selection.take() {
                window.paint_quad(sel);
            }
            if let Some(ph) = &p.placeholder {
                let _ = ph.paint(bounds.origin, line_height, window, cx);
            }
            let _ = p.line.paint(point(bounds.left() - scroll, bounds.top()), line_height, window, cx);
            if let Some(caret) = p.caret.take() {
                window.paint_quad(caret);
            }
        });
        let line = p.line.clone();
        self.field.update(cx, |f, _| {
            f.last_layout = Some(line);
            f.last_bounds = Some(bounds);
        });
    }
}
