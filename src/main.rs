// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

use adw::prelude::*;
use gtk::{gio, glib};
mod preferences;

use preferences::SharedState;
use ptyxis_rust::dressing::{Dressing, DressingColors};
use ptyxis_rust::installed::discover_installed_palettes;
use ptyxis_rust::layout::{ClosePaneResult, Layout, LayoutNode, PaneId, SplitId, SplitOrientation};
use ptyxis_rust::palette::{import_palette, PaletteCatalog};
use ptyxis_rust::process::{scarf_for_shell_cached, Scarf, ScarfCache};
use ptyxis_rust::profile::{
    CursorBlinkMode, CursorShape, EraseBinding, ExitAction, PreserveDirectory, Profile,
};
use ptyxis_rust::session::{Session, TabSession};
use ptyxis_rust::settings::{
    installed_palette_dirs, profile_font_description, user_palette_dir, AppSettings,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use vte::prelude::*;

// A neutral development ID: this is a rewrite in progress, not an official
// GNOME release, and it must not collide with an installed Ptyxis.
const APP_ID: &str = "dev.ptyxis.Rust";
const APP_NAME: &str = "Ptyxis Rust";

/// Launch diagnostics: a global-shortcut launch has no terminal, so
/// stderr/journal alone cannot tell "shortcut never fired" from
/// "started and exited". Every launch (including a second launch that
/// only forwards to the primary instance) appends timestamped stage
/// lines to `~/.local/state/dev.ptyxis.Rust/launch.log`, mirrored to
/// stderr. Logging is best-effort: any failure is silently ignored and
/// must never break startup. The file rotates to `launch.log.old`
/// past 256 KiB so it stays bounded.
fn launch_log_path() -> PathBuf {
    // XDG state dir (glib 0.22 has no user_state_dir binding).
    let state_home = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".local").join("state"));
    state_home.join(APP_ID).join("launch.log")
}

fn launch_log(message: &str) {
    eprintln!("ptyxis-rust: {message}");
    let path = launch_log_path();
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    if let Ok(metadata) = std::fs::metadata(&path) {
        if metadata.len() > 256 * 1024 {
            let _ = std::fs::rename(&path, path.with_extension("log.old"));
        }
    }
    let timestamp = glib::DateTime::now_local()
        .and_then(|now| now.format("%Y-%m-%dT%H:%M:%S%z"))
        .map(|text| text.to_string())
        .unwrap_or_else(|_| "unknown-time".to_string());
    let line = format!("[{timestamp} pid={}] {message}\n", std::process::id());
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Panics on the startup path (release builds abort) must leave a
/// trace in launch.log, not just on a stderr nobody sees.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown location".to_string());
        let payload = if let Some(text) = info.payload().downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            "non-string panic payload".to_string()
        };
        launch_log(&format!("PANIC at {location}: {payload}"));
        previous(info);
    }));
}

#[derive(Debug, Clone)]
struct Options {
    working_directory: Option<PathBuf>,
    command: Vec<String>,
    restore_session: bool,
    standalone: bool,
    present: bool,
    gapplication_service: bool,
    import_palette: Option<PathBuf>,
    import_upstream: bool,
    apply_theme: bool,
    open_preferences: bool,
    preferences_page: Option<String>,
    tab_with_profile: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            working_directory: None,
            command: Vec::new(),
            restore_session: true,
            standalone: std::env::var_os("PTYXIS_RUST_STANDALONE").is_some(),
            present: false,
            gapplication_service: false,
            import_palette: None,
            import_upstream: false,
            apply_theme: false,
            open_preferences: false,
            preferences_page: None,
            tab_with_profile: None,
        }
    }
}

enum ParseResult {
    Run(Options),
    Exit(i32),
}

fn print_help() {
    println!(
        "{APP_NAME} {version}\n\nUsage: ptyxis-rust [OPTIONS] [-- COMMAND [ARGS...]]\n\nOptions:\n  -d, --working-directory DIR  Start in DIR\n      --no-restore             Do not restore or save the session layout\n      --standalone             Start a separate application instance\n      --present                Present the running instance's window (starting it if needed); intended for a global shortcut such as Meta+Return\n      --import-palette=FILE    Import a .palette file and exit\n      --import-ptyxis-profiles Import profiles from an installed Ptyxis and exit\n      --apply-ptyxis-theme     Apply the installed Ptyxis theme (default profile, palette, font, interface style) and exit\n      --preferences            Open Preferences on startup\n      --tab-with-profile=UUID  Start a tab with the given profile UUID\n  -h, --help                   Show this help\n      --version                Show version",
        version = env!("CARGO_PKG_VERSION")
    );
}

fn parse_options() -> ParseResult {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return ParseResult::Exit(0);
            }
            "--version" => {
                println!("{APP_NAME} {}", env!("CARGO_PKG_VERSION"));
                return ParseResult::Exit(0);
            }
            "--no-restore" => options.restore_session = false,
            "--standalone" => options.standalone = true,
            "--present" => options.present = true,
            // D-Bus activation (DBusActivatable desktop entry): the
            // service file starts us with this flag and GApplication
            // waits for an Activate call before building a window.
            "--gapplication-service" => options.gapplication_service = true,
            "--import-ptyxis-profiles" => options.import_upstream = true,
            "--apply-ptyxis-theme" => options.apply_theme = true,
            "--preferences" => options.open_preferences = true,
            "-d" | "--working-directory" => {
                let Some(dir) = args.next() else {
                    eprintln!("ptyxis-rust: --working-directory requires a directory");
                    return ParseResult::Exit(2);
                };
                options.working_directory = Some(PathBuf::from(dir));
            }
            "--" => {
                options.command = args.collect();
                break;
            }
            _ if arg.starts_with("--import-palette=") => {
                options.import_palette = Some(PathBuf::from(&arg["--import-palette=".len()..]));
            }
            _ if arg.starts_with("--tab-with-profile=") => {
                options.tab_with_profile = Some(arg["--tab-with-profile=".len()..].to_string());
            }
            _ if arg.starts_with("--preferences-page=") => {
                options.open_preferences = true;
                options.preferences_page = Some(arg["--preferences-page=".len()..].to_string());
            }
            _ if arg.starts_with("--working-directory=") => {
                options.working_directory =
                    Some(PathBuf::from(&arg["--working-directory=".len()..]));
            }
            _ => {
                eprintln!("ptyxis-rust: unknown option: {arg}");
                eprintln!("Try 'ptyxis-rust --help' for more information.");
                return ParseResult::Exit(2);
            }
        }
    }
    ParseResult::Run(options)
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn valid_cwd(path: &Path) -> PathBuf {
    if path.is_dir() {
        path.to_path_buf()
    } else {
        home_dir()
    }
}

fn shell_command() -> Vec<String> {
    if let Some(shell) = std::env::var_os("PTYXIS_RUST_SHELL") {
        let shell = shell.to_string_lossy().into_owned();
        if Path::new(&shell).is_file() {
            return vec![shell];
        }
    }
    if let Some(shell) = std::env::var_os("SHELL") {
        let shell = shell.to_string_lossy().into_owned();
        if Path::new(&shell).is_file() {
            return vec![shell];
        }
    }
    vec!["/bin/bash".to_string()]
}

fn session_path() -> PathBuf {
    glib::user_config_dir().join(APP_ID).join("session.json")
}

fn load_session() -> Option<Session> {
    let data = std::fs::read(session_path()).ok()?;
    let session: Session = serde_json::from_slice(&data).ok()?;
    session.is_supported().then_some(session)
}

fn schedule_malloc_trim() {
    // Return free heap pages after panes/tabs close. This is delayed so it
    // never runs on an input or resize path.
    glib::timeout_add_seconds_local_once(1, || unsafe {
        libc::malloc_trim(0);
    });
}

fn rgba(value: &str) -> Option<gtk::gdk::RGBA> {
    gtk::gdk::RGBA::parse(value).ok()
}

/// Upstream zoom levels -14..=14; each step multiplies by sqrt(1.2).
fn zoom_scale(level: i32) -> f64 {
    1.2f64.powf(level.clamp(-14, 14) as f64 / 2.0)
}

fn command_for_profile(profile: &Profile, explicit: Option<Vec<String>>) -> Vec<String> {
    if let Some(command) = explicit {
        if !command.is_empty() {
            return command;
        }
    }
    if profile.use_custom_command && !profile.custom_command.trim().is_empty() {
        if let Ok(argv) = glib::shell_parse_argv(&profile.custom_command) {
            let argv: Vec<String> = argv
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            if !argv.is_empty() {
                return argv;
            }
        }
    }
    let mut command = shell_command();
    if profile.login_shell {
        if let Some(shell) = command.first_mut() {
            if let Some(name) = Path::new(shell).file_name() {
                *shell = format!("-{}", name.to_string_lossy());
            }
        }
        // VTE spawns argv[0] as the program; keep the real path in a wrapper
        // only when needed by using the shell's login flag instead.
        let shell = shell_command().remove(0);
        command = vec![shell, "-l".to_string()];
    }
    command
}

fn cwd_for_profile(profile: &Profile, inherited: &Path, explicit: Option<&Path>) -> PathBuf {
    if let Some(path) = explicit {
        return valid_cwd(path);
    }
    if profile.preserve_directory == PreserveDirectory::Never
        || profile.preserve_directory == PreserveDirectory::Safe
            && profile.use_custom_command
            && !profile.custom_command.trim().is_empty()
    {
        if !profile.initial_directory.trim().is_empty() {
            return valid_cwd(Path::new(&profile.initial_directory));
        }
        return home_dir();
    }
    valid_cwd(inherited)
}

fn initial_cwd_for_profile(profile: &Profile, fallback: &Path) -> PathBuf {
    if !profile.initial_directory.trim().is_empty() {
        valid_cwd(Path::new(&profile.initial_directory))
    } else {
        valid_cwd(fallback)
    }
}

struct Pane {
    terminal: vte::Terminal,
    scrolled: gtk::ScrolledWindow,
    cwd: RefCell<PathBuf>,
    title: RefCell<String>,
    profile_uuid: RefCell<String>,
    command: RefCell<Vec<String>>,
    /// Shell/custom-command pid from the VTE spawn callback, for
    /// foreground-process (superuser/remote scarf) tracking.
    child_pid: Cell<Option<i32>>,
}

impl Pane {
    fn display_title(&self) -> String {
        let title = self.title.borrow();
        if !title.trim().is_empty() {
            return title.clone();
        }
        let cwd = self.cwd.borrow();
        cwd.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Terminal".to_string())
    }
}

struct TabState {
    page: RefCell<Option<adw::TabPage>>,
    /// Upstream zoom level: -14..=14, scale = 1.2^(level/2), per tab.
    zoom_level: Cell<i32>,
    holder: gtk::Box,
    layout: RefCell<Layout>,
    panes: RefCell<HashMap<PaneId, Rc<Pane>>>,
    split_widgets: RefCell<HashMap<SplitId, gtk::Paned>>,
    window: Weak<WindowState>,
    /// Last (title, cwd tooltip) pushed to the TabPage. Title/cwd
    /// signals fire on every prompt; re-setting identical strings
    /// still invalidates the tab bar layout each time.
    last_tab_title: RefCell<Option<(String, String)>>,
}

impl TabState {
    fn focused_pane(&self) -> Option<Rc<Pane>> {
        let focused = self.layout.borrow().focused();
        self.panes.borrow().get(&focused).cloned()
    }

    fn update_title(&self) {
        let Some(pane) = self.focused_pane() else {
            return;
        };
        let page = self.page.borrow().clone();
        if let Some(page) = page {
            let title = pane.display_title();
            let cwd = pane.cwd.borrow().to_string_lossy().into_owned();
            let unchanged = self
                .last_tab_title
                .borrow()
                .as_ref()
                .is_some_and(|(last_title, last_cwd)| *last_title == title && *last_cwd == cwd);
            if !unchanged {
                page.set_title(&title);
                page.set_tooltip(&cwd);
                *self.last_tab_title.borrow_mut() = Some((title, cwd));
            }
        }
        if let Some(window) = self.window.upgrade() {
            window.update_window_title();
        }
    }

    fn focus_pane(&self, pane_id: PaneId, grab: bool) {
        if !self.layout.borrow_mut().set_focused(pane_id) {
            return;
        }
        self.update_title();
        if grab {
            let pane = self.panes.borrow().get(&pane_id).cloned();
            if let Some(pane) = pane {
                glib::timeout_add_local_once(std::time::Duration::from_millis(10), move || {
                    pane.terminal.grab_focus();
                });
            }
        }
        if let Some(window) = self.window.upgrade() {
            window.queue_dressing_update();
            window.save_session();
        }
    }

