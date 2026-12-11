use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use winit::event_loop::EventLoopProxy;

use crate::ipc::{self, Command};
use crate::log;
use crate::parser::Parser;
use crate::render::Action;

use super::{State, UserEvent};

impl State {
    pub(super) fn ipc_handle(&mut self, cmd: Command) -> Result<(), String> {
        match cmd {
            Command::Version => {
                let msg = format!("aeternus {}\r\n", env!("CARGO_PKG_VERSION"));
                self.with_term(|t| {
                    t.scroll_to_bottom();
                    t.selection_clear();
                    Parser::new().advance(t, msg.as_bytes());
                });
                self.window.request_redraw();
            }
            Command::Pref => self.run_action(Action::Settings),
            Command::Reload => self.run_action(Action::Reload),
        }
        Ok(())
    }
}
fn ipc_listener(l: UnixListener, proxy: EventLoopProxy<UserEvent>) {
    for conn in l.incoming() {
        let Ok(mut s) = conn else { break };
        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
        let Ok(r) = s.try_clone() else { continue };
        let mut line = String::new();
        if BufReader::new(r).take(256).read_line(&mut line).is_err() {
            continue;
        }
        match Command::parse(&line) {
            Some(cmd) => {
                if proxy.send_event(UserEvent::Ipc(cmd, s)).is_err() {
                    break;
                }
            }
            None => {
                let _ = s.write_all(b"err unknown command\n");
            }
        }
    }
}
pub(super) struct IpcPaths {
    pub(super) sock: PathBuf,
    pub(super) last: PathBuf,
}
impl IpcPaths {
    pub(super) fn bind(proxy: EventLoopProxy<UserEvent>) -> Option<Self> {
        let sock = ipc::socket_path(std::process::id());
        let last = ipc::last_path();
        let _ = std::fs::remove_file(&sock);
        let l = match UnixListener::bind(&sock) {
            Ok(l) => l,
            Err(e) => {
                log::error(&format!("aeternus: aet socket unavailable ({}): {e}", sock.display()));
                return None;
            }
        };
        let paths = Self { sock, last };
        paths.mark_focused();
        thread::spawn(move || ipc_listener(l, proxy));
        Some(paths)
    }
    pub(super) fn mark_focused(&self) {
        let _ = std::fs::write(&self.last, self.sock.to_string_lossy().as_bytes());
    }
    pub(super) fn cleanup(&self) {
        let _ = std::fs::remove_file(&self.sock);
        let mine = self.sock.to_string_lossy().to_string();
        if std::fs::read_to_string(&self.last).is_ok_and(|c| c.trim() == mine) {
            let _ = std::fs::remove_file(&self.last);
        }
    }
}
