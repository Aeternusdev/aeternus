use winit::event::KeyEvent;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::config::Action as KeyAction;
use crate::input::{self, KeyInput};
use crate::search::Search;

use super::{ClipKind, State};

impl State {
    pub(super) fn open_search(&mut self) {
        if self.search.is_none() {
            self.search = Some(Search::new());
        }
        self.window.request_redraw();
    }
    fn close_search(&mut self) {
        self.search = None;
        self.window.request_redraw();
    }
    pub(super) fn search_retarget(&mut self) {
        if self.search.is_none() {
            return;
        }
        let term = self.term();
        let mut t = term.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = self.search.as_mut() {
            let q = std::mem::take(&mut s.query);
            s.set_query(&mut t, q);
        }
    }
    pub(super) fn search_key(&mut self, event: &KeyEvent, key: &KeyInput, mods: ModifiersState) {
        if self.wants_paste(event, key, mods) {
            self.paste(ClipKind::Clipboard);
            return;
        }
        enum Edit<'a> {
            Step(bool),
            Pop,
            Clear,
            Push(&'a str),
        }
        let plain = !mods.control_key() && !mods.alt_key() && !mods.super_key();
        let edit = match &event.logical_key {
            Key::Named(NamedKey::Escape) => return self.close_search(),
            Key::Named(NamedKey::Enter) => Edit::Step(!mods.shift_key()),
            Key::Named(NamedKey::ArrowUp) => Edit::Step(true),
            Key::Named(NamedKey::ArrowDown) => Edit::Step(false),
            Key::Named(NamedKey::Backspace) if mods.control_key() => Edit::Clear,
            Key::Named(NamedKey::Backspace) => Edit::Pop,
            _ => {
                let action = self
                    .cfg
                    .keymap
                    .0
                    .iter()
                    .find(|(c, _)| input::combo_matches(c, key, mods))
                    .map(|(_, a)| *a);
                if let Some(action) = action {
                    if action != KeyAction::Search {
                        self.run_key_action(action);
                    }
                    return;
                }
                match event.text.as_deref() {
                    Some(t) if plain && !t.is_empty() && !t.chars().any(char::is_control) => Edit::Push(t),
                    _ => return,
                }
            }
        };
        let term = self.term();
        let mut t = term.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = self.search.as_mut() else { return };
        match edit {
            Edit::Step(up) => s.step(&mut t, up),
            Edit::Pop => s.pop_char(&mut t),
            Edit::Clear => s.clear_query(&mut t),
            Edit::Push(text) => s.push_str(&mut t, text),
        }
        drop(t);
        self.window.request_redraw();
    }
}