    fn rebuild(&self) {
        // Detach every pane first. The VTE widgets and their PTYs survive;
        // only the GtkPaned containers are recreated from the model.
        // Snapshot first: unparenting emits GTK signals whose callbacks may
        // touch the pane map; never iterate it under a borrow.
        // Clear old Paned children through the Paned API first. Directly
        // unparenting a Paned child leaves the Paned holding a stale
        // child pointer; when the old Paned is disposed a frame later it
        // unparents the widget again, wherever it was reparented to —
        // after close-pane that left the remaining pane parentless,
        // unmapped, and dead to input.
        let old_split_widgets = std::mem::take(&mut *self.split_widgets.borrow_mut());
        for paned in old_split_widgets.values() {
            paned.set_start_child(gtk::Widget::NONE);
            paned.set_end_child(gtk::Widget::NONE);
        }
        drop(old_split_widgets);
        let panes: Vec<Rc<Pane>> = self.panes.borrow().values().cloned().collect();
        for pane in panes {
            if pane.scrolled.parent().is_some() {
                pane.scrolled.unparent();
            }
        }
        while let Some(child) = self.holder.first_child() {
            self.holder.remove(&child);
        }

        // Clone the model before building widgets: Paned construction and
        // position notifications can re-enter the layout borrow.
        let layout = self.layout.borrow().clone();
        let root_widget = if let Some(maximized) = layout.maximized() {
            let pane = self.panes.borrow().get(&maximized).cloned();
            pane.map(|pane| pane.scrolled.clone().upcast::<gtk::Widget>())
        } else {
            Some(self.build_node(layout.root()))
        };

        if let Some(widget) = root_widget {
            widget.set_hexpand(true);
            widget.set_vexpand(true);
            self.holder.append(&widget);
        }
        self.schedule_paned_positions();
        // Reparented VTE widgets can come back with a stale allocation
        // and no focus (blank pane, dead input after close-pane).
        // Force a resize pass and re-grab focus for the focused pane.
        self.holder.queue_resize();
        let panes: Vec<Rc<Pane>> = self.panes.borrow().values().cloned().collect();
        for pane in panes {
            pane.scrolled.queue_resize();
            pane.terminal.queue_resize();
            pane.terminal.queue_draw();
        }
        if let Some(pane) = self.focused_pane() {
            // The previously focused widget may have just been destroyed
            // (close-pane); a single idle grab can race its teardown.
            let frames = Rc::new(Cell::new(0));
            self.holder.add_tick_callback(move |holder, _| {
                pane.terminal.grab_focus();
                let next = frames.get() + 1;
                frames.set(next);
                if next >= 5 {
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        }
        self.update_title();
    }

    fn build_node(&self, node: &LayoutNode) -> gtk::Widget {
        match node {
            LayoutNode::Leaf { pane } => self
                .panes
                .borrow()
                .get(pane)
                .map(|pane| pane.scrolled.clone().upcast::<gtk::Widget>())
                .unwrap_or_else(|| gtk::Label::new(Some("Missing pane")).upcast()),
            LayoutNode::Split {
                id,
                orientation,
                first,
                second,
                ..
            } => {
                let gtk_orientation = match orientation {
                    SplitOrientation::Horizontal => gtk::Orientation::Horizontal,
                    SplitOrientation::Vertical => gtk::Orientation::Vertical,
                };
                let paned = gtk::Paned::new(gtk_orientation);
                paned.set_wide_handle(true);
                paned.set_resize_start_child(true);
                paned.set_resize_end_child(true);
                paned.set_shrink_start_child(false);
                paned.set_shrink_end_child(false);
                paned.set_start_child(Some(&self.build_node(first)));
                paned.set_end_child(Some(&self.build_node(second)));

                let split_id = *id;
                let orientation = *orientation;
                let weak_tab = self
                    .window
                    .upgrade()
                    .and_then(|window| window.find_tab_weak(self));
                if let Some(weak_tab) = weak_tab {
                    paned.connect_position_notify(move |paned| {
                        let Some(tab) = weak_tab.upgrade() else {
                            return;
                        };
                        let extent = match orientation {
                            SplitOrientation::Horizontal => paned.width(),
                            SplitOrientation::Vertical => paned.height(),
                        };
                        let position = paned.position();
                        if extent > 0 && position > 0 && position < extent {
                            let ratio = position as f64 / extent as f64;
                            let mut layout = tab.layout.borrow_mut();
                            if layout
                                .ratio(split_id)
                                .map(|old| (old - ratio).abs() > 0.001)
                                .unwrap_or(false)
                            {
                                layout.set_ratio(split_id, ratio);
                                drop(layout);
                                if let Some(window) = tab.window.upgrade() {
                                    window.save_session();
                                }
                            }
                        }
                    });
                }
                self.split_widgets
                    .borrow_mut()
                    .insert(split_id, paned.clone());
                paned.upcast()
            }
        }
    }

    fn schedule_paned_positions(&self) {
        if self.split_widgets.borrow().is_empty() {
            return;
        }
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let Some(weak_tab) = window.find_tab_weak(self) else {
            return;
        };
        let frames = Rc::new(Cell::new(0));
        self.holder.add_tick_callback(move |_, _| {
            let Some(tab) = weak_tab.upgrade() else {
                return glib::ControlFlow::Break;
            };
            tab.apply_paned_positions();
            let next = frames.get() + 1;
            frames.set(next);
            if next >= 3 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn apply_paned_positions(&self) {
        // Snapshot ratios and widgets, then drop both borrows:
        // set_position emits position-notify, whose handler mutably borrows
        // the layout. Holding either borrow here was a re-entrancy panic
        // waiting to happen.
        let layout = self.layout.borrow().clone();
        let widgets: Vec<(SplitId, gtk::Paned)> = self
            .split_widgets
            .borrow()
            .iter()
            .map(|(id, paned)| (*id, paned.clone()))
            .collect();
        for (split_id, paned) in widgets {
            let Some(ratio) = layout.ratio(split_id) else {
                continue;
            };
            let extent = match paned.orientation() {
                gtk::Orientation::Horizontal => paned.width(),
                _ => paned.height(),
            };
            if extent > 0 {
                let position = ((extent as f64) * ratio).round() as i32;
                if (paned.position() - position).abs() > 1 {
                    paned.set_position(position);
                }
            }
        }
    }

    fn split_focused(self: &Rc<Self>, orientation: SplitOrientation) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let (cwd, profile_uuid) = self
            .focused_pane()
            .map(|pane| {
                (
                    pane.cwd.borrow().clone(),
                    pane.profile_uuid.borrow().clone(),
                )
            })
            .unwrap_or_else(|| {
                (
                    home_dir(),
                    window
                        .shared
                        .settings
                        .borrow()
                        .profiles
                        .default_uuid()
                        .to_string(),
                )
            });
        let profile = window.profile(&profile_uuid);
        let cwd = cwd_for_profile(&profile, &cwd, None);
        let new_pane_id = self.layout.borrow_mut().split_focused(orientation);
        let pane = window.create_pane(self, new_pane_id, cwd, None, profile_uuid);
        self.panes.borrow_mut().insert(new_pane_id, pane);
        self.rebuild();
        self.focus_pane(new_pane_id, true);
        window.save_session();
    }

    fn close_pane(self: &Rc<Self>, pane_id: PaneId) {
        let result = self.layout.borrow_mut().close_pane(pane_id);
        match result {
            ClosePaneResult::Closed { focus } => {
                let removed_pane = self.panes.borrow_mut().remove(&pane_id);
                drop(removed_pane);
                self.rebuild();
                self.focus_pane(focus, true);
                schedule_malloc_trim();
                if let Some(window) = self.window.upgrade() {
                    window.save_session();
                }
            }
            ClosePaneResult::LastPane => {
                if let Some(window) = self.window.upgrade() {
                    window.close_tab(self);
                }
            }
            ClosePaneResult::NotFound => {}
        }
    }
}

thread_local! {
    // GTK widgets and action closures only hold weak references to the Rust
    // state. Keep each window state alive until its GtkWindow is destroyed.
    static WINDOWS: RefCell<Vec<Rc<WindowState>>> = const { RefCell::new(Vec::new()) };
}

struct WindowState {
    app: adw::Application,
    window: adw::ApplicationWindow,
    tab_view: adw::TabView,
    window_title: adw::WindowTitle,
    tabs: RefCell<Vec<Rc<TabState>>>,
    shared: SharedState,
    preferences: RefCell<Option<adw::PreferencesWindow>>,
    toast_overlay: adw::ToastOverlay,
    dressing_provider: gtk::CssProvider,
    dressing_class: String,
    dressing_queued: Cell<bool>,
    /// Last CSS handed to the dressing provider. Focus/tab switches
    /// queue a dressing update even when the focused profile (and
    /// therefore the CSS) is unchanged; reloading identical CSS makes
    /// GTK re-parse it and invalidate styles for the whole window.
    last_dressing_css: RefCell<Option<String>>,
    /// Last (title, cwd subtitle) pushed to the header/window.
    last_window_title: RefCell<Option<(String, String)>>,
    scarf: Cell<Scarf>,
    scarf_cache: RefCell<ScarfCache>,
    settings_apply_queued: Cell<bool>,
    primary_button: gtk::MenuButton,
    profiles_button: gtk::Button,
    find_revealer: gtk::Revealer,
    find_entry: gtk::SearchEntry,
    find_match_case: gtk::CheckButton,
    find_whole_words: gtk::CheckButton,
    find_use_regex: gtk::CheckButton,
    save_session: bool,
    save_pending: Cell<bool>,
    focus_grace_until: Cell<Instant>,
}

impl WindowState {
    fn find_tab_weak(&self, tab: &TabState) -> Option<Weak<TabState>> {
        self.tabs
            .borrow()
            .iter()
            .find(|candidate| std::ptr::eq(candidate.as_ref(), tab))
            .map(Rc::downgrade)
    }

    fn selected_tab(&self) -> Option<Rc<TabState>> {
        let page = self.tab_view.selected_page()?;
        self.tabs
            .borrow()
            .iter()
            .find(|tab| tab.page.borrow().as_ref() == Some(&page))
            .cloned()
    }

    fn update_window_title(&self) {
        let (title, cwd) = match self.selected_tab().and_then(|tab| tab.focused_pane()) {
            Some(pane) => (
                pane.display_title(),
                pane.cwd.borrow().to_string_lossy().into_owned(),
            ),
            None => (APP_NAME.to_string(), String::new()),
        };
        let unchanged = self
            .last_window_title
            .borrow()
            .as_ref()
            .is_some_and(|(last_title, last_cwd)| *last_title == title && *last_cwd == cwd);
        if unchanged {
            return;
        }
        self.window_title.set_title(&title);
        self.window_title.set_subtitle(&cwd);
        self.window.set_title(Some(&title));
        *self.last_window_title.borrow_mut() = Some((title, cwd));
    }

    fn profile(&self, uuid: &str) -> Profile {
        self.shared
            .settings
            .borrow()
            .profiles
            .get_or_default(uuid)
            .clone()
    }

    fn apply_profile_to_pane(&self, pane: &Pane) {
        let profile_uuid = pane.profile_uuid.borrow().clone();
        let profile = self.profile(&profile_uuid);
        self.apply_profile(&pane.terminal, &profile);
        let scrollbar_policy = self
            .shared
            .settings
            .borrow()
            .general
            .scrollbar_policy
            .clone();
        let policy = match scrollbar_policy.as_str() {
            "never" => gtk::PolicyType::Never,
            "always" => gtk::PolicyType::Always,
            _ => gtk::PolicyType::Automatic,
        };
        pane.scrolled.set_vscrollbar_policy(policy);
    }

    fn apply_profile(&self, terminal: &vte::Terminal, profile: &Profile) {
        terminal.set_scrollback_lines(if profile.limit_scrollback {
            profile.scrollback_lines as i64
        } else {
            -1
        });
        terminal.set_scroll_on_keystroke(profile.scroll_on_keystroke);
        terminal.set_scroll_on_output(profile.scroll_on_output);
        terminal.set_audible_bell(profile.audible_bell);
        terminal.set_bold_is_bright(profile.bold_is_bright);
        terminal.set_cursor_shape(match profile.cursor_shape {
            CursorShape::Block => vte::CursorShape::Block,
            CursorShape::IBeam => vte::CursorShape::Ibeam,
            CursorShape::Underline => vte::CursorShape::Underline,
        });
        terminal.set_cursor_blink_mode(match profile.cursor_blink_mode {
            CursorBlinkMode::System => vte::CursorBlinkMode::System,
            CursorBlinkMode::On => vte::CursorBlinkMode::On,
            CursorBlinkMode::Off => vte::CursorBlinkMode::Off,
        });
        terminal.set_backspace_binding(match profile.backspace_binding {
            EraseBinding::Auto => vte::EraseBinding::Auto,
            EraseBinding::AsciiBackspace => vte::EraseBinding::AsciiBackspace,
            EraseBinding::AsciiDelete => vte::EraseBinding::AsciiDelete,
            EraseBinding::DeleteSequence => vte::EraseBinding::DeleteSequence,
            EraseBinding::Tty => vte::EraseBinding::Tty,
        });
        terminal.set_delete_binding(match profile.delete_binding {
            EraseBinding::Auto => vte::EraseBinding::Auto,
            EraseBinding::AsciiBackspace => vte::EraseBinding::AsciiBackspace,
            EraseBinding::AsciiDelete => vte::EraseBinding::AsciiDelete,
            EraseBinding::DeleteSequence => vte::EraseBinding::DeleteSequence,
            EraseBinding::Tty => vte::EraseBinding::Tty,
        });
        terminal.set_cell_width_scale(profile.cell_width_scale);
        terminal.set_cell_height_scale(profile.cell_height_scale);
        terminal.set_cjk_ambiguous_width(profile.cjk_ambiguous_width);
        let (text_blink_mode, disable_padding) = {
            let settings = self.shared.settings.borrow();
            (
                settings.general.text_blink_mode.clone(),
                settings.general.disable_padding,
            )
        };
        if disable_padding {
            terminal.remove_css_class("padded");
        } else {
            terminal.add_css_class("padded");
        }
        terminal.set_text_blink_mode(match text_blink_mode.as_str() {
            "never" => vte::TextBlinkMode::Never,
            "focused" => vte::TextBlinkMode::Focused,
            "unfocused" => vte::TextBlinkMode::Unfocused,
            _ => vte::TextBlinkMode::Always,
        });

        // Font: the system monospace font (org.gnome.desktop.interface)
        // for use-system-font profiles, otherwise the profile font. Zoom
        // is VTE font scale (upstream semantics), applied per tab.
        let description =
            gtk::pango::FontDescription::from_string(&profile_font_description(profile));
        terminal.set_font(Some(&description));
        terminal.set_font_scale(zoom_scale(self.zoom_level_for(terminal)));

        let palette = self.shared.palette(&profile.palette);
        let variant = palette.variant(adw::StyleManager::default().is_dark());
        let foreground = rgba(&variant.foreground).unwrap_or_else(|| gtk::gdk::RGBA::BLACK);
        let mut background = rgba(&variant.background).unwrap_or_else(|| gtk::gdk::RGBA::WHITE);
        // The window dressing paints palette background at profile
        // opacity exactly once. VTE must not stack its own alpha over
        // it (that double blend over an opaque window was the old
        // near-black translucent look).
        background.set_alpha(0.0);
        let colors: Vec<gtk::gdk::RGBA> = variant
            .colors
            .iter()
            .map(|color| rgba(color).unwrap_or(foreground))
            .collect();
        let color_refs: Vec<&gtk::gdk::RGBA> = colors.iter().collect();
        terminal.set_colors(Some(&foreground), Some(&background), &color_refs);
        terminal.set_color_cursor(variant.cursor_background.as_deref().and_then(rgba).as_ref());
        terminal.set_color_cursor_foreground(
            variant.cursor_foreground.as_deref().and_then(rgba).as_ref(),
        );
        terminal.set_color_highlight(
            variant
                .highlight_background
                .as_deref()
                .and_then(rgba)
                .as_ref(),
        );
        terminal.set_color_highlight_foreground(
            variant
                .highlight_foreground
                .as_deref()
                .and_then(rgba)
                .as_ref(),
        );
        if !profile.allow_bold {
            // Current VTE no longer exposes allow-bold. Pinning the bold
            // color to the foreground is only an approximation and is
            // recorded as partial parity.
            terminal.set_color_bold(Some(&foreground));
        } else {
            terminal.set_color_bold(None);
        }
    }

    fn zoom_level_for(&self, terminal: &vte::Terminal) -> i32 {
        let tabs: Vec<Rc<TabState>> = self.tabs.borrow().clone();
        for tab in tabs {
            let panes: Vec<Rc<Pane>> = tab.panes.borrow().values().cloned().collect();
            if panes.iter().any(|pane| &pane.terminal == terminal) {
                return tab.zoom_level.get();
            }
        }
        0
    }

    fn set_tab_zoom(&self, tab: &Rc<TabState>, level: i32) {
        tab.zoom_level.set(level.clamp(-14, 14));
        let panes: Vec<Rc<Pane>> = tab.panes.borrow().values().cloned().collect();
        for pane in panes {
            pane.terminal
                .set_font_scale(zoom_scale(tab.zoom_level.get()));
        }
    }

    fn zoom_selected_tab(&self, delta: i32) {
        if let Some(tab) = self.selected_tab() {
            let level = tab.zoom_level.get() + delta;
            self.set_tab_zoom(&tab, level);
        }
    }

    /// Upstream Ctrl+C semantics: the copy action is disabled when the
    /// focused terminal has no selection, so the accelerator does not
    /// consume the key and VTE delivers ^C (SIGINT) to the shell. With a
    /// selection the action is enabled and Ctrl+C copies.
    fn update_copy_action(&self) {
        let has_selection = self
            .selected_tab()
            .and_then(|tab| tab.focused_pane())
            .map(|pane| pane.terminal.has_selection())
            .unwrap_or(false);
        if let Some(action) = self
            .window
            .lookup_action("copy")
            .and_then(|action| action.downcast::<gio::SimpleAction>().ok())
        {
            action.set_enabled(has_selection);
        }
    }

    fn focused_terminal(&self) -> Option<vte::Terminal> {
        self.selected_tab()
            .and_then(|tab| tab.focused_pane())
            .map(|pane| pane.terminal.clone())
    }

    fn update_find(&self, direction: i32) {
        let Some(terminal) = self.focused_terminal() else {
            return;
        };
        let text = self.find_entry.text().to_string();
        if text.is_empty() {
            terminal.search_set_regex(None, 0);
            return;
        }
        // PCRE2 flags, as upstream find bar: MULTILINE always, CASELESS
        // unless Match Case. Literal text unless Use Regex.
        const PCRE2_CASELESS: u32 = 0x0000_0008;
        const PCRE2_MULTILINE: u32 = 0x0000_0400;
        let mut flags = PCRE2_MULTILINE;
        if !self.find_match_case.is_active() {
            flags |= PCRE2_CASELESS;
        }
        let mut query = if self.find_use_regex.is_active() {
            text
        } else {
            // Literal search: escape PCRE2 metacharacters.
            let mut escaped = String::with_capacity(text.len());
            for ch in text.chars() {
                if "\\.^$|()[]{}*+?".contains(ch) {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
            escaped
        };
        if self.find_whole_words.is_active() {
            query = format!(r"\b{query}\b");
        }
        match vte::Regex::for_search(&query, flags) {
            Ok(regex) => {
                terminal.search_set_regex(Some(&regex), 0);
                terminal.search_set_wrap_around(true);
                if direction < 0 {
                    terminal.search_find_previous();
                } else if direction > 0 {
                    terminal.search_find_next();
                }
            }
            Err(_) => terminal.search_set_regex(None, 0),
        }
    }

    fn present_find(&self) {
        self.find_revealer.set_reveal_child(true);
        self.find_entry.grab_focus();
        self.find_entry.select_region(0, -1);
        self.update_find(0);
    }

    fn dismiss_find(&self) {
        self.find_revealer.set_reveal_child(false);
        if let Some(terminal) = self.focused_terminal() {
            terminal.search_set_regex(None, 0);
            terminal.grab_focus();
        }
    }

    /// Coalesce bursts of Preferences edits (spin rows and sliders
    /// fire per step while dragging) into one apply on idle instead
    /// of re-applying font/colors to every pane per step. Live
    /// preview still lands within the same frame.
    fn queue_apply_settings(self: &Rc<Self>) {
        if self.settings_apply_queued.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(state) = weak.upgrade() {
                state.settings_apply_queued.set(false);
                state.apply_settings_to_all();
            }
        });
    }

    fn apply_settings_to_all(&self) {
        let style = self
            .shared
            .settings
            .borrow()
            .general
            .interface_style
            .clone();
        adw::StyleManager::default().set_color_scheme(match style.as_str() {
            "light" => adw::ColorScheme::ForceLight,
            "dark" => adw::ColorScheme::ForceDark,
            _ => adw::ColorScheme::Default,
        });
        // Snapshot tabs/panes: applying settings emits GTK/VTE signals
        // whose callbacks may close tabs/panes or borrow settings again.
        let tabs: Vec<Rc<TabState>> = self.tabs.borrow().clone();
        for tab in tabs {
            let panes: Vec<Rc<Pane>> = tab.panes.borrow().values().cloned().collect();
            for pane in panes {
                // Reassign panes whose profile was deleted.
                let profile_uuid = pane.profile_uuid.borrow().clone();
                let exists = self
                    .shared
                    .settings
                    .borrow()
                    .profiles
                    .get(&profile_uuid)
                    .is_some();
                if !exists {
                    let default_uuid = self
                        .shared
                        .settings
                        .borrow()
                        .profiles
                        .default_uuid()
                        .to_string();
                    *pane.profile_uuid.borrow_mut() = default_uuid;
                }
                self.apply_profile_to_pane(&pane);
            }
            tab.update_title();
        }
        self.update_window_title();
        self.queue_dressing_update();
    }

    /// Recompute this window's dressing from the focused pane's profile.
    /// All state is snapshotted and every RefCell borrow dropped before
    /// touching GTK CSS/classes, whose callbacks may re-enter.
    fn update_dressing(&self) {
        let profile_uuid = self.focused_profile_uuid();
        let profile = self.profile(&profile_uuid);
        let palette = self.shared.palette(&profile.palette);
        let blur_background = self.shared.settings.borrow().general.blur_background;
        let dark = adw::StyleManager::default().is_dark();
        let dressing = Dressing {
            css_class: self.dressing_class.clone(),
            colors: DressingColors::from_palette(&palette, dark),
            opacity: profile.opacity,
            blur_background,
            supports_custom_properties: gtk::major_version() > 4 || gtk::minor_version() >= 16,
            supports_backdrop_filter: gtk::major_version() > 4 || gtk::minor_version() >= 24,
        };
        let transparent = dressing.transparent();
        let css = dressing.css();
        if transparent {
            self.window.add_css_class("transparent-background");
        } else {
            self.window.remove_css_class("transparent-background");
        }
        if blur_background {
            self.window.add_css_class("blur-background");
        } else {
            self.window.remove_css_class("blur-background");
        }
        // Comparing the generated CSS (not just the profile id) keeps
        // this safe when a palette file or the system style changes
        // under the same profile: any real change produces new CSS.
        let unchanged = self
            .last_dressing_css
            .borrow()
            .as_deref()
            .is_some_and(|last| last == css);
        if !unchanged {
            self.dressing_provider.load_from_string(&css);
            *self.last_dressing_css.borrow_mut() = Some(css);
        }
    }

    /// Coalesce dressing updates on idle: profile/palette/opacity edits
    /// and focus changes can arrive in bursts, and reloading CSS for
    /// each one would flicker and risk re-entrant borrows.
    fn queue_dressing_update(&self) {
        if self.dressing_queued.replace(true) {
            return;
        }
        let weak = WINDOWS.with(|windows| {
            windows
                .borrow()
                .iter()
                .find(|candidate| std::ptr::eq(candidate.as_ref(), self))
                .map(Rc::downgrade)
        });
        let Some(weak) = weak else {
            // Not registered yet (initial build): apply synchronously.
            self.dressing_queued.set(false);
            self.update_dressing();
            return;
        };
        glib::idle_add_local_once(move || {
            if let Some(state) = weak.upgrade() {
                state.dressing_queued.set(false);
                state.update_dressing();
            }
        });
    }

    /// Poll the focused pane's foreground process group and toggle the
    /// superuser/remote scarf classes on the window. Upstream tracks
    /// this in its agent; here a 500ms poll walks only the focused
    /// pane's descendant tree (never all of /proc), skips inactive
    /// windows while Normal, and only touches CSS on state change.
    fn update_scarf(&self) {
        let scarf = match self
            .selected_tab()
            .and_then(|tab| tab.focused_pane())
            .and_then(|pane| pane.child_pid.get())
        {
            Some(pid) => scarf_for_shell_cached(pid, &mut self.scarf_cache.borrow_mut()),
            None => Scarf::Normal,
        };
        if self.scarf.replace(scarf) == scarf {
            return;
        }
        match scarf {
            Scarf::Superuser => {
                self.window.add_css_class("superuser");
                self.window.remove_css_class("remote");
            }
            Scarf::Remote => {
                self.window.add_css_class("remote");
                self.window.remove_css_class("superuser");
            }
            Scarf::Normal => {
                self.window.remove_css_class("superuser");
                self.window.remove_css_class("remote");
            }
        }
    }

    fn focused_profile_uuid(&self) -> String {
        self.selected_tab()
            .and_then(|tab| tab.focused_pane())
            .map(|pane| pane.profile_uuid.borrow().clone())
            .unwrap_or_else(|| {
                self.shared
                    .settings
                    .borrow()
                    .profiles
                    .default_uuid()
                    .to_string()
            })
    }

    fn create_pane(
        self: &Rc<Self>,
        tab: &Rc<TabState>,
        pane_id: PaneId,
        cwd: PathBuf,
        explicit_command: Option<Vec<String>>,
        profile_uuid: String,
    ) -> Rc<Pane> {
        let cwd = valid_cwd(&cwd);
        let profile = self.profile(&profile_uuid);
        let profile_uuid = profile.uuid.clone();
        let command = command_for_profile(&profile, explicit_command);
        let terminal = vte::Terminal::new();
        terminal.set_mouse_autohide(true);
        terminal.set_allow_hyperlink(true);
        terminal.set_enable_fallback_scrolling(false);
        terminal.set_scroll_unit_is_pixels(true);
        terminal.set_hexpand(true);
        terminal.set_vexpand(true);
        terminal.set_focusable(true);

        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            .child(&terminal)
            .build();
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        scrolled.set_focusable(false);

        let pane = Rc::new(Pane {
            terminal: terminal.clone(),
            scrolled,
            cwd: RefCell::new(cwd.clone()),
            title: RefCell::new(String::new()),
            profile_uuid: RefCell::new(profile_uuid),
            command: RefCell::new(command.clone()),
            child_pid: Cell::new(None),
        });
        self.apply_profile_to_pane(&pane);

        let weak_tab = Rc::downgrade(tab);
        let focus_controller = gtk::EventControllerFocus::new();
        focus_controller.connect_enter(move |_| {
            if let Some(tab) = weak_tab.upgrade() {
                let in_grace = tab
                    .window
                    .upgrade()
                    .map(|window| Instant::now() < window.focus_grace_until.get())
                    .unwrap_or(false);
                if in_grace && tab.layout.borrow().focused() != pane_id {
                    if let Some(pane) = tab.focused_pane() {
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(10),
                            move || {
                                pane.terminal.grab_focus();
                            },
                        );
                    }
                    return;
                }
                tab.focus_pane(pane_id, false);
            }
        });
        terminal.add_controller(focus_controller);

        // Ctrl+scroll zoom, upstream semantics: with Ctrl held the scroll
        // is always consumed; it zooms this pane's tab only when
        // enable-zoom-scroll-ctrl is on. Plain scroll is untouched.
        {
            let weak_tab = Rc::downgrade(tab);
            let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
            let scroll_weak = scroll.downgrade();
            scroll.connect_scroll_begin(move |scroll| {
                if scroll
                    .current_event_state()
                    .contains(gtk::gdk::ModifierType::CONTROL_MASK)
                {
                    scroll.set_flags(
                        gtk::EventControllerScrollFlags::VERTICAL
                            | gtk::EventControllerScrollFlags::DISCRETE,
                    );
                }
            });
            scroll.connect_scroll_end(move |scroll| {
                scroll.set_flags(gtk::EventControllerScrollFlags::VERTICAL);
            });
            scroll.connect_scroll(move |scroll, _dx, dy| {
                if !scroll
                    .current_event_state()
                    .contains(gtk::gdk::ModifierType::CONTROL_MASK)
                {
                    return glib::Propagation::Proceed;
                }
                if let Some(tab) = weak_tab.upgrade() {
                    if let Some(window) = tab.window.upgrade() {
                        let enabled = window
                            .shared
                            .settings
                            .borrow()
                            .general
                            .enable_zoom_scroll_ctrl;
                        if enabled && dy != 0.0 {
                            let delta = if dy < 0.0 { 1 } else { -1 };
                            let level = tab.zoom_level.get() + delta;
                            window.set_tab_zoom(&tab, level);
                        }
                    }
                }
                let _ = &scroll_weak;
                glib::Propagation::Stop
            });
            terminal.add_controller(scroll);
        }

        {
            let weak_tab = Rc::downgrade(tab);
            terminal.connect_selection_changed(move |_| {
                if let Some(window) = weak_tab.upgrade().and_then(|tab| tab.window.upgrade()) {
                    window.update_copy_action();
                }
            });
        }

        let weak_tab = Rc::downgrade(tab);
        terminal.connect_window_title_changed(move |terminal| {
            let Some(tab) = weak_tab.upgrade() else {
                return;
            };
            let pane = tab.panes.borrow().get(&pane_id).cloned();
            if let Some(pane) = pane {
                let ignore_title = tab
                    .window
                    .upgrade()
                    .map(|window| {
                        let general = window.shared.settings.borrow().general.clone();
                        general.ignore_osc_title || general.disable_dynamic_title
                    })
                    .unwrap_or(false);
                if ignore_title {
                    return;
                }
                *pane.title.borrow_mut() = terminal
                    .window_title()
                    .map(|title| title.to_string())
                    .unwrap_or_default();
                tab.update_title();
            }
        });

        let weak_tab = Rc::downgrade(tab);
        terminal.connect_current_directory_uri_changed(move |terminal| {
            let Some(tab) = weak_tab.upgrade() else {
                return;
            };
            let Some(uri) = terminal.current_directory_uri() else {
                return;
            };
            let uri = uri.to_string();
            if !(uri.starts_with("file:///") || uri.starts_with("file://localhost/")) {
                return;
            }
            let Some(path) = gio::File::for_uri(&uri).path() else {
                return;
            };
            if !path.is_dir() {
                return;
            }
            let pane = tab.panes.borrow().get(&pane_id).cloned();
            if let Some(pane) = pane {
                *pane.cwd.borrow_mut() = path;
                tab.update_title();
                if let Some(window) = tab.window.upgrade() {
                    window.save_session();
                }
            }
        });

        let weak_tab = Rc::downgrade(tab);
        terminal.connect_bell(move |terminal| {
            let Some(tab) = weak_tab.upgrade() else {
                return;
            };
            let pane = tab.panes.borrow().get(&pane_id).cloned();
            let Some(pane) = pane else {
                return;
            };
            let Some(window) = tab.window.upgrade() else {
                return;
            };
            let profile_uuid = pane.profile_uuid.borrow().clone();
            if !window.profile(&profile_uuid).visual_bell {
                return;
            }
            terminal.add_css_class("visual-bell-flash");
            let weak_terminal = terminal.downgrade();
            glib::timeout_add_local_once(std::time::Duration::from_millis(180), move || {
                if let Some(terminal) = weak_terminal.upgrade() {
                    terminal.remove_css_class("visual-bell-flash");
                }
            });
        });

        let weak_tab = Rc::downgrade(tab);
        terminal.connect_child_exited(move |terminal, _status| {
            let weak_tab = weak_tab.clone();
            let weak_terminal = terminal.downgrade();
            glib::idle_add_local_once(move || {
                let Some(tab) = weak_tab.upgrade() else {
                    return;
                };
                let Some(window) = tab.window.upgrade() else {
                    tab.close_pane(pane_id);
                    return;
                };
                let pane = tab.panes.borrow().get(&pane_id).cloned();
                let Some(pane) = pane else {
                    return;
                };
                let profile_uuid = pane.profile_uuid.borrow().clone();
                match window.profile(&profile_uuid).exit_action {
                    ExitAction::Close => tab.close_pane(pane_id),
                    ExitAction::None => {}
                    ExitAction::Restart => {
                        if let Some(terminal) = weak_terminal.upgrade() {
                            let command = pane.command.borrow().clone();
                            let argv: Vec<&str> = command.iter().map(String::as_str).collect();
                            let cwd = pane.cwd.borrow().to_string_lossy().into_owned();
                            let weak_pane = Rc::downgrade(&pane);
                            terminal.spawn_async(
                                vte::PtyFlags::DEFAULT,
                                Some(&cwd),
                                &argv,
                                &[],
                                glib::SpawnFlags::DEFAULT,
                                || {},
                                -1,
                                None::<&gio::Cancellable>,
                                move |result| {
                                    if let (Ok(pid), Some(pane)) = (result, weak_pane.upgrade()) {
                                        pane.child_pid.set(Some(pid.0));
                                    }
                                },
                            );
                        }
                    }
                }
            });
        });

        self.install_context_menu(&terminal);

        let argv: Vec<&str> = command.iter().map(String::as_str).collect();
        let cwd_string = cwd.to_string_lossy().into_owned();
        let profile_env = format!("PTYXIS_PROFILE={}", pane.profile_uuid.borrow());
        let version_env = format!("PTYXIS_VERSION={}", env!("CARGO_PKG_VERSION"));
        let envv = [
            "COLORTERM=truecolor",
            "TERM=xterm-256color",
            profile_env.as_str(),
            version_env.as_str(),
        ];
        let weak_terminal = terminal.downgrade();
        let weak_pane = Rc::downgrade(&pane);
        terminal.spawn_async(
            vte::PtyFlags::DEFAULT,
            Some(&cwd_string),
            &argv,
            &envv,
            glib::SpawnFlags::DEFAULT,
            || {},
            -1,
            None::<&gio::Cancellable>,
            move |result| match result {
                Ok(pid) => {
                    if let Some(pane) = weak_pane.upgrade() {
                        pane.child_pid.set(Some(pid.0));
                    }
                }
                Err(error) => {
                    if let Some(terminal) = weak_terminal.upgrade() {
                        terminal.feed(format!("\r\nFailed to start shell: {error}\r\n").as_bytes());
                    }
                }
            },
        );

        pane
    }

    fn show_context_menu(terminal: &vte::Terminal, x: f64, y: f64) {
        terminal.grab_focus();
        let menu = gio::Menu::new();
        let edit = gio::Menu::new();
        edit.append(Some("_Copy"), Some("win.copy"));
        edit.append(Some("_Paste"), Some("win.paste"));
        edit.append(Some("Select _All"), Some("win.select-all"));
        menu.append_section(None, &edit);
        let panes = gio::Menu::new();
        panes.append(Some("Split _Right"), Some("win.split-right"));
        panes.append(Some("Split _Down"), Some("win.split-down"));
        panes.append(Some("_Equalize Panes"), Some("win.equalize-panes"));
        panes.append(Some("_Maximize Pane"), Some("win.toggle-maximize-pane"));
        panes.append(Some("Close Pane"), Some("win.close-pane"));
        menu.append_section(None, &panes);

        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.set_has_arrow(false);
        popover.set_parent(terminal);
        popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        popover.connect_closed(|popover| {
            popover.unparent();
        });
        popover.popup();
    }

    fn install_context_menu(&self, terminal: &vte::Terminal) {
        let gesture = gtk::GestureClick::new();
        gesture.set_button(3);
        let weak_terminal = terminal.downgrade();
        gesture.connect_pressed(move |gesture, _n_press, x, y| {
            let Some(terminal) = weak_terminal.upgrade() else {
                return;
            };
            Self::show_context_menu(&terminal, x, y);
            gesture.set_state(gtk::EventSequenceState::Claimed);
        });
        terminal.add_controller(gesture);
    }

    fn add_tab(
        self: &Rc<Self>,
        layout: Layout,
        pane_specs: Vec<(PaneId, PathBuf, Option<Vec<String>>, String)>,
    ) {
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        holder.set_hexpand(true);
        holder.set_vexpand(true);
        // New tabs inherit the active tab's zoom, as upstream.
        let inherited_zoom = self
            .selected_tab()
            .map(|tab| tab.zoom_level.get())
            .unwrap_or(0);
        let tab = Rc::new(TabState {
            page: RefCell::new(None),
            zoom_level: Cell::new(inherited_zoom),
            holder: holder.clone(),
            layout: RefCell::new(layout),
            panes: RefCell::new(HashMap::new()),
            split_widgets: RefCell::new(HashMap::new()),
            window: Rc::downgrade(self),
            last_tab_title: RefCell::new(None),
        });
        self.tabs.borrow_mut().push(tab.clone());

        for (pane_id, cwd, command, profile_uuid) in pane_specs {
            let pane = self.create_pane(&tab, pane_id, cwd, command, profile_uuid);
            tab.panes.borrow_mut().insert(pane_id, pane);
        }
        tab.rebuild();

        let insert_next = self.shared.settings.borrow().general.new_tab_position == "next";
        let page = if insert_next {
            match self.tab_view.selected_page() {
                Some(selected) => {
                    let position = self.tab_view.page_position(&selected) + 1;
                    self.tab_view.insert(&holder, position)
                }
                None => self.tab_view.append(&holder),
            }
        } else {
            self.tab_view.append(&holder)
        };
        page.set_title("Terminal");
        let old_page = tab.page.borrow_mut().replace(page.clone());
        drop(old_page);
        self.tab_view.set_selected_page(&page);
        tab.update_title();
        if let Some(pane) = tab.focused_pane() {
            glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
                pane.terminal.grab_focus();
            });
        }
        self.save_session();
    }

    fn add_fresh_tab(
        self: &Rc<Self>,
        cwd: PathBuf,
        command: Option<Vec<String>>,
        profile_uuid: String,
    ) {
        self.add_tab(Layout::new(), vec![(1, cwd, command, profile_uuid)]);
    }

    fn add_tab_with_profile(self: &Rc<Self>, profile_uuid: &str) {
        let profile = self.profile(profile_uuid);
        let inherited = self
            .selected_tab()
            .and_then(|tab| tab.focused_pane())
            .map(|pane| pane.cwd.borrow().clone())
            .unwrap_or_else(home_dir);
        let cwd = cwd_for_profile(&profile, &inherited, None);
        self.add_fresh_tab(cwd, None, profile.uuid);
    }

    fn add_restored_tab(self: &Rc<Self>, tab_session: TabSession) -> bool {
        let Some((layout, panes)) = tab_session.into_layout() else {
            return false;
        };
        let default_uuid = self
            .shared
            .settings
            .borrow()
            .profiles
            .default_uuid()
            .to_string();
        let specs = panes
            .into_iter()
            .map(|(pane_id, cwd, profile_uuid)| {
                (
                    pane_id,
                    valid_cwd(&cwd),
                    None,
                    profile_uuid.unwrap_or_else(|| default_uuid.clone()),
                )
            })
            .collect();
        self.add_tab(layout, specs);
        true
    }

    fn close_tab(self: &Rc<Self>, tab: &Rc<TabState>) {
        let page = tab.page.borrow().clone();
        if let Some(page) = page {
            self.tab_view.close_page(&page);
        }
    }

    fn remove_tab(&self, page: &adw::TabPage) {
        // Drop the removed TabState after releasing the borrow: dropping it
        // destroys widgets and can re-enter tab callbacks.
        let removed = {
            let mut tabs = self.tabs.borrow_mut();
            tabs.iter()
                .position(|tab| tab.page.borrow().as_ref() == Some(page))
                .map(|index| tabs.remove(index))
        };
        drop(removed);
    }

    fn save_session(self: &Rc<Self>) {
        if !self.save_session || self.save_pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            if let Some(state) = weak.upgrade() {
                state.save_pending.set(false);
                state.flush_session();
            }
        });
    }

