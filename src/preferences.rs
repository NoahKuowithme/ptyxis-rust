// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

//! Lazily-created Preferences window.
//!
//! The window is built only when requested and dropped on close. Palette
//! discovery is likewise deferred until a palette selector is opened.

use adw::prelude::*;
use gtk::gio;
use ptyxis_rust::installed::discover_installed_palettes;
use ptyxis_rust::palette::{import_palette, Palette, PaletteCatalog};
use ptyxis_rust::profile::{
    CursorBlinkMode, CursorShape, EraseBinding, ExitAction, PreserveDirectory, Profile,
};
use ptyxis_rust::settings::{installed_palette_dirs, user_palette_dir, AppSettings};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub struct SharedState {
    pub settings: Rc<RefCell<AppSettings>>,
    pub catalog: Rc<RefCell<PaletteCatalog>>,
    /// Profile UUID the window should switch every pane to on the next
    /// change notification (set by Apply Installed Ptyxis Theme).
    pub pending_profile: Rc<RefCell<Option<String>>>,
    /// The one non-built-in palette currently in use, kept after the full
    /// catalog is unloaded so idle memory does not carry hundreds of
    /// parsed palettes just to paint the focused profile.
    palette_cache: Rc<RefCell<Option<Palette>>>,
}

impl SharedState {
    pub fn new(settings: AppSettings) -> Self {
        Self {
            settings: Rc::new(RefCell::new(settings)),
            catalog: Rc::new(RefCell::new(PaletteCatalog::new())),
            pending_profile: Rc::new(RefCell::new(None)),
            palette_cache: Rc::new(RefCell::new(None)),
        }
    }

    pub fn ensure_palettes_loaded(&self) {
        if self.catalog.borrow().is_loaded() {
            return;
        }
        // Read palettes built into the installed Ptyxis binary (in memory,
        // read-only) before taking the catalog borrow.
        let installed = discover_installed_palettes();
        let mut catalog = self.catalog.borrow_mut();
        if !catalog.is_loaded() {
            catalog.load_discovered_full(
                &user_palette_dir(),
                &installed_palette_dirs(),
                installed.palettes,
                installed.source,
                installed.notes,
            );
        }
    }

    pub fn take_pending_profile(&self) -> Option<String> {
        self.pending_profile.borrow_mut().take()
    }

    pub fn palette(&self, id: &str) -> Palette {
        if let Some(palette) = self.palette_cache.borrow().as_ref() {
            if palette.id.eq_ignore_ascii_case(id) {
                return palette.clone();
            }
        }
        if let Some(palette) = self.catalog.borrow().get(id).cloned() {
            if palette.origin != ptyxis_rust::palette::PaletteOrigin::BuiltIn {
                *self.palette_cache.borrow_mut() = Some(palette.clone());
            }
            return palette;
        }
        // A profile may reference a user/installed palette. Load the catalog
        // on demand, keep only the palette in use, then unload the rest:
        // normal startup stays lazy and idle memory stays flat.
        self.ensure_palettes_loaded();
        let loaded = self.catalog.borrow().get(id).cloned();
        self.release_palettes();
        if let Some(palette) = loaded {
            *self.palette_cache.borrow_mut() = Some(palette.clone());
            return palette;
        }
        let fallback = self.catalog.borrow().get("gnome").cloned();
        fallback.expect("built-in GNOME palette")
    }

    /// Unload the full palette catalog (selector/Preferences closed or a
    /// single palette extracted) and return the heap pages shortly after,
    /// off any input path.
    pub fn release_palettes(&self) {
        let was_loaded = self.catalog.borrow().is_loaded();
        if was_loaded {
            self.catalog.borrow_mut().unload();
            gtk::glib::timeout_add_seconds_local_once(1, || unsafe {
                libc::malloc_trim(0);
            });
        }
    }
}

type ChangeCallback = Rc<dyn Fn()>;

/// Text check mark instead of a GtkImage suffix. GtkImage baselines trigger
/// repeated GTK warnings on some GTK/icon-theme combinations; a label keeps
/// the same affordance without another image widget.
fn check_label() -> gtk::Label {
    gtk::Label::new(Some("✓"))
}

fn switch_row(
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    on_change: impl Fn(bool) + 'static,
) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(title)
        .active(active)
        .build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    row.connect_active_notify(move |row| on_change(row.is_active()));
    row
}

fn entry_row(title: &str, text: &str, on_change: impl Fn(String) + 'static) -> adw::EntryRow {
    let row = adw::EntryRow::builder().title(title).text(text).build();
    row.set_show_apply_button(true);
    let callback = Rc::new(on_change);
    let apply_callback = callback.clone();
    row.connect_apply(move |row| apply_callback(row.text().to_string()));
    row.connect_changed(move |row| {
        // EntryRow with an apply button still emits changed; only commit on
        // apply/activate so partial commands and paths are not saved.
        let _ = row;
    });
    row
}

fn spin_row(
    title: &str,
    subtitle: Option<&str>,
    value: f64,
    lower: f64,
    upper: f64,
    step: f64,
    digits: u32,
    on_change: impl Fn(f64) + 'static,
) -> adw::SpinRow {
    let adjustment = gtk::Adjustment::new(value, lower, upper, step, step * 10.0, 0.0);
    let row = adw::SpinRow::builder()
        .title(title)
        .adjustment(&adjustment)
        .digits(digits)
        .build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    row.connect_value_notify(move |row| on_change(row.value()));
    row
}

fn combo_row(
    title: &str,
    options: &[(&str, &str)],
    selected: &str,
    on_change: impl Fn(String) + 'static,
) -> adw::ComboRow {
    let labels: Vec<&str> = options.iter().map(|(_, label)| *label).collect();
    let model = gtk::StringList::new(&labels);
    let row = adw::ComboRow::builder().title(title).model(&model).build();
    if let Some(index) = options.iter().position(|(value, _)| *value == selected) {
        row.set_selected(index as u32);
    }
    let values: Vec<String> = options.iter().map(|(value, _)| value.to_string()).collect();
    row.connect_selected_notify(move |row| {
        if let Some(value) = values.get(row.selected() as usize) {
            on_change(value.clone());
        }
    });
    row
}

