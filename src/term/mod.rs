use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use serde::Deserialize;
use winit::window::CursorIcon;

use crate::cell::{Cell, Color};
use crate::colors::{DEFAULT_BG, DEFAULT_FG};
use crate::config::Config;
use crate::graphics::{Graphics, Image, Placement, QUOTA};
use crate::grid::Grid;

mod chars;
mod kitty;
mod modes;
mod osc;
mod perform;
mod reflow;
mod reports;
mod screen;
mod search;
mod selection;
mod sgr;
mod shell;
mod sixel;

const SCROLLBACK_LINES: usize = 10_000;
pub const SYNC_TIMEOUT: Duration = Duration::from_millis(150);
const OSC52_MAX_BYTES: usize = 1 << 20;
const MAX_INTERNED: usize = 1 << 16;
const MAX_LINK_LEN: usize = 2048;
const KB_STACK_MAX: usize = 16;
pub const KB_SUPPORTED: u8 = 0b1;
pub const WRAPLINE: u16 = 1 << 8;
pub const WIDE_SPACER: u16 = 1 << 9;
pub const PROMPT_MARK: u16 = 1 << 13;
pub const INPUT_MARK: u16 = 1 << 14;
pub const OUTPUT_MARK: u16 = 1 << 15;
const MARKS: u16 = PROMPT_MARK | INPUT_MARK | OUTPUT_MARK;
const NOTIFY_QUEUE_MAX: usize = 16;
const NOTIFY_TITLE_MAX: usize = 256;
const NOTIFY_BODY_MAX: usize = 4096;
const POINTER_STACK_MAX: usize = 16;
const ZWJ: char = '\u{200D}';
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseMode {
    Off,
    Click,
    Drag,
    Motion,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelMode {
    Simple,
    Word,
    Line,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SelPoint {
    pub line: usize,
    pub col: usize,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SearchMatch {
    pub start: SelPoint,
    pub end: SelPoint,
}
#[derive(Clone, Copy, Debug)]
struct Selection {
    anchor: SelPoint,
    head: SelPoint,
    mode: SelMode,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Charset {
    Ascii,
    DecGraphics,
    Uk,
}
#[derive(Clone, Copy)]
struct Pen {
    fg: Color,
    bg: Color,
    flags: u16,
    extra: u16,
}
impl Pen {
    const DEFAULT: Pen = Pen { fg: Color::Default, bg: Color::Default, flags: 0, extra: 0 };
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Cursor {
    pub row: usize,
    pub col: usize,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Urgency {
    Low,
    Normal,
    Critical,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Notification {
    pub title: String,
    pub body: String,
    pub urgency: Urgency,
    pub only_unfocused: bool,
}
impl Notification {
    fn new() -> Self {
        Self { title: String::new(), body: String::new(), urgency: Urgency::Normal, only_unfocused: false }
    }
}
#[derive(Clone, Copy)]
struct SavedCursor {
    cursor: Cursor,
    pen: Pen,
    charsets: [Charset; 2],
    gl: usize,
    origin: bool,
    autowrap: bool,
}
#[derive(Default)]
struct Extras {
    items: Vec<(u32, u32, u32)>,
    ids: HashMap<(u32, u32, u32), u16>,
}
impl Extras {
    fn id(&mut self, cluster: u32, link: u32, underline: u32) -> u16 {
        let key = (cluster, link, underline);
        if key == (0, 0, 0) {
            return 0;
        }
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        if self.items.len() >= u16::MAX as usize {
            return 0;
        }
        self.items.push(key);
        let id = self.items.len() as u16;
        self.ids.insert(key, id);
        id
    }
    fn get(&self, id: u16) -> (u32, u32, u32) {
        if id == 0 {
            return (0, 0, 0);
        }
        self.items.get(id as usize - 1).copied().unwrap_or((0, 0, 0))
    }
}
fn encode_color(c: Color) -> u32 {
    match c {
        Color::Default => 0,
        Color::Indexed(i) => 1 << 24 | i as u32,
        Color::Rgb(r, g, b) => 2 << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32,
    }
}
fn decode_color(v: u32) -> Color {
    match v >> 24 {
        1 => Color::Indexed(v as u8),
        2 => Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8),
        _ => Color::Default,
    }
}
#[derive(Default)]
struct Interner {
    items: Vec<String>,
    ids: HashMap<String, u32>,
}
impl Interner {
    fn intern(&mut self, s: &str) -> u32 {
        if let Some(&id) = self.ids.get(s) {
            return id;
        }
        if self.items.len() >= MAX_INTERNED {
            return 0;
        }
        self.items.push(s.to_string());
        let id = self.items.len() as u32;
        self.ids.insert(s.to_string(), id);
        id
    }
    fn get(&self, id: u32) -> Option<&str> {
        if id == 0 {
            return None;
        }
        self.items.get(id as usize - 1).map(String::as_str)
    }
}
pub struct Term {
    pub grid: Grid,
    pub cursor: Cursor,
    pen: Pen,
    scroll_top: usize,
    scroll_bottom: usize,
    wrap_pending: bool,
    saved: Option<SavedCursor>,
    other_saved: Option<SavedCursor>,
    main_grid: Option<Grid>,
    scrollback: VecDeque<Vec<Cell>>,
    max_scrollback: usize,
    popped: usize,
    selection: Option<Selection>,
    default_fg: [u8; 3],
    default_bg: [u8; 3],
    default_cursor_shape: CursorShape,
    default_cursor_blink: bool,
    clusters: Interner,
    links: Interner,
    extras: Extras,
    charsets: [Charset; 2],
    gl: usize,
    tabs: Vec<bool>,
    last_char: Option<char>,
    join_next: bool,
    insert_mode: bool,
    newline_mode: bool,
    origin_mode: bool,
    kb_stack: Vec<u8>,
    alt_kb: (u8, Vec<u8>),
    pub kb_flags: u8,
    pub cell_px: (u32, u32),
    pub display_offset: usize,
    pub replies: Vec<u8>,
    pub autowrap: bool,
    pub cursor_visible: bool,
    pub cursor_shape: CursorShape,
    pub cursor_blink: bool,
    pub app_cursor_keys: bool,
    pub app_keypad: bool,
    pub bracketed_paste: bool,
    pub mouse_mode: MouseMode,
    pub mouse_sgr: bool,
    pub focus_reporting: bool,
    pub alt_scroll: bool,
    pub title: String,
    pub cwd: Option<String>,
    pub bell: bool,
    pub sync_output: bool,
    pub sync_since: Option<Instant>,
    pub fg_override: Option<[u8; 3]>,
    pub bg_override: Option<[u8; 3]>,
    pub cursor_override: Option<[u8; 3]>,
    pub ansi_override: HashMap<u8, [u8; 3]>,
    palette_ansi: Box<[[u8; 3]; 256]>,
    pub clipboard_write: Option<(u8, String)>,
    pub osc52: bool,
    pub notifications: Vec<Notification>,
    notify_partial: Option<(String, Notification)>,
    pointer_stack: Vec<CursorIcon>,
    pub graphics: Graphics,
    saved_graphics: Option<Graphics>,
    kitty_pending: Option<kitty::Pending>,
    image_quota: usize,
    sixel: Option<Box<crate::sixel::Decoder>>,
    sixel_display_mode: bool,
    images: bool,
}
fn default_tabs(cols: usize) -> Vec<bool> {
    (0..cols).map(|c| c > 0 && c % 8 == 0).collect()
}
impl Term {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            grid: Grid::new(cols, rows),
            cursor: Cursor::default(),
            pen: Pen::DEFAULT,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            wrap_pending: false,
            saved: None,
            other_saved: None,
            main_grid: None,
            scrollback: VecDeque::new(),
            max_scrollback: SCROLLBACK_LINES,
            popped: 0,
            selection: None,
            default_fg: DEFAULT_FG,
            default_bg: DEFAULT_BG,
            default_cursor_shape: CursorShape::Block,
            default_cursor_blink: true,
            clusters: Interner::default(),
            links: Interner::default(),
            extras: Extras::default(),
            charsets: [Charset::Ascii; 2],
            gl: 0,
            tabs: default_tabs(cols),
            last_char: None,
            join_next: false,
            insert_mode: false,
            newline_mode: false,
            origin_mode: false,
            kb_stack: Vec::new(),
            alt_kb: (0, Vec::new()),
            kb_flags: 0,
            cell_px: (0, 0),
            display_offset: 0,
            replies: Vec::new(),
            autowrap: true,
            cursor_visible: true,
            cursor_shape: CursorShape::Block,
            cursor_blink: true,
            app_cursor_keys: false,
            app_keypad: false,
            bracketed_paste: false,
            mouse_mode: MouseMode::Off,
            mouse_sgr: false,
            focus_reporting: false,
            alt_scroll: true,
            title: String::new(),
            cwd: None,
            bell: false,
            sync_output: false,
            sync_since: None,
            fg_override: None,
            bg_override: None,
            cursor_override: None,
            ansi_override: HashMap::new(),
            palette_ansi: Box::new(crate::colors::Palette::default().ansi),
            clipboard_write: None,
            osc52: true,
            notifications: Vec::new(),
            notify_partial: None,
            pointer_stack: Vec::new(),
            graphics: Graphics::default(),
            saved_graphics: None,
            kitty_pending: None,
            image_quota: QUOTA,
            sixel: None,
            sixel_display_mode: false,
            images: true,
        }
    }
    pub fn apply_config(&mut self, cfg: &Config) {
        self.default_fg = cfg.palette.fg;
        self.default_bg = cfg.palette.bg;
        *self.palette_ansi = cfg.palette.ansi;
        self.max_scrollback = cfg.terminal.scrollback;
        self.trim_scrollback();
        self.osc52 = cfg.terminal.osc52;
        self.set_images(cfg.terminal.images);
        self.default_cursor_shape = cfg.cursor.shape;
        self.default_cursor_blink = cfg.cursor.blink;
        self.cursor_shape = cfg.cursor.shape;
        self.cursor_blink = cfg.cursor.blink;
    }
    fn trim_scrollback(&mut self) {
        while self.scrollback.len() > self.max_scrollback {
            self.scrollback.pop_front();
            self.popped += 1;
        }
        self.display_offset = self.display_offset.min(self.scrollback.len());
        self.graphics.prune_above(self.popped as isize);
    }
    fn set_images(&mut self, on: bool) {
        self.images = on;
        if !on {
            self.graphics.clear();
            if let Some(g) = &mut self.saved_graphics {
                g.clear();
            }
            self.kitty_pending = None;
            self.sixel = None;
        }
    }
    fn device_attributes(&mut self) {
        self.reply(if self.images { "\x1b[?62;4;22c" } else { "\x1b[?62;22c" });
    }
    fn screen_base(&self) -> isize {
        (self.popped + self.scrollback.len()) as isize
    }
    fn shift_images(&mut self, top: usize, bottom: usize, up: isize) {
        let base = self.screen_base();
        self.graphics.shift(base, top, bottom, up);
    }
    fn make_room(&mut self, need: usize) -> bool {
        if need > self.image_quota {
            return false;
        }
        loop {
            let used = self.graphics.bytes() + self.saved_graphics.as_ref().map_or(0, Graphics::bytes);
            if used + need <= self.image_quota {
                return true;
            }
            let freed = self
                .graphics
                .evict_one(true)
                .or_else(|| self.saved_graphics.as_mut().and_then(|g| g.evict_one(false)))
                .or_else(|| self.graphics.evict_one(false));
            if freed.is_none() {
                return false;
            }
        }
    }
    pub fn cols(&self) -> usize {
        self.grid.cols()
    }
    pub fn rows(&self) -> usize {
        self.grid.rows()
    }
    pub fn is_alt_screen(&self) -> bool {
        self.main_grid.is_some()
    }
    pub fn cluster(&self, cell: &Cell) -> Option<&str> {
        self.clusters.get(self.extras.get(cell.extra).0)
    }
    pub fn link(&self, cell: &Cell) -> Option<&str> {
        self.links.get(self.extras.get(cell.extra).1)
    }
    pub fn underline_color(&self, cell: &Cell) -> Option<Color> {
        match decode_color(self.extras.get(cell.extra).2) {
            Color::Default => None,
            c => Some(c),
        }
    }
    pub fn visible_row(&self, r: usize) -> &[Cell] {
        let sb = self.scrollback.len();
        let idx = sb.saturating_sub(self.display_offset) + r;
        if idx < sb {
            self.scrollback[idx].as_slice()
        } else {
            self.grid.row(idx - sb)
        }
    }
    pub fn scroll_display(&mut self, delta: isize) -> bool {
        if self.main_grid.is_some() {
            return false;
        }
        let max = self.scrollback.len() as isize;
        let new = (self.display_offset as isize).saturating_add(delta).clamp(0, max) as usize;
        let changed = new != self.display_offset;
        self.display_offset = new;
        changed
    }
    pub fn sync_deadline(&self) -> Option<Instant> {
        if self.sync_output {
            self.sync_since.map(|t| t + SYNC_TIMEOUT)
        } else {
            None
        }
    }
    pub fn expire_sync(&mut self, now: Instant) -> bool {
        match self.sync_deadline() {
            Some(d) if now >= d => {
                self.sync_output = false;
                self.sync_since = None;
                true
            }
            _ => false,
        }
    }
    pub fn scroll_to_bottom(&mut self) -> bool {
        let changed = self.display_offset != 0;
        self.display_offset = 0;
        changed
    }
    pub fn visible_images(&self) -> impl Iterator<Item = (isize, &Placement, &Image)> {
        let top = self.abs_line(0) as isize;
        let rows = self.rows() as isize;
        let g = &self.graphics;
        g.placements
            .iter()
            .filter(move |p| p.bottom() > top && p.line < top + rows)
            .filter_map(move |p| g.image(p.image).map(|i| (p.line - top, p, i)))
    }
    pub fn abs_line(&self, row: usize) -> usize {
        self.popped + self.scrollback.len().saturating_sub(self.display_offset) + row
    }
    pub fn dump(&self) -> String {
        let mut s = String::new();
        s.push('┌');
        s.push_str(&"─".repeat(self.cols()));
        s.push_str("┐\n");
        for r in 0..self.rows() {
            s.push('│');
            for (c, cell) in self.grid.row(r).iter().enumerate() {
                if r == self.cursor.row && c == self.cursor.col {
                    s.push('█');
                } else {
                    s.push(cell.ch);
                }
            }
            s.push_str("│\n");
        }
        s.push('└');
        s.push_str(&"─".repeat(self.cols()));
        s.push('┘');
        s
    }
    fn reply(&mut self, s: &str) {
        self.replies.extend_from_slice(s.as_bytes());
    }
}
#[cfg(test)]
#[cfg(test)]
mod size_tests {
    #[test]
    fn cell_stays_small() {
        assert_eq!(std::mem::size_of::<crate::cell::Cell>(), 16);
    }
}
