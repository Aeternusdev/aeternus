use crate::cell::Cell;
use crate::grid::Grid;

use super::{Charset, Pen, SavedCursor, Term, WIDE_SPACER};

impl Term {
    pub(super) fn blank(&self) -> Cell {
        Cell { bg: self.pen.bg, ..Cell::BLANK }
    }
    pub(super) fn clear_wide_edges(&mut self, r: usize, from: usize, to: usize) {
        let b = self.blank();
        let cols = self.cols();
        let row = self.grid.row_mut(r);
        if from > 0 && from < cols && row[from].flags & WIDE_SPACER != 0 {
            row[from - 1] = b;
        }
        if to > 0 && to < cols && row[to].flags & WIDE_SPACER != 0 {
            row[to] = b;
        }
    }
    pub(super) fn move_to(&mut self, row: usize, col: usize) {
        self.cursor.row = row.min(self.rows() - 1);
        self.cursor.col = col.min(self.cols() - 1);
        self.wrap_pending = false;
    }
    pub(super) fn move_to_origin(&mut self, row: usize, col: usize) {
        if self.origin_mode {
            let r = (self.scroll_top + row).min(self.scroll_bottom);
            self.move_to(r, col);
        } else {
            self.move_to(row, col);
        }
    }
    pub(super) fn push_scrollback(&mut self, n: usize) {
        if self.max_scrollback == 0 {
            self.popped += n;
            self.graphics.prune_above(self.popped as isize);
            return;
        }
        for i in 0..n {
            let row = self.grid.row(i);
            let len = row.iter().rposition(|c| *c != Cell::BLANK).map_or(0, |p| p + 1);
            let mut line = if self.scrollback.len() >= self.max_scrollback {
                self.popped += 1;
                let mut l = self.scrollback.pop_front().unwrap_or_default();
                l.clear();
                l
            } else {
                Vec::with_capacity(len)
            };
            line.extend_from_slice(&row[..len]);
            self.scrollback.push_back(line);
        }
        if self.display_offset > 0 {
            self.display_offset = (self.display_offset + n).min(self.scrollback.len());
        }
        self.graphics.prune_above(self.popped as isize);
    }
    pub(super) fn scroll_up_region(&mut self, n: usize) {
        let (top, bottom) = (self.scroll_top, self.scroll_bottom);
        if top == 0 && bottom == self.rows() - 1 && self.main_grid.is_none() {
            self.push_scrollback(n.min(self.rows()));
        } else {
            self.shift_images(top, bottom, n.min(bottom + 1 - top) as isize);
        }
        let b = self.blank();
        self.grid.scroll_up(top, bottom, n, b);
    }
    pub(super) fn linefeed(&mut self) {
        self.wrap_pending = false;
        if self.cursor.row == self.scroll_bottom {
            self.scroll_up_region(1);
        } else if self.cursor.row + 1 < self.rows() {
            self.cursor.row += 1;
        }
    }
    pub(super) fn reverse_index(&mut self) {
        self.wrap_pending = false;
        if self.cursor.row == self.scroll_top {
            let b = self.blank();
            self.grid.scroll_down(self.scroll_top, self.scroll_bottom, 1, b);
            self.shift_images(self.scroll_top, self.scroll_bottom, -1);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
        }
    }
    pub(super) fn save_cursor(&mut self) {
        self.saved = Some(SavedCursor {
            cursor: self.cursor,
            pen: self.pen,
            charsets: self.charsets,
            gl: self.gl,
            origin: self.origin_mode,
            autowrap: self.autowrap,
        });
    }
    pub(super) fn restore_cursor(&mut self) {
        match self.saved {
            Some(s) => {
                self.pen = s.pen;
                self.charsets = s.charsets;
                self.gl = s.gl;
                self.origin_mode = s.origin;
                self.autowrap = s.autowrap;
                self.move_to(s.cursor.row, s.cursor.col);
            }
            None => {
                self.pen = Pen::DEFAULT;
                self.charsets = [Charset::Ascii; 2];
                self.gl = 0;
                self.origin_mode = false;
                self.move_to(0, 0);
            }
        }
    }
    pub fn reset(&mut self) {
        let (c, r) = (self.cols(), self.rows());
        let title = std::mem::take(&mut self.title);
        let cwd = self.cwd.take();
        let replies = std::mem::take(&mut self.replies);
        let notifications = std::mem::take(&mut self.notifications);
        let (fg, bg) = (self.default_fg, self.default_bg);
        let (shape, blink) = (self.default_cursor_shape, self.default_cursor_blink);
        let max_sb = self.max_scrollback;
        let osc52 = self.osc52;
        let cell_px = self.cell_px;
        let image_quota = self.image_quota;
        let images = self.images;
        let palette_ansi = std::mem::replace(&mut self.palette_ansi, Box::new([[0; 3]; 256]));
        *self = Term::new(c, r);
        self.osc52 = osc52;
        self.title = title;
        self.cwd = cwd;
        self.replies = replies;
        self.notifications = notifications;
        self.default_fg = fg;
        self.default_bg = bg;
        self.default_cursor_shape = shape;
        self.default_cursor_blink = blink;
        self.cursor_shape = shape;
        self.cursor_blink = blink;
        self.max_scrollback = max_sb;
        self.cell_px = cell_px;
        self.image_quota = image_quota;
        self.images = images;
        self.palette_ansi = palette_ansi;
    }
    pub(super) fn erase_display(&mut self, mode: u16) {
        let b = self.blank();
        let (r, c) = (self.cursor.row, self.cursor.col);
        let (cols, rows) = (self.cols(), self.rows());
        match mode {
            0 => {
                self.erase_sixels(r, r, c, cols - 1);
                self.erase_sixels(r + 1, rows, 0, cols - 1);
                self.clear_wide_edges(r, c, cols);
                self.fill_keep_marks(r, c, cols, b);
                for i in (r + 1)..rows {
                    self.grid.fill(i, 0, cols, b);
                }
            }
            1 => {
                if r > 0 {
                    self.erase_sixels(0, r - 1, 0, cols - 1);
                }
                self.erase_sixels(r, r, 0, c);
                for i in 0..r {
                    self.grid.fill(i, 0, cols, b);
                }
                self.clear_wide_edges(r, 0, (c + 1).min(cols));
                self.fill_keep_marks(r, 0, (c + 1).min(cols), b);
            }
            2 => {
                for i in 0..rows {
                    self.grid.fill(i, 0, cols, b);
                }
                let base = self.screen_base();
                self.graphics.remove_placements(|p| p.bottom() > base, false);
            }
            3 => {
                self.graphics.clear();
                self.popped += self.scrollback.len();
                self.scrollback.clear();
                self.display_offset = 0;
                self.selection = None;
            }
            _ => {}
        }
    }
    pub(super) fn erase_line(&mut self, mode: u16) {
        let b = self.blank();
        let (r, c, cols) = (self.cursor.row, self.cursor.col, self.cols());
        match mode {
            0 => self.erase_sixels(r, r, c, cols - 1),
            1 => self.erase_sixels(r, r, 0, c),
            2 => self.erase_sixels(r, r, 0, cols - 1),
            _ => {}
        }
        match mode {
            0 => {
                self.clear_wide_edges(r, c, cols);
                self.fill_keep_marks(r, c, cols, b);
            }
            1 => {
                self.clear_wide_edges(r, 0, (c + 1).min(cols));
                self.fill_keep_marks(r, 0, (c + 1).min(cols), b);
            }
            2 => self.fill_keep_marks(r, 0, cols, b),
            _ => {}
        }
    }
    pub(super) fn insert_lines(&mut self, n: usize) {
        let r = self.cursor.row;
        if r >= self.scroll_top && r <= self.scroll_bottom {
            self.erase_sixels(r, self.scroll_bottom, 0, self.cols() - 1);
            let b = self.blank();
            self.grid.scroll_down(r, self.scroll_bottom, n, b);
            let n = n.min(self.scroll_bottom + 1 - r);
            self.shift_images(r, self.scroll_bottom, -(n as isize));
            self.cursor.col = 0;
            self.wrap_pending = false;
        }
    }
    pub(super) fn delete_lines(&mut self, n: usize) {
        let r = self.cursor.row;
        if r >= self.scroll_top && r <= self.scroll_bottom {
            self.erase_sixels(r, self.scroll_bottom, 0, self.cols() - 1);
            let b = self.blank();
            self.grid.scroll_up(r, self.scroll_bottom, n, b);
            let n = n.min(self.scroll_bottom + 1 - r);
            self.shift_images(r, self.scroll_bottom, n as isize);
            self.cursor.col = 0;
            self.wrap_pending = false;
        }
    }
    pub(super) fn insert_chars(&mut self, n: usize) {
        let b = self.blank();
        let (r, c, cols) = (self.cursor.row, self.cursor.col, self.cols());
        self.erase_sixels(r, r, c, cols - 1);
        let n = n.min(cols - c);
        let row = self.grid.row_mut(r);
        if c > 0 && row[c].flags & WIDE_SPACER != 0 {
            row[c - 1] = b;
            row[c] = b;
        }
        let k = cols - n;
        if k > c && k < cols && row[k].flags & WIDE_SPACER != 0 {
            row[k - 1] = b;
        }
        row.copy_within(c..cols - n, c + n);
        row[c..c + n].fill(b);
        self.wrap_pending = false;
    }
    pub(super) fn delete_chars(&mut self, n: usize) {
        let b = self.blank();
        let (r, c, cols) = (self.cursor.row, self.cursor.col, self.cols());
        self.erase_sixels(r, r, c, cols - 1);
        let n = n.min(cols - c);
        self.clear_wide_edges(r, c, c + n);
        let row = self.grid.row_mut(r);
        row.copy_within(c + n..cols, c);
        row[cols - n..].fill(b);
        self.wrap_pending = false;
    }
    pub(super) fn erase_chars(&mut self, n: usize) {
        let b = self.blank();
        let (r, c, cols) = (self.cursor.row, self.cursor.col, self.cols());
        let end = (c + n).min(cols);
        self.erase_sixels(r, r, c, end - 1);
        self.clear_wide_edges(r, c, end);
        self.grid.fill(r, c, end, b);
    }
    pub(super) fn screen_alignment(&mut self) {
        let e = Cell { ch: 'E', ..Cell::BLANK };
        self.erase_sixels(0, self.rows() - 1, 0, self.cols() - 1);
        for r in 0..self.rows() {
            self.grid.row_mut(r).fill(e);
        }
        self.scroll_top = 0;
        self.scroll_bottom = self.rows() - 1;
        self.origin_mode = false;
        self.move_to(0, 0);
    }
    pub(super) fn tab_forward(&mut self, n: usize) {
        let cols = self.cols();
        let mut col = self.cursor.col;
        for _ in 0..n {
            let next = (col + 1..cols).find(|&c| self.tabs.get(c).copied().unwrap_or(false));
            col = next.unwrap_or(cols - 1);
            if col == cols - 1 {
                break;
            }
        }
        self.cursor.col = col;
        self.wrap_pending = false;
    }
    pub(super) fn tab_backward(&mut self, n: usize) {
        let mut col = self.cursor.col;
        for _ in 0..n {
            if col == 0 {
                break;
            }
            col = (0..col).rev().find(|&c| self.tabs.get(c).copied().unwrap_or(false)).unwrap_or(0);
        }
        self.cursor.col = col;
        self.wrap_pending = false;
    }
    pub(super) fn set_alt_screen(&mut self, on: bool, save: bool) {
        if on == self.main_grid.is_some() {
            return;
        }
        self.selection = None;
        let kb = (self.kb_flags, std::mem::take(&mut self.kb_stack));
        let (flags, stack) = std::mem::replace(&mut self.alt_kb, kb);
        self.kb_flags = flags;
        self.kb_stack = stack;
        if on {
            self.display_offset = 0;
            if save {
                self.save_cursor();
            }
            std::mem::swap(&mut self.saved, &mut self.other_saved);
            let blank = Grid::new(self.cols(), self.rows());
            self.main_grid = Some(std::mem::replace(&mut self.grid, blank));
            self.saved_graphics = Some(std::mem::take(&mut self.graphics));
        } else {
            if let Some(g) = self.main_grid.take() {
                self.grid = g;
            }
            self.graphics = self.saved_graphics.take().unwrap_or_default();
            std::mem::swap(&mut self.saved, &mut self.other_saved);
            if save {
                self.restore_cursor();
            }
        }
    }
}