    fn flush_session(&self) {
        if !self.save_session {
            return;
        }
        let mut tab_sessions = Vec::new();
        for index in 0..self.tab_view.n_pages() {
            let page = self.tab_view.nth_page(index);
            let Some(tab) = self
                .tabs
                .borrow()
                .iter()
                .find(|tab| tab.page.borrow().as_ref() == Some(&page))
                .cloned()
            else {
                continue;
            };
            let cwd_by_pane = tab
                .panes
                .borrow()
                .iter()
                .map(|(id, pane)| (*id, pane.cwd.borrow().clone()))
                .collect::<HashMap<_, _>>();
            let profile_by_pane = tab
                .panes
                .borrow()
                .iter()
                .map(|(id, pane)| (*id, pane.profile_uuid.borrow().clone()))
                .collect::<HashMap<_, _>>();
            let layout = tab.layout.borrow().clone();
            tab_sessions.push(TabSession::from_layout(
                &layout,
                &cwd_by_pane,
                &profile_by_pane,
            ));
        }
        if tab_sessions.is_empty() {
            return;
        }
        let selected = self
            .tab_view
            .selected_page()
            .map(|page| self.tab_view.page_position(&page).max(0) as usize)
            .unwrap_or(0);
        let session = Session::new(selected, tab_sessions);
        let path = session_path();
        if let Some(parent) = path.parent() {
            if std::fs::create_dir_all(parent).is_err() {
                return;
            }
        }
        let Ok(json) = serde_json::to_vec_pretty(&session) else {
            return;
        };
        let temporary = path.with_extension("json.tmp");
        if std::fs::write(&temporary, json).is_ok() {
            let _ = std::fs::rename(temporary, path);
        }
    }

