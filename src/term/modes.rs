use std::time::Instant;

use super::{CursorShape, MouseMode, Term, KB_STACK_MAX, KB_SUPPORTED};

impl Term {
    fn set_mouse(&mut self, mode: MouseMode, on: bool) {
        if on {
            self.mouse_mode = mode;
        } else if self.mouse_mode == mode {
            self.mouse_mode = MouseMode::Off;
        }
    }
    pub(super) fn set_ansi_modes(&mut self, params: &[u16], on: bool) {
        for &m in params {
            match m {
                4 => self.insert_mode = on,
                20 => self.newline_mode = on,
                _ => {}
            }
        }
    }
    pub(super) fn set_modes(&mut self, params: &[u16], on: bool) {
        for &m in params {
            match m {
                1 => self.app_cursor_keys = on,
                6 => {
                    self.origin_mode = on;
                    self.move_to_origin(0, 0);
                }
                7 => self.autowrap = on,
                12 => self.cursor_blink = on,
                25 => self.cursor_visible = on,
                47 | 1047 => self.set_alt_screen(on, false),
                80 => self.sixel_display_mode = on,
                1000 => self.set_mouse(MouseMode::Click, on),
                1002 => self.set_mouse(MouseMode::Drag, on),
                1003 => self.set_mouse(MouseMode::Motion, on),
                1004 => self.focus_reporting = on,
                1006 => self.mouse_sgr = on,
                1007 => self.alt_scroll = on,
                1048 => {
                    if on {
                        self.save_cursor();
                    } else {
                        self.restore_cursor();
                    }
                }
                1049 => self.set_alt_screen(on, true),
                2004 => self.bracketed_paste = on,
                2026 => {
                    if on && !self.sync_output {
                        self.sync_since = Some(Instant::now());
                    } else if !on {
                        self.sync_since = None;
                    }
                    self.sync_output = on;
                }
                _ => {}
            }
        }
    }
    pub(super) fn decrqm(&mut self, mode: u16) {
        let state = match mode {
            1 => Some(self.app_cursor_keys),
            6 => Some(self.origin_mode),
            7 => Some(self.autowrap),
            12 => Some(self.cursor_blink),
            25 => Some(self.cursor_visible),
            47 | 1047 => Some(self.main_grid.is_some()),
            80 => Some(self.sixel_display_mode),
            1000 => Some(self.mouse_mode == MouseMode::Click),
            1002 => Some(self.mouse_mode == MouseMode::Drag),
            1003 => Some(self.mouse_mode == MouseMode::Motion),
            1004 => Some(self.focus_reporting),
            1006 => Some(self.mouse_sgr),
            1007 => Some(self.alt_scroll),
            1049 => Some(self.main_grid.is_some()),
            2004 => Some(self.bracketed_paste),
            2026 => Some(self.sync_output),
            _ => None,
        };
        let ps = match state {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        };
        self.reply(&format!("\x1b[?{};{}$y", mode, ps));
    }
    pub(super) fn decrqm_ansi(&mut self, mode: u16) {
        let ps = match mode {
            4 => {
                if self.insert_mode {
                    1
                } else {
                    2
                }
            }
            20 => {
                if self.newline_mode {
                    1
                } else {
                    2
                }
            }
            _ => 0,
        };
        self.reply(&format!("\x1b[{};{}$y", mode, ps));
    }
    pub(super) fn set_cursor_style(&mut self, n: u16) {
        let (shape, blink) = match n {
            0 => (self.default_cursor_shape, self.default_cursor_blink),
            1 => (CursorShape::Block, true),
            2 => (CursorShape::Block, false),
            3 => (CursorShape::Underline, true),
            4 => (CursorShape::Underline, false),
            5 => (CursorShape::Bar, true),
            6 => (CursorShape::Bar, false),
            _ => return,
        };
        self.cursor_shape = shape;
        self.cursor_blink = blink;
    }
    pub(super) fn kitty_keyboard(&mut self, private: u8, params: &[u16]) {
        let first = params.first().copied().unwrap_or(0);
        match private {
            b'?' => {
                let s = format!("\x1b[?{}u", self.kb_flags);
                self.reply(&s);
            }
            b'>' => {
                if self.kb_stack.len() >= KB_STACK_MAX {
                    self.kb_stack.remove(0);
                }
                self.kb_stack.push(self.kb_flags);
                self.kb_flags = (first as u8) & KB_SUPPORTED;
            }
            b'<' => {
                let n = (first as usize).max(1);
                for _ in 0..n {
                    match self.kb_stack.pop() {
                        Some(f) => self.kb_flags = f,
                        None => {
                            self.kb_flags = 0;
                            break;
                        }
                    }
                }
            }
            b'=' => {
                let f = (first as u8) & KB_SUPPORTED;
                match params.get(1).copied().unwrap_or(1) {
                    2 => self.kb_flags |= f,
                    3 => self.kb_flags &= !f,
                    _ => self.kb_flags = f,
                }
            }
            _ => {}
        }
    }
}
