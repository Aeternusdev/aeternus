use arboard::SetExtLinux;
use winit::window::Fullscreen;

use crate::about::about_art;
use crate::parser::Parser;
use crate::render::Action;

use super::{ClipKind, State};

impl State {
    pub(super) fn menu_click(&mut self, mx: f64, my: f64) {
        if let Some(m) = self.renderer.menu_open() {
            if let Some(i) = self.renderer.hit_item_index(mx, my) {
                let action = self.renderer.item_action(m, i);
                self.close_menus();
                if let Some(a) = action {
                    self.run_action(a);
                }
                return;
            }
            if let Some(t) = self.renderer.hit_title(mx, my) {
                let next = if t == m { None } else { Some(t) };
                self.close_menus();
                if let Some(n) = next {
                    self.renderer.set_open_menu(Some(n));
                }
                self.window.request_redraw();
                return;
            }
            self.close_menus();
            return;
        }
        if let Some(t) = self.renderer.hit_title(mx, my) {
            self.renderer.set_hover_title(Some(t));
            self.renderer.set_open_menu(Some(t));
            self.window.request_redraw();
        }
    }
    pub(super) fn close_menus(&mut self) {
        self.renderer.set_open_menu(None);
        self.renderer.set_hover_item(None);
        self.renderer.set_hover_title(None);
        self.window.request_redraw();
    }
    pub(super) fn run_action(&mut self, action: Action) {
        match action {
            Action::Copy => {
                self.copy_selection(ClipKind::Clipboard);
            }
            Action::Paste => self.paste(ClipKind::Clipboard),
            Action::PastePrimary => self.paste(ClipKind::Primary),
            Action::SelectAll => self.with_term(|t| t.selection_select_all()),
            Action::ZoomIn => self.set_zoom(self.renderer.zoom() + 0.1),
            Action::ZoomOut => self.set_zoom(self.renderer.zoom() - 0.1),
            Action::ZoomReset => self.set_zoom(1.0),
            Action::ScrollTop => {
                self.with_term(|t| t.scroll_display(isize::MAX));
            }
            Action::ScrollBottom => {
                self.with_term(|t| t.scroll_display(isize::MIN));
            }
            Action::ResetTerm => {
                self.with_term(|t| t.reset());
                if let Some(s) = self.search.as_mut() {
                    s.mark_stale();
                }
            }
            Action::Reload => self.reload_config(),
            Action::Settings => self.open_preferences(),
            Action::Quit => self.quit = true,
            Action::NewTab => self.new_tab(),
            Action::CloseTab => {
                let id = self.active_tab().id;
                self.close_tab(id);
            }
            Action::NextTab => self.cycle_tab(1),
            Action::PrevTab => self.cycle_tab(-1),
            Action::Find => self.open_search(),
            Action::PrevPrompt => {
                self.with_term(|t| t.jump_to_prompt(true));
            }
            Action::NextPrompt => {
                self.with_term(|t| t.jump_to_prompt(false));
            }
            Action::SelectOutput => {
                let text = self.with_term(|t| t.select_command_output());
                if let (Some(text), Some(cb)) = (text, self.clipboard.as_mut()) {
                    if !text.is_empty() {
                        let _ = cb.set().clipboard(ClipKind::Primary).text(text);
                    }
                }
            }
            Action::Fullscreen => {
                let on = self.window.fullscreen().is_some();
                self.window.set_fullscreen(if on { None } else { Some(Fullscreen::Borderless(None)) });
            }
            Action::About => {
                let art = about_art();
                self.with_term(|t| {
                    t.scroll_to_bottom();
                    t.selection_clear();
                    Parser::new().advance(t, art.as_bytes());
                });
                self.write(b"\n");
            }
        }
        self.window.request_redraw();
    }
}