fn action_row(title: &str, subtitle: Option<&str>) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    row
}

fn button_row(title: &str, on_click: impl Fn() + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .activatable(true)
        .build();
    row.connect_activated(move |_| on_click());
    row
}

fn update_profile<F>(shared: &SharedState, uuid: &str, on_change: &ChangeCallback, update: F)
where
    F: FnOnce(&mut Profile),
{
    let profile = {
        let settings = shared.settings.borrow();
        settings.profiles.get(uuid).cloned()
    };
    let Some(mut profile) = profile else {
        return;
    };
    update(&mut profile);
    shared.settings.borrow_mut().save_profile(profile);
    on_change();
}

fn update_general<F>(shared: &SharedState, on_change: &ChangeCallback, update: F)
where
    F: FnOnce(&mut ptyxis_rust::settings::GeneralSettings),
{
    {
        let mut settings = shared.settings.borrow_mut();
        update(&mut settings.general);
        settings.save_general();
    }
    on_change();
}

fn palette_preview(palette: &Palette, dark: bool) -> gtk::Label {
    let variant = palette.variant(dark);
    let mut markup = String::new();
    for color in &variant.colors[1..7] {
        markup.push_str(&format!("<span foreground=\"{color}\">██</span>"));
    }
    let label = gtk::Label::new(None);
    label.set_markup(&markup);
    label.set_tooltip_text(Some(&format!(
        "{} foreground on {} background",
        variant.foreground, variant.background
    )));
    label
}

fn present_palette_selector(
    parent: &adw::PreferencesWindow,
    shared: SharedState,
    profile_uuid: String,
    on_change: ChangeCallback,
    on_applied: ChangeCallback,
) {
    shared.ensure_palettes_loaded();

    let window = adw::Window::builder()
        .title("Select Palette")
        .transient_for(parent)
        .modal(true)
        .default_width(560)
        .default_height(640)
        .build();
    let header = adw::HeaderBar::new();
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search palettes")
        .hexpand(true)
        .build();
    header.set_title_widget(Some(&search));

    let show_all = gtk::CheckButton::with_label("Show all");
    header.pack_end(&show_all);

    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.append(&scrolled);

    let status = gtk::Label::new(None);
    status.set_wrap(true);
    status.set_xalign(0.0);
    content.append(&status);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&content));
    window.set_content(Some(&toolbar));

    let rebuild = {
        let shared = shared.clone();
        let profile_uuid = profile_uuid.clone();
        let on_change = on_change.clone();
        let on_applied = on_applied.clone();
        let list = list.clone();
        let search = search.clone();
        let show_all = show_all.clone();
        let status = status.clone();
        let window = window.clone();
        Rc::new(move || {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let query = search.text().to_string().to_ascii_lowercase();
            let dark = adw::StyleManager::default().is_dark();
            let current = shared
                .settings
                .borrow()
                .profiles
                .get(&profile_uuid)
                .map(|profile| profile.palette.clone())
                .unwrap_or_default();
            let palettes = shared.catalog.borrow().palettes().to_vec();
            let mut shown = 0;
            for palette in palettes {
                let matches_query = query.is_empty()
                    || palette.name.to_ascii_lowercase().contains(&query)
                    || palette.id.to_ascii_lowercase().contains(&query);
                let visible = matches_query
                    && (show_all.is_active()
                        || palette.primary
                        || palette.id == current
                        || (dark && palette.has_dark())
                        || (!dark && palette.has_light()));
                if !visible {
                    continue;
                }
                shown += 1;
                let row = adw::ActionRow::builder()
                    .title(&palette.name)
                    .subtitle(format!(
                        "{} · {} · {}",
                        palette.id,
                        palette.origin.label(),
                        if palette.has_light() && palette.has_dark() {
                            "Light + Dark"
                        } else if palette.has_dark() {
                            "Dark"
                        } else {
                            "Light"
                        }
                    ))
                    .activatable(true)
                    .build();
                row.add_suffix(&palette_preview(&palette, dark));
                if palette.id == current {
                    row.add_suffix(&check_label());
                }
                let shared = shared.clone();
                let profile_uuid = profile_uuid.clone();
                let on_change = on_change.clone();
                let on_applied = on_applied.clone();
                let palette_id = palette.id.clone();
                let window = window.clone();
                row.connect_activated(move |_| {
                    update_profile(&shared, &profile_uuid, &on_change, |profile| {
                        profile.palette = palette_id.clone();
                    });
                    on_applied();
                    window.close();
                });
                list.append(&row);
            }
            let errors = shared.catalog.borrow().errors.len();
            status.set_text(&format!(
                "{shown} palettes shown. Palettes built into the installed Ptyxis are read in memory from its binary (read-only, never copied); user palettes win over installed ones with the same ID.{}",
                if errors > 0 {
                    format!(" {errors} invalid palette file(s) were skipped.")
                } else {
                    String::new()
                }
            ));
        })
    };
    rebuild();
    {
        let rebuild = rebuild.clone();
        search.connect_search_changed(move |_| rebuild());
    }
    {
        let rebuild = rebuild.clone();
        show_all.connect_toggled(move |_| rebuild());
    }
    {
        let shared = shared.clone();
        window.connect_close_request(move |_| {
            // The full catalog was only needed to pick from; drop it so
            // hundreds of parsed palettes do not stay resident.
            shared.release_palettes();
            gtk::glib::Propagation::Proceed
        });
    }
    window.present();
    search.grab_focus();
}

fn import_palette_dialog(
    parent: &adw::PreferencesWindow,
    shared: SharedState,
    on_change: ChangeCallback,
    status_text: Rc<RefCell<String>>,
    refresh_appearance: ChangeCallback,
) {
    let dialog = gtk::FileDialog::builder()
        .title("Import Palette")
        .modal(true)
        .build();
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Ptyxis palettes"));
    filter.add_pattern("*.palette");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    dialog.set_filters(Some(&filters));
    dialog.set_default_filter(Some(&filter));

    let parent = parent.clone();
    dialog.open(Some(&parent), None::<&gio::Cancellable>, move |result| {
        let Ok(file) = result else {
            return;
        };
        let Some(path) = file.path() else {
            *status_text.borrow_mut() =
                "Import failed: the selected file has no local path.".to_string();
            refresh_appearance();
            return;
        };
        // Take the result first; no borrow is held while callbacks run.
        let result = import_palette(&path, &user_palette_dir());
        match result {
            Ok(palette) => {
                shared
                    .catalog
                    .borrow_mut()
                    .insert_user_palette(palette.clone());
                *status_text.borrow_mut() = format!(
                    "Imported palette “{}” ({}) into the user palette directory.",
                    palette.name, palette.id
                );
                on_change();
                refresh_appearance();
            }
            Err(error) => {
                *status_text.borrow_mut() = format!("Import failed: {error}");
                refresh_appearance();
            }
        }
    });
}

