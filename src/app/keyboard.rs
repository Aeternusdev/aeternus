use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

use crate::config::Action as KeyAction;
use crate::input::{self, KeyInput, KeyModes};
use crate::render::Action;

use super::{ClipKind, State};

impl State {
    pub(super) fn key_input(&mut self, event: &KeyEvent, mods: ModifiersState) {
        if event.state != ElementState::Pressed {
            return;
        }
        let key = key_input(event);
        if self.renderer.settings_open() {
            if self.wants_paste(event, &key, mods) {
                self.paste(ClipKind::Clipboard);
                return;
            }
            let outcome = self.renderer.settings_key(event, mods);
            self.settings_outcome(outcome);
            return;
        }
        if self.renderer.menu_open().is_some() {
            if let Key::Named(NamedKey::Escape) = &event.logical_key {
                self.close_menus();
            }
            return;
        }
        if self.search.is_some() {
            self.search_key(event, &key, mods);
            return;
        }
        if self.cfg.terminal.smart_copy_paste
            && mods.control_key()
            && !mods.shift_key()
            && !mods.alt_key()
            && !mods.super_key()
        {
            if let Key::Character(c) = &event.logical_key {
                if c.eq_ignore_ascii_case("c") && self.with_term(|t| t.selection_bounds().is_some()) {
                    self.copy_selection(ClipKind::Clipboard);
                    self.with_term(|t| t.selection_clear());
                    self.window.request_redraw();
                    return;
                }
                if c.eq_ignore_ascii_case("v") {
                    self.paste(ClipKind::Clipboard);
                    return;
                }
            }
        }
        let action =
            self.cfg.keymap.0.iter().find(|(c, _)| input::combo_matches(c, &key, mods)).map(|(_, a)| *a);
        if let Some(action) = action {
            if self.run_key_action(action) {
                return;
            }
        }
        let modes = self.with_term(|t| KeyModes {
            app_cursor: t.app_cursor_keys,
            app_keypad: t.app_keypad,
            kitty: t.kb_flags,
        });
        if let Some(bytes) = input::key_bytes(&key, mods, modes) {
            self.with_term(|t| {
                t.scroll_to_bottom();
                t.selection_clear();
            });
            self.reset_blink();
            self.write(&bytes);
            self.window.request_redraw();
        }
    }
    pub(super) fn wants_paste(&self, event: &KeyEvent, key: &KeyInput, mods: ModifiersState) -> bool {
        self.cfg.keymap.0.iter().any(|(c, a)| *a == KeyAction::Paste && input::combo_matches(c, key, mods))
            || (mods.control_key()
                && !mods.shift_key()
                && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("v")))
    }
    pub(super) fn run_key_action(&mut self, action: KeyAction) -> bool {
        let a = match action {
            KeyAction::Copy => Action::Copy,
            KeyAction::Paste => Action::Paste,
            KeyAction::PastePrimary => Action::PastePrimary,
            KeyAction::ReloadConfig => Action::Reload,
            KeyAction::ZoomIn => Action::ZoomIn,
            KeyAction::ZoomOut => Action::ZoomOut,
            KeyAction::ZoomReset => Action::ZoomReset,
            KeyAction::NewTab => Action::NewTab,
            KeyAction::CloseTab => Action::CloseTab,
            KeyAction::NextTab => Action::NextTab,
            KeyAction::PrevTab => Action::PrevTab,
            KeyAction::Fullscreen => Action::Fullscreen,
            KeyAction::Preferences => Action::Settings,
            KeyAction::Search => Action::Find,
            KeyAction::PrevPrompt | KeyAction::NextPrompt | KeyAction::SelectOutput => {
                if self.with_term(|t| t.is_alt_screen()) {
                    return false;
                }
                match action {
                    KeyAction::PrevPrompt => Action::PrevPrompt,
                    KeyAction::NextPrompt => Action::NextPrompt,
                    _ => Action::SelectOutput,
                }
            }
            KeyAction::ScrollPageUp
            | KeyAction::ScrollPageDown
            | KeyAction::ScrollToTop
            | KeyAction::ScrollToBottom => {
                let changed = self.with_term(|t| {
                    if t.is_alt_screen() {
                        return None;
                    }
                    let page = t.rows() as isize - 1;
                    let delta = match action {
                        KeyAction::ScrollPageUp => page,
                        KeyAction::ScrollPageDown => -page,
                        KeyAction::ScrollToTop => isize::MAX,
                        _ => isize::MIN,
                    };
                    Some(t.scroll_display(delta))
                });
                return match changed {
                    None => false,
                    Some(c) => {
                        if c {
                            self.window.request_redraw();
                        }
                        true
                    }
                };
            }
        };
        self.run_action(a);
        true
    }
}
pub(super) fn key_input(event: &KeyEvent) -> KeyInput {
    let base = match event.key_without_modifiers() {
        Key::Character(s) => s.chars().next(),
        _ => None,
    };
    KeyInput {
        key: event.logical_key.clone(),
        base,
        text: event.text.as_ref().map(|t| t.to_string()),
        location: event.location,
    }
}
