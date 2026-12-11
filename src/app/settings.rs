use crate::config;
use crate::log;
use crate::render::SettingsOutcome;

use super::launch::spawn_preferences;
use super::State;

impl State {
    pub(super) fn reload_config(&mut self) {
        match config::load() {
            Ok(cfg) => {
                self.renderer.apply_config(&cfg);
                for tab in &self.tabs {
                    if let Ok(mut t) = tab.term.lock() {
                        t.apply_config(&cfg);
                    }
                }
                self.cfg = cfg;
                let size = self.window.inner_size();
                self.resize(size);
                log::info("aeternus: configuration reloaded");
            }
            Err(e) => log::error(&format!("aeternus: configuration error (keeping the current one):\n{e}")),
        }
        self.window.request_redraw();
    }
    pub(super) fn open_preferences(&mut self) {
        if !spawn_preferences() {
            self.renderer.open_settings(&self.cfg);
        }
    }
    fn settings_save(&mut self) {
        let mut cfg = self.cfg.clone();
        self.renderer.settings_writeback(&mut cfg);
        match config::save(&cfg) {
            Ok(()) => {
                self.config_mtime = config::watched_mtime(&cfg);
                self.reload_config();
            }
            Err(e) => log::error(&format!("aeternus: could not save the configuration: {e}")),
        }
        self.renderer.close_settings();
        self.window.request_redraw();
    }
    pub(super) fn settings_outcome(&mut self, outcome: Option<SettingsOutcome>) {
        match outcome {
            Some(SettingsOutcome::Saved) => self.settings_save(),
            Some(SettingsOutcome::Cancelled) => self.renderer.close_settings(),
            None => {}
        }
        self.window.request_redraw();
    }
}