/// Human-readable accelerator label, e.g. `<ctrl><shift>t` -> "Ctrl+Shift+T".
fn accel_label(accelerator: &str) -> String {
    if accelerator.trim().is_empty() {
        return "Disabled".to_string();
    }
    match gtk::accelerator_parse(accelerator) {
        Some((key, mods)) => gtk::accelerator_get_label(key, mods).to_string(),
        None => accelerator.to_string(),
    }
}

fn capture_shortcut(
    parent: &adw::PreferencesWindow,
    shared: SharedState,
    key: String,
    title: String,
    on_change: ChangeCallback,
    refresh_labels: ChangeCallback,
) {
    let window = adw::Window::builder()
        .title("Set Shortcut")
        .transient_for(parent)
        .modal(true)
        .default_width(360)
        .default_height(160)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);
    content.set_valign(gtk::Align::Center);
    let heading = gtk::Label::new(Some(&format!("Press a shortcut for {title}")));
    heading.add_css_class("title-3");
    heading.set_wrap(true);
    content.append(&heading);
    let hint = gtk::Label::new(Some("Esc to cancel · Backspace to clear"));
    hint.add_css_class("dim-label");
    content.append(&hint);
    window.set_content(Some(&content));

    let controller = gtk::EventControllerKey::new();
    let window_weak = window.downgrade();
    controller.connect_key_pressed(move |_, keyval, _code, mods| {
        let close = |window_weak: &gtk::glib::WeakRef<adw::Window>| {
            if let Some(window) = window_weak.upgrade() {
                window.close();
            }
        };
        match keyval {
            gtk::gdk::Key::Escape => {
                close(&window_weak);
                return gtk::glib::Propagation::Stop;
            }
            gtk::gdk::Key::BackSpace => {
                shared.settings.borrow_mut().set_shortcut(&key, "");
                on_change();
                refresh_labels();
                close(&window_weak);
                return gtk::glib::Propagation::Stop;
            }
            // Modifier-only presses are not shortcuts yet.
            gtk::gdk::Key::Control_L
            | gtk::gdk::Key::Control_R
            | gtk::gdk::Key::Shift_L
            | gtk::gdk::Key::Shift_R
            | gtk::gdk::Key::Alt_L
            | gtk::gdk::Key::Alt_R
            | gtk::gdk::Key::Super_L
            | gtk::gdk::Key::Super_R
            | gtk::gdk::Key::Meta_L
            | gtk::gdk::Key::Meta_R => return gtk::glib::Propagation::Stop,
            _ => {}
        }
        let mods = mods
            & (gtk::gdk::ModifierType::CONTROL_MASK
                | gtk::gdk::ModifierType::SHIFT_MASK
                | gtk::gdk::ModifierType::ALT_MASK
                | gtk::gdk::ModifierType::SUPER_MASK);
        let accelerator = gtk::accelerator_name(keyval, mods).to_string();
        if accelerator.is_empty() {
            return gtk::glib::Propagation::Stop;
        }
        // Conflict: another action already owns this accelerator. Clear
        // the other binding (and say so via its row turning Disabled)
        // instead of leaving two actions fighting over one key.
        {
            let mut settings = shared.settings.borrow_mut();
            let conflicts: Vec<String> = settings
                .shortcuts
                .iter()
                .filter(|(other, value)| *other != &key && *value == &accelerator)
                .map(|(other, _)| other.clone())
                .collect();
            for other in conflicts {
                settings.set_shortcut(&other, "");
            }
            settings.set_shortcut(&key, &accelerator);
        }
        on_change();
        refresh_labels();
        close(&window_weak);
        gtk::glib::Propagation::Stop
    });
    window.add_controller(controller);
    window.present();
}

fn shortcuts_page(
    parent: &adw::PreferencesWindow,
    shared: &SharedState,
    on_change: &ChangeCallback,
) -> adw::PreferencesPage {
    use ptyxis_rust::settings::SHORTCUT_KEYS;
    let page = adw::PreferencesPage::builder()
        .name("shortcuts")
        .title("Shortcuts")
        .icon_name("preferences-desktop-keyboard-shortcuts-symbolic")
        .build();

    // (key, suffix label) pairs so labels refresh in place after capture.
    let labels: Rc<RefCell<Vec<(String, gtk::Label)>>> = Rc::new(RefCell::new(Vec::new()));
    let refresh_labels: ChangeCallback = {
        let shared = shared.clone();
        let labels = labels.clone();
        Rc::new(move || {
            let settings = shared.settings.borrow();
            for (key, label) in labels.borrow().iter() {
                label.set_text(&accel_label(settings.shortcut(key)));
            }
        })
    };

    let groups: &[(&str, &[&str])] = &[
        (
            "Terminal",
            &[
                "copy-clipboard",
                "paste-clipboard",
                "select-all",
                "select-none",
                "search",
                "reset",
                "reset-and-clear",
                "popup-menu",
            ],
        ),
        (
            "Tabs and Windows",
            &[
                "new-tab",
                "new-window",
                "close-tab",
                "close-other-tabs",
                "close-window",
                "detach-tab",
                "tab-overview",
                "tab-menu",
                "primary-menu",
                "move-previous-tab",
                "move-next-tab",
                "move-tab-left",
                "move-tab-right",
                "focus-tab-1",
                "focus-tab-2",
                "focus-tab-3",
                "focus-tab-4",
                "focus-tab-5",
                "focus-tab-6",
                "focus-tab-7",
                "focus-tab-8",
                "focus-tab-9",
                "focus-tab-10",
                "focus-tab-last",
                "undo-close-tab",
                "set-title",
            ],
        ),
        (
            "View",
            &[
                "zoom-in",
                "zoom-out",
                "zoom-one",
                "toggle-fullscreen",
                "preferences",
                "show-keyboard-shortcuts",
            ],
        ),
        (
            "Split Panes",
            &[
                "split-right",
                "split-down",
                "close-pane",
                "focus-next-pane",
                "focus-previous-pane",
                "equalize-panes",
                "toggle-maximize-pane",
            ],
        ),
    ];
    for (group_title, keys) in groups {
        let group = adw::PreferencesGroup::builder().title(*group_title).build();
        for key in *keys {
            let Some((_, title, _)) = SHORTCUT_KEYS.iter().find(|(known, _, _)| known == key)
            else {
                continue;
            };
            let row = adw::ActionRow::builder()
                .title(*title)
                .activatable(true)
                .build();
            let label = gtk::Label::new(Some(&accel_label(shared.settings.borrow().shortcut(key))));
            label.add_css_class("dim-label");
            row.add_suffix(&label);
            labels.borrow_mut().push((key.to_string(), label));
            let parent = parent.clone();
            let shared = shared.clone();
            let on_change = on_change.clone();
            let refresh_labels = refresh_labels.clone();
            let key = key.to_string();
            let title = title.to_string();
            row.connect_activated(move |_| {
                capture_shortcut(
                    &parent,
                    shared.clone(),
                    key.clone(),
                    title.clone(),
                    on_change.clone(),
                    refresh_labels.clone(),
                );
            });
            group.add(&row);
        }
        page.add(&group);
    }
    page
}