    fn apply_font_to_all(&self) {
        let tabs: Vec<Rc<TabState>> = self.tabs.borrow().clone();
        for tab in tabs {
            let panes: Vec<Rc<Pane>> = tab.panes.borrow().values().cloned().collect();
            for pane in panes {
                self.apply_profile_to_pane(&pane);
            }
        }
    }

    fn apply_colors_to_all(&self) {
        self.apply_font_to_all();
    }
}

fn menu_button(label: &str, menu: &gio::Menu) -> gtk::MenuButton {
    let button = gtk::MenuButton::builder()
        .label(label)
        .menu_model(menu)
        .build();
    button.add_css_class("flat");
    button
}

fn build_window(
    app: &adw::Application,
    save_session: bool,
    shared: SharedState,
) -> Rc<WindowState> {
    let header = adw::HeaderBar::new();
    let window_title = adw::WindowTitle::new(APP_NAME, "");
    header.set_title_widget(Some(&window_title));

    let split_menu = gio::Menu::new();
    split_menu.append(Some("Split _Right"), Some("win.split-right"));
    split_menu.append(Some("Split _Down"), Some("win.split-down"));
    split_menu.append(Some("_Equalize Panes"), Some("win.equalize-panes"));
    split_menu.append(Some("_Maximize Pane"), Some("win.toggle-maximize-pane"));
    split_menu.append(Some("Close Pane"), Some("win.close-pane"));
    header.pack_start(&menu_button("Split", &split_menu));
    let profiles_button = gtk::Button::builder()
        .label("Profiles")
        .tooltip_text("Switch pane profile or open a tab with a profile")
        .build();
    profiles_button.add_css_class("flat");
    header.pack_start(&profiles_button);

    let primary_menu = gio::Menu::new();
    let file = gio::Menu::new();
    file.append(Some("New _Tab"), Some("win.new-tab"));
    file.append(Some("New _Window"), Some("win.new-window"));
    file.append(Some("Close Tab"), Some("win.close-tab"));
    file.append(Some("Close Window"), Some("win.close-window"));
    primary_menu.append_section(None, &file);
    let edit = gio::Menu::new();
    edit.append(Some("_Copy"), Some("win.copy"));
    edit.append(Some("_Paste"), Some("win.paste"));
    edit.append(Some("Select _All"), Some("win.select-all"));
    edit.append(Some("_Search"), Some("win.search"));
    primary_menu.append_section(None, &edit);
    let view = gio::Menu::new();
    view.append(Some("Zoom _In"), Some("win.zoom-in"));
    view.append(Some("Zoom _Out"), Some("win.zoom-out"));
    view.append(Some("Reset Zoom"), Some("win.zoom-reset"));
    view.append(Some("_Fullscreen"), Some("win.toggle-fullscreen"));
    primary_menu.append_section(None, &view);
    let preferences = gio::Menu::new();
    preferences.append(Some("_Preferences"), Some("win.preferences"));
    primary_menu.append_section(None, &preferences);
    let help = gio::Menu::new();
    help.append(Some("_About Ptyxis Rust"), Some("win.about"));
    primary_menu.append_section(None, &help);

    let primary_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main Menu")
        .menu_model(&primary_menu)
        .build();
    primary_button.add_css_class("flat");
    header.pack_end(&primary_button);

    let tab_view = adw::TabView::new();
    tab_view.set_hexpand(true);
    tab_view.set_vexpand(true);
    let tab_bar = adw::TabBar::new();
    tab_bar.set_view(Some(&tab_view));
    tab_bar.set_autohide(false);
    // Match upstream (expand-tabs defaults to false). Expanding a single
    // tab made AdwTabBox report a negative min width on GTK 4.24; the
    // "tabbar tabbox { min-width: 0 }" CSS installed on activation
    // clamps the remaining -6 report (also seen in Nautilus) at 0.
    tab_bar.set_expand_tabs(false);
    let new_tab_button = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("New Tab")
        .action_name("win.new-tab")
        .build();
    new_tab_button.add_css_class("flat");
    tab_bar.set_end_action_widget(Some(&new_tab_button));

    // Find bar (upstream layout: entry, prev/next, match options, close),
    // revealed under the tab bar; searches the focused pane.
    let find_entry = gtk::SearchEntry::builder()
        .placeholder_text("Search")
        .hexpand(true)
        .build();
    let find_prev = gtk::Button::from_icon_name("go-up-symbolic");
    find_prev.set_tooltip_text(Some("Previous Match"));
    find_prev.add_css_class("flat");
    let find_next = gtk::Button::from_icon_name("go-down-symbolic");
    find_next.set_tooltip_text(Some("Next Match"));
    find_next.add_css_class("flat");
    let find_match_case = gtk::CheckButton::with_label("Match Case");
    let find_whole_words = gtk::CheckButton::with_label("Whole Words");
    let find_use_regex = gtk::CheckButton::with_label("Regex");
    let find_close = gtk::Button::from_icon_name("window-close-symbolic");
    find_close.set_tooltip_text(Some("Close Search"));
    find_close.add_css_class("flat");
    let find_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    find_box.set_margin_top(6);
    find_box.set_margin_bottom(6);
    find_box.set_margin_start(12);
    find_box.set_margin_end(12);
    find_box.append(&find_entry);
    find_box.append(&find_prev);
    find_box.append(&find_next);
    find_box.append(&find_match_case);
    find_box.append(&find_whole_words);
    find_box.append(&find_use_regex);
    find_box.append(&find_close);
    let find_revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .child(&find_box)
        .build();

    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&tab_view));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.add_top_bar(&tab_bar);
    toolbar.add_top_bar(&find_revealer);
    toolbar.set_content(Some(&toast_overlay));

    let (default_width, default_height) = {
        let general = shared.settings.borrow().general.clone();
        if general.restore_window_size && general.window_width > 0 && general.window_height > 0 {
            // Upstream stores columns x rows, not pixels; approximate the
            // pixel size from the default monospace cell.
            (
                (general.window_width as i32 * 8).max(640),
                (general.window_height as i32 * 17).max(400),
            )
        } else {
            (1100, 700)
        }
    };
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(default_width)
        .default_height(default_height)
        .content(&toolbar)
        .build();
    // Per-window dressing: unique class + provider at upstream's
    // priority (USER + 1) so palette colors win over the desktop theme
    // for this window only.
    static DRESSING_SEQUENCE: AtomicUsize = AtomicUsize::new(0);
    let dressing_class = format!(
        "window-dressing-{}",
        DRESSING_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1
    );
    window.add_css_class("ptyxis-rust-window");
    window.add_css_class(&dressing_class);
    let dressing_provider = gtk::CssProvider::new();
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &dressing_provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
        );
    }

    let state = Rc::new(WindowState {
        app: app.clone(),
        window: window.clone(),
        tab_view: tab_view.clone(),
        window_title,
        tabs: RefCell::new(Vec::new()),
        shared,
        preferences: RefCell::new(None),
        toast_overlay,
        dressing_provider,
        dressing_class,
        dressing_queued: Cell::new(false),
        last_dressing_css: RefCell::new(None),
        last_window_title: RefCell::new(None),
        scarf: Cell::new(Scarf::Normal),
        scarf_cache: RefCell::new(ScarfCache::default()),
        settings_apply_queued: Cell::new(false),
        primary_button: primary_button.clone(),
        profiles_button: profiles_button.clone(),
        find_revealer: find_revealer.clone(),
        find_entry: find_entry.clone(),
        find_match_case: find_match_case.clone(),
        find_whole_words: find_whole_words.clone(),
        find_use_regex: find_use_regex.clone(),
        save_session,
        save_pending: Cell::new(false),
        // GTK may move focus to the first pane while a new window is being
        // mapped/activated. During this short startup window the layout
        // model (restored focus or the new split pane) wins.
        focus_grace_until: Cell::new(Instant::now() + std::time::Duration::from_secs(2)),
    });

    install_actions(&state);
    install_window_handlers(&state);
    state.update_copy_action();
    {
        let weak = Rc::downgrade(&state);
        find_entry.connect_search_changed(move |_| {
            if let Some(state) = weak.upgrade() {
                state.update_find(1);
            }
        });
        let weak = Rc::downgrade(&state);
        let key_controller = gtk::EventControllerKey::new();
        key_controller.connect_key_pressed(move |_, keyval, _code, mods| {
            let Some(state) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            match keyval {
                gtk::gdk::Key::Escape => {
                    state.dismiss_find();
                    glib::Propagation::Stop
                }
                gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter => {
                    if mods.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                        state.update_find(-1);
                    } else {
                        state.update_find(1);
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        find_entry.add_controller(key_controller);
        let weak = Rc::downgrade(&state);
        find_next.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                state.update_find(1);
            }
        });
        let weak = Rc::downgrade(&state);
        find_prev.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                state.update_find(-1);
            }
        });
        let weak = Rc::downgrade(&state);
        find_close.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                state.dismiss_find();
            }
        });
        for toggle in [&find_match_case, &find_whole_words, &find_use_regex] {
            let weak = Rc::downgrade(&state);
            toggle.connect_toggled(move |_| {
                if let Some(state) = weak.upgrade() {
                    state.update_find(0);
                }
            });
        }
    }
    {
        let weak = Rc::downgrade(&state);
        profiles_button.connect_clicked(move |button| {
            if let Some(state) = weak.upgrade() {
                present_profile_menu(&state, button);
            }
        });
    }
    state.apply_settings_to_all();
    WINDOWS.with(|windows| windows.borrow_mut().push(state.clone()));
    {
        // Superuser/remote scarf polling; stops when the window state
        // is gone (destroy handler drops it from WINDOWS).
        let weak = Rc::downgrade(&state);
        glib::timeout_add_local_full(
            std::time::Duration::from_millis(500),
            glib::Priority::LOW,
            move || {
                let Some(state) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                // Idle CPU: an unfocused window with a Normal scarf
                // does not need polling; the is-active handler below
                // refreshes immediately on focus. A red/remote scarf
                // keeps polling so it clears when the command ends in
                // the background.
                if state.window.is_active() || state.scarf.get() != Scarf::Normal {
                    state.update_scarf();
                }
                glib::ControlFlow::Continue
            },
        );
    }
    {
        let weak = Rc::downgrade(&state);
        state.window.connect_is_active_notify(move |window| {
            if window.is_active() {
                if let Some(state) = weak.upgrade() {
                    state.update_scarf();
                }
            }
        });
    }
    let weak = Rc::downgrade(&state);
    state.window.connect_destroy(move |_| {
        if let Some(state) = weak.upgrade() {
            // Closing the last window must exit the process, not linger
            // in the background holding ~300 MiB: close Preferences,
            // SIGHUP every pane's process group, and quit explicitly
            // instead of relying on GtkApplication's last-window rule
            // (a transient Preferences/About window defeats it).
            let is_last = WINDOWS.with(|windows| {
                windows
                    .borrow()
                    .iter()
                    .all(|candidate| std::ptr::eq(candidate.as_ref(), state.as_ref()))
            });
            if is_last {
                if let Some(preferences) = state.preferences.borrow_mut().take() {
                    preferences.close();
                }
                let tabs: Vec<Rc<TabState>> = state.tabs.borrow().clone();
                for tab in tabs {
                    let panes: Vec<Rc<Pane>> = tab.panes.borrow().values().cloned().collect();
                    for pane in panes {
                        if let Some(pid) = pane.child_pid.get() {
                            unsafe {
                                // Negative pid: whole foreground process
                                // group of the shell, like a terminal
                                // hangup. Ignore ESRCH races.
                                libc::kill(-pid, libc::SIGHUP);
                                libc::kill(pid, libc::SIGHUP);
                            }
                        }
                    }
                }
            }
            if let Some(display) = gtk::gdk::Display::default() {
                gtk::style_context_remove_provider_for_display(&display, &state.dressing_provider);
            }
            // Drop removed window states outside the borrow; destroying
            // their widgets can re-enter this handler.
            let removed = WINDOWS.with(|windows| {
                let mut windows = windows.borrow_mut();
                let mut removed = Vec::new();
                windows.retain(|candidate| {
                    if std::ptr::eq(candidate.as_ref(), state.as_ref()) {
                        removed.push(candidate.clone());
                        false
                    } else {
                        true
                    }
                });
                removed
            });
            drop(removed);
            if WINDOWS.with(|windows| windows.borrow().is_empty()) {
                state.app.quit();
            }
        }
    });
    state
}

