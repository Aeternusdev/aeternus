use crate::cell::Cell;
use crate::parser::Perform;

use super::chars::{charset_for, is_emoji_modifier};
use super::osc::{base64_decode, parse_color_spec, parse_osc7};
use super::{Charset, Pen, Term, MARKS, MAX_LINK_LEN, OSC52_MAX_BYTES, WIDE_SPACER, WRAPLINE, ZWJ};

impl Perform for Term {
    fn print(&mut self, c: char) {
        let c = self.map_charset(c);
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(1);
        let join = std::mem::take(&mut self.join_next);
        if w == 0 || (join && w == 2) || (is_emoji_modifier(c) && self.prev_is_wide()) {
            if self.attach_to_prev(c) {
                self.join_next = c == ZWJ;
            }
            return;
        }
        if self.wrap_pending {
            if self.autowrap {
                let last = self.cols() - 1;
                self.grid.row_mut(self.cursor.row)[last].flags |= WRAPLINE;
                self.cursor.col = 0;
                self.linefeed();
            }
            self.wrap_pending = false;
        }
        let cols = self.cols();
        if w == 2 && self.cursor.col + 2 > cols {
            if self.autowrap {
                let last = cols - 1;
                self.grid.row_mut(self.cursor.row)[last].flags |= WRAPLINE;
                self.cursor.col = 0;
                self.linefeed();
            } else {
                self.cursor.col = cols.saturating_sub(2);
            }
        }
        if self.insert_mode {
            self.insert_chars(w);
        }
        let col = self.cursor.col;
        self.erase_sixels(self.cursor.row, self.cursor.row, col, (col + w).min(cols) - 1);
        self.clear_wide_edges(self.cursor.row, col, (col + w).min(cols));
        let cell =
            Cell { ch: c, fg: self.pen.fg, bg: self.pen.bg, flags: self.pen.flags, extra: self.pen.extra };
        let slot = &mut self.grid.row_mut(self.cursor.row)[self.cursor.col];
        *slot = Cell { flags: cell.flags | (slot.flags & MARKS), ..cell };
        if w == 2 && self.cursor.col + 1 < cols {
            let spacer = Cell { ch: ' ', flags: self.pen.flags | WIDE_SPACER, ..cell };
            self.grid.row_mut(self.cursor.row)[self.cursor.col + 1] = spacer;
        }
        self.last_char = Some(c);
        let advance = if w == 2 { 2 } else { 1 };
        if self.cursor.col + advance < cols {
            self.cursor.col += advance;
        } else {
            self.cursor.col = cols - 1;
            self.wrap_pending = self.autowrap;
        }
    }
    fn print_ascii(&mut self, mut s: &[u8]) {
        if self.print_slow() {
            for &b in s {
                self.print(b as char);
            }
            return;
        }
        let cols = self.cols();
        while !s.is_empty() {
            if self.wrap_pending {
                if self.autowrap {
                    let last = cols - 1;
                    self.grid.row_mut(self.cursor.row)[last].flags |= WRAPLINE;
                    self.cursor.col = 0;
                    self.linefeed();
                }
                self.wrap_pending = false;
            }
            let col = self.cursor.col;
            let n = s.len().min(cols - col);
            self.erase_sixels(self.cursor.row, self.cursor.row, col, col + n - 1);
            self.clear_wide_edges(self.cursor.row, col, col + n);
            let (fg, bg, fl, extra) = (self.pen.fg, self.pen.bg, self.pen.flags, self.pen.extra);
            let row = self.grid.row_mut(self.cursor.row);
            for (cell, &b) in row[col..col + n].iter_mut().zip(&s[..n]) {
                *cell = Cell { ch: b as char, fg, bg, flags: fl | (cell.flags & MARKS), extra };
            }
            self.last_char = Some(s[n - 1] as char);
            s = &s[n..];
            if col + n < cols {
                self.cursor.col = col + n;
            } else {
                self.cursor.col = cols - 1;
                self.wrap_pending = self.autowrap;
            }
        }
    }
    fn execute(&mut self, byte: u8) {
        match byte {
            0x07 => self.bell = true,
            0x08 => {
                self.cursor.col = self.cursor.col.saturating_sub(1);
                self.wrap_pending = false;
            }
            0x09 => self.tab_forward(1),
            0x0A..=0x0C => {
                self.linefeed();
                if self.newline_mode {
                    self.cursor.col = 0;
                }
            }
            0x0D => {
                self.cursor.col = 0;
                self.wrap_pending = false;
            }
            0x0E => self.gl = 1,
            0x0F => self.gl = 0,
            _ => {}
        }
    }
    fn csi(&mut self, params: &[u16], subs: &[bool], inter: &[u8], private: Option<u8>, action: u8) {
        if !inter.is_empty() {
            match (inter, private, action) {
                ([b' '], None, b'q') => {
                    self.set_cursor_style(params.first().copied().unwrap_or(0));
                }
                ([b'$'], Some(b'?'), b'p') => {
                    self.decrqm(params.first().copied().unwrap_or(0));
                }
                ([b'$'], None, b'p') => {
                    self.decrqm_ansi(params.first().copied().unwrap_or(0));
                }
                ([b'!'], None, b'p') => {
                    let keep = (self.default_fg, self.default_bg);
                    self.pen = Pen::DEFAULT;
                    self.insert_mode = false;
                    self.origin_mode = false;
                    self.autowrap = true;
                    self.cursor_visible = true;
                    self.app_cursor_keys = false;
                    self.app_keypad = false;
                    self.scroll_top = 0;
                    self.scroll_bottom = self.rows() - 1;
                    self.charsets = [Charset::Ascii; 2];
                    self.gl = 0;
                    self.saved = None;
                    (self.default_fg, self.default_bg) = keep;
                }
                _ => {}
            }
            return;
        }
        let p = |i: usize, d: usize| -> usize {
            match params.get(i) {
                Some(&v) if v != 0 => v as usize,
                _ => d,
            }
        };
        let first = params.first().copied().unwrap_or(0);
        let (row, col) = (self.cursor.row, self.cursor.col);
        match (private, action) {
            (Some(b'?'), b'h') => self.set_modes(params, true),
            (Some(b'?'), b'l') => self.set_modes(params, false),
            (Some(b'>'), b'c') if first == 0 => self.reply("\x1b[>1;10;0c"),
            (Some(b'>'), b'q') => {
                self.reply(concat!("\x1bP>|aeternus ", env!("CARGO_PKG_VERSION"), "\x1b\\"))
            }
            (Some(pv @ (b'?' | b'>' | b'<' | b'=')), b'u') => self.kitty_keyboard(pv, params),
            (Some(b'?'), b'S') => self.xtsmgraphics(params),
            (Some(_), _) => {}
            (None, b'A') => {
                let top = if row >= self.scroll_top { self.scroll_top } else { 0 };
                self.move_to(row.saturating_sub(p(0, 1)).max(top), col);
            }
            (None, b'B') | (None, b'e') => {
                let bottom = if row <= self.scroll_bottom { self.scroll_bottom } else { self.rows() - 1 };
                self.move_to((row + p(0, 1)).min(bottom), col);
            }
            (None, b'C') | (None, b'a') => self.move_to(row, col + p(0, 1)),
            (None, b'D') => self.move_to(row, col.saturating_sub(p(0, 1))),
            (None, b'E') => {
                let bottom = if row <= self.scroll_bottom { self.scroll_bottom } else { self.rows() - 1 };
                self.move_to((row + p(0, 1)).min(bottom), 0);
            }
            (None, b'F') => {
                let top = if row >= self.scroll_top { self.scroll_top } else { 0 };
                self.move_to(row.saturating_sub(p(0, 1)).max(top), 0);
            }
            (None, b'G') | (None, b'`') => self.move_to(row, p(0, 1) - 1),
            (None, b'H') | (None, b'f') => self.move_to_origin(p(0, 1) - 1, p(1, 1) - 1),
            (None, b'd') => {
                let c = self.cursor.col;
                self.move_to_origin(p(0, 1) - 1, c);
            }
            (None, b'I') => self.tab_forward(p(0, 1)),
            (None, b'Z') => self.tab_backward(p(0, 1)),
            (None, b'g') => match first {
                0 => {
                    if let Some(t) = self.tabs.get_mut(col) {
                        *t = false;
                    }
                }
                3 => self.tabs.iter_mut().for_each(|t| *t = false),
                _ => {}
            },
            (None, b'b') => {
                if let Some(c) = self.last_char {
                    let n = p(0, 1).min(self.cols() * self.rows());
                    for _ in 0..n {
                        self.print(c);
                    }
                }
            }
            (None, b'J') => self.erase_display(first),
            (None, b'K') => self.erase_line(first),
            (None, b'L') => self.insert_lines(p(0, 1)),
            (None, b'M') => self.delete_lines(p(0, 1)),
            (None, b'@') => self.insert_chars(p(0, 1)),
            (None, b'P') => self.delete_chars(p(0, 1)),
            (None, b'X') => self.erase_chars(p(0, 1)),
            (None, b'S') => self.scroll_up_region(p(0, 1)),
            (None, b'T') => {
                let b = self.blank();
                let n = p(0, 1).min(self.scroll_bottom + 1 - self.scroll_top);
                self.grid.scroll_down(self.scroll_top, self.scroll_bottom, n, b);
                self.shift_images(self.scroll_top, self.scroll_bottom, -(n as isize));
            }
            (None, b'h') => self.set_ansi_modes(params, true),
            (None, b'l') => self.set_ansi_modes(params, false),
            (None, b'm') => self.sgr(params, subs),
            (None, b'r') => {
                let top = p(0, 1) - 1;
                let bottom = p(1, self.rows()).min(self.rows()) - 1;
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                    self.move_to_origin(0, 0);
                }
            }
            (None, b's') => self.save_cursor(),
            (None, b'u') => self.restore_cursor(),
            (None, b'c') if first == 0 => self.device_attributes(),
            (None, b'n') => match first {
                5 => self.reply("\x1b[0n"),
                6 => {
                    let r = if self.origin_mode { row.saturating_sub(self.scroll_top) } else { row };
                    let s = format!("\x1b[{};{}R", r + 1, col + 1);
                    self.reply(&s);
                }
                _ => {}
            },
            (None, b't') => match first {
                14 => {
                    let (cw, ch) = self.cell_px;
                    let s = format!("\x1b[4;{};{}t", ch as usize * self.rows(), cw as usize * self.cols());
                    self.reply(&s);
                }
                16 => {
                    let (cw, ch) = self.cell_px;
                    let s = format!("\x1b[6;{};{}t", ch, cw);
                    self.reply(&s);
                }
                18 => {
                    let s = format!("\x1b[8;{};{}t", self.rows(), self.cols());
                    self.reply(&s);
                }
                _ => {}
            },
            _ => {}
        }
    }
    fn esc(&mut self, inter: &[u8], byte: u8) {
        match inter {
            [] => match byte {
                b'7' => self.save_cursor(),
                b'8' => self.restore_cursor(),
                b'D' => self.linefeed(),
                b'E' => {
                    self.linefeed();
                    self.cursor.col = 0;
                }
                b'H' => {
                    let c = self.cursor.col;
                    if let Some(t) = self.tabs.get_mut(c) {
                        *t = true;
                    }
                }
                b'M' => self.reverse_index(),
                b'=' => self.app_keypad = true,
                b'>' => self.app_keypad = false,
                b'Z' => self.device_attributes(),
                b'c' => self.reset(),
                b'n' => self.gl = 0,
                _ => {}
            },
            [b'('] => self.charsets[0] = charset_for(byte),
            [b')'] => self.charsets[1] = charset_for(byte),
            [b'#'] if byte == b'8' => self.screen_alignment(),
            _ => {}
        }
    }
    fn dcs(&mut self, _params: &[u16], inter: &[u8], private: Option<u8>, action: u8, data: &[u8]) {
        match (private, inter, action) {
            (None, [b'+'], b'q') => self.xtgettcap(data),
            (None, [b'$'], b'q') => self.decrqss(data),
            _ => {}
        }
    }
    fn apc(&mut self, data: &[u8]) {
        if self.images {
            self.kitty_apc(data);
        }
    }
    fn dcs_hook(&mut self, params: &[u16], inter: &[u8], private: Option<u8>, action: u8) -> bool {
        if !self.images || action != b'q' || !inter.is_empty() || private.is_some() {
            return false;
        }
        self.sixel_start(params);
        true
    }
    fn dcs_put(&mut self, data: &[u8]) {
        self.sixel_put(data);
    }
    fn dcs_unhook(&mut self, complete: bool) {
        self.sixel_end(complete);
    }
    fn osc(&mut self, data: &[u8]) {
        let mut top = data.splitn(2, |&b| b == b';');
        let code = top.next().unwrap_or(&[]);
        let rest = top.next().unwrap_or(&[]);
        match code {
            b"0" | b"2" => self.title = String::from_utf8_lossy(rest).into_owned(),
            b"4" => {
                let mut it = rest.split(|&b| b == b';');
                while let (Some(idx), Some(spec)) = (it.next(), it.next()) {
                    let Ok(i) = std::str::from_utf8(idx).unwrap_or("").parse::<u8>() else {
                        continue;
                    };
                    if spec == b"?" {
                        let c = self.ansi_override.get(&i).copied().unwrap_or(self.palette_ansi[i as usize]);
                        let s = format!(
                            "\x1b]4;{};rgb:{:02x}{:02x}/{:02x}{:02x}/{:02x}{:02x}\x1b\\",
                            i, c[0], c[0], c[1], c[1], c[2], c[2]
                        );
                        self.reply(&s);
                        continue;
                    }
                    if let Some(c) = parse_color_spec(spec) {
                        self.ansi_override.insert(i, c);
                    }
                }
            }
            b"7" => {
                if let Some(path) = parse_osc7(rest) {
                    self.cwd = Some(path);
                }
            }
            b"8" => {
                let mut it = rest.splitn(2, |&b| b == b';');
                let _params = it.next();
                let uri = it.next().unwrap_or(&[]);
                let (_, _, underline) = self.extras.get(self.pen.extra);
                let link = if uri.is_empty() || uri.len() > MAX_LINK_LEN {
                    0
                } else {
                    self.links.intern(&String::from_utf8_lossy(uri))
                };
                self.pen.extra = self.extras.id(0, link, underline);
            }
            b"10" | b"11" | b"12" => {
                if rest == b"?" {
                    let c = match code {
                        b"10" => self.fg_override.unwrap_or(self.default_fg),
                        b"11" => self.bg_override.unwrap_or(self.default_bg),
                        _ => self.cursor_override.unwrap_or(self.default_fg),
                    };
                    let s = format!(
                        "\x1b]{};rgb:{:02x}{:02x}/{:02x}{:02x}/{:02x}{:02x}\x1b\\",
                        String::from_utf8_lossy(code),
                        c[0],
                        c[0],
                        c[1],
                        c[1],
                        c[2],
                        c[2]
                    );
                    self.reply(&s);
                } else if let Some(c) = parse_color_spec(rest) {
                    match code {
                        b"10" => self.fg_override = Some(c),
                        b"11" => self.bg_override = Some(c),
                        _ => self.cursor_override = Some(c),
                    }
                }
            }
            b"104" => {
                if rest.is_empty() {
                    self.ansi_override.clear();
                } else {
                    for idx in rest.split(|&b| b == b';') {
                        if let Ok(i) = std::str::from_utf8(idx).unwrap_or("").parse::<u8>() {
                            self.ansi_override.remove(&i);
                        }
                    }
                }
            }
            b"110" => self.fg_override = None,
            b"111" => self.bg_override = None,
            b"112" => self.cursor_override = None,
            b"133" => self.shell_mark(rest),
            b"9" => self.osc9(rest),
            b"99" => self.osc99(rest),
            b"777" => self.osc777(rest),
            b"22" => self.osc22(rest),
            b"52" if self.osc52 => {
                let mut it = rest.splitn(2, |&b| b == b';');
                let sel = it.next().unwrap_or(&[]);
                let payload = it.next().unwrap_or(&[]);
                if payload != b"?" && payload != b"!" {
                    if let Some(text) = base64_decode(payload)
                        .filter(|b| b.len() <= OSC52_MAX_BYTES)
                        .and_then(|b| String::from_utf8(b).ok())
                    {
                        let kind = sel.first().copied().unwrap_or(b'c');
                        self.clipboard_write = Some((kind, text));
                    }
                }
            }
            _ => {}
        }
    }
}