fn general_page(shared: &SharedState, on_change: &ChangeCallback) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .name("general")
        .title("General")
        .icon_name("preferences-system-symbolic")
        .build();
    let general = shared.settings.borrow().general.clone();

    let behavior = adw::PreferencesGroup::builder().title("Behavior").build();
    behavior.add(&combo_row(
        "New Tab Position",
        &[("last", "Last"), ("next", "Next to Current")],
        &general.new_tab_position,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |value| {
                update_general(&shared, &on_change, |general| {
                    general.new_tab_position = value;
                })
            }
        },
    ));
    behavior.add(&switch_row(
        "Restore Session",
        Some("Restore tabs and split panes on startup"),
        general.restore_session,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |active| {
                update_general(&shared, &on_change, |general| {
                    general.restore_session = active;
                })
            }
        },
    ));
    behavior.add(&switch_row(
        "Prompt on Close",
        Some("Ask before closing a tab with a foreground process"),
        general.prompt_on_close,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |active| {
                update_general(&shared, &on_change, |general| {
                    general.prompt_on_close = active;
                })
            }
        },
    ));
    behavior.add(&switch_row(
        "Ignore OSC Title",
        None,
        general.ignore_osc_title,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |active| {
                update_general(&shared, &on_change, |general| {
                    general.ignore_osc_title = active;
                })
            }
        },
    ));
    behavior.add(&switch_row(
        "Disable Dynamic Title",
        None,
        general.disable_dynamic_title,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |active| {
                update_general(&shared, &on_change, |general| {
                    general.disable_dynamic_title = active;
                })
            }
        },
    ));
    behavior.add(&switch_row(
        "Toast on Copy",
        None,
        general.toast_on_copy_clipboard,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |active| {
                update_general(&shared, &on_change, |general| {
                    general.toast_on_copy_clipboard = active;
                })
            }
        },
    ));
    page.add(&behavior);

    let terminal = adw::PreferencesGroup::builder().title("Terminal").build();
    terminal.add(&combo_row(
        "Scrollbar Policy",
        &[
            ("never", "Never"),
            ("system", "System"),
            ("always", "Always"),
        ],
        &general.scrollbar_policy,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |value| {
                update_general(&shared, &on_change, |general| {
                    general.scrollbar_policy = value;
                })
            }
        },
    ));
    terminal.add(&combo_row(
        "Text Blink Mode",
        &[
            ("never", "Never"),
            ("focused", "Focused"),
            ("unfocused", "Unfocused"),
            ("always", "Always"),
        ],
        &general.text_blink_mode,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |value| {
                update_general(&shared, &on_change, |general| {
                    general.text_blink_mode = value;
                })
            }
        },
    ));
    terminal.add(&switch_row(
        "Ctrl-scroll Zoom",
        None,
        general.enable_zoom_scroll_ctrl,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |active| {
                update_general(&shared, &on_change, |general| {
                    general.enable_zoom_scroll_ctrl = active;
                })
            }
        },
    ));
    terminal.add(&switch_row(
        "Disable Padding",
        None,
        general.disable_padding,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |active| {
                update_general(&shared, &on_change, |general| {
                    general.disable_padding = active;
                })
            }
        },
    ));
    page.add(&terminal);
    page
}

fn appearance_style_group(
    shared: &SharedState,
    on_change: &ChangeCallback,
) -> adw::PreferencesGroup {
    let general = shared.settings.borrow().general.clone();
    let style = adw::PreferencesGroup::builder().title("Style").build();
    style.add(&combo_row(
        "Interface Style",
        &[("system", "System"), ("light", "Light"), ("dark", "Dark")],
        &general.interface_style,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |value| {
                update_general(&shared, &on_change, |general| {
                    general.interface_style = value;
                })
            }
        },
    ));
    style.add(&switch_row(
        "Blur Background",
        Some("Blurs what is visible behind transparent windows"),
        general.blur_background,
        {
            let shared = shared.clone();
            let on_change = on_change.clone();
            move |active| {
                update_general(&shared, &on_change, |general| {
                    general.blur_background = active;
                })
            }
        },
    ));
    style
}

