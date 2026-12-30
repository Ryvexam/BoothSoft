// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Touch keyboard of the maintenance (`docs/specs/TOUCH_KEYBOARD.md`, chantier K1).
//!
//! The booth has no keyboard: as soon as a text field of the maintenance has the focus,
//! an AZERTY keyboard drawn by BoothSoft rises from the bottom of the screen and types
//! into it. A touch on a key becomes egui events (`Event::Text`, `Event::Key`) injected
//! at the start of the next frame, after giving the focus back to the field (a touch
//! outside a field takes its focus away in egui).

use super::Pal;
use crate::kiosk::ui;
use eframe::egui::{self, Align2, Color32, CornerRadius, Event, Id, Key as EKey, Modifiers, Pos2, Rect, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

/// Settings › Apparence › Écran & veille › Clavier tactile.
/// 0 automatic, 1 always (any other value), 2 never.
pub const MODE_AUTO: u8 = 0;
pub const MODE_NEVER: u8 = 2;

/// Holding ⌫ erases again after this, then at this pace.
const REPEAT_AFTER: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(60);
const ACCENTS: [&str; 12] = ["é", "è", "ê", "ë", "à", "â", "ù", "û", "î", "ï", "ô", "ç"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(&'static str),
    Shift,
    Backspace,
    Space,
    Enter,
    Left,
    Right,
    Numbers,
    Letters,
    Accents,
    Done,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shift {
    #[default]
    Off,
    Once,
    Locked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Letters,
    Numbers,
}

#[derive(Default)]
pub struct TouchKeyboard {
    page: Page,
    shift: Shift,
    accents: bool,
    last_shift_tap: Option<Instant>,
    /// Events to give the field at the start of the next frame.
    pending: Vec<Event>,
    /// The text field the keyboard types into.
    target: Option<Id>,
    /// The keyboard was touched during the last frame: keep the field's focus.
    touched: bool,
    /// A physical keyboard typed: in automatic mode the touch keyboard stays hidden.
    physical: bool,
    /// The keyboard has just appeared: bring the field into view.
    opened: bool,
    held: Option<(Key, Instant, Instant)>,
    /// « Terminé » touched: the field's focus is dropped at the end of the frame.
    done: bool,
}

impl TouchKeyboard {
    /// Start of a maintenance frame, before any field is drawn.
    pub fn begin_frame(&mut self, ctx: &egui::Context, mode: u8) {
        let typed_physically = ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Text(_) | Event::Key { pressed: true, .. })));
        if typed_physically && mode == MODE_AUTO && !self.physical {
            crate::log::info("Touch keyboard hidden: a physical keyboard is used");
            self.physical = true;
        }
        if let Some(target) = self.target {
            if self.touched || !self.pending.is_empty() {
                ctx.memory_mut(|m| m.request_focus(target));
            }
        }
        if !self.pending.is_empty() {
            let events = std::mem::take(&mut self.pending);
            ctx.input_mut(|i| i.events.extend(events));
        }
        self.touched = false;
        // The field with the focus is the target; a touch on the keyboard keeps it.
        let focused = ctx.memory(|m| m.focused());
        if let Some(id) = focused.filter(|&id| ctx.wants_keyboard_input() && self.target != Some(id)) {
            self.target = Some(id);
            self.opened = true;
            self.page = Page::Letters;
            self.accents = false;
        }
    }

    /// Height the keyboard takes at the bottom of `full` this frame (0 when hidden).
    pub fn height(&self, ctx: &egui::Context, full: Rect, mode: u8) -> f32 {
        if !self.visible(ctx, mode) { return 0.0; }
        (full.height() * 0.40).clamp(280.0, 420.0)
    }

    fn visible(&self, ctx: &egui::Context, mode: u8) -> bool {
        if mode == MODE_NEVER || (mode == MODE_AUTO && self.physical) { return false; }
        let Some(target) = self.target else { return false };
        ctx.memory(|m| m.focused()) == Some(target) || self.touched || !self.pending.is_empty()
    }

    /// Once, when the keyboard appears: the focused field's rectangle to scroll to.
    pub fn take_opened(&mut self, ctx: &egui::Context) -> Option<Rect> {
        if !std::mem::take(&mut self.opened) { return None; }
        ctx.read_response(self.target?).map(|r| r.rect)
    }

    /// Maintenance closed: next time starts afresh (and asks again for the physical keyboard).
    pub fn reset(&mut self) { *self = Self::default(); }

    /// Draws the keyboard in `rect` and records the touches.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, rect: Rect, pal: &Pal) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, pal.surface);
        painter.hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, pal.line));
        let rows = self.rows();
        let gap = 6.0;
        let inner = rect.shrink2(Vec2::new((rect.width() - 1100.0).max(24.0) / 2.0, 12.0));
        let row_h = (inner.height() - gap * (rows.len() as f32 - 1.0)) / rows.len() as f32;
        let mut pressed_now = None;
        for (r, row) in rows.iter().enumerate() {
            let units: f32 = row.iter().map(|(_, w)| w).sum();
            let unit = (inner.width() - gap * (row.len() as f32 - 1.0)) / units;
            let mut x = inner.left();
            let y = inner.top() + r as f32 * (row_h + gap);
            for (index, &(key, width)) in row.iter().enumerate() {
                let key_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(unit * width, row_h));
                x += unit * width + gap;
                let id = ui.id().with(("touch-key", r, index));
                let response = ui.interact(key_rect, id, Sense::click_and_drag());
                if response.is_pointer_button_down_on() {
                    self.touched = true;
                    if response.drag_started() || response.clicked() { pressed_now = Some(key); }
                    if key == Key::Backspace && self.held.is_none() {
                        let now = Instant::now();
                        self.held = Some((key, now, now));
                    }
                }
                if response.clicked() && pressed_now.is_none() { pressed_now = Some(key); }
                let down = ui::press(ui.ctx(), id, response.is_pointer_button_down_on());
                self.paint_key(&painter, key_rect.shrink(down * 2.0), key, pal);
            }
        }
        if let Some(key) = pressed_now {
            self.touched = true;
            // ⌫ already erased once when it went down (see `held`).
            if !(key == Key::Backspace && self.held.is_some_and(|(_, since, _)| since.elapsed() > Duration::from_millis(30))) {
                self.press(key);
            }
        }
        // Holding ⌫: one erase on touch, then repeated.
        if let Some((key, since, last)) = self.held {
            if !ui.input(|i| i.pointer.any_down()) {
                self.held = None;
            } else {
                self.touched = true;
                if since.elapsed() >= REPEAT_AFTER && last.elapsed() >= REPEAT_EVERY {
                    self.press(key);
                    self.held = Some((key, since, Instant::now()));
                }
                ui.ctx().request_repaint_after(REPEAT_EVERY);
            }
        }
        if self.touched { ui.ctx().request_repaint_after(Duration::from_millis(1)); }
    }

    fn rows(&self) -> Vec<Vec<(Key, f32)>> {
        let chars = |list: &[&'static str]| list.iter().map(|&c| (Key::Char(c), 1.0)).collect::<Vec<_>>();
        match self.page {
            Page::Letters => {
                let mut top = if self.accents { chars(&ACCENTS[..10]) } else { chars(&["a", "z", "e", "r", "t", "y", "u", "i", "o", "p"]) };
                if self.accents { top.extend(chars(&ACCENTS[10..])); }
                let mut third = vec![(Key::Shift, 1.5)];
                third.extend(chars(&["w", "x", "c", "v", "b", "n", "’"]));
                third.push((Key::Backspace, 1.5));
                vec![
                    top,
                    chars(&["q", "s", "d", "f", "g", "h", "j", "k", "l", "m"]),
                    third,
                    vec![(Key::Numbers, 1.5), (Key::Accents, 1.2), (Key::Left, 0.9), (Key::Space, 4.0), (Key::Right, 0.9), (Key::Char("-"), 1.0), (Key::Done, 1.8)],
                ]
            }
            Page::Numbers => {
                let mut third = chars(&[".", ",", "!", "?", ":", "/", "@", "&", "#", "_"]);
                third.push((Key::Backspace, 1.5));
                vec![
                    chars(&["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]),
                    chars(&["+", "=", "(", ")", "{", "}", "'", "\"", "%", "€"]),
                    third,
                    vec![(Key::Letters, 1.5), (Key::Left, 0.9), (Key::Space, 4.0), (Key::Right, 0.9), (Key::Enter, 1.2), (Key::Done, 1.8)],
                ]
            }
        }
    }

    /// What a touch on `key` types (pushed to `pending`) or changes in the keyboard.
    pub fn press(&mut self, key: Key) {
        let event = |key: EKey| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        match key {
            Key::Char(c) => {
                let text = if self.shift != Shift::Off { c.to_uppercase() } else { c.to_string() };
                self.pending.push(Event::Text(text));
                if self.shift == Shift::Once { self.shift = Shift::Off; }
                self.accents = false;
            }
            Key::Shift => {
                // Double touch: caps lock.
                let double = self.last_shift_tap.is_some_and(|t| t.elapsed() < Duration::from_millis(400));
                self.shift = match (self.shift, double) {
                    (Shift::Locked, _) => Shift::Off,
                    (_, true) => Shift::Locked,
                    (Shift::Off, false) => Shift::Once,
                    (Shift::Once, false) => Shift::Off,
                };
                self.last_shift_tap = Some(Instant::now());
            }
            Key::Backspace => self.pending.push(event(EKey::Backspace)),
            Key::Space => self.pending.push(Event::Text(" ".into())),
            Key::Enter => self.pending.push(event(EKey::Enter)),
            Key::Left => self.pending.push(event(EKey::ArrowLeft)),
            Key::Right => self.pending.push(event(EKey::ArrowRight)),
            Key::Numbers => { self.page = Page::Numbers; self.accents = false; }
            Key::Letters => self.page = Page::Letters,
            Key::Accents => self.accents = !self.accents,
            Key::Done => {
                // The field loses its focus: the keyboard goes down.
                self.pending.clear();
                self.touched = false;
                self.target = None;
                self.done = true;
            }
        }
    }

    fn paint_key(&self, painter: &egui::Painter, rect: Rect, key: Key, pal: &Pal) {
        let action = matches!(key, Key::Done);
        let active = (key == Key::Shift && self.shift != Shift::Off) || (key == Key::Accents && self.accents);
        let fill = if action || active { pal.primary } else if matches!(key, Key::Char(_) | Key::Space) { pal.bg } else { ui::shade(pal.bg, if pal.dark { 1.25 } else { 0.92 }) };
        let ink = if action || active { pal.on_primary } else { pal.ink };
        painter.rect(rect, CornerRadius::same(10), fill, Stroke::new(1.0_f32, pal.line), egui::StrokeKind::Inside);
        let c = rect.center();
        let label = |s: &str, size: f32| { painter.text(c, Align2::CENTER_CENTER, s, ui::bold(size), ink); };
        match key {
            Key::Char(s) => label(&if self.shift != Shift::Off { s.to_uppercase() } else { s.to_string() }, 24.0),
            Key::Shift => shift_glyph(painter, c, ink, self.shift == Shift::Locked),
            Key::Backspace => super::backspace_glyph(painter, c, ink),
            Key::Space => label(crate::tr!(fr: "espace", en: "space"), 17.0),
            Key::Enter => label("↵", 24.0),
            Key::Left => arrow_glyph(painter, c, ink, -1.0),
            Key::Right => arrow_glyph(painter, c, ink, 1.0),
            Key::Numbers => label("123", 18.0),
            Key::Letters => label("abc", 18.0),
            Key::Accents => label("é è", 18.0),
            Key::Done => label(crate::tr!(fr: "Terminé", en: "Done"), 18.0),
        }
    }

    /// « Terminé » was touched this frame: drop the field's focus.
    pub fn end_frame(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.done) { ctx.memory_mut(|m| m.stop_text_input()); }
    }
}

fn shift_glyph(painter: &egui::Painter, c: Pos2, color: Color32, locked: bool) {
    let stroke = Stroke::new(2.5_f32, color);
    let points = vec![
        c + Vec2::new(0.0, -13.0), c + Vec2::new(11.0, -1.0), c + Vec2::new(5.0, -1.0), c + Vec2::new(5.0, 9.0),
        c + Vec2::new(-5.0, 9.0), c + Vec2::new(-5.0, -1.0), c + Vec2::new(-11.0, -1.0),
    ];
    painter.add(egui::Shape::closed_line(points, stroke));
    if locked { painter.line_segment([c + Vec2::new(-6.0, 14.0), c + Vec2::new(6.0, 14.0)], stroke); }
}

fn arrow_glyph(painter: &egui::Painter, c: Pos2, color: Color32, direction: f32) {
    let stroke = Stroke::new(2.5_f32, color);
    painter.line_segment([c + Vec2::new(-9.0 * direction, 0.0), c + Vec2::new(9.0 * direction, 0.0)], stroke);
    painter.line_segment([c + Vec2::new(9.0 * direction, 0.0), c + Vec2::new(2.0 * direction, -7.0)], stroke);
    painter.line_segment([c + Vec2::new(9.0 * direction, 0.0), c + Vec2::new(2.0 * direction, 7.0)], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(keys: &[Key]) -> (Vec<Event>, TouchKeyboard) {
        let mut keyboard = TouchKeyboard::default();
        for &key in keys { keyboard.press(key); }
        (std::mem::take(&mut keyboard.pending), keyboard)
    }

    #[test]
    fn letters_shift_once_and_accents() {
        let (events, keyboard) = typed(&[Key::Shift, Key::Char("l"), Key::Char("e"), Key::Accents, Key::Char("a"), Key::Space, Key::Char("’")]);
        let texts: Vec<_> = events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect();
        assert_eq!(texts, ["L", "e", "a", " ", "’"]);
        assert_eq!(keyboard.shift, Shift::Off);
        assert!(!keyboard.accents, "an accent is typed once, then the letters come back");
    }

    #[test]
    fn caps_lock_on_double_touch() {
        let (events, keyboard) = typed(&[Key::Shift, Key::Shift, Key::Char("a"), Key::Char("b")]);
        assert_eq!(keyboard.shift, Shift::Locked);
        assert!(matches!(&events[1], Event::Text(t) if t == "B"));
    }

    #[test]
    fn erase_and_template_variables() {
        let (events, _) = typed(&[Key::Numbers, Key::Char("{"), Key::Letters, Key::Char("e"), Key::Backspace]);
        assert!(matches!(&events[0], Event::Text(t) if t == "{"));
        assert!(matches!(events[2], Event::Key { key: EKey::Backspace, pressed: true, .. }));
    }

    #[test]
    fn done_drops_what_was_not_given_yet() {
        let (events, keyboard) = typed(&[Key::Char("x"), Key::Done]);
        assert!(events.is_empty());
        assert!(keyboard.target.is_none());
    }
}
