use crate::cell::Cell;

use super::{SearchMatch, SelPoint, Term, WIDE_SPACER, WRAPLINE};

impl Term {
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchMatch> {
        let smart = query.chars().any(char::is_uppercase);
        let norm = |c: char| if smart { c } else { fold_case(c) };
        let needle: Vec<char> = query.chars().map(norm).collect();
        let mut out = Vec::new();
        if needle.is_empty() || limit == 0 {
            return out;
        }
        let sb = self.scrollback.len();
        let first = if self.is_alt_screen() { self.popped + sb } else { self.popped };
        let end = self.popped + sb + self.rows();
        let mut chars: Vec<char> = Vec::new();
        let mut pos: Vec<SelPoint> = Vec::new();
        let mut line = first;
        while line < end {
            chars.clear();
            pos.clear();
            loop {
                let cells = self.line_cells(line).unwrap_or(&[]);
                for (col, c) in cells.iter().enumerate() {
                    if c.flags & WIDE_SPACER != 0 {
                        continue;
                    }
                    let p = SelPoint { line, col };
                    chars.push(norm(c.ch));
                    pos.push(p);
                    if let Some(extra) = self.cluster(c) {
                        for e in extra.chars() {
                            chars.push(norm(e));
                            pos.push(p);
                        }
                    }
                }
                line += 1;
                let wrapped = cells.last().is_some_and(|c| c.flags & WRAPLINE != 0);
                if !wrapped || line >= end {
                    break;
                }
            }
            let mut i = 0;
            while i + needle.len() <= chars.len() {
                if chars[i..i + needle.len()] == needle[..] {
                    out.push(SearchMatch { start: pos[i], end: pos[i + needle.len() - 1] });
                    if out.len() >= limit.saturating_mul(2) {
                        out.drain(..limit);
                    }
                    i += needle.len();
                } else {
                    i += 1;
                }
            }
        }
        if out.len() > limit {
            out.drain(..out.len() - limit);
        }
        out
    }
    pub fn scroll_to_line(&mut self, abs: usize) -> bool {
        if self.is_alt_screen() {
            return false;
        }
        let rows = self.rows();
        if abs >= self.abs_line(0) && abs <= self.abs_line(rows.saturating_sub(1)) {
            return false;
        }
        let sb = self.scrollback.len();
        let target = (self.popped + sb + rows / 2).saturating_sub(abs).min(sb);
        let changed = target != self.display_offset;
        self.display_offset = target;
        changed
    }
    pub(super) fn line_cells(&self, abs: usize) -> Option<&[Cell]> {
        let idx = abs.checked_sub(self.popped)?;
        let sb = self.scrollback.len();
        if idx < sb {
            Some(self.scrollback[idx].as_slice())
        } else if idx - sb < self.rows() {
            Some(self.grid.row(idx - sb))
        } else {
            None
        }
    }
}
fn fold_case(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}
