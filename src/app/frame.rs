use std::sync::atomic::Ordering;
use std::time::Instant;

use winit::window::{CursorIcon, UserAttentionType};

use crate::config;
use crate::log;
use crate::notify;
use crate::render::View;
use crate::search::Search;

use super::{State, APP_ID, BLINK_INTERVAL, CONFIG_POLL_INTERVAL, FONT_POLL, FRAME};

impl State {
    pub(super) fn wakeup(&mut self, id: u64) {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else { return };
        let (bell, clip, notes) = match self.tabs[idx].term.lock() {
            Ok(mut t) => {
                (std::mem::take(&mut t.bell), t.clipboard_write.take(), std::mem::take(&mut t.notifications))
            }
            Err(_) => return,
        };
        if self.cfg.terminal.notifications {
            let visible = self.focused && idx == self.active;
            for n in notes.iter().filter(|n| !(n.only_unfocused && visible)) {
                notify::send(n, APP_ID);
            }
        }
        if let Some((kind, text)) = clip {
            self.osc52_copy(kind, text);
        }
        if bell {
            if self.cfg.bell.visual && idx == self.active {
                self.renderer.flash(Instant::now());
            }
            if self.cfg.bell.urgent && !self.focused {
                self.window.request_user_attention(Some(UserAttentionType::Informational));
            }
        }
        if idx == self.active {
            if let Some(s) = self.search.as_mut() {
                s.mark_stale();
            }
            self.window.request_redraw();
        } else {
            self.tabs[idx].dirty.store(false, Ordering::Release);
        }
    }
    pub(super) fn redraw(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        self.sync_tabs();
        let tab = &self.tabs[self.active];
        tab.dirty.store(false, Ordering::Release);
        tab.want_lock.store(true, Ordering::Release);
        let term = tab.term.clone();
        let reader = tab.reader.clone();
        let mut skip_draw = false;
        let mut title = None;
        let pointer;
        {
            let mut t = term.lock().unwrap_or_else(|e| e.into_inner());
            tab.want_lock.store(false, Ordering::Release);
            reader.unpark();
            if !t.title.is_empty() && t.title != self.last_title {
                title = Some(t.title.clone());
            }
            pointer = t.pointer_shape();
            let now = Instant::now();
            t.expire_sync(now);
            if let Some(s) = self.search.as_mut() {
                if s.refresh_due().is_some_and(|due| due <= now) {
                    s.refresh(&t, now);
                }
            }
            if t.sync_output {
                skip_draw = true;
            } else {
                let view = View {
                    focused: self.focused,
                    blink_on: self.blink_on,
                    text_blink_on: self.text_blink_on,
                    search: self.search.as_ref(),
                };
                self.renderer.build(&t, &view);
            }
        }
        if let Some(title) = title {
            self.window.set_title(&title);
            self.last_title = title;
        }
        if pointer != self.last_pointer {
            self.last_pointer = pointer;
            if self.pointer_over_term() {
                self.window.set_cursor(pointer.unwrap_or(CursorIcon::Text));
            }
        }
        if !skip_draw {
            self.window.pre_present_notify();
            self.renderer.draw();
            log::trace_first_frame();
        }
    }
    pub(super) fn tick(&mut self, now: Instant) -> Option<Instant> {
        if self.tabs.is_empty() {
            return None;
        }
        let (blinking, sync_expired, sync_deadline) = {
            let mut t = self.tabs[self.active].term.lock().unwrap_or_else(|e| e.into_inner());
            let expired = t.expire_sync(now);
            (self.focused && t.cursor_blink && t.cursor_visible, expired, t.sync_deadline())
        };
        if sync_expired {
            self.window.request_redraw();
        }
        let mut next_config_check = self.last_config_check + CONFIG_POLL_INTERVAL;
        if now >= next_config_check {
            self.last_config_check = now;
            next_config_check = now + CONFIG_POLL_INTERVAL;
            let mtime = config::watched_mtime(&self.cfg);
            if mtime != self.config_mtime {
                self.config_mtime = mtime;
                self.reload_config();
            }
        }
        let mut wake = Some(sync_deadline.map_or(next_config_check, |w| w.min(next_config_check)));
        let mut at = |t: Instant| wake = Some(wake.map_or(t, |w| w.min(t)));
        if blinking {
            let mut next = self.last_blink + BLINK_INTERVAL;
            if now >= next {
                self.blink_on = !self.blink_on;
                self.last_blink = now;
                next = now + BLINK_INTERVAL;
                self.window.request_redraw();
            }
            at(next);
        } else if !self.blink_on {
            self.blink_on = true;
            self.window.request_redraw();
        }
        if self.focused && self.renderer.blinking_text() {
            let mut next = self.last_text_blink + BLINK_INTERVAL;
            if now >= next {
                self.text_blink_on = !self.text_blink_on;
                self.last_text_blink = now;
                next = now + BLINK_INTERVAL;
                self.window.request_redraw();
            }
            at(next);
        } else if !self.text_blink_on {
            self.text_blink_on = true;
            self.window.request_redraw();
        }
        if let Some(end) = self.renderer.settings_anim_wake(now) {
            self.window.request_redraw();
            at((now + FRAME).min(end));
        }
        match self.renderer.poll_fonts() {
            Some(true) => self.window.request_redraw(),
            Some(false) => at(now + FONT_POLL),
            None => {}
        }
        if self.renderer.trail_animating() {
            self.window.request_redraw();
            at(now + FRAME);
        }
        if let Some(due) = self.search.as_ref().and_then(Search::refresh_due) {
            if due <= now {
                self.window.request_redraw();
            }
            at(due.max(now));
        }
        if let Some(end) = self.renderer.flash_deadline() {
            self.window.request_redraw();
            at(if now < end { end } else { now + FRAME });
        }
        wake
    }
}
