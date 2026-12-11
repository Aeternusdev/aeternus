use std::path::PathBuf;
use std::thread;

use crate::config;
use crate::log;

const PREFS_BIN: &str = "aeternus-prefs";
const OPENABLE: [&str; 6] = ["https://", "http://", "file://", "ftp://", "mailto:", "ssh://"];
pub(super) fn spawn_preferences() -> bool {
    let sibling =
        std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(PREFS_BIN))).filter(|p| p.is_file());
    let mut cmd = std::process::Command::new(sibling.unwrap_or_else(|| PathBuf::from(PREFS_BIN)));
    if let Some(path) = config::config_path() {
        cmd.arg("--config").arg(path);
    }
    match cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}
pub(super) fn open_url(url: &str) {
    if !OPENABLE.iter().any(|s| url.starts_with(s)) {
        log::error(&format!("aeternus: refusing to open {url:?}"));
        return;
    }
    match std::process::Command::new("xdg-open")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => log::error(&format!("aeternus: could not run xdg-open: {e}")),
    }
}
