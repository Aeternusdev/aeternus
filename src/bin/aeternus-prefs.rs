use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use aeternus::colors::Palette;
use aeternus::config::{self, Config};
use aeternus::term::CursorShape;
use gtk::prelude::*;
use gtk::{gdk, gio, glib, pango};
use gtk4 as gtk;

const APP_ID: &str = "io.github.Aeternusdev.Aeternus.Preferences";
const ICON: &str = "io.github.Aeternusdev.Aeternus";
const SAVE_DELAY: Duration = Duration::from_millis(250);

const HELP: &str = "\
Aeternus Preferences - edit the Aeternus configuration with a GTK window

usage: aeternus-prefs [options]

options:
  -c, --config <path>  edit this configuration file instead of the default one
  -h, --help           show this help and exit
  -V, --version        print the version and exit

Changes are written to config.toml as you make them; running Aeternus windows
pick them up on their own.";

struct State {
    cfg: RefCell<Config>,
    pending: Cell<Option<glib::SourceId>>,
    syncing: Cell<bool>,
    error: gtk::Label,
}

impl State {
    fn edit(self: &Rc<Self>, f: impl FnOnce(&mut Config)) {
        if self.syncing.get() {
            return;
        }
        f(&mut self.cfg.borrow_mut());
        if let Some(id) = self.pending.take() {
            id.remove();
        }
        let st = self.clone();
        let id = glib::timeout_add_local_once(SAVE_DELAY, move || {
            st.pending.set(None);
            st.write();
        });
        self.pending.set(Some(id));
    }
    fn flush(&self) {
        if let Some(id) = self.pending.take() {
            id.remove();
            self.write();
        }
    }
    fn write(&self) {
        match config::save(&self.cfg.borrow()) {
            Ok(()) => self.error.set_visible(false),
            Err(e) => {
                self.error.set_label(&format!("Could not save the configuration: {e}"));
                self.error.set_visible(true);
            }
        }
    }
}

type ColorSpec = (&'static str, &'static str, &'static str, &'static str, fn(&Palette) -> [u8; 3]);

const COLOR_SPECS: [ColorSpec; 4] = [
    ("foreground", "Text color", "Color of normal text.", "Use the theme color", |p| p.fg),
    ("background", "Background color", "Color behind the text.", "Use the theme color", |p| p.bg),
    ("selection_background", "Selection color", "Background of selected text.", "Use the theme color", |p| {
        p.selection
    }),
    ("cursor", "Cursor color", "Unset follows the text color.", "Same as the text color", |p| p.cursor),
];

struct ColorField {
    key: &'static str,
    button: gtk::ColorDialogButton,
    reset: gtk::Button,
    effective: fn(&Palette) -> [u8; 3],
}

fn parse_args() -> Result<bool, String> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(false);
            }
            "-V" | "-v" | "--version" => {
                println!("aeternus-prefs {}", env!("CARGO_PKG_VERSION"));
                return Ok(false);
            }
            "-c" | "--config" => match args.next() {
                Some(p) => config::set_config_path(p.into()),
                None => return Err(format!("{a} needs a path")),
            },
            s if s.starts_with("--config=") => config::set_config_path(s["--config=".len()..].into()),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(true)
}

fn main() -> glib::ExitCode {
    match parse_args() {
        Ok(true) => {}
        Ok(false) => return glib::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("aeternus-prefs: {e}\n\n{HELP}");
            return glib::ExitCode::FAILURE;
        }
    }
    let app = gtk::Application::builder().application_id(APP_ID).build();
    app.connect_activate(activate);
    app.run_with_args::<&str>(&[])
}