/// The only Appearance group that changes after construction (default
/// profile palette + import status). Refreshing replaces just this group;
/// the page, its header icon, and the other pages are left alone.
fn appearance_palette_groups(
    parent: &adw::PreferencesWindow,
    shared: &SharedState,
    on_change: &ChangeCallback,
    refresh_profiles: ChangeCallback,
    refresh_appearance: ChangeCallback,
    status_text: Rc<RefCell<String>>,
) -> Vec<adw::PreferencesGroup> {
    let default_profile = shared.settings.borrow().profiles.default_profile().clone();
    let palette_group = adw::PreferencesGroup::builder().title("Palette").build();
    let palette_row = action_row(
        "Palette",
        Some(&shared.palette(&default_profile.palette).name),
    );
    palette_row.add_suffix(&palette_preview(
        &shared.palette(&default_profile.palette),
        adw::StyleManager::default().is_dark(),
    ));
    palette_row.set_activatable(true);
    {
        let parent = parent.clone();
        let shared = shared.clone();
        let on_change = on_change.clone();
        let refresh_profiles = refresh_profiles.clone();
        let refresh_appearance = refresh_appearance.clone();
        let uuid = default_profile.uuid.clone();
        palette_row.connect_activated(move |_| {
            let refresh_profiles = refresh_profiles.clone();
            let refresh_appearance = refresh_appearance.clone();
            present_palette_selector(
                &parent,
                shared.clone(),
                uuid.clone(),
                on_change.clone(),
                Rc::new(move || {
                    refresh_profiles();
                    refresh_appearance();
                }),
            );
        });
    }
    palette_group.add(&palette_row);

    let installed_group = adw::PreferencesGroup::builder()
        .title("Installed Ptyxis")
        .build();
    installed_group.add(&button_row("Import Palette…", {
        let parent = parent.clone();
        let shared = shared.clone();
        let on_change = on_change.clone();
        let status_text = status_text.clone();
        let refresh_appearance = refresh_appearance.clone();
        move || {
            import_palette_dialog(
                &parent,
                shared.clone(),
                on_change.clone(),
                status_text.clone(),
                refresh_appearance.clone(),
            )
        }
    }));
    installed_group.add(&button_row("Import Profiles", {
        let shared = shared.clone();
        let on_change = on_change.clone();
        let status_text = status_text.clone();
        let refresh_profiles = refresh_profiles.clone();
        let refresh_appearance = refresh_appearance.clone();
        move || {
            // Take the result and drop the RefMut before any callback.
            // Holding it across the match was the 0.2.0 crash: on_change ->
            // apply_settings_to_all -> settings.borrow() panicked with
            // "RefCell already mutably borrowed".
            let result = shared.settings.borrow_mut().import_upstream_profiles();
            match result {
                Ok(report) => {
                    *status_text.borrow_mut() = report.summary();
                    on_change();
                }
                Err(error) => {
                    *status_text.borrow_mut() = format!("Import failed: {error}");
                }
            }
            refresh_profiles();
            refresh_appearance();
        }
    }));
    installed_group.add(&button_row("Apply Installed Ptyxis Theme", {
        let shared = shared.clone();
        let on_change = on_change.clone();
        let status_text = status_text.clone();
        let refresh_profiles = refresh_profiles.clone();
        let refresh_appearance = refresh_appearance.clone();
        move || {
            // Load the catalog (including palettes read from the installed
            // Ptyxis binary) so the upstream palette can be validated
            // before anything changes.
            shared.ensure_palettes_loaded();
            let (palette_name, installed_count, discovery_note) = {
                let catalog = shared.catalog.borrow();
                (
                    catalog
                        .palettes()
                        .iter()
                        .map(|palette| (palette.id.clone(), palette.name.clone()))
                        .collect::<std::collections::HashMap<_, _>>(),
                    catalog.installed_count(),
                    catalog.discovery_notes.join(" "),
                )
            };
            let available: std::collections::HashSet<String> =
                palette_name.keys().cloned().collect();
            // Take the result and drop the RefMut before any callback
            // (same borrow rule as the import button above).
            let result = shared
                .settings
                .borrow_mut()
                .apply_upstream_theme(&|id| available.contains(id));
            match result {
                Ok(report) => {
                    let name = palette_name
                        .get(&report.palette_id)
                        .cloned()
                        .unwrap_or_else(|| report.palette_id.clone());
                    *status_text.borrow_mut() = format!(
                        "{} ({installed_count} palette(s) read from the installed Ptyxis.) \
                         Window dressing, transparency and blur follow the applied theme.",
                        report.summary(&name)
                    );
                    *shared.pending_profile.borrow_mut() = Some(report.profile_uuid.clone());
                    on_change();
                }
                Err(error) => {
                    *status_text.borrow_mut() = if discovery_note.is_empty() {
                        format!("Apply theme failed: {error}")
                    } else {
                        format!("Apply theme failed: {error} Discovery: {discovery_note}")
                    };
                }
            }
            refresh_profiles();
            refresh_appearance();
        }
    }));
    let status = status_text.borrow().clone();
    let status_row = action_row(
        "Import Status",
        Some(if status.is_empty() {
            "No import yet"
        } else {
            status.as_str()
        }),
    );
    installed_group.add(&status_row);
    vec![palette_group, installed_group]
}

