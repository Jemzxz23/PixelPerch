//! A one-line text field in the island: what is typed, and the keyboard,
//! which it takes when clicked and hands back when done.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_DELETE, VK_END, VK_HOME, VK_LEFT, VK_RIGHT, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

use super::edit::Text;
use crate::clipboard::watch::{self, Payload};
use crate::config::Rgba;
use crate::layout::RectF;
use crate::ui::painter::{Painter, TextStyle};

pub const MAX_TEXT: usize = 64;
const CARET_H: f32 = 14.0;
const CTRL_A: char = '\u{1}';
const CTRL_C: char = '\u{3}';
const CTRL_V: char = '\u{16}';
const CTRL_X: char = '\u{18}';
const CTRL_Z: char = '\u{1a}';
const CTRL_BACKSPACE: char = '\u{7f}';

fn held(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0.into()) < 0 }
}

/// The keyboard while something in the island is typed into.
#[derive(Default)]
pub struct Keyboard {
    active: bool,
    /// The window that had the keyboard before, and the island's own.
    prev: Option<isize>,
    own: isize,
}

impl Keyboard {
    pub fn active(&self) -> bool {
        self.active
    }

    /// Takes the keyboard for the island's window.
    pub fn focus(&mut self, hwnd: HWND) {
        if self.has_keyboard() {
            return;
        }
        self.active = true;
        self.own = hwnd.0 as isize;
        let prev = unsafe { GetForegroundWindow() };
        if prev != hwnd {
            self.prev = Some(prev.0 as isize);
        }
        unsafe {
            let _ = SetForegroundWindow(hwnd);
        }
    }

    /// Whether what is typed comes here: the user may have clicked into
    /// another window since.
    pub fn has_keyboard(&self) -> bool {
        self.active && unsafe { GetForegroundWindow() }.0 as isize == self.own
    }

    /// Done, with the keyboard about to go elsewhere by itself.
    pub fn let_go(&mut self) {
        self.active = false;
        self.prev = None;
    }

    /// Gives the keyboard back to the window that had it, unless the user
    /// has already moved on to another.
    pub fn release(&mut self) {
        let ours = self.has_keyboard();
        self.active = false;
        if let Some(h) = self.prev.take().filter(|_| ours) {
            unsafe {
                let _ = SetForegroundWindow(HWND(h as *mut _));
            }
        }
    }

}

#[derive(Default)]
pub struct Field {
    pub text: String,
    edit: Text,
    keys: Keyboard,
}

impl Field {
    /// Being typed into, for a picture: without a window.
    #[cfg(test)]
    pub fn typed(text: &str) -> Field {
        Field { text: text.into(), edit: Text::new(text), keys: Keyboard { active: true, ..Keyboard::default() } }
    }

    pub fn active(&self) -> bool {
        self.keys.active()
    }

    pub fn focus(&mut self, hwnd: HWND) {
        self.keys.focus(hwnd);
    }

    pub fn has_keyboard(&self) -> bool {
        self.keys.has_keyboard()
    }

    pub fn let_go(&mut self) {
        self.keys.let_go();
    }

    pub fn release(&mut self) {
        self.keys.release();
    }

    fn sync_from_text(&mut self) {
        if self.edit.as_str() != self.text {
            self.edit = Text::new(&self.text);
        }
    }

    fn sync_to_text(&mut self) {
        self.text = self.edit.as_str().to_string();
    }

    pub fn type_char(&mut self, c: char) {
        self.on_char(c, HWND::default());
    }

    /// Handles typed characters and standard Ctrl shortcuts (A/C/X/V/Z/Backspace).
    /// Returns true if the text or selection changed.
    pub fn on_char(&mut self, c: char, hwnd: HWND) -> bool {
        self.sync_from_text();
        let before_text = self.edit.as_str().to_string();
        let before_sel = self.edit.selection();
        let before_caret = self.edit.caret();
        match c {
            '\u{8}' => self.edit.backspace(false),
            CTRL_BACKSPACE => self.edit.backspace(true),
            '\u{1b}' => self.edit = Text::default(),
            CTRL_A => self.edit.select_all(),
            CTRL_C => {
                if !self.edit.selection().is_empty() && !hwnd.is_invalid() {
                    let _ = watch::write(hwnd, Payload::Text(self.edit.selected()));
                }
            }
            CTRL_X => {
                if !self.edit.selection().is_empty() {
                    if !hwnd.is_invalid() {
                        let _ = watch::write(hwnd, Payload::Text(self.edit.selected()));
                    }
                    self.edit.backspace(false);
                }
            }
            CTRL_V => {
                if !hwnd.is_invalid()
                    && let Some(pasted) = watch::read_text(hwnd)
                {
                    let clean: String = pasted.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ").chars().filter(|ch| !ch.is_control()).collect();
                    let sel_chars = self.edit.selected().chars().count();
                    let cur_chars = self.edit.as_str().chars().count();
                    let room = MAX_TEXT.saturating_sub(cur_chars.saturating_sub(sel_chars));
                    let limited: String = clean.chars().take(room).collect();
                    if !limited.is_empty() {
                        self.edit.insert(&limited);
                    }
                }
            }
            CTRL_Z => {
                self.edit.undo();
            }
            c if c.is_control() => return false,
            c => {
                let sel_chars = self.edit.selected().chars().count();
                let cur_chars = self.edit.as_str().chars().count();
                if cur_chars.saturating_sub(sel_chars) < MAX_TEXT {
                    self.edit.type_char(c);
                }
            }
        }
        self.sync_to_text();
        self.edit.as_str() != before_text || self.edit.selection() != before_sel || self.edit.caret() != before_caret
    }

