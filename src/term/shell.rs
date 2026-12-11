use crate::cell::Cell;

use super::{SelMode, SelPoint, Selection, Term, INPUT_MARK, MARKS, OUTPUT_MARK, PROMPT_MARK, WIDE_SPACER};

impl Term {
    pub(super) fn shell_mark(&mut self, rest: &[u8]) {
        let mark = match rest.first() {
            Some(b'A' | b'P' | b'N') => PROMPT_MARK,
            Some(b'B') => INPUT_MARK,
            Some(b'C') => OUTPUT_MARK,
            _ => return,
        };
        let (r, c) = (self.cursor.row, self.cursor.col);
        self.grid.row_mut(r)[c].flags |= mark;
    }
    pub(super) fn fill_keep_marks(&mut self, r: usize, from: usize, to: usize, b: Cell) {
        for cell in &mut self.grid.row_mut(r)[from..to] {
            *cell = Cell { flags: b.flags | (cell.flags & MARKS), ..b };
        }
    }
    pub(super) fn prompt_lines(&self) -> Vec<usize> {
        if self.is_alt_screen() {
            return Vec::new();
        }
        let end = self.popped + self.scrollback.len() + self.rows();
        (self.popped..end).filter(|&l| self.line_has_mark(l, PROMPT_MARK)).collect()
    }
    fn line_has_mark(&self, line: usize, mark: u16) -> bool {
        self.line_cells(line).is_some_and(|cells| cells.iter().any(|c| c.flags & mark != 0))
    }
    fn line_is_blank(&self, line: usize) -> bool {
        self.line_cells(line).is_none_or(|cells| {
            cells.iter().all(|c| (c.ch == ' ' || c.flags & WIDE_SPACER != 0) && self.cluster(c).is_none())
        })
    }
    fn scroll_line_to_top(&mut self, abs: usize) -> bool {
        let sb = self.scrollback.len();
        let target = (self.popped + sb).saturating_sub(abs).min(sb);
        let changed = target != self.display_offset;
        self.display_offset = target;
        changed
    }
    pub fn jump_to_prompt(&mut self, up: bool) -> bool {
        let top = self.abs_line(0);
        let prompts = self.prompt_lines();
        let target =
            if up { prompts.iter().rev().find(|&&l| l < top) } else { prompts.iter().find(|&&l| l > top) };
        match target {
            Some(&l) => self.scroll_line_to_top(l),
            None if !up && !prompts.is_empty() => self.scroll_to_bottom(),
            None => false,
        }
    }
    pub fn command_outputs(&self) -> Vec<(usize, usize)> {
        let prompts = self.prompt_lines();
        let cursor_line = self.popped + self.scrollback.len() + self.cursor.row;
        let mut out = Vec::new();
        for (i, &p) in prompts.iter().enumerate() {
            let next = prompts.get(i + 1).copied();
            let last = next.map_or(cursor_line, |n| n.saturating_sub(1));
            let start = (p + 1..=last)
                .find(|&l| self.line_has_mark(l, OUTPUT_MARK))
                .or_else(|| (p..=last).find(|&l| self.line_has_mark(l, INPUT_MARK)).map(|l| l + 1))
                .unwrap_or(p + 1);
            let mut end = last;
            while end > start && self.line_is_blank(end) {
                end -= 1;
            }
            if start <= end && !self.line_is_blank(end) {
                out.push((start, end));
            }
        }
        out
    }
    pub fn select_command_output(&mut self) -> Option<String> {
        let outputs = self.command_outputs();
        let bottom = self.abs_line(self.rows().saturating_sub(1));
        let current = self.selection_bounds().map(|(a, b)| (a.line, b.line));
        let mut idx = outputs.iter().rposition(|&(s, _)| s <= bottom)?;
        if current == Some(outputs[idx]) {
            idx = idx.checked_sub(1)?;
        }
        let (start, end) = outputs[idx];
        self.selection = Some(Selection {
            anchor: SelPoint { line: start, col: 0 },
            head: SelPoint { line: end, col: usize::MAX },
            mode: SelMode::Line,
        });
        if start < self.abs_line(0) || start > bottom {
            self.scroll_line_to_top(start);
        }
        self.selection_text()
    }
}