fn present_profile_menu(state: &Rc<WindowState>, button: &gtk::Button) {
    let popover = gtk::Popover::new();
    popover.set_parent(button);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.set_margin_top(6);
    content.set_margin_bottom(6);
    content.set_margin_start(6);
    content.set_margin_end(6);

    let profiles = state.shared.settings.borrow().profiles.profiles().to_vec();
    let current = state.focused_profile_uuid();
    let label = gtk::Label::new(Some("Current Pane Profile"));
    label.set_xalign(0.0);
    label.add_css_class("heading");
    content.append(&label);
    for profile in &profiles {
        let title = if profile.uuid == current {
            format!("✓ {}", profile.label)
        } else {
            profile.label.clone()
        };
        let row = gtk::Button::with_label(&title);
        row.set_halign(gtk::Align::Fill);
        let weak = Rc::downgrade(state);
        let uuid = profile.uuid.clone();
        let popover_weak = popover.downgrade();
        row.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                    *pane.profile_uuid.borrow_mut() = uuid.clone();
                    state.apply_profile_to_pane(&pane);
                    state.queue_dressing_update();
                    state.save_session();
                }
            }
            if let Some(popover) = popover_weak.upgrade() {
                popover.popdown();
            }
        });
        content.append(&row);
    }

    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let label = gtk::Label::new(Some("New Tab with Profile"));
    label.set_xalign(0.0);
    label.add_css_class("heading");
    content.append(&label);
    for profile in &profiles {
        let row = gtk::Button::with_label(&profile.label);
        row.set_halign(gtk::Align::Fill);
        let weak = Rc::downgrade(state);
        let uuid = profile.uuid.clone();
        let popover_weak = popover.downgrade();
        row.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                state.add_tab_with_profile(&uuid);
            }
            if let Some(popover) = popover_weak.upgrade() {
                popover.popdown();
            }
        });
        content.append(&row);
    }

    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let preferences = gtk::Button::with_label("Preferences…");
    let weak = Rc::downgrade(state);
    let popover_weak = popover.downgrade();
    preferences.connect_clicked(move |_| {
        if let Some(state) = weak.upgrade() {
            present_preferences(&state, None);
        }
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
    });
    content.append(&preferences);

    popover.set_child(Some(&content));
    popover.connect_closed(|popover| popover.unparent());
    popover.popup();
}

fn switch_all_panes_to_profile(uuid: &str) {
    let windows: Vec<Rc<WindowState>> = WINDOWS.with(|windows| windows.borrow().clone());
    for window in windows {
        let tabs: Vec<Rc<TabState>> = window.tabs.borrow().clone();
        for tab in tabs {
            let panes: Vec<Rc<Pane>> = tab.panes.borrow().values().cloned().collect();
            for pane in panes {
                *pane.profile_uuid.borrow_mut() = uuid.to_string();
            }
        }
        window.apply_settings_to_all();
        window.save_session();
    }
}

fn present_preferences(state: &Rc<WindowState>, page: Option<&str>) {
    let existing = state.preferences.borrow().clone();
    if let Some(window) = existing {
        if let Some(page) = page {
            window.set_visible_page_name(page);
        }
        window.present();
        return;
    }
    let weak = Rc::downgrade(state);
    let shared = state.shared.clone();
    let on_change: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(state) = weak.upgrade() {
            // Shortcut edits/imports take effect immediately.
            install_accelerators(&state.app, &state.shared);
        }
        // Apply Installed Ptyxis Theme asks every pane in every window to
        // switch to the imported default profile.
        if let Some(uuid) = shared.take_pending_profile() {
            switch_all_panes_to_profile(&uuid);
            return;
        }
        if let Some(state) = weak.upgrade() {
            state.queue_apply_settings();
            state.save_session();
        }
    });
    let window =
        preferences::present_preferences(&state.window, state.shared.clone(), on_change, page);
    let weak = Rc::downgrade(state);
    window.connect_close_request(move |_| {
        if let Some(state) = weak.upgrade() {
            *state.preferences.borrow_mut() = None;
            schedule_malloc_trim();
        }
        glib::Propagation::Proceed
    });
    *state.preferences.borrow_mut() = Some(window);
}

fn action<F>(
    name: &str,
    weak_state: Weak<WindowState>,
    handler: F,
) -> gio::ActionEntry<adw::ApplicationWindow>
where
    F: Fn(&Rc<WindowState>) + 'static,
{
    gio::ActionEntry::builder(name)
        .activate(move |_, _, _| {
            if let Some(state) = weak_state.upgrade() {
                handler(&state);
            }
        })
        .build()
}