fn activate(app: &gtk::Application) {
    if let Some(w) = app.active_window() {
        w.present();
        return;
    }
    gtk::Window::set_default_icon_name(ICON);
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Aeternus Preferences")
        .icon_name(ICON)
        .default_width(640)
        .default_height(760)
        .build();
    let header = gtk::HeaderBar::new();
    let open = gtk::Button::from_icon_name("document-open-symbolic");
    open.set_tooltip_text(Some("Open config.toml"));
    open.connect_clicked(|b| {
        let Some(path) = config::config_path() else { return };
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        let win = b.root().and_downcast::<gtk::Window>();
        launcher.launch(win.as_ref(), gio::Cancellable::NONE, |_| {});
    });
    header.pack_end(&open);
    window.set_titlebar(Some(&header));

    let keys = gtk::ShortcutController::new();
    keys.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("Escape"),
        Some(gtk::NamedAction::new("window.close")),
    ));
    window.add_controller(keys);

    match config::load() {
        Ok(cfg) => {
            let error =
                gtk::Label::builder().xalign(0.0).wrap(true).visible(false).css_classes(["error"]).build();
            let st = Rc::new(State {
                cfg: RefCell::new(cfg),
                pending: Cell::new(None),
                syncing: Cell::new(false),
                error,
            });
            window.set_child(Some(&page(&st)));
            window.connect_close_request(move |_| {
                st.flush();
                glib::Propagation::Proceed
            });
        }
        Err(e) => window.set_child(Some(&load_error(&e))),
    }
    window.present();
}

fn load_error(e: &str) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    b.set_valign(gtk::Align::Center);
    b.set_margin_start(32);
    b.set_margin_end(32);
    let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
    icon.set_pixel_size(48);
    b.append(&icon);
    b.append(&gtk::Label::builder().use_markup(true).label("<b>config.toml has errors</b>").build());
    b.append(
        &gtk::Label::builder()
            .label(format!("Fix it in a text editor and open the preferences again.\n\n{e}"))
            .wrap(true)
            .selectable(true)
            .justify(gtk::Justification::Center)
            .build(),
    );
    b.upcast()
}

fn section(page: &gtk::Box, title: &str) -> gtk::ListBox {
    let label = gtk::Label::builder()
        .use_markup(true)
        .label(format!("<b>{}</b>", glib::markup_escape_text(title)))
        .xalign(0.0)
        .margin_top(12)
        .build();
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("rich-list");
    let frame = gtk::Frame::builder().child(&list).build();
    page.append(&label);
    page.append(&frame);
    list
}

fn row(list: &gtk::ListBox, title: &str, hint: &str, control: &impl IsA<gtk::Widget>) {
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    text.append(&gtk::Label::builder().label(title).xalign(0.0).build());
    let small = pango::AttrList::new();
    small.insert(pango::AttrFloat::new_scale(pango::SCALE_SMALL));
    text.append(
        &gtk::Label::builder()
            .label(hint)
            .xalign(0.0)
            .wrap(true)
            .attributes(&small)
            .css_classes(["dim-label"])
            .build(),
    );
    control.set_valign(gtk::Align::Center);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    b.set_margin_top(6);
    b.set_margin_bottom(6);
    b.set_margin_start(6);
    b.set_margin_end(6);
    b.append(&text);
    b.append(control);
    list.append(&gtk::ListBoxRow::builder().child(&b).activatable(false).selectable(false).build());
}

fn spin(
    st: &Rc<State>,
    value: f64,
    range: (f64, f64, f64),
    digits: u32,
    apply: impl Fn(&mut Config, f64) + 'static,
) -> gtk::SpinButton {
    let s = gtk::SpinButton::with_range(range.0, range.1, range.2);
    s.set_digits(digits);
    s.set_value(value);
    let st = st.clone();
    s.connect_value_changed(move |s| {
        let v = s.value();
        st.edit(|c| apply(c, v));
    });
    s
}

fn switch(st: &Rc<State>, active: bool, apply: impl Fn(&mut Config, bool) + 'static) -> gtk::Switch {
    let w = gtk::Switch::builder().active(active).build();
    let st = st.clone();
    w.connect_active_notify(move |w| {
        let v = w.is_active();
        st.edit(|c| apply(c, v));
    });
    w
}

fn entry(
    st: &Rc<State>,
    text: &str,
    placeholder: &str,
    apply: impl Fn(&mut Config, String) + 'static,
) -> gtk::Entry {
    let e = gtk::Entry::builder().text(text).placeholder_text(placeholder).width_chars(24).build();
    let st = st.clone();
    e.connect_changed(move |e| {
        let v = e.text().trim().to_string();
        st.edit(|c| apply(c, v));
    });
    e
}

fn rgba(c: [u8; 3]) -> gdk::RGBA {
    gdk::RGBA::new(f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, 1.0)
}

fn hex(c: &gdk::RGBA) -> String {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", ch(c.red()), ch(c.green()), ch(c.blue()))
}

