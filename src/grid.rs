use crate::cell::Cell;
pub struct Grid {
    cells: Vec<Cell>,
    cols: usize,
    rows: usize,
    map: Vec<usize>,
}
impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self { cells: vec![Cell::BLANK; cols * rows], cols, rows, map: (0..rows).collect() }
    }
    pub fn cols(&self) -> usize {
        self.cols
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
    #[inline]
    fn start(&self, row: usize) -> usize {
        self.map[row] * self.cols
    }
    #[inline]
    pub fn row(&self, r: usize) -> &[Cell] {
        let s = self.start(r);
        &self.cells[s..s + self.cols]
    }
    #[inline]
    pub fn row_mut(&mut self, r: usize) -> &mut [Cell] {
        let s = self.start(r);
        &mut self.cells[s..s + self.cols]
    }
    pub fn fill(&mut self, r: usize, from: usize, to: usize, blank: Cell) {
        self.row_mut(r)[from..to].fill(blank);
    }
    pub fn scroll_up(&mut self, top: usize, bottom: usize, n: usize, blank: Cell) {
        let n = n.min(bottom - top + 1);
        if n == 0 {
            return;
        }
        self.map[top..=bottom].rotate_left(n);
        for r in (bottom + 1 - n)..=bottom {
            self.row_mut(r).fill(blank);
        }
    }
    pub fn scroll_down(&mut self, top: usize, bottom: usize, n: usize, blank: Cell) {
        let n = n.min(bottom - top + 1);
        if n == 0 {
            return;
        }
        self.map[top..=bottom].rotate_right(n);
        for r in top..(top + n) {
            self.row_mut(r).fill(blank);
        }
    }
    pub fn resized(&self, cols: usize, rows: usize) -> Grid {
        let mut g = Grid::new(cols, rows);
        let n = cols.min(self.cols);
        for r in 0..rows.min(self.rows) {
            g.row_mut(r)[..n].copy_from_slice(&self.row(r)[..n]);
        }
        g
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn mark(g: &mut Grid) {
        for r in 0..g.rows() {
            g.row_mut(r)[0].ch = char::from(b'a' + r as u8);
        }
    }
    fn col0(g: &Grid) -> String {
        (0..g.rows()).map(|r| g.row(r)[0].ch).collect()
    }
    #[test]
    fn region_scrolls_rotate_rows_and_blank_the_gap() {
        let mut g = Grid::new(3, 6);
        mark(&mut g);
        g.scroll_up(1, 4, 2, Cell::BLANK);
        assert_eq!(col0(&g), "ade  f");
        g.scroll_down(0, 5, 1, Cell::BLANK);
        assert_eq!(col0(&g), " ade  ");
        g.scroll_up(0, 5, 10, Cell::BLANK);
        assert_eq!(col0(&g), "      ");
    }
}