fn profile_editor_group(
    parent: &adw::PreferencesWindow,
    shared: &SharedState,
    profile: &Profile,
    on_change: &ChangeCallback,
    refresh_both: ChangeCallback,
) -> adw::PreferencesGroup {
    let uuid = profile.uuid.clone();
    let advanced = adw::ExpanderRow::builder().title("Advanced").build();
    let group = adw::PreferencesGroup::builder()
        .title(profile.label.clone())
        .build();

    group.add(&entry_row("Label", &profile.label, {
        let shared = shared.clone();
        let uuid = uuid.clone();
        let on_change = on_change.clone();
        move |value| {
            update_profile(&shared, &uuid, &on_change, |profile| {
                profile.label = value;
            })
        }
    }));

    let palette_row = action_row("Palette", Some(&shared.palette(&profile.palette).name));
    palette_row.add_suffix(&palette_preview(
        &shared.palette(&profile.palette),
        adw::StyleManager::default().is_dark(),
    ));
    palette_row.set_activatable(true);
    {
        let parent = parent.clone();
        let shared = shared.clone();
        let uuid = uuid.clone();
        let on_change = on_change.clone();
        let refresh_both = refresh_both.clone();
        palette_row.connect_activated(move |_| {
            present_palette_selector(
                &parent,
                shared.clone(),
                uuid.clone(),
                on_change.clone(),
                refresh_both.clone(),
            );
        });
    }
    group.add(&palette_row);

    group.add(&switch_row(
        "Use System Font",
        None,
        profile.use_system_font,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |active| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.use_system_font = active;
                })
            }
        },
    ));
    group.add(&entry_row("Font", &profile.font_name, {
        let shared = shared.clone();
        let uuid = uuid.clone();
        let on_change = on_change.clone();
        move |value| {
            update_profile(&shared, &uuid, &on_change, |profile| {
                profile.font_name = value;
            })
        }
    }));
    group.add(&spin_row(
        "Opacity",
        None,
        profile.opacity,
        0.0,
        1.0,
        0.05,
        2,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.opacity = value;
                })
            }
        },
    ));
    group.add(&switch_row(
        "Limit Scrollback",
        None,
        profile.limit_scrollback,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |active| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.limit_scrollback = active;
                })
            }
        },
    ));
    group.add(&spin_row(
        "Scrollback Lines",
        None,
        profile.scrollback_lines as f64,
        0.0,
        1_000_000.0,
        100.0,
        0,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.scrollback_lines = value as i32;
                })
            }
        },
    ));
    advanced.add_row(&switch_row(
        "Scroll on Output",
        None,
        profile.scroll_on_output,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |active| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.scroll_on_output = active;
                })
            }
        },
    ));
    advanced.add_row(&switch_row(
        "Scroll on Keystroke",
        None,
        profile.scroll_on_keystroke,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |active| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.scroll_on_keystroke = active;
                })
            }
        },
    ));
    group.add(&combo_row(
        "Cursor Shape",
        &[
            ("block", "Block"),
            ("ibeam", "I-Beam"),
            ("underline", "Underline"),
        ],
        profile.cursor_shape.as_str(),
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.cursor_shape = CursorShape::from_str(&value);
                })
            }
        },
    ));
    group.add(&combo_row(
        "Cursor Blink",
        &[("system", "System"), ("on", "On"), ("off", "Off")],
        profile.cursor_blink_mode.as_str(),
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.cursor_blink_mode = CursorBlinkMode::from_str(&value);
                })
            }
        },
    ));
    advanced.add_row(&switch_row("Audible Bell", None, profile.audible_bell, {
        let shared = shared.clone();
        let uuid = uuid.clone();
        let on_change = on_change.clone();
        move |active| {
            update_profile(&shared, &uuid, &on_change, |profile| {
                profile.audible_bell = active;
            })
        }
    }));
    advanced.add_row(&switch_row("Visual Bell", None, profile.visual_bell, {
        let shared = shared.clone();
        let uuid = uuid.clone();
        let on_change = on_change.clone();
        move |active| {
            update_profile(&shared, &uuid, &on_change, |profile| {
                profile.visual_bell = active;
            })
        }
    }));
    advanced.add_row(&switch_row("Allow Bold", None, profile.allow_bold, {
        let shared = shared.clone();
        let uuid = uuid.clone();
        let on_change = on_change.clone();
        move |active| {
            update_profile(&shared, &uuid, &on_change, |profile| {
                profile.allow_bold = active;
            })
        }
    }));
    advanced.add_row(&switch_row(
        "Bold Is Bright",
        None,
        profile.bold_is_bright,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |active| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.bold_is_bright = active;
                })
            }
        },
    ));
    group.add(&switch_row("Login Shell", None, profile.login_shell, {
        let shared = shared.clone();
        let uuid = uuid.clone();
        let on_change = on_change.clone();
        move |active| {
            update_profile(&shared, &uuid, &on_change, |profile| {
                profile.login_shell = active;
            })
        }
    }));
    group.add(&switch_row(
        "Use Custom Command",
        None,
        profile.use_custom_command,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |active| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.use_custom_command = active;
                })
            }
        },
    ));
    group.add(&entry_row("Custom Command", &profile.custom_command, {
        let shared = shared.clone();
        let uuid = uuid.clone();
        let on_change = on_change.clone();
        move |value| {
            update_profile(&shared, &uuid, &on_change, |profile| {
                profile.custom_command = value;
            })
        }
    }));
    advanced.add_row(&entry_row(
        "Initial Directory",
        &profile.initial_directory,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.initial_directory = value;
                })
            }
        },
    ));
    advanced.add_row(&combo_row(
        "Preserve Directory",
        &[("never", "Never"), ("safe", "Safe"), ("always", "Always")],
        profile.preserve_directory.as_str(),
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.preserve_directory = PreserveDirectory::from_str(&value);
                })
            }
        },
    ));
    advanced.add_row(&combo_row(
        "Exit Action",
        &[
            ("close", "Close Pane"),
            ("restart", "Restart"),
            ("none", "Keep Pane Open"),
        ],
        profile.exit_action.as_str(),
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.exit_action = ExitAction::from_str(&value);
                })
            }
        },
    ));
    advanced.add_row(&spin_row(
        "Cell Width Scale",
        None,
        profile.cell_width_scale,
        1.0,
        2.0,
        0.05,
        2,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.cell_width_scale = value;
                })
            }
        },
    ));
    advanced.add_row(&spin_row(
        "Cell Height Scale",
        None,
        profile.cell_height_scale,
        1.0,
        2.0,
        0.05,
        2,
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.cell_height_scale = value;
                })
            }
        },
    ));
    advanced.add_row(&combo_row(
        "CJK Ambiguous Width",
        &[("1", "Narrow"), ("2", "Wide")],
        &profile.cjk_ambiguous_width.to_string(),
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.cjk_ambiguous_width = value.parse().unwrap_or(1);
                })
            }
        },
    ));
    let erase_options = [
        ("auto", "Auto"),
        ("ascii-backspace", "ASCII Backspace"),
        ("ascii-delete", "ASCII Delete"),
        ("delete-sequence", "Delete Sequence"),
        ("tty", "TTY"),
    ];
    advanced.add_row(&combo_row(
        "Backspace Binding",
        &erase_options,
        profile.backspace_binding.as_str(),
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.backspace_binding = EraseBinding::from_str(&value);
                })
            }
        },
    ));
    advanced.add_row(&combo_row(
        "Delete Binding",
        &erase_options,
        profile.delete_binding.as_str(),
        {
            let shared = shared.clone();
            let uuid = uuid.clone();
            let on_change = on_change.clone();
            move |value| {
                update_profile(&shared, &uuid, &on_change, |profile| {
                    profile.delete_binding = EraseBinding::from_str(&value);
                })
            }
        },
    ));
    group.add(&advanced);
    group
}

