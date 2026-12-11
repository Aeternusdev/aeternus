use crate::cell::Cell;
use crate::grid::Grid;

use super::chars::is_wide;
use super::{default_tabs, Term, WIDE_SPACER, WRAPLINE};

impl Term {
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        self.selection = None;
        let old_cols = self.cols();
        if self.main_grid.is_some() {
            self.grid = self.grid.resized(cols, rows);
            if let Some(g) = &mut self.main_grid {
                *g = g.resized(cols, rows);
            }
        } else if cols != self.cols() {
            self.reflow(cols, rows);
        } else {
            let old_rows = self.rows();
            let mut shift_up = 0;
            let mut pull = 0;
            if rows < old_rows {
                if self.cursor.row >= rows {
                    shift_up = self.cursor.row + 1 - rows;
                }
            } else if rows > old_rows {
                pull = (rows - old_rows).min(self.scrollback.len());
            }
            if shift_up > 0 {
                self.push_scrollback(shift_up);
            }
            let mut g = Grid::new(cols, rows);
            for i in 0..pull {
                if let Some(line) = self.scrollback.pop_back() {
                    let n = line.len().min(cols);
                    g.row_mut(pull - 1 - i)[..n].copy_from_slice(&line[..n]);
                }
            }
            for r in shift_up..old_rows {
                let nr = r - shift_up + pull;
                if nr >= rows {
                    break;
                }
                g.row_mut(nr).copy_from_slice(self.grid.row(r));
            }
            self.grid = g;
            self.cursor.row = (self.cursor.row + pull).saturating_sub(shift_up);
            self.display_offset = self.display_offset.min(self.scrollback.len());
        }
        fix_wide_pairs(&mut self.grid);
        if let Some(g) = &mut self.main_grid {
            fix_wide_pairs(g);
        }
        if cols != old_cols {
            let defaults = default_tabs(cols);
            self.tabs.resize(cols, false);
            let from = old_cols.min(cols);
            self.tabs[from..cols].copy_from_slice(&defaults[from..cols]);
        }
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.move_to(self.cursor.row, self.cursor.col);
        let limit = self.screen_base() + rows as isize;
        self.graphics.prune_below(limit);
        if let Some(g) = &mut self.saved_graphics {
            g.prune_below(limit);
        }
    }
    fn reflow(&mut self, cols: usize, rows: usize) {
        let old_sb_len = self.scrollback.len();
        let old_rows = self.rows();
        let cursor_phys_index = old_sb_len + self.cursor.row;
        let cursor_col = self.cursor.col;

        let mut physical: Vec<(Vec<Cell>, bool)> = Vec::with_capacity(old_sb_len + old_rows);
        for line in self.scrollback.drain(..) {
            let wrapped = line.last().is_some_and(|c| c.flags & WRAPLINE != 0);
            physical.push((line, wrapped));
        }
        let last_used = (0..old_rows)
            .rev()
            .find(|&r| self.grid.row(r).iter().any(|c| *c != Cell::BLANK))
            .unwrap_or(0)
            .max(self.cursor.row);
        for r in 0..=last_used {
            let row = self.grid.row(r);
            let wrapped = row[row.len() - 1].flags & WRAPLINE != 0;
            let len = if wrapped {
                row.len()
            } else {
                row.iter().rposition(|c| *c != Cell::BLANK).map_or(0, |p| p + 1)
            };
            physical.push((row[..len].to_vec(), wrapped));
        }

        let phys_len = physical.len();
        let mut anchors: Vec<(usize, usize, usize)> = (self.graphics.placements.iter().enumerate())
            .filter_map(|(k, p)| {
                let i = p.line - self.popped as isize;
                (i >= 0).then_some((i as usize, p.col, k))
            })
            .collect();
        anchors.sort_unstable();
        let mut next_anchor = 0;
        let mut open_anchors: Vec<(usize, usize)> = Vec::new();
        let mut moved: Vec<(usize, usize, usize)> = Vec::new();
        let mut new_rows: Vec<Vec<Cell>> = Vec::new();
        let mut new_cursor = (0usize, 0usize);
        let mut logical: Vec<Cell> = Vec::new();
        let mut cursor_offset: Option<usize> = None;

        for (i, (line, wrapped)) in physical.into_iter().enumerate() {
            if i == cursor_phys_index {
                cursor_offset = Some(logical.len() + cursor_col);
            }
            while let Some(&(ai, col, k)) = anchors.get(next_anchor).filter(|a| a.0 == i) {
                debug_assert_eq!(ai, i);
                open_anchors.push((k, logical.len() + col));
                next_anchor += 1;
            }
            logical.extend(line.into_iter().map(|mut c| {
                c.flags &= !WRAPLINE;
                c
            }));
            if !wrapped {
                let base = new_rows.len();
                let chunks = wrap_logical_line(std::mem::take(&mut logical), cols);
                if let Some(off) = cursor_offset.take() {
                    new_cursor = (base + off / cols, off % cols);
                }
                place_anchors(&mut open_anchors, &mut moved, base, chunks.len(), cols);
                new_rows.extend(chunks);
            }
        }
        if !logical.is_empty() || new_rows.is_empty() {
            let base = new_rows.len();
            let chunks = wrap_logical_line(logical, cols);
            if let Some(off) = cursor_offset {
                new_cursor = (base + off / cols, off % cols);
            }
            place_anchors(&mut open_anchors, &mut moved, base, chunks.len(), cols);
            new_rows.extend(chunks);
        }
        let total_rows = new_rows.len();
        for &(i, col, k) in &anchors[next_anchor..] {
            moved.push((k, total_rows + (i - phys_len), col.min(cols - 1)));
        }
        let popped = self.popped as isize;
        for (k, row, col) in moved {
            let p = &mut self.graphics.placements[k];
            p.line = popped + row as isize;
            p.col = col;
        }

        let total = new_rows.len();
        let grid_start = total.saturating_sub(rows);
        let mut g = Grid::new(cols, rows);
        for (i, row) in new_rows[grid_start..].iter().enumerate() {
            g.row_mut(i).copy_from_slice(row);
        }
        self.grid = g;

        for mut line in new_rows.drain(..grid_start) {
            let n = line.iter().rposition(|c| *c != Cell::BLANK).map_or(0, |p| p + 1);
            line.truncate(n);
            self.scrollback.push_back(line);
        }
        self.trim_scrollback();

        let cur_row = new_cursor.0.max(grid_start) - grid_start;
        self.cursor.row = cur_row.min(rows - 1);
        self.cursor.col = new_cursor.1.min(cols - 1);
        self.display_offset = 0;
    }
}
fn place_anchors(
    open: &mut Vec<(usize, usize)>,
    moved: &mut Vec<(usize, usize, usize)>,
    base: usize,
    chunks: usize,
    cols: usize,
) {
    for (k, off) in open.drain(..) {
        let row = (off / cols).min(chunks.saturating_sub(1));
        moved.push((k, base + row, (off - row * cols).min(cols - 1)));
    }
}
fn wrap_logical_line(line: Vec<Cell>, cols: usize) -> Vec<Vec<Cell>> {
    let len = line.len();
    if len == 0 {
        return vec![vec![Cell::BLANK; cols]];
    }
    let mut out = Vec::with_capacity(len.div_ceil(cols).max(1));
    let mut i = 0;
    while i < len {
        let end = (i + cols).min(len);
        let mut row = line[i..end].to_vec();
        if row.len() < cols {
            row.resize(cols, Cell::BLANK);
        } else if end < len {
            row[cols - 1].flags |= WRAPLINE;
        }
        out.push(row);
        i = end;
    }
    out
}
fn fix_wide_pairs(g: &mut Grid) {
    let cols = g.cols();
    for r in 0..g.rows() {
        let row = g.row_mut(r);
        for c in 0..cols {
            if row[c].flags & WIDE_SPACER != 0 {
                if c == 0 || !is_wide(row[c - 1].ch) || row[c - 1].flags & WIDE_SPACER != 0 {
                    row[c] = Cell { flags: row[c].flags & !WIDE_SPACER, ..row[c] };
                }
            } else if is_wide(row[c].ch) && (c + 1 >= cols || row[c + 1].flags & WIDE_SPACER == 0) {
                row[c] = Cell { ch: ' ', extra: 0, ..row[c] };
            }
        }
    }
}
