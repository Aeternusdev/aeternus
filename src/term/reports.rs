use crate::terminfo::{self, Cap};

use super::{CursorShape, Term};

impl Term {
    pub(super) fn xtgettcap(&mut self, data: &[u8]) {
        for hex in data.split(|&b| b == b';') {
            let cap = hex_decode(hex)
                .and_then(|n| String::from_utf8(n).ok())
                .and_then(|n| terminfo::capability(&n));
            let name = String::from_utf8_lossy(hex);
            let s = match cap {
                Some(Cap::Bool) => format!("\x1bP1+r{name}\x1b\\"),
                Some(Cap::Num(n)) => format!("\x1bP1+r{name}={}\x1b\\", hex_encode(n.to_string().as_bytes())),
                Some(Cap::Str(v)) => format!("\x1bP1+r{name}={}\x1b\\", hex_encode(&v)),
                None => "\x1bP0+r\x1b\\".to_string(),
            };
            self.reply(&s);
        }
    }
    pub(super) fn decrqss(&mut self, data: &[u8]) {
        let value = match data {
            b"m" => Some(format!("{}m", self.sgr_state())),
            b"r" => Some(format!("{};{}r", self.scroll_top + 1, self.scroll_bottom + 1)),
            b" q" => {
                let base = match self.cursor_shape {
                    CursorShape::Block => 1,
                    CursorShape::Underline => 3,
                    CursorShape::Bar => 5,
                };
                Some(format!("{} q", base + u8::from(!self.cursor_blink)))
            }
            _ => None,
        };
        let s = match value {
            Some(v) => format!("\x1bP1$r{v}\x1b\\"),
            None => "\x1bP0$r\x1b\\".to_string(),
        };
        self.reply(&s);
    }
}
pub(super) fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}
pub(super) fn hex_decode(s: &[u8]) -> Option<Vec<u8>> {
    if s.is_empty() || !s.len().is_multiple_of(2) {
        return None;
    }
    s.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
}
