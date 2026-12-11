use super::{SelMode, SelPoint, Selection, Term, WIDE_SPACER, WRAPLINE};

impl Term {
    fn snap_col(&self, row: usize, col: usize) -> usize {
        if col > 0 && self.visible_row(row).get(col).is_some_and(|c| c.flags & WIDE_SPACER != 0) {
            col - 1
        } else {
            col
        }
    }
    pub fn selection_start(&mut self, row: usize, col: usize, mode: SelMode) {
        let col = self.snap_col(row, col);
        let p = SelPoint { line: self.abs_line(row), col };
        self.selection = Some(Selection { anchor: p, head: p, mode });
    }
    pub fn selection_update(&mut self, row: usize, col: usize) {
        let col = self.snap_col(row, col);
        let p = SelPoint { line: self.abs_line(row), col };
        if let Some(sel) = &mut self.selection {
            sel.head = p;
        }
    }
    pub fn selection_clear(&mut self) {
        self.selection = None;
    }
    pub fn selection_select_all(&mut self) {
        let last = SelPoint {
            line: self.abs_line(self.rows().saturating_sub(1)),
            col: self.cols().saturating_sub(1),
        };
        self.selection = Some(Selection {
            anchor: SelPoint { line: self.popped, col: 0 },
            head: last,
            mode: SelMode::Line,
        });
    }
    pub fn selection_bounds(&self) -> Option<(SelPoint, SelPoint)> {
        let sel = self.selection?;
        if sel.mode == SelMode::Simple && sel.anchor == sel.head {
            return None;
        }
        let key = |p: SelPoint| (p.line, p.col);
        let (mut a, mut b) =
            if key(sel.anchor) <= key(sel.head) { (sel.anchor, sel.head) } else { (sel.head, sel.anchor) };
        match sel.mode {
            SelMode::Simple => {}
            SelMode::Word => {
                a.col = self.word_bounds(a).0;
                b.col = self.word_bounds(b).1;
            }
            SelMode::Line => {
                a.col = 0;
                b.col = usize::MAX;
            }
        }
        Some((a, b))
    }
    fn word_bounds(&self, p: SelPoint) -> (usize, usize) {
        let Some(cells) = self.line_cells(p.line) else {
            return (p.col, p.col);
        };
        let at = |c: usize| cells.get(c).map_or(0, |x| char_kind(x.ch));
        let k = at(p.col);
        let mut s = p.col;
        while s > 0 && at(s - 1) == k {
            s -= 1;
        }
        let limit = self.cols().max(cells.len());
        let mut e = p.col;
        while e + 1 < limit && at(e + 1) == k {
            e += 1;
        }
        (s, e)
    }
    pub fn selection_text(&self) -> Option<String> {
        let (a, b) = self.selection_bounds()?;
        let mut out = String::new();
        for line in a.line..=b.line {
            let cells = self.line_cells(line).unwrap_or(&[]);
            let start = if line == a.line { a.col } else { 0 };
            let end = if line == b.line { b.col.saturating_add(1) } else { usize::MAX };
            let end = end.min(cells.len());
            let start = start.min(end);
            let wrapped = line != b.line && cells.last().is_some_and(|c| c.flags & WRAPLINE != 0);
            let mut text = String::new();
            for c in cells[start..end].iter().filter(|c| c.flags & WIDE_SPACER == 0) {
                text.push(c.ch);
                if let Some(extra) = self.cluster(c) {
                    text.push_str(extra);
                }
            }
            if !wrapped {
                let n = text.trim_end_matches(' ').len();
                text.truncate(n);
            }
            out.push_str(&text);
            if line != b.line && !wrapped {
                out.push('\n');
            }
        }
        Some(out)
    }
    pub fn link_at(&self, row: usize, col: usize) -> Option<String> {
        let cell = self.visible_row(row).get(col)?;
        self.link(cell).map(str::to_string)
    }
    pub fn url_at(&self, row: usize, col: usize) -> Option<String> {
        if let Some(l) = self.link_at(row, col) {
            return Some(l);
        }
        let mut first = row;
        while first > 0 && self.visible_row(first - 1).last().is_some_and(|c| c.flags & WRAPLINE != 0) {
            first -= 1;
        }
        let mut last = row;
        while last + 1 < self.rows() && self.visible_row(last).last().is_some_and(|c| c.flags & WRAPLINE != 0)
        {
            last += 1;
        }
        let mut chars: Vec<char> = Vec::new();
        let mut target = 0usize;
        for r in first..=last {
            for (c, cell) in self.visible_row(r).iter().enumerate() {
                if r == row && c == col {
                    target = chars.len();
                }
                if cell.flags & WIDE_SPACER != 0 {
                    continue;
                }
                chars.push(cell.ch);
            }
        }
        find_url(&chars, target)
    }
}
const URL_SCHEMES: [&str; 6] = ["https://", "http://", "file://", "ftp://", "mailto:", "ssh://"];
fn url_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '<' | '>' | '"' | '`' | '{' | '}' | '|' | '\\' | '^')
}
fn find_url(chars: &[char], target: usize) -> Option<String> {
    if target >= chars.len() || !url_char(chars[target]) {
        return None;
    }
    let mut s = target;
    while s > 0 && url_char(chars[s - 1]) {
        s -= 1;
    }
    let mut e = target + 1;
    while e < chars.len() && url_char(chars[e]) {
        e += 1;
    }
    let word: String = chars[s..e].iter().collect();
    let target_byte: usize = chars[s..target].iter().map(|c| c.len_utf8()).sum();
    let mut best: Option<(usize, usize)> = None;
    for scheme in URL_SCHEMES {
        let mut from = 0;
        while let Some(pos) = word[from..].find(scheme) {
            let start = from + pos;
            if start <= target_byte && best.is_none_or(|(b, _)| start > b) {
                best = Some((start, scheme.len()));
            }
            from = start + scheme.len();
        }
    }
    let (start, scheme_len) = best?;
    let mut url = &word[start..];
    loop {
        let trimmed = url.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'']);
        let unbalanced_paren =
            trimmed.ends_with(')') && trimmed.matches('(').count() < trimmed.matches(')').count();
        let unbalanced_bracket = trimmed.ends_with(']') && !trimmed.contains('[');
        let trimmed =
            if unbalanced_paren || unbalanced_bracket { &trimmed[..trimmed.len() - 1] } else { trimmed };
        if trimmed.len() == url.len() {
            break;
        }
        url = trimmed;
    }
    if url.len() <= scheme_len || start + url.len() <= target_byte {
        return None;
    }
    Some(url.to_string())
}
fn char_kind(c: char) -> u8 {
    if c == ' ' || c == '\0' {
        0
    } else if ",│`|:\"'()[]{}<>".contains(c) {
        1
    } else {
        2
    }
}
