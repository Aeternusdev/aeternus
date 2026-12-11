use std::time::Instant;

use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::ModifiersState;
use winit::window::CursorIcon;

use crate::input;
use crate::term::{MouseMode, SelMode};

use super::launch::open_url;
use super::{ClipKind, State, MULTI_CLICK};

impl State {
    pub(super) fn mouse_input(&mut self, st: ElementState, button: MouseButton, mods: ModifiersState) {
        let pressed = st == ElementState::Pressed;
        let (mx, my) = self.mouse_pos;
        if self.renderer.settings_open() {
            if pressed && button == MouseButton::Left {
                let outcome = self.renderer.settings_click(mx, my);
                self.settings_outcome(outcome);
            } else if !pressed && button == MouseButton::Left && self.renderer.picker_release() {
                self.window.request_redraw();
            }
            return;
        }
        if self.renderer.menu_open().is_some() {
            if pressed && button == MouseButton::Left {
                self.menu_click(mx, my);
            }
            return;
        }
        if pressed && button == MouseButton::Left && self.renderer.hit_gear(mx, my) {
            self.open_preferences();
            self.window.request_redraw();
            return;
        }
        if pressed && self.renderer.tabs_visible() && self.tab_click(button, mx, my) {
            return;
        }
        if my <= self.renderer.top_inset() as f64 {
            if pressed && button == MouseButton::Left && my < self.renderer.toolbar_h() as f64 {
                self.menu_click(mx, my);
            }
            return;
        }
        let (row, col) = self.mouse_cell;
        let (mode, sgr) = self.with_term(|t| (t.mouse_mode, t.mouse_sgr));
        if pressed
            && button == MouseButton::Left
            && mods.control_key()
            && (mode == MouseMode::Off || mods.shift_key())
        {
            if let Some(url) = self.with_term(|t| t.url_at(row, col)) {
                open_url(&url);
                return;
            }
        }
        let reporting =
            (mode != MouseMode::Off && !mods.shift_key()) || (!pressed && self.report_button.is_some());
        if reporting {
            let code = match button {
                MouseButton::Left => 0,
                MouseButton::Middle => 1,
                MouseButton::Right => 2,
                _ => return,
            };
            self.report_button = if pressed { Some(code) } else { None };
            if let Some(b) = input::mouse_report(sgr, code, row, col, !pressed, false, mods) {
                self.write(&b);
            }
            return;
        }
        match (button, pressed) {
            (MouseButton::Left, true) => {
                let now = Instant::now();
                if now.duration_since(self.last_click) < MULTI_CLICK && self.last_click_cell == (row, col) {
                    self.click_count = self.click_count % 3 + 1;
                } else {
                    self.click_count = 1;
                }
                self.last_click = now;
                self.last_click_cell = (row, col);
                let sel_mode = match self.click_count {
                    2 => SelMode::Word,
                    3 => SelMode::Line,
                    _ => SelMode::Simple,
                };
                self.with_term(|t| t.selection_start(row, col, sel_mode));
                self.selecting = true;
                self.window.request_redraw();
            }
            (MouseButton::Left, false) => {
                self.selecting = false;
                let has = self.with_term(|t| {
                    let has = t.selection_bounds().is_some();
                    if !has {
                        t.selection_clear();
                    }
                    has
                });
                if has {
                    self.copy_selection(ClipKind::Primary);
                }
                self.window.request_redraw();
            }
            (MouseButton::Middle, true) => self.paste(ClipKind::Primary),
            _ => {}
        }
    }
    fn tab_click(&mut self, button: MouseButton, mx: f64, my: f64) -> bool {
        if let Some(id) = self.renderer.hit_tab_close(mx, my) {
            if matches!(button, MouseButton::Left | MouseButton::Middle) {
                self.close_tab(id);
                return true;
            }
            return false;
        }
        match button {
            MouseButton::Middle => {
                if let Some(id) = self.renderer.hit_tab(mx, my) {
                    self.close_tab(id);
                    return true;
                }
            }
            MouseButton::Left => {
                if self.renderer.hit_tab_prev(mx, my) {
                    if self.renderer.tab_strip_scroll(-1) {
                        self.window.request_redraw();
                    }
                    return true;
                }
                if self.renderer.hit_tab_next(mx, my) {
                    if self.renderer.tab_strip_scroll(1) {
                        self.window.request_redraw();
                    }
                    return true;
                }
                if self.renderer.hit_new_tab(mx, my) {
                    self.new_tab();
                    return true;
                }
                if let Some(id) = self.renderer.hit_tab(mx, my) {
                    self.switch_tab_by_id(id);
                    return true;
                }
            }
            _ => {}
        }
        false
    }
    pub(super) fn update_link_hover(&mut self, mods: ModifiersState) {
        if self.renderer.settings_open() || self.renderer.menu_open().is_some() {
            return;
        }
        if self.mouse_pos.1 <= self.renderer.top_inset() as f64 {
            return;
        }
        let (row, col) = self.mouse_cell;
        let over = mods.control_key()
            && self.with_term(|t| {
                (t.mouse_mode == MouseMode::Off || mods.shift_key()) && t.url_at(row, col).is_some()
            });
        let icon = if over { CursorIcon::Pointer } else { self.term_pointer() };
        self.window.set_cursor(icon);
    }
    fn term_pointer(&self) -> CursorIcon {
        self.with_term(|t| t.pointer_shape()).unwrap_or(CursorIcon::Text)
    }
    pub(super) fn pointer_over_term(&self) -> bool {
        !self.renderer.settings_open()
            && self.renderer.menu_open().is_none()
            && self.mouse_pos.1 > self.renderer.top_inset() as f64
    }
    pub(super) fn cursor_moved(&mut self, x: f64, y: f64, mods: ModifiersState) {
        self.mouse_pos = (x, y);
        if self.renderer.settings_open() {
            self.window.set_cursor(CursorIcon::Default);
            if self.renderer.settings_move(x, y) {
                self.window.request_redraw();
            }
            return;
        }
        if let Some(open) = self.renderer.menu_open() {
            if y <= self.renderer.top_inset() as f64 {
                if let Some(t) = self.renderer.hit_title(x, y) {
                    if t != open {
                        self.renderer.set_hover_item(None);
                        self.renderer.set_open_menu(Some(t));
                        self.window.request_redraw();
                    }
                }
            } else if let Some(i) = self.renderer.hit_item_index(x, y) {
                if self.renderer.set_hover_item(Some(i)) {
                    self.window.request_redraw();
                }
            } else if self.renderer.set_hover_item(None) {
                self.window.request_redraw();
            }
            self.window.set_cursor(CursorIcon::Default);
            return;
        }
        if y <= self.renderer.top_inset() as f64 {
            self.hover_chrome(x, y);
            return;
        }
        let mut ui_clear = self.renderer.set_hover_title(None);
        ui_clear |= self.renderer.set_hover_item(None);
        ui_clear |= self.renderer.set_hover_gear(false);
        ui_clear |= self.renderer.clear_hover();
        if ui_clear {
            self.window.set_cursor(self.term_pointer());
            self.window.request_redraw();
        }
        let cell = self.renderer.cell_at(x, y);
        let changed = cell != self.mouse_cell;
        self.mouse_cell = cell;
        if changed {
            self.update_link_hover(mods);
        }
        let (row, col) = cell;
        let (mode, sgr) = self.with_term(|t| (t.mouse_mode, t.mouse_sgr));
        if (mode != MouseMode::Off && !mods.shift_key()) || self.report_button.is_some() {
            if !changed {
                return;
            }
            let wanted = match mode {
                MouseMode::Motion => true,
                MouseMode::Drag => self.report_button.is_some(),
                _ => false,
            };
            if !wanted {
                return;
            }
            let btn = self.report_button.unwrap_or(3);
            if let Some(b) = input::mouse_report(sgr, btn, row, col, false, true, mods) {
                self.write(&b);
            }
            return;
        }
        if self.selecting {
            let h = self.window.inner_size().height as f64;
            let pad = self.renderer.pad() as f64;
            let top = self.renderer.top_inset() as f64;
            self.with_term(|t| {
                if y < top + pad {
                    t.scroll_display(1);
                } else if y > h - pad {
                    t.scroll_display(-1);
                }
                t.selection_update(row, col);
            });
            self.window.request_redraw();
        }
    }
    fn hover_chrome(&mut self, x: f64, y: f64) {
        if y >= self.renderer.toolbar_h() as f64 && self.renderer.tabs_visible() {
            let c = self.renderer.hit_tab_close(x, y);
            let t = if c.is_none() { self.renderer.hit_tab(x, y) } else { None };
            let n = self.renderer.hit_new_tab(x, y);
            let p = self.renderer.hit_tab_prev(x, y);
            let nx = self.renderer.hit_tab_next(x, y);
            let mut changed = self.renderer.set_hover_tab(t);
            changed |= self.renderer.set_hover_close(c);
            changed |= self.renderer.set_hover_new(n);
            changed |= self.renderer.set_hover_prev(p);
            changed |= self.renderer.set_hover_next(nx);
            changed |= self.renderer.set_hover_gear(false);
            changed |= self.renderer.set_hover_title(None);
            if changed {
                self.window.request_redraw();
            }
            let pointer = t.is_some() || n || c.is_some() || p || nx;
            self.window.set_cursor(if pointer { CursorIcon::Pointer } else { CursorIcon::Default });
            return;
        }
        let g = self.renderer.hit_gear(x, y);
        let mut changed = self.renderer.set_hover_gear(g);
        changed |= self.renderer.clear_hover();
        let t = self.renderer.hit_title(x, y);
        changed |= self.renderer.set_hover_title(t);
        if changed {
            self.window.request_redraw();
        }
        self.window.set_cursor(if t.is_some() || g { CursorIcon::Pointer } else { CursorIcon::Default });
    }
    pub(super) fn wheel(&mut self, delta: MouseScrollDelta, mods: ModifiersState) {
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => y * 3.0,
            MouseScrollDelta::PixelDelta(p) => p.y as f32 / self.renderer.cell_h,
        };
        if self.renderer.settings_open() {
            self.renderer.settings_scroll(-lines);
            self.window.request_redraw();
            return;
        }
        if mods.control_key() {
            if lines != 0.0 {
                let z = self.renderer.zoom() + 0.1 * lines.signum();
                self.set_zoom(z);
            }
            return;
        }
        self.scroll_accum += lines;
        let whole = self.scroll_accum.trunc();
        if whole == 0.0 {
            return;
        }
        self.scroll_accum -= whole;
        let n = whole as isize;
        let (mx, my) = self.mouse_pos;
        if self.renderer.tab_strip_hit(mx, my) {
            if self.renderer.tab_strip_scroll(-n) {
                self.window.request_redraw();
            }
            return;
        }
        if my <= self.renderer.top_inset() as f64 {
            return;
        }
        let count = n.unsigned_abs().min(30);
        let (row, col) = self.mouse_cell;
        let (mode, sgr, alt, app_cursor, alt_scroll) = self
            .with_term(|t| (t.mouse_mode, t.mouse_sgr, t.is_alt_screen(), t.app_cursor_keys, t.alt_scroll));
        if mode != MouseMode::Off && !mods.shift_key() {
            let code = if n > 0 { 64 } else { 65 };
            let mut out = Vec::new();
            for _ in 0..count {
                if let Some(b) = input::mouse_report(sgr, code, row, col, false, false, mods) {
                    out.extend_from_slice(&b);
                }
            }
            self.write(&out);
        } else if alt && alt_scroll && !mods.shift_key() {
            let key = if n > 0 { b'A' } else { b'B' };
            let seq: [u8; 3] = if app_cursor { [0x1b, b'O', key] } else { [0x1b, b'[', key] };
            let out: Vec<u8> = seq.iter().copied().cycle().take(count * 3).collect();
            self.write(&out);
        } else if self.with_term(|t| t.scroll_display(n)) {
            self.window.request_redraw();
        }
    }
}
