use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use winit::event_loop::EventLoopProxy;

use crate::config::Config;
use crate::log;
use crate::parser::Parser;
use crate::pty::{self, Pty, Size};
use crate::term::Term;
use crate::terminfo;

use super::{State, UserEvent};

impl State {
    pub(super) fn sync_tabs(&mut self) {
        let list: Vec<(u64, String)> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                let title = tab.term.lock().map(|t| t.title.clone()).unwrap_or_default();
                let label = if title.trim().is_empty() { format!("Shell {}", i + 1) } else { title };
                (tab.id, label)
            })
            .collect();
        let active_id = self.active_tab().id;
        if self.renderer.set_tabs(&list, active_id) {
            self.resize_active();
        }
    }
    pub(super) fn create_tab(&mut self, cwd: Option<PathBuf>) -> Result<(), String> {
        let size = self.pty_size();
        let argv = resolve_shell(&self.cfg);
        let term_env = terminfo::term_env(&self.cfg.terminal.term);
        let (pty, reader) = Pty::spawn(&argv, cwd.as_deref(), size, &term_env)
            .map_err(|e| format!("could not start {:?}: {e}", argv[0]))?;
        let mut t = Term::new(size.cols as usize, size.rows as usize);
        t.apply_config(&self.cfg);
        t.cell_px = self.renderer.cell_px();
        let term = Arc::new(Mutex::new(t));
        let id = self.next_id;
        self.next_id += 1;
        let dirty = Arc::new(AtomicBool::new(false));
        let want_lock = Arc::new(AtomicBool::new(false));
        let writer = pty.writer.clone();
        let proxy = self.proxy.clone();
        let (t2, d2, w2) = (term.clone(), dirty.clone(), want_lock.clone());
        let handle = thread::Builder::new()
            .name(format!("pty-reader-{id}"))
            .spawn(move || reader_loop(id, reader, t2, writer, d2, w2, proxy))
            .map_err(|e| format!("could not start the reader thread: {e}"))?;
        self.tabs.push(Tab {
            id,
            term,
            pty: Some(pty),
            size,
            dirty,
            want_lock,
            reader: handle.thread().clone(),
        });
        self.active = self.tabs.len() - 1;
        self.search_retarget();
        self.renderer.reset_trail();
        self.sync_tabs();
        self.renderer.ensure_tab_visible(id);
        self.window.request_redraw();
        Ok(())
    }
    pub(super) fn new_tab(&mut self) {
        let cwd = self.tabs.get(self.active).and_then(Tab::cwd).or_else(|| {
            Some(self.cfg.terminal.working_directory.trim()).filter(|s| !s.is_empty()).map(PathBuf::from)
        });
        if let Err(e) = self.create_tab(cwd) {
            log::error(&format!("aeternus: {e}"));
        }
    }
    pub(super) fn close_tab(&mut self, id: u64) {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else { return };
        let mut tab = self.tabs.remove(idx);
        drop(tab.reap());
        if self.tabs.is_empty() {
            self.quit = true;
            return;
        }
        if idx < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len() - 1);
        self.selecting = false;
        self.search_retarget();
        self.renderer.reset_trail();
        self.sync_tabs();
        let id = self.active_tab().id;
        self.renderer.ensure_tab_visible(id);
        self.resize_active();
        self.window.request_redraw();
    }
    fn switch_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() || idx == self.active {
            return;
        }
        self.active = idx;
        self.selecting = false;
        self.search_retarget();
        self.reset_blink();
        self.renderer.reset_trail();
        self.sync_tabs();
        let id = self.active_tab().id;
        self.renderer.ensure_tab_visible(id);
        self.resize_active();
        self.window.request_redraw();
    }
    pub(super) fn switch_tab_by_id(&mut self, id: u64) {
        if let Some(idx) = self.tabs.iter().position(|t| t.id == id) {
            self.switch_tab(idx);
        }
    }
    pub(super) fn cycle_tab(&mut self, dir: isize) {
        let n = self.tabs.len() as isize;
        if n < 2 {
            return;
        }
        let next = (self.active as isize + dir).rem_euclid(n) as usize;
        self.switch_tab(next);
    }
    pub(super) fn resize_active(&mut self) {
        let size = self.pty_size();
        let cell_px = self.renderer.cell_px();
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let Ok(mut t) = tab.term.lock() else { return };
        t.cell_px = cell_px;
        if size.cols as usize != t.cols() || size.rows as usize != t.rows() {
            t.resize(size.cols as usize, size.rows as usize);
            if let Some(s) = self.search.as_mut() {
                s.mark_stale();
            }
        }
        drop(t);
        if size != tab.size {
            tab.size = size;
            if let Some(p) = &tab.pty {
                p.resize(size);
            }
        }
    }
}
pub(super) struct Tab {
    pub(super) id: u64,
    pub(super) term: Arc<Mutex<Term>>,
    pub(super) pty: Option<Pty>,
    pub(super) size: Size,
    pub(super) dirty: Arc<AtomicBool>,
    pub(super) want_lock: Arc<AtomicBool>,
    pub(super) reader: thread::Thread,
}
impl Tab {
    pub(super) fn write(&self, bytes: &[u8]) {
        if let Some(p) = &self.pty {
            let _ = p.writer.send(bytes.to_vec());
        }
    }
    pub(super) fn reap(&mut self) -> Option<thread::JoinHandle<()>> {
        let mut pty = self.pty.take()?;
        Some(thread::spawn(move || {
            let _ = pty.child.kill();
            let _ = pty.child.wait();
        }))
    }
    pub(super) fn cwd(&self) -> Option<PathBuf> {
        if let Some(c) = self.term.lock().ok().and_then(|t| t.cwd.clone()) {
            return Some(PathBuf::from(c));
        }
        let pid = self.pty.as_ref()?.pid()?;
        std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
    }
}
fn reader_loop(
    id: u64,
    mut reader: Box<dyn Read + Send>,
    term: Arc<Mutex<Term>>,
    writer: pty::Writer,
    dirty: Arc<AtomicBool>,
    want_lock: Arc<AtomicBool>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let mut parser = Parser::new();
    let mut buf = vec![0u8; 65536];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
            Ok(n) => {
                while want_lock.load(Ordering::Acquire) {
                    thread::park_timeout(Duration::from_millis(4));
                }
                let replies = {
                    let Ok(mut term) = term.lock() else { break };
                    parser.advance(&mut *term, &buf[..n]);
                    std::mem::take(&mut term.replies)
                };
                if !replies.is_empty() {
                    let _ = writer.send(replies);
                }
                if !dirty.swap(true, Ordering::AcqRel) {
                    let _ = proxy.send_event(UserEvent::Wakeup(id));
                }
            }
        }
    }
    let _ = proxy.send_event(UserEvent::CloseTab(id));
}
fn resolve_shell(cfg: &Config) -> Vec<String> {
    let configured = cfg.terminal.shell.trim();
    if !configured.is_empty() {
        match pty::parse_command(configured) {
            Ok(argv) => return argv,
            Err(e) => log::error(&format!("aeternus: {e}; using $SHELL")),
        }
    }
    let shell = std::env::var("SHELL").ok().filter(|s| !s.trim().is_empty());
    vec![shell.unwrap_or_else(|| "/bin/sh".into())]
}
