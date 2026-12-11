use super::{Charset, Term, WIDE_SPACER};

impl Term {
    fn prev_cell_pos(&self) -> Option<(usize, usize)> {
        let row = self.cursor.row;
        let mut col = if self.wrap_pending { self.cursor.col } else { self.cursor.col.checked_sub(1)? };
        if col > 0 && self.grid.row(row)[col].flags & WIDE_SPACER != 0 {
            col -= 1;
        }
        Some((row, col))
    }
    pub(super) fn attach_to_prev(&mut self, c: char) -> bool {
        let Some((r, col)) = self.prev_cell_pos() else {
            return false;
        };
        let cell = self.grid.row(r)[col];
        let (cluster, link, underline) = self.extras.get(cell.extra);
        let mut s = self.clusters.get(cluster).unwrap_or("").to_string();
        if s.chars().count() >= 16 {
            return true;
        }
        s.push(c);
        let id = self.clusters.intern(&s);
        if id != 0 {
            let extra = self.extras.id(id, link, underline);
            if extra != 0 {
                self.grid.row_mut(r)[col].extra = extra;
            }
        }
        true
    }
    pub(super) fn prev_is_wide(&self) -> bool {
        self.prev_cell_pos().is_some_and(|(r, c)| is_wide(self.grid.row(r)[c].ch))
    }
    pub(super) fn map_charset(&self, c: char) -> char {
        match self.charsets[self.gl] {
            Charset::Ascii => c,
            Charset::Uk => {
                if c == '#' {
                    '£'
                } else {
                    c
                }
            }
            Charset::DecGraphics => dec_graphics(c),
        }
    }
    pub(super) fn print_slow(&self) -> bool {
        self.charsets[self.gl] != Charset::Ascii || self.insert_mode || self.join_next
    }
}
pub(super) fn is_wide(c: char) -> bool {
    unicode_width::UnicodeWidthChar::width(c) == Some(2)
}
pub(super) fn is_emoji_modifier(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}
fn dec_graphics(c: char) -> char {
    match c {
        '`' => '◆',
        'a' => '▒',
        'b' => '␉',
        'c' => '␌',
        'd' => '␍',
        'e' => '␊',
        'f' => '°',
        'g' => '±',
        'h' => '␤',
        'i' => '␋',
        'j' => '┘',
        'k' => '┐',
        'l' => '┌',
        'm' => '└',
        'n' => '┼',
        'o' => '⎺',
        'p' => '⎻',
        'q' => '─',
        'r' => '⎼',
        's' => '⎽',
        't' => '├',
        'u' => '┤',
        'v' => '┴',
        'w' => '┬',
        'x' => '│',
        'y' => '≤',
        'z' => '≥',
        '{' => 'π',
        '|' => '≠',
        '}' => '£',
        '~' => '·',
        _ => c,
    }
}
pub(super) fn charset_for(b: u8) -> Charset {
    match b {
        b'0' => Charset::DecGraphics,
        b'A' => Charset::Uk,
        _ => Charset::Ascii,
    }
}
