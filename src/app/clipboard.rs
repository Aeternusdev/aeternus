use arboard::{GetExtLinux, SetExtLinux};

use crate::input;

use super::{ClipKind, State};

impl State {
    pub(super) fn copy_selection(&mut self, kind: ClipKind) -> bool {
        let text = self.with_term(|t| t.selection_text());
        if let (Some(text), Some(cb)) = (text, self.clipboard.as_mut()) {
            if !text.is_empty() {
                let _ = cb.set().clipboard(kind).text(text);
                return true;
            }
        }
        false
    }
    pub(super) fn osc52_copy(&mut self, kind: u8, text: String) {
        if text.is_empty() {
            return;
        }
        let Some(cb) = self.clipboard.as_mut() else { return };
        let target = if kind == b'p' { ClipKind::Primary } else { ClipKind::Clipboard };
        let _ = cb.set().clipboard(target).text(text);
    }
    fn clipboard_text(&mut self, kind: ClipKind) -> Option<String> {
        self.clipboard.as_mut()?.get().clipboard(kind).text().ok()
    }
    pub(super) fn paste(&mut self, kind: ClipKind) {
        let Some(text) = self.clipboard_text(kind) else { return };
        if self.renderer.settings_open() {
            self.renderer.settings_paste(&text);
            self.window.request_redraw();
            return;
        }
        if self.search.is_some() {
            let line = text.lines().next().unwrap_or("").replace(|c: char| c.is_control(), "");
            if !line.is_empty() {
                let term = self.term();
                let mut t = term.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = self.search.as_mut() {
                    s.push_str(&mut t, &line);
                }
            }
            self.window.request_redraw();
            return;
        }
        let bracketed = self.with_term(|t| {
            t.scroll_to_bottom();
            t.selection_clear();
            t.bracketed_paste
        });
        let data = input::paste_bytes(&text, bracketed);
        self.write(&data);
        self.window.request_redraw();
    }
}
