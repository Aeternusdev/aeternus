use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use arboard::{Clipboard, LinuxClipboardKind};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::platform::wayland::WindowAttributesExtWayland;
use winit::platform::x11::WindowAttributesExtX11;
use winit::window::{CursorIcon, Window, WindowId};

use crate::config::{self, Config};
use crate::ipc::{self, Command};
use crate::log;
use crate::pty::Size;
use crate::render::{FontPreload, GpuPreload, Renderer};
use crate::search::Search;
use crate::term::Term;

use self::socket::IpcPaths;
use self::tabs::Tab;

mod clipboard;
mod frame;
mod keyboard;
mod launch;
mod menu;
mod mouse;
mod search;
mod settings;
mod socket;
mod tabs;

pub const APP_ID: &str = "io.github.Aeternusdev.Aeternus";
const BLINK_INTERVAL: Duration = Duration::from_millis(530);
const MULTI_CLICK: Duration = Duration::from_millis(400);
const CONFIG_POLL_INTERVAL: Duration = Duration::from_millis(1000);
const FRAME: Duration = Duration::from_millis(8);
const FONT_POLL: Duration = Duration::from_millis(50);
type ClipKind = LinuxClipboardKind;
#[derive(Debug)]
enum UserEvent {
    Wakeup(u64),
    CloseTab(u64),
    Ipc(Command, UnixStream),
    Quit,
}
struct State {
    window: Arc<Window>,
    renderer: Renderer,
    proxy: EventLoopProxy<UserEvent>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    last_title: String,
    last_pointer: Option<CursorIcon>,
    cfg: Config,
    scroll_accum: f32,
    clipboard: Option<Clipboard>,
    focused: bool,
    blink_on: bool,
    last_blink: Instant,
    text_blink_on: bool,
    last_text_blink: Instant,
    mouse_pos: (f64, f64),
    mouse_cell: (usize, usize),
    selecting: bool,
    report_button: Option<u8>,
    last_click: Instant,
    last_click_cell: (usize, usize),
    click_count: u8,
    config_mtime: Option<std::time::SystemTime>,
    last_config_check: Instant,
    search: Option<Search>,
    quit: bool,
}
impl State {
    fn new(el: &ActiveEventLoop, proxy: EventLoopProxy<UserEvent>, boot: Boot) -> Result<Self, String> {
        let Boot { cfg, fonts, gpu } = boot;
        let attrs = Window::default_attributes()
            .with_title("Aeternus")
            .with_inner_size(LogicalSize::new(cfg.window.width as f64, cfg.window.height as f64))
            .with_min_inner_size(LogicalSize::new(200.0, 120.0))
            .with_decorations(true)
            .with_transparent(true);
        let attrs = WindowAttributesExtWayland::with_name(attrs, APP_ID, "aeternus");
        let attrs = WindowAttributesExtX11::with_name(attrs, APP_ID, "aeternus");
        let window = Arc::new(el.create_window(attrs).map_err(|e| format!("could not open a window: {e}"))?);
        window.set_cursor(CursorIcon::Text);
        log::trace("window created");
        let renderer = Renderer::new(window.clone(), &cfg, fonts, gpu)?;
        log::trace("renderer ready");
        let now = Instant::now();
        let config_mtime = config::watched_mtime(&cfg);
        let mut state = Self {
            window,
            renderer,
            proxy,
            tabs: Vec::new(),
            active: 0,
            next_id: 0,
            last_title: String::new(),
            last_pointer: None,
            cfg,
            scroll_accum: 0.0,
            clipboard: Clipboard::new().ok(),
            focused: true,
            blink_on: true,
            last_blink: now,
            text_blink_on: true,
            last_text_blink: now,
            mouse_pos: (0.0, 0.0),
            mouse_cell: (0, 0),
            selecting: false,
            report_button: None,
            last_click: now,
            last_click_cell: (usize::MAX, usize::MAX),
            click_count: 0,
            config_mtime,
            last_config_check: now,
            search: None,
            quit: false,
        };
        let cwd =
            Some(state.cfg.terminal.working_directory.trim()).filter(|s| !s.is_empty()).map(PathBuf::from);
        state.create_tab(cwd)?;
        log::trace("shell started");
        state.window.request_redraw();
        Ok(state)
    }
    fn active_tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    fn term(&self) -> Arc<Mutex<Term>> {
        self.active_tab().term.clone()
    }
    fn with_term<R>(&self, f: impl FnOnce(&mut Term) -> R) -> R {
        let term = self.term();
        let mut t = term.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut t)
    }
    fn write(&self, bytes: &[u8]) {
        self.active_tab().write(bytes);
    }
    fn pty_size(&self) -> Size {
        let (cols, rows) = self.renderer.grid_size();
        let (cw, ch) = self.renderer.cell_px();
        Size {
            cols: cols.min(u16::MAX as usize) as u16,
            rows: rows.min(u16::MAX as usize) as u16,
            cell_w: cw.min(u16::MAX as u32) as u16,
            cell_h: ch.min(u16::MAX as u32) as u16,
        }
    }
    fn shutdown(&mut self) {
        let handles: Vec<_> = self.tabs.iter_mut().filter_map(Tab::reap).collect();
        for h in handles {
            let _ = h.join();
        }
    }
    fn reset_blink(&mut self) {
        self.blink_on = true;
        self.last_blink = Instant::now();
    }
    fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.renderer.set_open_menu(None);
        self.renderer.set_hover_item(None);
        self.renderer.resize(size.width, size.height);
        self.resize_active();
        self.window.request_redraw();
    }
    fn set_zoom(&mut self, z: f32) {
        self.renderer.set_zoom(z);
        let size = self.window.inner_size();
        self.resize(size);
    }
    fn focus_changed(&mut self, focused: bool) {
        self.focused = focused;
        self.reset_blink();
        if self.with_term(|t| t.focus_reporting) {
            self.write(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
        self.window.request_redraw();
    }
}
struct App {
    proxy: EventLoopProxy<UserEvent>,
    state: Option<State>,
    mods: ModifiersState,
    ipc: Option<IpcPaths>,
    error: Option<String>,
    boot: Option<Boot>,
}
struct Boot {
    cfg: Config,
    fonts: FontPreload,
    gpu: GpuPreload,
}
impl Boot {
    fn start() -> Self {
        let gpu = GpuPreload::start();
        let cfg = config::load().unwrap_or_else(|e| {
            log::error(&format!("aeternus: configuration error, using defaults:\n{e}"));
            Config::defaults()
        });
        let fonts = FontPreload::start(&cfg.font.family);
        Self { cfg, fonts, gpu }
    }
}
impl App {
    fn finish(&mut self, el: &ActiveEventLoop) {
        if self.state.as_ref().is_some_and(|s| s.quit) {
            el.exit();
        }
    }
}
impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let boot = self.boot.take().unwrap_or_else(Boot::start);
        match State::new(el, self.proxy.clone(), boot) {
            Ok(s) => self.state = Some(s),
            Err(e) => {
                self.error = Some(e);
                el.exit();
            }
        }
    }
    fn user_event(&mut self, el: &ActiveEventLoop, ev: UserEvent) {
        match ev {
            UserEvent::Wakeup(id) => {
                if let Some(s) = self.state.as_mut().filter(|s| !s.quit) {
                    s.wakeup(id);
                }
            }
            UserEvent::CloseTab(id) => {
                if let Some(s) = self.state.as_mut().filter(|s| !s.quit) {
                    s.close_tab(id);
                }
            }
            UserEvent::Quit => {
                if let Some(s) = self.state.as_mut() {
                    s.quit = true;
                } else {
                    el.exit();
                }
            }
            UserEvent::Ipc(cmd, mut stream) => {
                let reply = match self.state.as_mut().filter(|s| !s.quit) {
                    Some(s) => match s.ipc_handle(cmd) {
                        Ok(()) => String::from("ok\n"),
                        Err(e) => format!("err {e}\n"),
                    },
                    None => String::from("err no window\n"),
                };
                let _ = stream.write_all(reply.as_bytes());
            }
        }
        self.finish(el);
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.finish(el);
        let Some(s) = self.state.as_mut().filter(|s| !s.quit) else { return };
        match s.tick(Instant::now()) {
            Some(w) => el.set_control_flow(ControlFlow::WaitUntil(w)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
        self.finish(el);
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(s) = self.state.as_mut().filter(|s| !s.quit) else { return };
        match event {
            WindowEvent::CloseRequested => s.quit = true,
            WindowEvent::Resized(size) => s.resize(size),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                s.renderer.set_scale(scale_factor as f32);
                let size = s.window.inner_size();
                s.resize(size);
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                s.update_link_hover(self.mods);
            }
            WindowEvent::KeyboardInput { event, .. } => s.key_input(&event, self.mods),
            WindowEvent::MouseInput { state, button, .. } => s.mouse_input(state, button, self.mods),
            WindowEvent::CursorMoved { position, .. } => s.cursor_moved(position.x, position.y, self.mods),
            WindowEvent::MouseWheel { delta, .. } => s.wheel(delta, self.mods),
            WindowEvent::Focused(f) => {
                if f {
                    if let Some(ipc) = &self.ipc {
                        ipc.mark_focused();
                    }
                }
                s.focus_changed(f);
            }
            WindowEvent::RedrawRequested => s.redraw(),
            _ => {}
        }
        self.finish(el);
    }
    fn exiting(&mut self, _el: &ActiveEventLoop) {
        if let Some(ipc) = &self.ipc {
            ipc.cleanup();
        }
        if let Some(mut s) = self.state.take() {
            s.shutdown();
            std::mem::forget(s);
        }
    }
}
fn watch_signals(proxy: EventLoopProxy<UserEvent>) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    match signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP]) {
        Ok(mut signals) => {
            thread::spawn(move || {
                if signals.forever().next().is_some() {
                    let _ = proxy.send_event(UserEvent::Quit);
                }
            });
        }
        Err(e) => log::error(&format!("aeternus: could not install signal handlers: {e}")),
    }
}
pub fn run() -> Result<(), String> {
    let boot = Boot::start();
    log::trace("config loaded");
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| format!("could not connect to the display server: {e}"))?;
    log::trace("event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let ipc = IpcPaths::bind(proxy.clone());
    watch_signals(proxy.clone());
    let mut app =
        App { proxy, state: None, mods: ModifiersState::default(), ipc, error: None, boot: Some(boot) };
    let result = event_loop.run_app(&mut app).map_err(|e| e.to_string());
    if let Some(ipc) = &app.ipc {
        ipc.cleanup();
    }
    if let Some(e) = app.error.take() {
        return Err(e);
    }
    result
}
pub fn cleanup_ipc_files() {
    IpcPaths { sock: ipc::socket_path(std::process::id()), last: ipc::last_path() }.cleanup();
}