fn install_actions(state: &Rc<WindowState>) {
    let weak = Rc::downgrade(state);
    state.window.add_action_entries([
        action("new-tab", weak.clone(), |state| {
            let uuid = state.focused_profile_uuid();
            state.add_tab_with_profile(&uuid);
        }),
        action("new-window", weak.clone(), |state| {
            let cwd = state
                .selected_tab()
                .and_then(|tab| tab.focused_pane())
                .map(|pane| pane.cwd.borrow().clone())
                .unwrap_or_else(home_dir);
            let uuid = state.focused_profile_uuid();
            let profile = state.profile(&uuid);
            let cwd = cwd_for_profile(&profile, &cwd, None);
            let new_state = build_window(&state.app, false, state.shared.clone());
            new_state.add_fresh_tab(cwd, None, uuid);
            new_state.window.present();
        }),
        action("close-tab", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                state.close_tab(&tab);
            }
        }),
        action("close-window", weak.clone(), |state| {
            state.window.close();
        }),
        action("split-right", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                tab.split_focused(SplitOrientation::Horizontal);
            }
        }),
        action("split-down", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                tab.split_focused(SplitOrientation::Vertical);
            }
        }),
        action("close-pane", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                let focused = tab.layout.borrow().focused();
                tab.close_pane(focused);
            }
        }),
        action("focus-next-pane", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                let pane = tab.layout.borrow_mut().focus_next();
                if tab.layout.borrow().maximized().is_some() {
                    tab.rebuild();
                }
                tab.focus_pane(pane, true);
            }
        }),
        action("focus-previous-pane", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                let pane = tab.layout.borrow_mut().focus_previous();
                if tab.layout.borrow().maximized().is_some() {
                    tab.rebuild();
                }
                tab.focus_pane(pane, true);
            }
        }),
        action("equalize-panes", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                tab.layout.borrow_mut().equalize();
                tab.layout.borrow_mut().clear_maximized();
                tab.rebuild();
                if let Some(pane) = tab.focused_pane() {
                    pane.terminal.grab_focus();
                }
                state.save_session();
            }
        }),
        action("toggle-maximize-pane", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                tab.layout.borrow_mut().toggle_maximized();
                tab.rebuild();
                if let Some(pane) = tab.focused_pane() {
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(50),
                        move || {
                            pane.terminal.grab_focus();
                        },
                    );
                }
                state.save_session();
            }
        }),
        action("copy", weak.clone(), |state| {
            if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                if pane.terminal.has_selection() {
                    pane.terminal.copy_clipboard_format(vte::Format::Text);
                    let toast_on_copy =
                        state.shared.settings.borrow().general.toast_on_copy_clipboard;
                    if toast_on_copy {
                        state
                            .toast_overlay
                            .add_toast(adw::Toast::new("Copied to clipboard"));
                    }
                }
            }
        }),
        action("paste", weak.clone(), |state| {
            if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                pane.terminal.paste_clipboard();
                pane.terminal.grab_focus();
            }
        }),
        action("select-all", weak.clone(), |state| {
            if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                pane.terminal.select_all();
                pane.terminal.grab_focus();
            }
        }),
        action("zoom-in", weak.clone(), |state| {
            state.zoom_selected_tab(1);
        }),
        action("zoom-out", weak.clone(), |state| {
            state.zoom_selected_tab(-1);
        }),
        action("zoom-reset", weak.clone(), |state| {
            if let Some(tab) = state.selected_tab() {
                state.set_tab_zoom(&tab, 0);
            }
        }),
        action("search", weak.clone(), |state| {
            state.present_find();
        }),
        action("select-none", weak.clone(), |state| {
            if let Some(terminal) = state.focused_terminal() {
                terminal.unselect_all();
            }
        }),
        action("reset", weak.clone(), |state| {
            if let Some(terminal) = state.focused_terminal() {
                terminal.reset(true, false);
            }
        }),
        action("reset-and-clear", weak.clone(), |state| {
            if let Some(terminal) = state.focused_terminal() {
                terminal.reset(true, true);
            }
        }),
        action("move-previous-tab", weak.clone(), |state| {
            let n = state.tab_view.n_pages();
            if n > 1 {
                if let Some(page) = state.tab_view.selected_page() {
                    let pos = (state.tab_view.page_position(&page) - 1).rem_euclid(n);
                    state.tab_view.set_selected_page(&state.tab_view.nth_page(pos));
                }
            }
        }),
        action("move-next-tab", weak.clone(), |state| {
            let n = state.tab_view.n_pages();
            if n > 1 {
                if let Some(page) = state.tab_view.selected_page() {
                    let pos = (state.tab_view.page_position(&page) + 1).rem_euclid(n);
                    state.tab_view.set_selected_page(&state.tab_view.nth_page(pos));
                }
            }
        }),
        action("move-tab-left", weak.clone(), |state| {
            if let Some(page) = state.tab_view.selected_page() {
                let pos = state.tab_view.page_position(&page);
                if pos > 0 {
                    state.tab_view.reorder_page(&page, pos - 1);
                }
            }
        }),
        action("move-tab-right", weak.clone(), |state| {
            if let Some(page) = state.tab_view.selected_page() {
                let pos = state.tab_view.page_position(&page);
                if pos + 1 < state.tab_view.n_pages() {
                    state.tab_view.reorder_page(&page, pos + 1);
                }
            }
        }),
        action("close-other-tabs", weak.clone(), |state| {
            let selected = state.tab_view.selected_page();
            let pages: Vec<adw::TabPage> = (0..state.tab_view.n_pages())
                .map(|index| state.tab_view.nth_page(index))
                .filter(|page| Some(page) != selected.as_ref())
                .collect();
            for page in pages {
                state.tab_view.close_page(&page);
            }
        }),
        action("focus-tab-last", weak.clone(), |state| {
            let n = state.tab_view.n_pages();
            if n > 0 {
                state.tab_view.set_selected_page(&state.tab_view.nth_page(n - 1));
            }
        }),
        action("show-keyboard-shortcuts", weak.clone(), |state| {
            present_preferences(state, Some("shortcuts"));
        }),
        action("primary-menu", weak.clone(), |state| {
            state.primary_button.popup();
        }),
        action("tab-menu", weak.clone(), |state| {
            state.profiles_button.emit_clicked();
        }),
        action("popup-menu", weak.clone(), |state| {
            if let Some(terminal) = state.focused_terminal() {
                let x = terminal.width() as f64 / 2.0;
                let y = terminal.height() as f64 / 2.0;
                WindowState::show_context_menu(&terminal, x, y);
            }
        }),
        action("preferences", weak.clone(), |state| {
            present_preferences(state, None);
        }),
        action("toggle-fullscreen", weak.clone(), |state| {
            if state.window.is_fullscreen() {
                state.window.unfullscreen();
            } else {
                state.window.fullscreen();
            }
        }),
        action("about", weak, |state| {
            let about = adw::AboutWindow::builder()
                .application_name(APP_NAME)
                .application_icon("utilities-terminal")
                .version(env!("CARGO_PKG_VERSION"))
                .developer_name("Ptyxis Rust contributors")
                .license_type(gtk::License::Gpl30)
                .comments("Phase 2 Rust rewrite using GTK4, libadwaita, and VTE, with profiles, palettes, preferences, and one-click apply of the installed Ptyxis theme. Full upstream parity is in progress; see docs/PARITY.md.")
                .transient_for(&state.window)
                .build();
            about.present();
        }),
    ]);

    for index in 0..10 {
        let weak = Rc::downgrade(state);
        let name = format!("focus-tab-{}", index + 1);
        state
            .window
            .add_action_entries([gio::ActionEntry::builder(&name)
                .activate(move |_, _, _| {
                    if let Some(state) = weak.upgrade() {
                        if index < state.tab_view.n_pages() {
                            state
                                .tab_view
                                .set_selected_page(&state.tab_view.nth_page(index));
                        }
                    }
                })
                .build()]);
    }
    let weak = Rc::downgrade(state);
    state
        .window
        .add_action_entries([gio::ActionEntry::builder("set-pane-profile")
            .parameter_type(Some(glib::VariantTy::STRING))
            .activate(move |_, _, parameter| {
                let Some(uuid) = parameter.and_then(|value| value.get::<String>()) else {
                    return;
                };
                if let Some(state) = weak.upgrade() {
                    if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                        *pane.profile_uuid.borrow_mut() = uuid;
                        state.apply_profile_to_pane(&pane);
                        state.save_session();
                    }
                }
            })
            .build()]);
    let weak = Rc::downgrade(state);
    state
        .window
        .add_action_entries([gio::ActionEntry::builder("new-tab-with-profile")
            .parameter_type(Some(glib::VariantTy::STRING))
            .activate(move |_, _, parameter| {
                let Some(uuid) = parameter.and_then(|value| value.get::<String>()) else {
                    return;
                };
                if let Some(state) = weak.upgrade() {
                    state.add_tab_with_profile(&uuid);
                }
            })
            .build()]);
}

fn install_window_handlers(state: &Rc<WindowState>) {
    let weak = Rc::downgrade(state);
    state.tab_view.connect_close_page(move |tab_view, page| {
        if let Some(state) = weak.upgrade() {
            state.remove_tab(page);
            tab_view.close_page_finish(page, true);
            schedule_malloc_trim();
            if tab_view.n_pages() == 0 {
                state.window.close();
            } else {
                state.save_session();
                state.update_window_title();
                if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                    glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
                        pane.terminal.grab_focus();
                    });
                }
            }
        } else {
            tab_view.close_page_finish(page, true);
        }
        glib::Propagation::Stop
    });

    let weak = Rc::downgrade(state);
    state.tab_view.connect_selected_page_notify(move |_| {
        if let Some(state) = weak.upgrade() {
            state.update_copy_action();
            state.update_window_title();
            state.queue_dressing_update();
            if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                glib::idle_add_local_once(move || {
                    pane.terminal.grab_focus();
                });
            }
            state.save_session();
        }
    });

    let weak = Rc::downgrade(state);
    state.window.connect_map(move |_| {
        if let Some(state) = weak.upgrade() {
            if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
                    pane.terminal.grab_focus();
                });
            }
        }
    });

    let weak = Rc::downgrade(state);
    state.window.connect_close_request(move |_window| {
        if let Some(state) = weak.upgrade() {
            let restore_window_size = state.shared.settings.borrow().general.restore_window_size;
            if restore_window_size {
                if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
                    let columns = pane.terminal.column_count().max(0) as u32;
                    let rows = pane.terminal.row_count().max(0) as u32;
                    let mut settings = state.shared.settings.borrow_mut();
                    settings.general.window_width = columns;
                    settings.general.window_height = rows;
                    settings.save_general();
                }
            }
            state.flush_session();
        }
        glib::Propagation::Proceed
    });

    let weak = Rc::downgrade(state);
    adw::StyleManager::default().connect_dark_notify(move |_| {
        if let Some(state) = weak.upgrade() {
            state.apply_colors_to_all();
            state.queue_dressing_update();
        }
    });
}

/// Bind every implemented action from the Shortcuts settings (upstream
/// keys/defaults, user edits and imported upstream values included).
/// Keys whose action is not implemented yet (tab-overview, detach-tab,
/// set-title, undo-close-tab) keep their stored value but bind nothing.
/// An empty accelerator unbinds. Re-run after any shortcut change.
fn install_accelerators(app: &adw::Application, shared: &SharedState) {
    const BINDINGS: &[(&str, &str)] = &[
        ("copy-clipboard", "win.copy"),
        ("paste-clipboard", "win.paste"),
        ("new-tab", "win.new-tab"),
        ("new-window", "win.new-window"),
        ("preferences", "win.preferences"),
        ("show-keyboard-shortcuts", "win.show-keyboard-shortcuts"),
        ("zoom-out", "win.zoom-out"),
        ("zoom-one", "win.zoom-reset"),
        ("zoom-in", "win.zoom-in"),
        ("toggle-fullscreen", "win.toggle-fullscreen"),
        ("reset", "win.reset"),
        ("reset-and-clear", "win.reset-and-clear"),
        ("search", "win.search"),
        ("select-all", "win.select-all"),
        ("select-none", "win.select-none"),
        ("popup-menu", "win.popup-menu"),
        ("primary-menu", "win.primary-menu"),
        ("tab-menu", "win.tab-menu"),
        ("move-previous-tab", "win.move-previous-tab"),
        ("move-next-tab", "win.move-next-tab"),
        ("move-tab-left", "win.move-tab-left"),
        ("move-tab-right", "win.move-tab-right"),
        ("close-tab", "win.close-tab"),
        ("close-other-tabs", "win.close-other-tabs"),
        ("close-window", "win.close-window"),
        ("focus-tab-1", "win.focus-tab-1"),
        ("focus-tab-2", "win.focus-tab-2"),
        ("focus-tab-3", "win.focus-tab-3"),
        ("focus-tab-4", "win.focus-tab-4"),
        ("focus-tab-5", "win.focus-tab-5"),
        ("focus-tab-6", "win.focus-tab-6"),
        ("focus-tab-7", "win.focus-tab-7"),
        ("focus-tab-8", "win.focus-tab-8"),
        ("focus-tab-9", "win.focus-tab-9"),
        ("focus-tab-10", "win.focus-tab-10"),
        ("focus-tab-last", "win.focus-tab-last"),
        ("split-right", "win.split-right"),
        ("split-down", "win.split-down"),
        ("close-pane", "win.close-pane"),
        ("focus-next-pane", "win.focus-next-pane"),
        ("focus-previous-pane", "win.focus-previous-pane"),
        ("equalize-panes", "win.equalize-panes"),
        ("toggle-maximize-pane", "win.toggle-maximize-pane"),
    ];
    let settings = shared.settings.borrow();
    for (key, action) in BINDINGS {
        // This runs on every Preferences edit, not just shortcut
        // edits; only touch the GTK accel map when a binding changed.
        let accelerator = settings.shortcut(key);
        let current = app.accels_for_action(action);
        if accelerator.trim().is_empty() {
            if !current.is_empty() {
                app.set_accels_for_action(action, &[]);
            }
        } else if current.len() != 1 || current[0].as_str() != accelerator {
            app.set_accels_for_action(action, &[accelerator]);
        }
    }
}

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok()?.parse().ok()
}

fn apply_benchmark_shape(state: &Rc<WindowState>) {
    // Deterministic shape hooks for scripts/benchmark.sh. They use the same
    // actions as the UI and are inert unless explicitly requested.
    let panes = env_usize("PTYXIS_RUST_BENCH_PANES")
        .unwrap_or(1)
        .clamp(1, 16);
    let tabs = env_usize("PTYXIS_RUST_BENCH_TABS")
        .unwrap_or(1)
        .clamp(1, 16);
    for index in 1..panes {
        let action = if index % 2 == 1 {
            "split-right"
        } else {
            "split-down"
        };
        let detailed_action = format!("win.{action}");
        let result = <adw::ApplicationWindow as gtk::prelude::WidgetExt>::activate_action(
            &state.window,
            &detailed_action,
            None,
        );
        if std::env::var_os("PTYXIS_RUST_STARTUP_LOG").is_some() {
            eprintln!("ptyxis-rust benchmark action {action}: {result:?}");
        }
    }
    for _ in 1..tabs {
        let result = <adw::ApplicationWindow as gtk::prelude::WidgetExt>::activate_action(
            &state.window,
            "win.new-tab",
            None,
        );
        if std::env::var_os("PTYXIS_RUST_STARTUP_LOG").is_some() {
            eprintln!("ptyxis-rust benchmark action new-tab: {result:?}");
        }
    }
    if let Some(delay_ms) = env_usize("PTYXIS_RUST_EXIT_AFTER_MS") {
        let app = state.app.clone();
        glib::timeout_add_local_once(
            std::time::Duration::from_millis(delay_ms as u64),
            move || {
                app.quit();
            },
        );
    }
}