    /// Handles navigation and deletion keys (Left/Right/Home/End/Delete + Ctrl/Shift).
    pub fn on_key(&mut self, key: VIRTUAL_KEY) -> bool {
        self.sync_from_text();
        let (word, select) = (held(VK_CONTROL), held(VK_SHIFT));
        match key {
            VK_LEFT => self.edit.left(word, select),
            VK_RIGHT => self.edit.right(word, select),
            VK_DELETE => self.edit.delete(word),
            VK_HOME => self.edit.go_to(0, select),
            VK_END => self.edit.go_to(self.edit.as_str().len(), select),
            _ => return false,
        }
        self.sync_to_text();
        true
    }

    /// The text (or `hint` while empty and unused) in `r`, with selection and caret.
    pub fn draw(&self, p: &mut Painter, r: RectF, hint: &str, size: f32) {
        let theme = p.theme.clone();
        let hinting = self.text.is_empty() && !self.active();
        let (text, color) = if hinting { (hint, theme.subtext) } else { (self.text.as_str(), theme.text) };
        let st = TextStyle { size, color, ..TextStyle::default() };
        let tw = p.text_width(text, &st).ceil();
        let synced = self.edit.as_str() == self.text;
        let caret_pos = if synced { self.edit.caret() } else { self.text.len() };
        let caret_tw = if caret_pos == self.text.len() { tw } else { p.text_width(&self.text[..caret_pos], &st).ceil() };
        // Too long while typing: keep the caret in view.
        let over = if self.active() { (caret_tw + 3.0 - r.w).max(0.0) } else { 0.0 };
        p.push_clip(r);
        if self.active() && synced {
            let sel = self.edit.selection();
            if !sel.is_empty() {
                let sx0 = p.text_width(&self.text[..sel.start], &st);
                let sx1 = p.text_width(&self.text[..sel.end], &st);
                let highlight = RectF {
                    x: r.x - over + sx0,
                    y: r.y + (r.h - CARET_H - 4.0) / 2.0,
                    w: (sx1 - sx0).max(2.0),
                    h: CARET_H + 4.0,
                };
                p.round_rect(highlight, 3.0, Rgba(theme.accent.0, theme.accent.1, theme.accent.2, 0x55));
            }
        }
        if over > 0.0 {
            p.text(text, RectF { x: r.x - over, w: tw + 2.0, ..r }, &st);
        } else {
            p.text(text, r, &st);
        }
        p.pop_clip();
        if self.active() {
            // A drawn caret, centred in the box (a typed "|" sits low).
            let x = caret_x(r.x, r.w, caret_tw);
            let caret = RectF { x, y: r.y + (r.h - CARET_H) / 2.0, w: 1.5, h: CARET_H };
            p.round_rect(caret, 0.75, theme.text);
        }
    }
}

/// `text` after typing `c` (Backspace deletes, Esc clears; other control
/// characters are ignored). At most `MAX_TEXT` characters.
fn edited(text: &str, c: char) -> String {
    match c {
        '\u{8}' => {
            let mut s = text.to_string();
            s.pop();
            s
        }
        '\u{1b}' => String::new(),
        c if c.is_control() || text.chars().count() >= MAX_TEXT => text.to_string(),
        c => format!("{text}{c}"),
    }
}

/// Where the caret goes: just after the typed text, never past the field's end.
fn caret_x(field_x: f32, field_w: f32, text_w: f32) -> f32 {
    field_x + text_w.min(field_w - 2.0) + 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_sits_after_the_text_and_never_past_the_field() {
        assert_eq!(caret_x(100.0, 80.0, 0.0), 101.0);
        assert_eq!(caret_x(100.0, 80.0, 30.0), 131.0);
        assert_eq!(caret_x(100.0, 80.0, 500.0), 179.0);
    }

    #[test]
    fn typing_edits_the_text() {
        assert_eq!(edited("ab", 'c'), "abc");
        assert_eq!(edited("abc", '\u{8}'), "ab");
        assert_eq!(edited("", '\u{8}'), "");
        assert_eq!(edited("abc", '\u{1b}'), "");
        assert_eq!(edited("ab", '\r'), "ab");
        assert_eq!(edited("ab", 'é'), "abé");
        let long = "x".repeat(MAX_TEXT);
        assert_eq!(edited(&long, 'y'), long);
    }
}