/// Dynamic Profiles page content: profile list + editor for the selected
/// profile. Refreshing replaces only these groups on the existing page.
fn profiles_groups(
    parent: &adw::PreferencesWindow,
    shared: &SharedState,
    selected_uuid: Rc<RefCell<String>>,
    on_change: &ChangeCallback,
    refresh_profiles: ChangeCallback,
    refresh_appearance: ChangeCallback,
) -> Vec<adw::PreferencesGroup> {
    let (profiles, default_uuid) = {
        let settings = shared.settings.borrow();
        (
            settings.profiles.profiles().to_vec(),
            settings.profiles.default_uuid().to_string(),
        )
    };
    let mut selected = selected_uuid.borrow().clone();
    if !profiles.iter().any(|profile| profile.uuid == selected) {
        selected = default_uuid.clone();
        *selected_uuid.borrow_mut() = selected.clone();
    }

    let refresh_both: ChangeCallback = {
        let refresh_profiles = refresh_profiles.clone();
        let refresh_appearance = refresh_appearance.clone();
        Rc::new(move || {
            refresh_profiles();
            refresh_appearance();
        })
    };

    let list_group = adw::PreferencesGroup::builder().title("Profiles").build();
    for profile in &profiles {
        let subtitle = (profile.uuid == default_uuid).then_some("Default");
        let row = action_row(&profile.label, subtitle);
        row.set_activatable(true);
        if profile.uuid == selected {
            row.add_suffix(&check_label());
        }
        let selected_uuid = selected_uuid.clone();
        let refresh_profiles = refresh_profiles.clone();
        let uuid = profile.uuid.clone();
        row.connect_activated(move |_| {
            *selected_uuid.borrow_mut() = uuid.clone();
            refresh_profiles();
        });
        list_group.add(&row);
    }
    list_group.add(&button_row("New Profile", {
        let shared = shared.clone();
        let selected_uuid = selected_uuid.clone();
        let on_change = on_change.clone();
        let refresh_profiles = refresh_profiles.clone();
        move || {
            let profile = shared.settings.borrow_mut().create_profile("New Profile");
            *selected_uuid.borrow_mut() = profile.uuid;
            on_change();
            refresh_profiles();
        }
    }));
    list_group.add(&button_row("Duplicate Profile", {
        let shared = shared.clone();
        let selected_uuid = selected_uuid.clone();
        let on_change = on_change.clone();
        let refresh_profiles = refresh_profiles.clone();
        let selected = selected.clone();
        move || {
            // Result first, callbacks after the RefMut is dropped. The
            // if-let-scrutinee form held the borrow across on_change and
            // rebuild, the same crash class as the import button.
            let duplicated = shared.settings.borrow_mut().duplicate_profile(&selected);
            if let Some(profile) = duplicated {
                *selected_uuid.borrow_mut() = profile.uuid;
                on_change();
                refresh_profiles();
            }
        }
    }));
    list_group.add(&button_row("Set as Default", {
        let shared = shared.clone();
        let on_change = on_change.clone();
        let refresh_both = refresh_both.clone();
        let selected = selected.clone();
        move || {
            shared.settings.borrow_mut().set_default_profile(&selected);
            on_change();
            refresh_both();
        }
    }));
    list_group.add(&button_row("Delete Profile", {
        let shared = shared.clone();
        let selected_uuid = selected_uuid.clone();
        let on_change = on_change.clone();
        let refresh_both = refresh_both.clone();
        let selected = selected.clone();
        move || {
            let replacement = shared.settings.borrow_mut().remove_profile(&selected);
            if let Some(replacement) = replacement {
                *selected_uuid.borrow_mut() = replacement;
                on_change();
                refresh_both();
            }
        }
    }));

    let mut groups = vec![list_group];
    if let Some(profile) = profiles.iter().find(|profile| profile.uuid == selected) {
        groups.push(profile_editor_group(
            parent,
            shared,
            profile,
            on_change,
            refresh_both,
        ));
    }
    groups
}