fn font_button(st: &Rc<State>, family: &str) -> gtk::FontDialogButton {
    let filter = gtk::CustomFilter::new(|obj| {
        if let Some(f) = obj.downcast_ref::<pango::FontFamily>() {
            return f.is_monospace();
        }
        if let Some(f) = obj.downcast_ref::<pango::FontFace>() {
            return f.family().is_monospace();
        }
        true
    });
    let dialog = gtk::FontDialog::builder().title("Font family").modal(true).filter(&filter).build();
    let b = gtk::FontDialogButton::new(Some(dialog));
    b.set_level(gtk::FontLevel::Family);
    b.set_use_font(true);
    b.set_font_desc(&pango::FontDescription::from_string(family));
    let st = st.clone();
    b.connect_font_desc_notify(move |b| {
        if let Some(f) = b.font_desc().and_then(|d| d.family()) {
            let f = f.to_string();
            st.edit(|c| c.font.family = f);
        }
    });
    b
}

fn folder_entry(st: &Rc<State>, dir: &str) -> gtk::Box {
    let e = entry(st, dir, "Current directory", |c, v| c.terminal.working_directory = v);
    let pick = gtk::Button::from_icon_name("folder-open-symbolic");
    pick.set_tooltip_text(Some("Choose a folder"));
    let target = e.clone();
    pick.connect_clicked(move |b| {
        let dialog = gtk::FileDialog::builder().title("Working directory").modal(true).build();
        let current = target.text();
        if !current.is_empty() {
            dialog.set_initial_folder(Some(&gio::File::for_path(current.as_str())));
        }
        let win = b.root().and_downcast::<gtk::Window>();
        let target = target.clone();
        dialog.select_folder(win.as_ref(), gio::Cancellable::NONE, move |res| {
            if let Some(p) = res.ok().and_then(|f| f.path()) {
                target.set_text(&p.to_string_lossy());
            }
        });
    });
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    b.add_css_class("linked");
    b.append(&e);
    b.append(&pick);
    b
}

fn refresh_colors(st: &State, fields: &[ColorField]) {
    let cfg = st.cfg.borrow();
    st.syncing.set(true);
    for f in fields {
        f.button.set_rgba(&rgba((f.effective)(&cfg.palette)));
        f.reset.set_sensitive(cfg.colors.values.contains_key(f.key));
    }
    st.syncing.set(false);
}

fn colors_section(st: &Rc<State>, page: &gtk::Box) {
    let list = section(page, "Colors");
    let mut fields = Vec::new();
    for (key, title, hint, reset_tip, effective) in COLOR_SPECS {
        let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
        let reset = gtk::Button::from_icon_name("edit-undo-symbolic");
        reset.set_tooltip_text(Some(reset_tip));
        reset.add_css_class("flat");
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        b.append(&reset);
        b.append(&button);
        row(&list, title, hint, &b);
        fields.push(ColorField { key, button, reset, effective });
    }
    let fields = Rc::new(fields);
    refresh_colors(st, &fields);
    for f in fields.iter() {
        let key = f.key;
        let st1 = st.clone();
        let reset = f.reset.clone();
        f.button.connect_rgba_notify(move |b| {
            let v = hex(&b.rgba());
            st1.edit(|c| {
                c.colors.values.insert(key.to_string(), v);
            });
            if !st1.syncing.get() {
                reset.set_sensitive(true);
            }
        });
        let st2 = st.clone();
        let all = fields.clone();
        f.reset.connect_clicked(move |_| {
            if let Some(id) = st2.pending.take() {
                id.remove();
            }
            st2.cfg.borrow_mut().colors.values.remove(key);
            st2.write();
            if let Ok(fresh) = config::load() {
                *st2.cfg.borrow_mut() = fresh;
            }
            refresh_colors(&st2, &all);
        });
    }
}

