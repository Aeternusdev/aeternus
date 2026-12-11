use crate::cell::{flags, Color};

use super::{decode_color, encode_color, Pen, Term};

impl Term {
    pub(super) fn sgr(&mut self, params: &[u16], subs: &[bool]) {
        if params.is_empty() {
            self.reset_pen_attrs();
            return;
        }
        let mut i = 0;
        while i < params.len() {
            let p = params[i];
            match p {
                0 => self.reset_pen_attrs(),
                1 => self.pen.flags |= flags::BOLD,
                2 => self.pen.flags |= flags::DIM,
                3 => self.pen.flags |= flags::ITALIC,
                4 => {
                    let style = if subs.get(i + 1) == Some(&true) {
                        i += 1;
                        params[i]
                    } else {
                        1
                    };
                    self.set_underline(style);
                }
                21 => self.set_underline(2),
                5 | 6 => self.pen.flags |= flags::BLINK,
                7 => self.pen.flags |= flags::INVERSE,
                8 => self.pen.flags |= flags::HIDDEN,
                9 => self.pen.flags |= flags::STRIKE,
                22 => self.pen.flags &= !(flags::BOLD | flags::DIM),
                23 => self.pen.flags &= !flags::ITALIC,
                24 => self.set_underline(0),
                25 => self.pen.flags &= !flags::BLINK,
                27 => self.pen.flags &= !flags::INVERSE,
                28 => self.pen.flags &= !flags::HIDDEN,
                29 => self.pen.flags &= !flags::STRIKE,
                30..=37 => self.pen.fg = Color::Indexed((p - 30) as u8),
                38 => {
                    if let Some(c) = extended_color(params, subs, &mut i) {
                        self.pen.fg = c;
                    }
                }
                39 => self.pen.fg = Color::Default,
                40..=47 => self.pen.bg = Color::Indexed((p - 40) as u8),
                48 => {
                    if let Some(c) = extended_color(params, subs, &mut i) {
                        self.pen.bg = c;
                    }
                }
                49 => self.pen.bg = Color::Default,
                58 => {
                    if let Some(c) = extended_color(params, subs, &mut i) {
                        self.set_underline_color(c);
                    }
                }
                59 => self.set_underline_color(Color::Default),
                90..=97 => self.pen.fg = Color::Indexed((p - 90 + 8) as u8),
                100..=107 => self.pen.bg = Color::Indexed((p - 100 + 8) as u8),
                _ => {}
            }
            i += 1;
        }
    }
    fn reset_pen_attrs(&mut self) {
        let extra = self.pen.extra;
        self.pen = Pen::DEFAULT;
        self.pen.extra = extra;
        self.set_underline_color(Color::Default);
    }
    fn set_underline(&mut self, style: u16) {
        self.pen.flags &= !(flags::UNDERLINE | flags::UNDERLINE_STYLE);
        self.pen.flags |= match style {
            0 => 0,
            2 => flags::UNDERLINE | flags::UNDERLINE_DOUBLE,
            3 => flags::UNDERLINE | flags::UNDERLINE_CURLY,
            4 => flags::UNDERLINE | flags::UNDERLINE_DOTTED,
            5 => flags::UNDERLINE | flags::UNDERLINE_DASHED,
            _ => flags::UNDERLINE,
        };
    }
    fn set_underline_color(&mut self, c: Color) {
        let (_, link, _) = self.extras.get(self.pen.extra);
        self.pen.extra = self.extras.id(0, link, encode_color(c));
    }
    pub(super) fn sgr_state(&self) -> String {
        let f = self.pen.flags;
        let mut parts = vec!["0".to_string()];
        for (flag, code) in [(flags::BOLD, "1"), (flags::DIM, "2"), (flags::ITALIC, "3")] {
            if f & flag != 0 {
                parts.push(code.into());
            }
        }
        if f & flags::UNDERLINE != 0 {
            parts.push(
                match f & flags::UNDERLINE_STYLE {
                    flags::UNDERLINE_DOUBLE => "4:2",
                    flags::UNDERLINE_CURLY => "4:3",
                    flags::UNDERLINE_DOTTED => "4:4",
                    flags::UNDERLINE_DASHED => "4:5",
                    _ => "4",
                }
                .into(),
            );
        }
        for (flag, code) in
            [(flags::BLINK, "5"), (flags::INVERSE, "7"), (flags::HIDDEN, "8"), (flags::STRIKE, "9")]
        {
            if f & flag != 0 {
                parts.push(code.into());
            }
        }
        let color = |c: Color, base: u8, bright: u8, ext: u8| match c {
            Color::Default => None,
            Color::Indexed(i) if i < 8 && base > 0 => Some(format!("{}", base + i)),
            Color::Indexed(i) if i < 16 && base > 0 => Some(format!("{}", bright + i - 8)),
            Color::Indexed(i) => Some(format!("{ext}:5:{i}")),
            Color::Rgb(r, g, b) => Some(format!("{ext}:2::{r}:{g}:{b}")),
        };
        parts.extend(color(self.pen.fg, 30, 90, 38));
        parts.extend(color(self.pen.bg, 40, 100, 48));
        parts.extend(color(decode_color(self.extras.get(self.pen.extra).2), 0, 0, 58));
        parts.join(";")
    }
}
fn extended_color(params: &[u16], subs: &[bool], i: &mut usize) -> Option<Color> {
    match *params.get(*i + 1)? {
        5 => {
            let n = *params.get(*i + 2)?;
            *i += 2;
            Some(Color::Indexed(n as u8))
        }
        2 => {
            let base = *i + 2;
            let mut run = 0usize;
            while matches!(subs.get(base + run), Some(true)) {
                run += 1;
            }
            let skip = if run >= 4 { 1 } else { 0 };
            let r = *params.get(base + skip)?;
            let g = *params.get(base + skip + 1)?;
            let b = *params.get(base + skip + 2)?;
            *i = base + skip + 2;
            Some(Color::Rgb(r as u8, g as u8, b as u8))
        }
        _ => None,
    }
}