pub fn present_preferences(
    parent: &adw::ApplicationWindow,
    shared: SharedState,
    on_change: ChangeCallback,
    initial_page: Option<&str>,
) -> adw::PreferencesWindow {
    let window = adw::PreferencesWindow::builder()
        .title("Preferences")
        .transient_for(parent)
        .modal(false)
        .default_width(760)
        .default_height(760)
        .search_enabled(true)
        .build();

    let selected_uuid = Rc::new(RefCell::new(
        shared.settings.borrow().profiles.default_uuid().to_string(),
    ));
    let status_text = Rc::new(RefCell::new(String::new()));

    // Pages are built once. Refreshes replace only the dynamic groups on
    // the Appearance/Profiles pages and are idle-coalesced, instead of the
    // 0.2.0 behavior of rebuilding all three pages (and every row/icon in
    // them) on each profile operation, which amplified GTK warnings and
    // layout cost on the target laptop.
    let general = general_page(&shared, &on_change);
    let appearance = adw::PreferencesPage::builder()
        .name("appearance")
        .title("Appearance")
        .icon_name("applications-graphics-symbolic")
        .build();
    let profiles = adw::PreferencesPage::builder()
        .name("profiles")
        .title("Profiles")
        .icon_name("avatar-default-symbolic")
        .build();
    window.add(&general);
    window.add(&appearance);
    window.add(&profiles);
    window.add(&shortcuts_page(&window, &shared, &on_change));

    let appearance_groups_slot: Rc<RefCell<Vec<adw::PreferencesGroup>>> =
        Rc::new(RefCell::new(Vec::new()));
    let profiles_groups_slot: Rc<RefCell<Vec<adw::PreferencesGroup>>> =
        Rc::new(RefCell::new(Vec::new()));

    // Delegate wrappers so group builders can capture refresh callbacks
    // before the real refresh closures exist.
    let refresh_profiles_slot: Rc<RefCell<Option<ChangeCallback>>> = Rc::new(RefCell::new(None));
    let refresh_appearance_slot: Rc<RefCell<Option<ChangeCallback>>> = Rc::new(RefCell::new(None));
    let refresh_profiles: ChangeCallback = {
        let slot = refresh_profiles_slot.clone();
        Rc::new(move || {
            let callback = slot.borrow().clone();
            if let Some(callback) = callback {
                callback();
            }
        })
    };
    let refresh_appearance: ChangeCallback = {
        let slot = refresh_appearance_slot.clone();
        Rc::new(move || {
            let callback = slot.borrow().clone();
            if let Some(callback) = callback {
                callback();
            }
        })
    };

    // Initial dynamic groups, built synchronously before presenting.
    // The style group is dynamic too: applying the installed theme can
    // change the interface style behind the combo row's back.
    let mut initial_appearance = vec![appearance_style_group(&shared, &on_change)];
    initial_appearance.extend(appearance_palette_groups(
        &window,
        &shared,
        &on_change,
        refresh_profiles.clone(),
        refresh_appearance.clone(),
        status_text.clone(),
    ));
    for group in &initial_appearance {
        appearance.add(group);
    }
    *appearance_groups_slot.borrow_mut() = initial_appearance;
    let initial_profiles = profiles_groups(
        &window,
        &shared,
        selected_uuid.clone(),
        &on_change,
        refresh_profiles.clone(),
        refresh_appearance.clone(),
    );
    for group in &initial_profiles {
        profiles.add(group);
    }
    *profiles_groups_slot.borrow_mut() = initial_profiles;

    let profiles_pending = Rc::new(Cell::new(false));
    let actual_refresh_profiles: ChangeCallback = {
        let window = window.clone();
        let profiles = profiles.clone();
        let shared = shared.clone();
        let on_change = on_change.clone();
        let selected_uuid = selected_uuid.clone();
        let slot = profiles_groups_slot.clone();
        let pending = profiles_pending.clone();
        let refresh_profiles = refresh_profiles.clone();
        let refresh_appearance = refresh_appearance.clone();
        Rc::new(move || {
            if pending.replace(true) {
                return;
            }
            let window = window.clone();
            let profiles = profiles.clone();
            let shared = shared.clone();
            let on_change = on_change.clone();
            let selected_uuid = selected_uuid.clone();
            let slot = slot.clone();
            let pending = pending.clone();
            let refresh_profiles = refresh_profiles.clone();
            let refresh_appearance = refresh_appearance.clone();
            gtk::glib::idle_add_local_once(move || {
                pending.set(false);
                // Take the old groups out before touching GTK so no borrow
                // is held across remove/add signal emission.
                let old_groups = std::mem::take(&mut *slot.borrow_mut());
                for group in &old_groups {
                    profiles.remove(group);
                }
                drop(old_groups);
                let groups = profiles_groups(
                    &window,
                    &shared,
                    selected_uuid.clone(),
                    &on_change,
                    refresh_profiles.clone(),
                    refresh_appearance.clone(),
                );
                for group in &groups {
                    profiles.add(group);
                }
                let old_groups = std::mem::replace(&mut *slot.borrow_mut(), groups);
                drop(old_groups);
            });
        })
    };
    *refresh_profiles_slot.borrow_mut() = Some(actual_refresh_profiles);

    let appearance_pending = Rc::new(Cell::new(false));
    let actual_refresh_appearance: ChangeCallback = {
        let window = window.clone();
        let appearance = appearance.clone();
        let shared = shared.clone();
        let on_change = on_change.clone();
        let status_text = status_text.clone();
        let slot = appearance_groups_slot.clone();
        let pending = appearance_pending.clone();
        let refresh_profiles = refresh_profiles.clone();
        let refresh_appearance = refresh_appearance.clone();
        Rc::new(move || {
            if pending.replace(true) {
                return;
            }
            let window = window.clone();
            let appearance = appearance.clone();
            let shared = shared.clone();
            let on_change = on_change.clone();
            let status_text = status_text.clone();
            let slot = slot.clone();
            let pending = pending.clone();
            let refresh_profiles = refresh_profiles.clone();
            let refresh_appearance = refresh_appearance.clone();
            gtk::glib::idle_add_local_once(move || {
                pending.set(false);
                let old_groups = std::mem::take(&mut *slot.borrow_mut());
                for group in &old_groups {
                    appearance.remove(group);
                }
                drop(old_groups);
                let mut groups = vec![appearance_style_group(&shared, &on_change)];
                groups.extend(appearance_palette_groups(
                    &window,
                    &shared,
                    &on_change,
                    refresh_profiles.clone(),
                    refresh_appearance.clone(),
                    status_text.clone(),
                ));
                for group in &groups {
                    appearance.add(group);
                }
                let old_groups = std::mem::replace(&mut *slot.borrow_mut(), groups);
                drop(old_groups);
            });
        })
    };
    *refresh_appearance_slot.borrow_mut() = Some(actual_refresh_appearance);

    {
        // Break the refresh-callback Rc cycles on close so the whole
        // Preferences widget tree is actually freed instead of leaking
        // until process exit, and drop the palette catalog with it.
        let shared = shared.clone();
        let refresh_profiles_slot = refresh_profiles_slot.clone();
        let refresh_appearance_slot = refresh_appearance_slot.clone();
        let appearance_groups_slot = appearance_groups_slot.clone();
        let profiles_groups_slot = profiles_groups_slot.clone();
        window.connect_close_request(move |_| {
            let callbacks = (
                refresh_profiles_slot.borrow_mut().take(),
                refresh_appearance_slot.borrow_mut().take(),
            );
            let groups = (
                std::mem::take(&mut *appearance_groups_slot.borrow_mut()),
                std::mem::take(&mut *profiles_groups_slot.borrow_mut()),
            );
            drop(callbacks);
            drop(groups);
            shared.release_palettes();
            gtk::glib::timeout_add_seconds_local_once(1, || unsafe {
                libc::malloc_trim(0);
            });
            gtk::glib::Propagation::Proceed
        });
    }
    if let Some(page) = initial_page {
        window.set_visible_page_name(page);
    }
    window.present();
    window
}