fn page(st: &Rc<State>) -> gtk::Widget {
    let cfg = st.cfg.borrow().clone();
    let page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    page.set_margin_top(12);
    page.set_margin_bottom(24);
    page.set_margin_start(24);
    page.set_margin_end(24);
    page.append(&st.error);

    let font = section(&page, "Font");
    row(&font, "Font family", "Monospace fonts installed on the system.", &font_button(st, &cfg.font.family));
    row(
        &font,
        "Font size",
        "Logical pixels (4 to 128).",
        &spin(st, f64::from(cfg.font.size), (4.0, 128.0, 0.5), 1, |c, v| c.font.size = v as f32),
    );
    row(
        &font,
        "Line height",
        "Multiplier of the font size (1.0 to 3.0).",
        &spin(st, f64::from(cfg.font.line_height), (1.0, 3.0, 0.05), 2, |c, v| c.font.line_height = v as f32),
    );

    let window = section(&page, "Window");
    row(
        &window,
        "Window width",
        "In pixels; applied on next launch.",
        &spin(st, f64::from(cfg.window.width), (200.0, 10_000.0, 10.0), 0, |c, v| c.window.width = v as u32),
    );
    row(
        &window,
        "Window height",
        "In pixels; applied on next launch.",
        &spin(st, f64::from(cfg.window.height), (120.0, 10_000.0, 10.0), 0, |c, v| {
            c.window.height = v as u32
        }),
    );
    row(
        &window,
        "Padding",
        "Space between the border and the text (0 to 200).",
        &spin(st, f64::from(cfg.window.padding), (0.0, 200.0, 1.0), 0, |c, v| c.window.padding = v as f32),
    );
    let opacity = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.05);
    opacity.set_value(f64::from(cfg.window.opacity));
    opacity.set_digits(2);
    opacity.set_draw_value(true);
    opacity.set_value_pos(gtk::PositionType::Left);
    opacity.set_width_request(220);
    {
        let st = st.clone();
        opacity.connect_value_changed(move |s| {
            let v = s.value();
            st.edit(|c| c.window.opacity = v.clamp(0.0, 1.0) as f32);
        });
    }
    row(&window, "Background opacity", "0.0 (transparent) to 1.0 (opaque); text stays solid.", &opacity);
    row(
        &window,
        "Menu bar",
        "Show the menus at the top of the window.",
        &switch(st, cfg.window.toolbar, |c, v| c.window.toolbar = v),
    );

    let term = section(&page, "Terminal");
    row(
        &term,
        "Shell",
        "Empty uses $SHELL; accepts arguments, e.g. bash -l.",
        &entry(st, &cfg.terminal.shell, "$SHELL", |c, v| c.terminal.shell = v),
    );
    row(
        &term,
        "Working directory",
        "Empty = current directory.",
        &folder_entry(st, &cfg.terminal.working_directory),
    );
    row(
        &term,
        "Scrollback lines",
        "History kept per tab (up to 1,000,000).",
        &spin(st, cfg.terminal.scrollback as f64, (0.0, 1_000_000.0, 1000.0), 0, |c, v| {
            c.terminal.scrollback = v as usize
        }),
    );
    row(
        &term,
        "OSC 52 (clipboard)",
        "Programs may copy through OSC 52.",
        &switch(st, cfg.terminal.osc52, |c, v| c.terminal.osc52 = v),
    );
    row(
        &term,
        "Smart Ctrl+C / Ctrl+V",
        "Ctrl+C copies a selection, Ctrl+V pastes.",
        &switch(st, cfg.terminal.smart_copy_paste, |c, v| c.terminal.smart_copy_paste = v),
    );
    row(
        &term,
        "Visual bell",
        "Flash the window on BEL.",
        &switch(st, cfg.bell.visual, |c, v| c.bell.visual = v),
    );

    let cursor = section(&page, "Cursor");
    let shape = gtk::DropDown::from_strings(&["Block", "Underline", "Bar"]);
    shape.set_selected(match cfg.cursor.shape {
        CursorShape::Block => 0,
        CursorShape::Underline => 1,
        CursorShape::Bar => 2,
    });
    {
        let st = st.clone();
        shape.connect_selected_notify(move |d| {
            let s = match d.selected() {
                1 => CursorShape::Underline,
                2 => CursorShape::Bar,
                _ => CursorShape::Block,
            };
            st.edit(|c| c.cursor.shape = s);
        });
    }
    row(&cursor, "Cursor shape", "Block, underline or bar.", &shape);
    row(
        &cursor,
        "Blinking cursor",
        "Blink the cursor while idle.",
        &switch(st, cfg.cursor.blink, |c, v| c.cursor.blink = v),
    );
    row(
        &cursor,
        "Cursor trail",
        "Milliseconds of rest before a move animates (0 = off).",
        &spin(st, f64::from(cfg.cursor.trail), (0.0, 60_000.0, 10.0), 0, |c, v| c.cursor.trail = v as u32),
    );

    colors_section(st, &page);

    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&page)
        .vexpand(true)
        .build()
        .upcast()
}