/// Single-instance re-activation (e.g. Meta+Return bound to the launch
/// command while the app is already running): present the existing main
/// window instead of opening a new one. `active_window()` is None when
/// the window is on another virtual desktop or otherwise unfocused, so
/// look the window up in the registry. The startup-notification id is
/// the xdg-activation token forwarded from the second launch; handing
/// it to the window before present() is what lets KWin switch desktop
/// and grant focus instead of only marking the window urgent.
/// KWin focus fallback: a KDE custom shortcut bound to a bare command
/// (`ptyxis-rust`) carries no xdg-activation token, so present() alone
/// is stopped by KWin focus-stealing prevention and the window only
/// gets marked urgent. Ask KWin itself, over its scripting D-Bus API,
/// to activate our window; a compositor-initiated activation is not
/// subject to focus-stealing prevention and switches virtual desktop.
fn kwin_activate_window() {
    // Unique plugin/file per attempt: the previous script is kept
    // loaded for ~500ms (below), so a rapid second attempt must not
    // collide with it in KWin's scripting registry.
    static ATTEMPT: AtomicUsize = AtomicUsize::new(0);
    let attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(move || {
        // Plasma 6 API: workspace.windowList(), w.desktops is an array
        // of VirtualDesktop objects, workspace.currentDesktop is one
        // such object (assigning w.desktops[0] switches to it).
        // Plasma 5 names are guarded fallbacks. Match resourceClass /
        // resourceName first; caption only as a last resort so a
        // browser tab titled "ptyxis" cannot steal the activation.
        let script = r#"
function ptyxisFind() {
    const wins = workspace.windowList ? workspace.windowList() : workspace.clientList();
    for (const w of wins) {
        const cls = (w.resourceClass || "").toLowerCase();
        const name = (w.resourceName || "").toLowerCase();
        if (cls.includes("ptyxis") || name.includes("ptyxis")) return w;
    }
    for (const w of wins) {
        const cap = (w.caption || "").toLowerCase();
        if (cap.includes("ptyxis")) return w;
    }
    return null;
}
try {
    const w = ptyxisFind();
    if (w) {
        try { w.minimized = false; } catch (e) {}
        try {
            if (!w.onAllDesktops && w.desktops && w.desktops.length &&
                !w.desktops.some(function (d) { return d === workspace.currentDesktop; })) {
                workspace.currentDesktop = w.desktops[0];
            }
        } catch (e) {}
        try { workspace.raiseWindow(w); } catch (e) {}
        workspace.activeWindow = w;
    }
} catch (e) {}
"#;
        let dir = glib::user_cache_dir().join(APP_ID);
        if std::fs::create_dir_all(&dir).is_err() {
            launch_log("kwin fallback: cannot create cache dir");
            return;
        }
        let plugin = format!("ptyxis-rust-activate-{}-{attempt}", std::process::id());
        let path = dir.join(format!("{plugin}.js"));
        if std::fs::write(&path, script).is_err() {
            launch_log("kwin fallback: cannot write script file");
            return;
        }
        let conn = match gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>) {
            Ok(conn) => conn,
            Err(error) => {
                launch_log(&format!("kwin fallback: no session bus: {error}"));
                return;
            }
        };
        let call = |object: &str, iface: &str, method: &str, params: Option<&glib::Variant>| {
            conn.call_sync(
                Some("org.kde.KWin"),
                object,
                iface,
                method,
                params,
                None,
                gio::DBusCallFlags::NONE,
                1000,
                None::<&gio::Cancellable>,
            )
        };
        let loaded = call(
            "/Scripting",
            "org.kde.kwin.Scripting",
            "loadScript",
            Some(&(path.to_string_lossy().as_ref(), plugin.as_str()).to_variant()),
        );
        match loaded {
            Ok(reply) => {
                if let Some(id) = reply.child_value(0).get::<i32>() {
                    let object = format!("/Scripting/Script{id}");
                    match call(&object, "org.kde.kwin.Script", "run", None) {
                        Ok(_) => launch_log(&format!("kwin fallback: script {id} ran")),
                        Err(error) => {
                            launch_log(&format!("kwin fallback: run failed: {error}"))
                        }
                    }
                    // Do not stop/unload immediately: give KWin time to
                    // execute the script before tearing it down.
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    let _ = call(&object, "org.kde.kwin.Script", "stop", None);
                } else {
                    launch_log("kwin fallback: loadScript returned no script id");
                }
            }
            Err(error) => {
                launch_log(&format!("kwin fallback: loadScript failed: {error}"));
            }
        }
        let _ = call(
            "/Scripting",
            "org.kde.kwin.Scripting",
            "unloadScript",
            Some(&(plugin.as_str(),).to_variant()),
        );
        let _ = std::fs::remove_file(&path);
    });
}

/// Self-register a KGlobalAccel global shortcut (KDE Plasma) for
/// presenting the window, as a second binding path next to the
/// desktop entry's `_launch` service shortcut.
///
/// Why both: the `_launch` binding (X-KDE-Shortcuts in the desktop
/// entry, stored under [services][dev.ptyxis.Rust.desktop] in
/// kglobalshortcutsrc) is what cold-starts the app, but it only
/// takes effect when KWin's kglobalaccel actually loads it — a
/// hand-written or stale config entry can sit in the file while
/// the running compositor never fires it, and reloadConfig does
/// not reliably pick it up. Registering our own component/action
/// over D-Bus talks to the live daemon, so once the app is running
/// Meta+Return presents the window even if the service binding is
/// stale. It cannot cold-start the app by itself; keep the
/// `_launch` binding for that.
///
/// Conflict safety: the daemon does not steal a key that another
/// action already owns (the Shortcuts KCM clears the other action
/// explicitly after asking), so if `_launch` already owns
/// Meta+Return our setShortcutKeys simply assigns nothing and the
/// service binding keeps working. We also never override an
/// existing assignment for our own action, and if a default is
/// already recorded but no active key, the user unbound it in
/// System Settings and we respect that. Opt out entirely with
/// PTYXIS_RUST_NO_GLOBAL_SHORTCUT=1.
///
/// D-Bus API (org.kde.KGlobalAccel on /kglobalaccel, KF6):
/// doRegister(as actionId), shortcutKeys(as) -> a(ai),
/// defaultShortcutKeys(as) -> a(ai),
/// setShortcutKeys(as, a(ai) keys, u flags) -> a(ai) with
/// flags SetPresent=2, IsDefault=8. Keys are QKeySequence values
/// marshalled as (ai); Meta+Return is Qt::MetaModifier
/// (0x10000000) | Qt::Key_Return (0x01000004). Presses arrive as
/// org.kde.kglobalaccel.Component.globalShortcutPressed(s, s, x)
/// on /component/<unique with non-[A-Za-z0-9_] replaced by _>.
fn register_kglobalaccel_shortcut(
    app: &adw::Application,
    activate: Rc<dyn Fn(&adw::Application, Option<&str>, bool)>,
) {
    if std::env::var_os("PTYXIS_RUST_NO_GLOBAL_SHORTCUT").is_some() {
        launch_log("kglobalaccel: disabled via PTYXIS_RUST_NO_GLOBAL_SHORTCUT");
        return;
    }
    let Some(conn) = app.dbus_connection() else {
        launch_log("kglobalaccel: no D-Bus connection, skipping registration");
        return;
    };
    // Subscribe before registering so no press can be missed, and
    // so a key the user binds to our action later in System
    // Settings also works without restarting the app.
    let app_weak = app.downgrade();
    conn.signal_subscribe(
        Some("org.kde.kglobalaccel"),
        Some("org.kde.kglobalaccel.Component"),
        Some("globalShortcutPressed"),
        Some("/component/dev_ptyxis_Rust"),
        None,
        gio::DBusSignalFlags::NONE,
        move |_conn, _sender, _path, _iface, _signal, params| {
            let component = params.child_value(0).get::<String>();
            let action = params.child_value(1).get::<String>();
            if component.as_deref() == Some(APP_ID) && action.as_deref() == Some("present") {
                launch_log("kglobalaccel: present shortcut pressed");
                if let Some(app) = app_weak.upgrade() {
                    activate(&app, None, true);
                }
            }
        },
    );
    // Registration calls run on a thread (GDBusConnection is
    // thread-safe) so a slow/absent daemon can never delay startup.
    std::thread::spawn(move || {
        let action_id: Vec<String> = vec![
            APP_ID.to_string(),
            "present".to_string(),
            APP_NAME.to_string(),
            "Present Ptyxis Rust window".to_string(),
        ];
        let call = |method: &str, params: glib::Variant| {
            conn.call_sync(
                Some("org.kde.kglobalaccel"),
                "/kglobalaccel",
                "org.kde.KGlobalAccel",
                method,
                Some(&params),
                None,
                gio::DBusCallFlags::NONE,
                2000,
                None::<&gio::Cancellable>,
            )
        };
        let keys_of = |reply: &glib::Variant| -> Vec<Vec<i32>> {
            reply
                .child_value(0)
                .get::<Vec<(Vec<i32>,)>>()
                .map(|keys| keys.into_iter().map(|(seq,)| seq).collect())
                .unwrap_or_default()
        };
        if let Err(error) = call("doRegister", (action_id.clone(),).to_variant()) {
            // Not KDE, or daemon absent: the _launch binding and
            // --present remain the wake-up paths.
            launch_log(&format!("kglobalaccel: doRegister failed (not KDE?): {error}"));
            return;
        }
        let active = call("shortcutKeys", (action_id.clone(),).to_variant())
            .map(|reply| keys_of(&reply))
            .unwrap_or_default();
        if !active.is_empty() {
            launch_log(&format!(
                "kglobalaccel: present action already bound to {active:?}, leaving it"
            ));
            return;
        }
        let default = call("defaultShortcutKeys", (action_id.clone(),).to_variant())
            .map(|reply| keys_of(&reply))
            .unwrap_or_default();
        if !default.is_empty() {
            launch_log(
                "kglobalaccel: present action has a default but no active key \
                 (unbound in System Settings), respecting that",
            );
            return;
        }
        // First registration: record Meta+Return as the default
        // (restorable in System Settings), then claim it as the
        // active key. If another action (e.g. the _launch service
        // binding) already owns it in the live daemon, the daemon
        // assigns nothing and returns an empty list.
        let meta_return: i32 = 0x1100_0004; // Qt::MetaModifier | Qt::Key_Return
        let keys = vec![(vec![meta_return],)];
        let _ = call(
            "setShortcutKeys",
            (action_id.clone(), keys.clone(), 8u32).to_variant(), // IsDefault
        );
        match call(
            "setShortcutKeys",
            (action_id, keys, 2u32).to_variant(), // SetPresent
        ) {
            Ok(reply) => {
                let assigned = keys_of(&reply);
                if assigned.is_empty() {
                    launch_log(
                        "kglobalaccel: Meta+Return already owned by another action \
                         in the live daemon (likely the _launch service binding); \
                         present action registered without a key",
                    );
                } else {
                    launch_log(&format!(
                        "kglobalaccel: present action bound to {assigned:?} (Meta+Return)"
                    ));
                }
            }
            Err(error) => {
                launch_log(&format!("kglobalaccel: setShortcutKeys failed: {error}"));
            }
        }
    });
}

/// Present the existing main window if one is alive. Returns false
/// when the registry has no live window (e.g. a zombie primary whose
/// window was destroyed but whose process lingered): the caller must
/// build a fresh window instead of presenting an empty registry.
fn present_existing_window(app: &adw::Application, startup_id: Option<&str>) -> bool {
    let token = startup_id.filter(|id| !id.is_empty());
    let registry_count = WINDOWS.with(|windows| windows.borrow().len());
    launch_log(&format!(
        "re-activation received (activation token: {}, registry windows: {registry_count})",
        if token.is_some() { "yes" } else { "no" }
    ));
    // A registry entry whose window is no longer among the app's
    // toplevels is dead weight from a destroyed window; skip it.
    let app_windows = app.windows();
    let state = WINDOWS.with(|windows| {
        windows
            .borrow()
            .iter()
            .rev()
            .find(|state| {
                app_windows
                    .iter()
                    .any(|window| window == state.window.upcast_ref::<gtk::Window>())
            })
            .cloned()
    });
    if let Some(state) = state {
        if let Some(startup_id) = token {
            state.window.set_startup_id(startup_id);
        }
        state.window.present();
        if token.is_none() {
            kwin_activate_window();
        }
        // Even with a token, present() can lose to focus-stealing
        // prevention; if the window is still not active shortly
        // after, ask KWin directly.
        let weak_window = state.window.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
            if let Some(window) = weak_window.upgrade() {
                if !window.is_active() {
                    launch_log("window still not active 300ms after present; kwin fallback");
                    kwin_activate_window();
                }
            }
        });
        if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
            glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
                pane.terminal.grab_focus();
            });
        }
        return true;
    }
    if let Some(window) = app
        .active_window()
        .or_else(|| app.windows().into_iter().next())
    {
        if let Some(startup_id) = token {
            window.set_startup_id(startup_id);
        }
        window.present();
        if token.is_none() {
            kwin_activate_window();
        }
        let weak_window = window.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
            if let Some(window) = weak_window.upgrade() {
                if !window.is_active() {
                    launch_log("window still not active 300ms after present; kwin fallback");
                    kwin_activate_window();
                }
            }
        });
        return true;
    }
    launch_log("re-activation: no live window to present");
    false
}

fn main() -> glib::ExitCode {
    // First thing, before option parsing or any GTK work: leave a
    // trace even if startup dies immediately. A second launch that
    // forwards to the primary instance also logs here, then exits;
    // the primary logs the matching re-activation line.
    install_panic_hook();
    launch_log(&format!(
        "launch: version={} args={:?} GSK_RENDERER={} XDG_SESSION_TYPE={} WAYLAND_DISPLAY={} activation-token={}",
        env!("CARGO_PKG_VERSION"),
        std::env::args().collect::<Vec<_>>(),
        std::env::var("GSK_RENDERER").unwrap_or_else(|_| "(unset, default cairo)".to_string()),
        std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "(unset)".to_string()),
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "set"
        } else {
            "unset"
        },
        if std::env::var_os("XDG_ACTIVATION_TOKEN").is_some()
            || std::env::var_os("DESKTOP_STARTUP_ID").is_some()
        {
            "yes"
        } else {
            "no"
        },
    ));
    // Memory budget (PSS <= 100 MiB idle): the GL/Vulkan GSK renderer
    // pulls Mesa/LLVM and large GPU texture heaps into the process
    // (measured 237 MiB PSS in VM, ~300 MiB on the target laptop).
    // Cairo is the traditional VTE path and measured ~100 MiB in the
    // same VM including software-Mesa overhead that a real GPU session
    // does not pay. Transparency still works; backdrop blur needs GL,
    // so GSK_RENDERER=gl remains an explicit opt-in override.
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "cairo");
    }
    // One malloc arena + eager trim/mmap thresholds: GTK worker threads
    // otherwise keep per-thread arenas of freed heap resident.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 1);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 64 * 1024);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 64 * 1024);
    }
    let started = Instant::now();
    let options = match parse_options() {
        ParseResult::Run(options) => options,
        ParseResult::Exit(code) => {
            launch_log(&format!("exiting after option parsing: code {code}"));
            return glib::ExitCode::from(code as u8);
        }
    };
    if let Some(path) = &options.import_palette {
        return match import_palette(path, &user_palette_dir()) {
            Ok(palette) => {
                println!(
                    "Imported palette {} ({}) into {}",
                    palette.name,
                    palette.id,
                    user_palette_dir().display()
                );
                glib::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ptyxis-rust: failed to import palette: {error}");
                glib::ExitCode::from(1)
            }
        };
    }
    if options.apply_theme {
        let mut settings = match AppSettings::load() {
            Ok(settings) => settings,
            Err(error) => {
                launch_log(&format!("failed to load settings: {error}"));
                return glib::ExitCode::from(1);
            }
        };
        // Load the full catalog first (including palettes read in memory
        // from the installed Ptyxis binary) so the upstream palette can be
        // validated before any setting changes.
        let installed = discover_installed_palettes();
        let installed_source = installed.source.clone();
        let discovery_notes = installed.notes.clone();
        let mut catalog = PaletteCatalog::new();
        catalog.load_discovered_full(
            &user_palette_dir(),
            &installed_palette_dirs(),
            installed.palettes,
            installed.source,
            installed.notes,
        );
        let available: std::collections::HashSet<String> = catalog
            .palettes()
            .iter()
            .map(|palette| palette.id.clone())
            .collect();
        let result = settings.apply_upstream_theme(&|id| available.contains(id));
        return match result {
            Ok(report) => {
                // Migrate the saved session so the next launch restores
                // panes on the applied profile, not the pre-apply one
                // (the GUI apply path switches live panes instead).
                if let Some(mut session) = load_session() {
                    if session.remap_all_profiles(&report.profile_uuid) > 0 {
                        let path = session_path();
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if let Ok(json) = serde_json::to_vec_pretty(&session) {
                            let _ = std::fs::write(&path, json);
                        }
                    }
                }
                let palette_name = catalog
                    .get(&report.palette_id)
                    .map(|palette| palette.name.clone())
                    .unwrap_or_else(|| report.palette_id.clone());
                println!("{}", report.summary(&palette_name));
                match &installed_source {
                    Some(source) => println!(
                        "Read {} palette(s) from the installed Ptyxis binary at {} (in memory, read-only; nothing was copied).",
                        catalog.installed_count(),
                        source.display()
                    ),
                    None => println!(
                        "No palettes were read from an installed Ptyxis binary."
                    ),
                }
                println!(
                    "Window dressing (titlebar/selected tab/popover/bell/scarf colors, transparency and blur) follows the applied theme."
                );
                glib::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ptyxis-rust: failed to apply installed Ptyxis theme: {error}");
                for note in &discovery_notes {
                    eprintln!("ptyxis-rust: palette discovery: {note}");
                }
                glib::ExitCode::from(1)
            }
        };
    }
    if options.import_upstream {
        let mut settings = match AppSettings::load() {
            Ok(settings) => settings,
            Err(error) => {
                launch_log(&format!("failed to load settings: {error}"));
                return glib::ExitCode::from(1);
            }
        };
        let result = settings.import_upstream_profiles();
        return match result {
            Ok(report) => {
                println!("{}", report.summary());
                glib::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ptyxis-rust: failed to import Ptyxis profiles: {error}");
                glib::ExitCode::from(1)
            }
        };
    }

    let settings = match AppSettings::load() {
        Ok(settings) => settings,
        Err(error) => {
            launch_log(&format!("failed to load settings: {error}"));
            return glib::ExitCode::from(1);
        }
    };
    let shared = SharedState::new(settings);
    // A CLI `--apply-ptyxis-theme` while the GUI is running changes the
    // default profile externally. Reload settings and switch live panes
    // instead of keeping (and later re-persisting) the stale profile.
    {
        let app_settings = shared.settings.borrow().app_settings();
        let shared_watch = shared.clone();
        app_settings.connect_changed(Some("default-profile-uuid"), move |settings, _| {
            let new_uuid = settings.string("default-profile-uuid").to_string();
            if new_uuid.is_empty()
                || shared_watch.settings.borrow().profiles.default_uuid() == new_uuid
            {
                return;
            }
            if let Ok(reloaded) = AppSettings::load() {
                *shared_watch.settings.borrow_mut() = reloaded;
            }
            shared_watch.ensure_palettes_loaded();
            switch_all_panes_to_profile(&new_uuid);
        });
        // Keep the Settings object alive for the process lifetime.
        std::mem::forget(app_settings);
    }
    {
        // A CLI apply/import while the GUI runs also rewrites shortcuts;
        // reload and rebind live. The app object exists by the time any
        // external change can arrive, so look it up through the windows.
        let shortcuts_settings = shared.settings.borrow().shortcuts_settings();
        let shared_watch = shared.clone();
        shortcuts_settings.connect_changed(None, move |_, _| {
            if let Ok(reloaded) = AppSettings::load() {
                // Only shortcuts are reloaded here; the default-profile
                // watcher above owns profile switching.
                let shortcuts = reloaded.shortcuts.clone();
                shared_watch.settings.borrow_mut().shortcuts = shortcuts;
            }
            let windows: Vec<Rc<WindowState>> = WINDOWS.with(|windows| windows.borrow().clone());
            if let Some(window) = windows.first() {
                install_accelerators(&window.app, &shared_watch);
            }
        });
        std::mem::forget(shortcuts_settings);
    }
    let options = Rc::new(options);
    let mut builder = adw::Application::builder().application_id(APP_ID);
    if options.standalone {
        builder = builder.flags(gio::ApplicationFlags::NON_UNIQUE);
    } else {
        // Unique by default: a second launch forwards to the primary
        // instance instead of opening another window. Handling the
        // command line (instead of only activate) gives the primary
        // the second launch's platform data, which carries the
        // xdg-activation token as startup-notification-id.
        builder = builder.flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    }
    let app = builder.build();
    install_accelerators(&app, &shared);

    let standalone = options.standalone;
    let present_flag = options.present;
    let gapplication_service = options.gapplication_service;
    // Whether a window was ever built in this process. Re-activation
    // is decided by whether a *live* window exists (registry), not by
    // activation count: a zombie primary whose window was destroyed
    // must rebuild a window, not present an empty registry.
    let built_once = Rc::new(Cell::new(false));
    let css_installed = Rc::new(Cell::new(false));
    let activate: Rc<dyn Fn(&adw::Application, Option<&str>, bool)> =
        Rc::new(move |app, startup_id, present_requested| {
        if !css_installed.replace(true) {
            if let Some(display) = gtk::gdk::Display::default() {
                let provider = gtk::CssProvider::new();
                provider.load_from_string(
                    "scrollbar.overlay-indicator.vertical range.vertical trough slider { outline-width: 0; } \
                     tabbar tabbox, tabbar tabboxchild, tabbar tab { min-width: 0; }",
                );
                gtk::style_context_add_provider_for_display(
                    &display,
                    &provider,
                    gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
            }
        }
        let rebuilding = built_once.get();
        if rebuilding {
            if present_requested {
                launch_log("explicit --present / present action received");
            }
            if present_existing_window(app, startup_id) {
                return;
            }
            launch_log("no live window in registry; rebuilding window (zombie primary)");
        }
        built_once.set(true);

        let restore_enabled =
            options.restore_session && shared.settings.borrow().general.restore_session;
        let save_session = restore_enabled
            && options.command.is_empty()
            && options.working_directory.is_none()
            && options.tab_with_profile.is_none();
        let state = build_window(app, save_session, shared.clone());
        let cwd = options
            .working_directory
            .clone()
            .map(|path| valid_cwd(&path))
            .unwrap_or_else(home_dir);

        let restored = if restore_enabled
            && (rebuilding || options.command.is_empty())
            && options.working_directory.is_none()
            && options.tab_with_profile.is_none()
        {
            load_session()
        } else {
            None
        };

        if let Some(session) = restored {
            let selected = session.selected_tab;
            let mut restored_any = false;
            for tab in session.tabs {
                restored_any |= state.add_restored_tab(tab);
            }
            if !restored_any {
                let uuid = state.focused_profile_uuid();
                let profile = state.profile(&uuid);
                state.add_fresh_tab(initial_cwd_for_profile(&profile, &cwd), None, uuid);
            } else if let Some(page) = state
                .tab_view
                .nth_page(selected.min(state.tab_view.n_pages().saturating_sub(1) as usize) as i32)
                .into()
            {
                state.tab_view.set_selected_page(&page);
            }
        } else {
            let uuid = if rebuilding {
                state.focused_profile_uuid()
            } else {
                options
                    .tab_with_profile
                    .clone()
                    .unwrap_or_else(|| state.focused_profile_uuid())
            };
            let profile = state.profile(&uuid);
            let cwd = if options.working_directory.is_some() {
                cwd
            } else {
                initial_cwd_for_profile(&profile, &cwd)
            };
            let command = if rebuilding || options.command.is_empty() {
                None
            } else {
                Some(options.command.clone())
            };
            state.add_fresh_tab(cwd, command, profile.uuid);
        }

        if !rebuilding {
            apply_benchmark_shape(&state);
        }
        if !rebuilding && options.open_preferences || std::env::var_os("PTYXIS_RUST_OPEN_PREFERENCES").is_some() {
            let page = options
                .preferences_page
                .clone()
                .or_else(|| std::env::var("PTYXIS_RUST_PREFERENCES_PAGE").ok());
            present_preferences(&state, page.as_deref());
        }

        if std::env::var_os("PTYXIS_RUST_STARTUP_LOG").is_some() {
            let started = started;
            state.window.add_tick_callback(move |_, _| {
                eprintln!(
                    "ptyxis-rust first-frame-ms={:.3}",
                    started.elapsed().as_secs_f64() * 1000.0
                );
                glib::ControlFlow::Break
            });
        }
        if let Some(startup_id) = startup_id.filter(|id| !id.is_empty()) {
            state.window.set_startup_id(startup_id);
        }
        state.window.present();
        launch_log(&format!(
            "window built and presented (registry windows: {})",
            WINDOWS.with(|windows| windows.borrow().len())
        ));
        if let Some(pane) = state.selected_tab().and_then(|tab| tab.focused_pane()) {
            glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
                pane.terminal.grab_focus();
            });
        }
    });
    {
        let activate = activate.clone();
        let present = present_flag;
        app.connect_activate(move |app| activate(app, None, present));
    }
    // D-Bus wake-up interface: org.gtk.Actions "present" on the
    // application object, as a fallback global-shortcut binding:
    //   gdbus call --session --dest dev.ptyxis.Rust \
    //     --object-path /dev/ptyxis/Rust \
    //     --method org.gtk.Actions.Activate present '[]' '{}'
    // (Only reaches a running instance; bind --present to also
    // start the app when it is not running.)
    {
        let activate = activate.clone();
        let action = gio::SimpleAction::new("present", None);
        let app_weak = app.downgrade();
        action.connect_activate(move |_, _| {
            if let Some(app) = app_weak.upgrade() {
                activate(&app, None, true);
            }
        });
        app.add_action(&action);
    }
    if !standalone {
        // Primary instance only: startup is not emitted for a
        // remote second launch, and standalone instances must not
        // fight over the same KGlobalAccel component.
        let activate = activate.clone();
        app.connect_startup(move |app| {
            register_kglobalaccel_shortcut(app, activate.clone());
        });
    }
    if !standalone {
        let activate = activate.clone();
        app.connect_command_line(move |app, command_line| {
            let startup_id = command_line
                .platform_data()
                .and_then(|data| {
                    glib::VariantDict::new(Some(&data))
                        .lookup::<String>("startup-notification-id")
                        .ok()
                        .flatten()
                })
                .filter(|id| !id.is_empty())
                // KDE shortcut launches may pass the token only via the
                // environment of the second launch, not platform data.
                .or_else(|| command_line.getenv("XDG_ACTIVATION_TOKEN").map(|s| s.to_string()))
                .or_else(|| command_line.getenv("DESKTOP_STARTUP_ID").map(|s| s.to_string()))
                .filter(|id| !id.is_empty());
            let present_requested = command_line
                .arguments()
                .iter()
                .any(|arg| arg.to_string_lossy() == "--present");
            launch_log(&format!(
                "command line forwarded from second launch (present: {present_requested}, token: {})",
                if startup_id.is_some() { "yes" } else { "no" }
            ));
            activate(app, startup_id.as_deref(), present_requested);
            glib::ExitCode::SUCCESS
        });
    }

    // Options were parsed above; do not let GTK reinterpret a user command.
    launch_log(&format!(
        "entering application run loop (standalone: {standalone}, present: {})",
        present_flag
    ));
    // Forward only --present: the primary instance reads it from the
    // forwarded command line, while a user command after `--` must
    // never be reinterpreted by GTK.
    let mut run_args: Vec<&str> = vec!["ptyxis-rust"];
    if present_flag {
        run_args.push("--present");
    }
    if gapplication_service {
        run_args.push("--gapplication-service");
    }
    let exit_code = app.run_with_args(&run_args);
    launch_log(&format!("application run loop exited: {exit_code:?}"));
    exit_code
}
