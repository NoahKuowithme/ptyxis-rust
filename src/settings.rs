// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

//! GSettings persistence for the development schema `dev.ptyxis.Rust`.
//!
//! The compiled schema is embedded in the binary and materialized into the
//! user cache directory at startup, so `cargo run` works without installing
//! the schema system-wide. Installed packages may also install the XML file
//! into the usual GLib schema directory; the embedded copy keeps development
//! and installed behavior identical for this phase.

use crate::profile::{
    CursorBlinkMode, CursorShape, EraseBinding, ExitAction, PreserveDirectory, Profile,
    ProfileStore,
};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::path::PathBuf;

pub const APP_SCHEMA_ID: &str = "dev.ptyxis.Rust";
pub const PROFILE_SCHEMA_ID: &str = "dev.ptyxis.Rust.Profile";
pub const SHORTCUTS_SCHEMA_ID: &str = "dev.ptyxis.Rust.Shortcuts";

/// Every shortcut key: upstream Ptyxis keys/defaults first (so upstream
/// Shortcuts settings import 1:1, including keys whose action is not
/// implemented yet — the imported value is preserved, never dropped),
/// then this rewrite's split-pane additions. Empty default = unbound.
pub const SHORTCUT_KEYS: &[(&str, &str, &str)] = &[
    ("copy-clipboard", "Copy to Clipboard", "<ctrl><shift>c"),
    ("paste-clipboard", "Paste from Clipboard", "<ctrl><shift>v"),
    ("new-tab", "New Tab", "<ctrl><shift>t"),
    ("new-window", "New Window", "<ctrl><shift>n"),
    ("tab-overview", "Tab Overview", "<ctrl><shift>o"),
    ("preferences", "Preferences", "<ctrl>comma"),
    (
        "show-keyboard-shortcuts",
        "Keyboard Shortcuts",
        "<ctrl>question",
    ),
    ("zoom-out", "Zoom Out", "<ctrl>minus"),
    ("zoom-one", "Reset Zoom", "<ctrl>0"),
    ("zoom-in", "Zoom In", "<ctrl>plus"),
    ("toggle-fullscreen", "Toggle Fullscreen", "F11"),
    ("reset", "Reset Terminal", ""),
    ("reset-and-clear", "Reset Terminal and Clear History", ""),
    ("search", "Search History", "<ctrl><shift>f"),
    ("select-all", "Select All", "<ctrl><shift>a"),
    ("select-none", "Select None", ""),
    ("popup-menu", "Popup Menu", "<shift>F10"),
    ("primary-menu", "Primary Menu", "F10"),
    ("tab-menu", "Tab Menu", "<alt>comma"),
    ("move-previous-tab", "Move to Previous Tab", "<ctrl>Page_Up"),
    ("move-next-tab", "Move to Next Tab", "<ctrl>Page_Down"),
    ("move-tab-left", "Move Tab Left", "<ctrl><shift>Page_Up"),
    ("move-tab-right", "Move Tab Right", "<ctrl><shift>Page_Down"),
    ("detach-tab", "Move Tab to New Window", ""),
    ("close-tab", "Close Tab", "<ctrl><shift>w"),
    ("close-other-tabs", "Close Other Tabs", ""),
    ("close-window", "Close Window", "<ctrl><shift>q"),
    ("set-title", "Set Title", ""),
    ("focus-tab-1", "Focus Tab 1", "<alt>1"),
    ("focus-tab-2", "Focus Tab 2", "<alt>2"),
    ("focus-tab-3", "Focus Tab 3", "<alt>3"),
    ("focus-tab-4", "Focus Tab 4", "<alt>4"),
    ("focus-tab-5", "Focus Tab 5", "<alt>5"),
    ("focus-tab-6", "Focus Tab 6", "<alt>6"),
    ("focus-tab-7", "Focus Tab 7", "<alt>7"),
    ("focus-tab-8", "Focus Tab 8", "<alt>8"),
    ("focus-tab-9", "Focus Tab 9", "<alt>9"),
    ("focus-tab-10", "Focus Tab 10", "<alt>0"),
    ("focus-tab-last", "Focus Last Tab", ""),
    ("undo-close-tab", "Undo Close Tab", "<ctrl><shift><alt>t"),
    ("split-right", "Split Right", "<ctrl><shift>d"),
    ("split-down", "Split Down", "<ctrl><shift>e"),
    ("close-pane", "Close Pane", "<ctrl><shift>x"),
    ("focus-next-pane", "Focus Next Pane", "<ctrl><alt>Tab"),
    (
        "focus-previous-pane",
        "Focus Previous Pane",
        "<ctrl><alt><shift>Tab",
    ),
    ("equalize-panes", "Equalize Panes", "<ctrl><shift>0"),
    (
        "toggle-maximize-pane",
        "Maximize Pane",
        "<ctrl><shift>Return",
    ),
];
const EMBEDDED_SCHEMA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/schema/gschemas.compiled"));

#[derive(Debug, Clone, PartialEq)]
pub struct GeneralSettings {
    pub interface_style: String,
    pub new_tab_position: String,
    pub scrollbar_policy: String,
    pub restore_session: bool,
    pub restore_window_size: bool,
    pub show_window_size: bool,
    pub toast_on_copy_clipboard: bool,
    pub enable_a11y: bool,
    pub enable_zoom_scroll_ctrl: bool,
    pub disable_padding: bool,
    pub prompt_on_close: bool,
    pub ignore_osc_title: bool,
    pub disable_dynamic_title: bool,
    pub inhibit_logout: bool,
    pub blur_background: bool,
    pub visual_process_leader: bool,
    pub text_blink_mode: String,
    pub window_width: u32,
    pub window_height: u32,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            interface_style: "dark".to_string(),
            new_tab_position: "last".to_string(),
            scrollbar_policy: "system".to_string(),
            restore_session: true,
            restore_window_size: true,
            show_window_size: true,
            toast_on_copy_clipboard: true,
            enable_a11y: false,
            enable_zoom_scroll_ctrl: true,
            disable_padding: false,
            prompt_on_close: true,
            ignore_osc_title: false,
            disable_dynamic_title: false,
            inhibit_logout: true,
            blur_background: false,
            visual_process_leader: true,
            text_blink_mode: "always".to_string(),
            window_width: 0,
            window_height: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub source_schema: String,
    pub imported_profiles: usize,
    pub merged_profiles: usize,
    pub copied_profiles: usize,
    pub skipped_profiles: usize,
    pub imported_shortcuts: usize,
}

impl ImportReport {
    pub fn summary(&self) -> String {
        format!(
            "Imported {}, merged {}, copied {}, skipped {} profile(s) from {}. Existing customized profiles were not overwritten.",
            self.imported_profiles,
            self.merged_profiles,
            self.copied_profiles,
            self.skipped_profiles,
            self.source_schema
        ) + &(if self.imported_shortcuts > 0 {
            format!(" Imported {} keyboard shortcut(s).", self.imported_shortcuts)
        } else {
            String::new()
        })
    }
}

/// Result of applying the installed Ptyxis theme (default profile plus
/// supported general appearance settings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeReport {
    pub source_schema: String,
    pub profile_uuid: String,
    pub profile_label: String,
    pub palette_id: String,
    pub font_description: String,
    pub interface_style: String,
    pub import: ImportReport,
}

impl ThemeReport {
    pub fn summary(&self, palette_name: &str) -> String {
        format!(
            "Applied installed Ptyxis theme: palette \u{201c}{palette_name}\u{201d} ({}) from profile \u{201c}{}\u{201d}, font {}, interface style {}. {}",
            self.palette_id,
            self.profile_label,
            self.font_description,
            self.interface_style,
            self.import.summary()
        )
    }
}

/// Appearance-relevant data read from an installed Ptyxis. Font, cursor
/// and bell are app-global upstream; here they are overlaid onto the
/// imported default profile, matching this app's per-profile model.
#[derive(Debug, Clone)]
struct UpstreamData {
    schema_id: String,
    default_uuid: String,
    profiles: Vec<Profile>,
    interface_style: String,
    scrollbar_policy: String,
    text_blink_mode: String,
    blur_background: bool,
    use_system_font: bool,
    font_name: String,
    cursor_shape: CursorShape,
    cursor_blink_mode: CursorBlinkMode,
    audible_bell: bool,
    visual_bell: bool,
    enable_zoom_scroll_ctrl: bool,
    /// User-set upstream shortcut values only (key, accelerator).
    shortcuts: Vec<(String, String)>,
}

pub struct AppSettings {
    source: gio::SettingsSchemaSource,
    backend: Option<gio::SettingsBackend>,
    app: gio::Settings,
    shortcuts_gsettings: gio::Settings,
    pub general: GeneralSettings,
    pub profiles: ProfileStore,
    /// Effective accelerator per shortcut key ("" = unbound).
    pub shortcuts: std::collections::BTreeMap<String, String>,
}

fn embedded_schema_source() -> Result<gio::SettingsSchemaSource, String> {
    let directory = glib::user_cache_dir().join(APP_SCHEMA_ID).join("schemas");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let compiled = directory.join("gschemas.compiled");
    let needs_write = std::fs::read(&compiled)
        .map(|existing| existing != EMBEDDED_SCHEMA)
        .unwrap_or(true);
    if needs_write {
        let temporary = directory.join(format!("gschemas.compiled.{}.tmp", std::process::id()));
        std::fs::write(&temporary, EMBEDDED_SCHEMA)
            .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
        if let Err(error) = std::fs::rename(&temporary, &compiled) {
            let _ = std::fs::remove_file(&temporary);
            // Another process/thread may have installed the identical file.
            let installed = std::fs::read(&compiled)
                .map(|existing| existing == EMBEDDED_SCHEMA)
                .unwrap_or(false);
            if !installed {
                return Err(format!("cannot install {}: {error}", compiled.display()));
            }
        }
    }
    let parent = gio::SettingsSchemaSource::default();
    gio::SettingsSchemaSource::from_directory(&directory, parent.as_ref(), true)
        .map_err(|error| format!("cannot load embedded GSettings schema: {error}"))
}

fn settings_for(
    source: &gio::SettingsSchemaSource,
    backend: Option<&gio::SettingsBackend>,
    schema_id: &str,
    path: Option<&str>,
) -> Result<gio::Settings, String> {
    let schema = source
        .lookup(schema_id, true)
        .ok_or_else(|| format!("GSettings schema not found: {schema_id}"))?;
    Ok(gio::Settings::new_full(&schema, backend, path))
}

fn profile_path(uuid: &str) -> String {
    format!("/dev/ptyxis/Rust/Profiles/{uuid}/")
}

fn read_profile(settings: &gio::Settings, uuid: &str) -> Profile {
    let mut profile = Profile::new(uuid, settings.string("label").as_str());
    profile.palette = settings.string("palette").to_string();
    profile.use_system_font = settings.boolean("use-system-font");
    profile.font_name = settings.string("font-name").to_string();
    profile.opacity = settings.double("opacity");
    profile.limit_scrollback = settings.boolean("limit-scrollback");
    profile.scrollback_lines = settings.int("scrollback-lines");
    profile.scroll_on_output = settings.boolean("scroll-on-output");
    profile.scroll_on_keystroke = settings.boolean("scroll-on-keystroke");
    profile.cursor_shape = CursorShape::from_str(settings.string("cursor-shape").as_str());
    profile.cursor_blink_mode =
        CursorBlinkMode::from_str(settings.string("cursor-blink-mode").as_str());
    profile.audible_bell = settings.boolean("audible-bell");
    profile.visual_bell = settings.boolean("visual-bell");
    profile.allow_bold = settings.boolean("allow-bold");
    profile.bold_is_bright = settings.boolean("bold-is-bright");
    profile.login_shell = settings.boolean("login-shell");
    profile.use_custom_command = settings.boolean("use-custom-command");
    profile.custom_command = settings.string("custom-command").to_string();
    profile.initial_directory = settings.string("initial-directory").to_string();
    profile.preserve_directory =
        PreserveDirectory::from_str(settings.string("preserve-directory").as_str());
    profile.exit_action = ExitAction::from_str(settings.string("exit-action").as_str());
    profile.cell_width_scale = settings.double("cell-width-scale");
    profile.cell_height_scale = settings.double("cell-height-scale");
    profile.cjk_ambiguous_width = settings.int("cjk-ambiguous-width");
    profile.backspace_binding =
        EraseBinding::from_str(settings.string("backspace-binding").as_str());
    profile.delete_binding = EraseBinding::from_str(settings.string("delete-binding").as_str());
    profile.default_container = settings.string("default-container").to_string();
    profile.preserve_container = settings.boolean("preserve-container");
    profile.use_proxy = settings.boolean("use-proxy");
    profile.custom_links = settings
        .value("custom-links")
        .get::<Vec<(String, String)>>()
        .unwrap_or_default();
    profile.sanitize();
    profile
}

fn write_profile(settings: &gio::Settings, profile: &Profile) {
    let _ = settings.set_string("label", &profile.label);
    let _ = settings.set_string("palette", &profile.palette);
    let _ = settings.set_boolean("use-system-font", profile.use_system_font);
    let _ = settings.set_string("font-name", &profile.font_name);
    let _ = settings.set_double("opacity", profile.opacity);
    let _ = settings.set_boolean("limit-scrollback", profile.limit_scrollback);
    let _ = settings.set_int("scrollback-lines", profile.scrollback_lines);
    let _ = settings.set_boolean("scroll-on-output", profile.scroll_on_output);
    let _ = settings.set_boolean("scroll-on-keystroke", profile.scroll_on_keystroke);
    let _ = settings.set_string("cursor-shape", profile.cursor_shape.as_str());
    let _ = settings.set_string("cursor-blink-mode", profile.cursor_blink_mode.as_str());
    let _ = settings.set_boolean("audible-bell", profile.audible_bell);
    let _ = settings.set_boolean("visual-bell", profile.visual_bell);
    let _ = settings.set_boolean("allow-bold", profile.allow_bold);
    let _ = settings.set_boolean("bold-is-bright", profile.bold_is_bright);
    let _ = settings.set_boolean("login-shell", profile.login_shell);
    let _ = settings.set_boolean("use-custom-command", profile.use_custom_command);
    let _ = settings.set_string("custom-command", &profile.custom_command);
    let _ = settings.set_string("initial-directory", &profile.initial_directory);
    let _ = settings.set_string("preserve-directory", profile.preserve_directory.as_str());
    let _ = settings.set_string("exit-action", profile.exit_action.as_str());
    let _ = settings.set_double("cell-width-scale", profile.cell_width_scale);
    let _ = settings.set_double("cell-height-scale", profile.cell_height_scale);
    let _ = settings.set_int("cjk-ambiguous-width", profile.cjk_ambiguous_width);
    let _ = settings.set_string("backspace-binding", profile.backspace_binding.as_str());
    let _ = settings.set_string("delete-binding", profile.delete_binding.as_str());
    let _ = settings.set_string("default-container", &profile.default_container);
    let _ = settings.set_boolean("preserve-container", profile.preserve_container);
    let _ = settings.set_boolean("use-proxy", profile.use_proxy);
    let _ = settings.set_value("custom-links", &profile.custom_links.to_variant());
}

impl AppSettings {
    pub fn load() -> Result<Self, String> {
        Self::load_with_backend(None)
    }

    pub fn load_with_backend(backend: Option<gio::SettingsBackend>) -> Result<Self, String> {
        let source = embedded_schema_source()?;
        let app = settings_for(&source, backend.as_ref(), APP_SCHEMA_ID, None)?;
        let uuids: Vec<String> = app
            .value("profile-uuids")
            .get::<Vec<String>>()
            .unwrap_or_default();
        let mut profiles = Vec::new();
        for uuid in &uuids {
            if uuid.trim().is_empty() || uuid.contains('/') {
                continue;
            }
            let settings = settings_for(
                &source,
                backend.as_ref(),
                PROFILE_SCHEMA_ID,
                Some(&profile_path(uuid)),
            )?;
            profiles.push(read_profile(&settings, uuid));
        }
        let default_uuid = app.string("default-profile-uuid").to_string();
        let profiles = ProfileStore::new(profiles, &default_uuid);
        let general = Self::read_general(&app);
        let shortcuts_gsettings =
            settings_for(&source, backend.as_ref(), SHORTCUTS_SCHEMA_ID, None)?;
        let shortcuts = SHORTCUT_KEYS
            .iter()
            .map(|(key, _, _)| (key.to_string(), shortcuts_gsettings.string(key).to_string()))
            .collect();

        let settings = Self {
            source,
            backend,
            app,
            shortcuts_gsettings,
            general,
            profiles,
            shortcuts,
        };
        // First run or corrupt profile list: persist the recovered store so
        // the next start has a stable default profile.
        if uuids.is_empty() || settings.app.string("default-profile-uuid").is_empty() {
            settings.persist_profile_index();
            for profile in settings.profiles.profiles().to_vec() {
                settings.persist_profile(&profile);
            }
        }
        Ok(settings)
    }

    fn read_general(app: &gio::Settings) -> GeneralSettings {
        GeneralSettings {
            interface_style: app.string("interface-style").to_string(),
            new_tab_position: app.string("new-tab-position").to_string(),
            scrollbar_policy: app.string("scrollbar-policy").to_string(),
            restore_session: app.boolean("restore-session"),
            restore_window_size: app.boolean("restore-window-size"),
            show_window_size: app.boolean("show-window-size"),
            toast_on_copy_clipboard: app.boolean("toast-on-copy-clipboard"),
            enable_a11y: app.boolean("enable-a11y"),
            enable_zoom_scroll_ctrl: app.boolean("enable-zoom-scroll-ctrl"),
            disable_padding: app.boolean("disable-padding"),
            prompt_on_close: app.boolean("prompt-on-close"),
            ignore_osc_title: app.boolean("ignore-osc-title"),
            disable_dynamic_title: app.boolean("disable-dynamic-title"),
            inhibit_logout: app.boolean("inhibit-logout"),
            blur_background: app.boolean("blur-background"),
            visual_process_leader: app.boolean("visual-process-leader"),
            text_blink_mode: app.string("text-blink-mode").to_string(),
            window_width: app
                .value("window-size")
                .get::<(u32, u32)>()
                .map(|size| size.0)
                .unwrap_or(0),
            window_height: app
                .value("window-size")
                .get::<(u32, u32)>()
                .map(|size| size.1)
                .unwrap_or(0),
        }
    }

    pub fn save_general(&self) {
        let app = &self.app;
        let general = &self.general;
        let _ = app.set_string("interface-style", &general.interface_style);
        let _ = app.set_string("new-tab-position", &general.new_tab_position);
        let _ = app.set_string("scrollbar-policy", &general.scrollbar_policy);
        let _ = app.set_boolean("restore-session", general.restore_session);
        let _ = app.set_boolean("restore-window-size", general.restore_window_size);
        let _ = app.set_boolean("show-window-size", general.show_window_size);
        let _ = app.set_boolean("toast-on-copy-clipboard", general.toast_on_copy_clipboard);
        let _ = app.set_boolean("enable-a11y", general.enable_a11y);
        let _ = app.set_boolean("enable-zoom-scroll-ctrl", general.enable_zoom_scroll_ctrl);
        let _ = app.set_boolean("disable-padding", general.disable_padding);
        let _ = app.set_boolean("prompt-on-close", general.prompt_on_close);
        let _ = app.set_boolean("ignore-osc-title", general.ignore_osc_title);
        let _ = app.set_boolean("disable-dynamic-title", general.disable_dynamic_title);
        let _ = app.set_boolean("inhibit-logout", general.inhibit_logout);
        let _ = app.set_boolean("blur-background", general.blur_background);
        let _ = app.set_boolean("visual-process-leader", general.visual_process_leader);
        let _ = app.set_string("text-blink-mode", &general.text_blink_mode);
        let _ = app.set_value(
            "window-size",
            &(general.window_width, general.window_height).to_variant(),
        );
    }

    fn persist_profile_index(&self) {
        let uuids: Vec<String> = self
            .profiles
            .profiles()
            .iter()
            .map(|profile| profile.uuid.clone())
            .collect();
        let _ = self.app.set_value("profile-uuids", &uuids.to_variant());
        let _ = self
            .app
            .set_string("default-profile-uuid", self.profiles.default_uuid());
    }

    fn persist_profile(&self, profile: &Profile) {
        if let Ok(settings) = settings_for(
            &self.source,
            self.backend.as_ref(),
            PROFILE_SCHEMA_ID,
            Some(&profile_path(&profile.uuid)),
        ) {
            write_profile(&settings, profile);
        }
    }

    pub fn save_profile(&mut self, profile: Profile) -> bool {
        if !self.profiles.update(profile.clone()) {
            return false;
        }
        self.persist_profile(&profile);
        true
    }

    pub fn add_profile(&mut self, profile: Profile) -> bool {
        if !self.profiles.add(profile.clone()) {
            return false;
        }
        self.persist_profile(&profile);
        self.persist_profile_index();
        true
    }

    pub fn duplicate_profile(&mut self, uuid: &str) -> Option<Profile> {
        let source = self.profiles.get(uuid)?.clone();
        let copy = source.duplicate(glib::uuid_string_random().to_string());
        self.add_profile(copy.clone()).then_some(copy)
    }

    pub fn create_profile(&mut self, label: &str) -> Profile {
        let profile = Profile::new(glib::uuid_string_random().to_string(), label);
        self.add_profile(profile.clone());
        profile
    }

    pub fn remove_profile(&mut self, uuid: &str) -> Option<String> {
        let replacement = self.profiles.remove(uuid)?;
        self.persist_profile_index();
        // Like upstream, deleting a profile only removes it from the index;
        // its relocatable subtree is kept so re-adding the UUID restores it.
        Some(replacement)
    }

    /// App-level GSettings object, for watching external changes (e.g. a
    /// CLI `--apply-ptyxis-theme` run while the GUI is open).
    pub fn app_settings(&self) -> gio::Settings {
        self.app.clone()
    }

    pub fn set_default_profile(&mut self, uuid: &str) -> bool {
        if !self.profiles.set_default(uuid) {
            return false;
        }
        self.persist_profile_index();
        true
    }

    pub fn shortcut(&self, key: &str) -> &str {
        self.shortcuts.get(key).map(String::as_str).unwrap_or("")
    }

    pub fn set_shortcut(&mut self, key: &str, accelerator: &str) {
        if !SHORTCUT_KEYS.iter().any(|(known, _, _)| *known == key) {
            return;
        }
        self.shortcuts
            .insert(key.to_string(), accelerator.to_string());
        let _ = self.shortcuts_gsettings.set_string(key, accelerator);
    }

    /// Shortcuts GSettings object, for watching external changes.
    pub fn shortcuts_settings(&self) -> gio::Settings {
        self.shortcuts_gsettings.clone()
    }

    /// Write user-set upstream shortcut values over ours. Keys upstream
    /// never customized are left alone, so local edits survive an import
    /// that has nothing to say about them. Returns how many were applied.
    fn apply_imported_shortcuts(&mut self, shortcuts: &[(String, String)]) -> usize {
        let mut applied = 0;
        for (key, accelerator) in shortcuts {
            if SHORTCUT_KEYS.iter().any(|(known, _, _)| known == key) {
                self.set_shortcut(key, accelerator);
                applied += 1;
            }
        }
        applied
    }

    /// Import already-read upstream profiles with collision-safe semantics:
    ///
    /// - no UUID collision: imported as-is;
    /// - collision with a pristine factory-default profile: merged into it;
    /// - the upstream default profile merges into a pristine local default
    ///   placeholder even when the UUIDs differ, so its settings take effect;
    /// - collision with a customized profile: imported as a copy with a
    ///   deterministic derived UUID and an "(Imported)" label suffix;
    /// - an identical profile (or identical imported copy) already present:
    ///   skipped, so repeating the same import is idempotent.
    pub fn import_profiles(
        &mut self,
        source_schema: &str,
        upstream_default_uuid: Option<&str>,
        imported_profiles: Vec<Profile>,
    ) -> ImportReport {
        self.import_profiles_tracked(source_schema, upstream_default_uuid, imported_profiles)
            .0
    }

    /// Like `import_profiles`, but also returns the local UUID that the
    /// upstream default profile ended up as (merged placeholder, imported
    /// profile, identical existing profile, or imported copy), so theme
    /// apply can select it without overwriting customized profiles.
    fn import_profiles_tracked(
        &mut self,
        source_schema: &str,
        upstream_default_uuid: Option<&str>,
        imported_profiles: Vec<Profile>,
    ) -> (ImportReport, Option<String>) {
        let mut tracked_default: Option<String> = None;
        let mut report = ImportReport {
            source_schema: source_schema.to_string(),
            imported_profiles: 0,
            merged_profiles: 0,
            copied_profiles: 0,
            skipped_profiles: 0,
            imported_shortcuts: 0,
        };

        for mut imported in imported_profiles {
            imported.sanitize();
            if imported.uuid.trim().is_empty() || imported.uuid.contains('/') {
                report.skipped_profiles += 1;
                continue;
            }

            // Upstream default into a pristine local placeholder.
            if upstream_default_uuid == Some(imported.uuid.as_str())
                && self.profiles.get(&imported.uuid).is_none()
                && self.profiles.default_profile().is_pristine()
            {
                let mut merged = imported.clone();
                merged.uuid = self.profiles.default_uuid().to_string();
                tracked_default = Some(merged.uuid.clone());
                if self.profiles.default_profile() == &merged {
                    report.skipped_profiles += 1;
                } else if self.save_profile(merged) {
                    report.merged_profiles += 1;
                } else {
                    report.skipped_profiles += 1;
                }
                continue;
            }

            let is_upstream_default = upstream_default_uuid == Some(imported.uuid.as_str());
            // Already merged into the local default placeholder on a
            // previous import (different UUID, same content): repeating
            // the import must stay idempotent instead of adding a
            // duplicate profile under the upstream UUID.
            if is_upstream_default
                && self.profiles.get(&imported.uuid).is_none()
                && profile_content_eq(self.profiles.default_profile(), &imported)
            {
                report.skipped_profiles += 1;
                tracked_default = Some(self.profiles.default_uuid().to_string());
                continue;
            }
            match self.profiles.get(&imported.uuid).cloned() {
                None => {
                    let uuid = imported.uuid.clone();
                    if self.add_profile(imported) {
                        report.imported_profiles += 1;
                        if is_upstream_default {
                            tracked_default = Some(uuid);
                        }
                    } else {
                        report.skipped_profiles += 1;
                    }
                }
                Some(existing) if existing == imported => {
                    report.skipped_profiles += 1;
                    if is_upstream_default {
                        tracked_default = Some(existing.uuid.clone());
                    }
                }
                Some(existing) if existing.is_pristine() => {
                    let uuid = imported.uuid.clone();
                    if self.save_profile(imported) {
                        report.merged_profiles += 1;
                        if is_upstream_default {
                            tracked_default = Some(uuid);
                        }
                    } else {
                        report.skipped_profiles += 1;
                    }
                }
                Some(_) => {
                    // Customized collision: never overwrite. Find the
                    // deterministic imported copy, or create it.
                    let mut handled = false;
                    for attempt in 0..100 {
                        let derived = derived_import_uuid(source_schema, &imported, attempt);
                        match self.profiles.get(&derived).cloned() {
                            None => {
                                let mut copy = imported.clone();
                                copy.uuid = derived;
                                if !copy.label.ends_with(" (Imported)") {
                                    copy.label = format!("{} (Imported)", copy.label);
                                }
                                let copy_uuid = copy.uuid.clone();
                                if self.add_profile(copy) {
                                    report.copied_profiles += 1;
                                    if is_upstream_default {
                                        tracked_default = Some(copy_uuid);
                                    }
                                } else {
                                    report.skipped_profiles += 1;
                                }
                                handled = true;
                                break;
                            }
                            Some(existing_copy)
                                if profile_content_eq(&existing_copy, &imported) =>
                            {
                                report.skipped_profiles += 1;
                                if is_upstream_default {
                                    tracked_default = Some(existing_copy.uuid.clone());
                                }
                                handled = true;
                                break;
                            }
                            Some(_) => continue,
                        }
                    }
                    if !handled {
                        report.skipped_profiles += 1;
                    }
                }
            }
        }
        (report, tracked_default)
    }

    /// Read-only import from an installed Ptyxis. Only values the user
    /// actually set upstream are copied (unset keys keep this app's
    /// defaults). Collision semantics are documented on `import_profiles`;
    /// customized local profiles are never overwritten. General settings are
    /// not imported, so the current appearance/behavior cannot change
    /// unexpectedly.
    pub fn import_upstream_profiles(&mut self) -> Result<ImportReport, String> {
        let Some(default_source) = gio::SettingsSchemaSource::default() else {
            return Err("no default GSettings schema source is available".to_string());
        };
        self.import_upstream_profiles_from(&default_source)
    }

    fn import_upstream_profiles_from(
        &mut self,
        default_source: &gio::SettingsSchemaSource,
    ) -> Result<ImportReport, String> {
        let data = Self::read_upstream(default_source)?;
        let mut report = self.import_profiles(
            &data.schema_id,
            (!data.default_uuid.is_empty()).then_some(data.default_uuid.as_str()),
            data.profiles,
        );
        report.imported_shortcuts = self.apply_imported_shortcuts(&data.shortcuts);
        Ok(report)
    }

    /// Apply the installed Ptyxis theme: import its profiles with the
    /// usual merged/copied/idempotent semantics, select the imported
    /// default profile as this app's default, and apply the supported
    /// general appearance settings (interface style, scrollbar policy,
    /// text blink, blur flag) plus the upstream-global font/cursor/bell
    /// overlaid on the default profile.
    ///
    /// `palette_available` must report whether the upstream default
    /// profile's palette can be resolved (built-in, user, or read from
    /// the installed binary). Validation happens before any mutation, so
    /// a missing install or unresolvable palette leaves settings
    /// untouched. Customized local profiles are never overwritten; when
    /// the upstream default collides with one, the imported copy becomes
    /// the default instead.
    pub fn apply_upstream_theme(
        &mut self,
        palette_available: &dyn Fn(&str) -> bool,
    ) -> Result<ThemeReport, String> {
        let Some(default_source) = gio::SettingsSchemaSource::default() else {
            return Err("no default GSettings schema source is available".to_string());
        };
        let data = Self::read_upstream(&default_source)?;
        self.apply_theme_data(data, palette_available)
    }

    fn apply_theme_data(
        &mut self,
        mut data: UpstreamData,
        palette_available: &dyn Fn(&str) -> bool,
    ) -> Result<ThemeReport, String> {
        let default_index = data
            .profiles
            .iter()
            .position(|profile| profile.uuid == data.default_uuid)
            .ok_or_else(|| {
                "installed Ptyxis has no usable default profile; nothing was changed".to_string()
            })?;
        {
            let default = &mut data.profiles[default_index];
            default.use_system_font = data.use_system_font;
            default.font_name = data.font_name.clone();
            default.cursor_shape = data.cursor_shape;
            default.cursor_blink_mode = data.cursor_blink_mode;
            default.audible_bell = data.audible_bell;
            default.visual_bell = data.visual_bell;
            default.sanitize();
        }
        let palette_id = data.profiles[default_index].palette.clone();
        if !palette_available(&palette_id) {
            return Err(format!(
                "palette \u{201c}{palette_id}\u{201d} from the installed Ptyxis default                  profile could not be resolved (not built in, not a user palette, and                  not readable from the installed Ptyxis binary); nothing was changed"
            ));
        }

        let (mut import, tracked) = self.import_profiles_tracked(
            &data.schema_id,
            Some(data.default_uuid.as_str()),
            data.profiles,
        );
        let profile_uuid = tracked.ok_or_else(|| {
            "installed Ptyxis default profile could not be imported;              general settings were not changed"
                .to_string()
        })?;
        if !self.set_default_profile(&profile_uuid) || self.profiles.default_uuid() != profile_uuid
        {
            return Err("applied profile could not be selected as the default profile".to_string());
        }
        self.general.interface_style = data.interface_style.clone();
        self.general.scrollbar_policy = data.scrollbar_policy.clone();
        self.general.text_blink_mode = data.text_blink_mode.clone();
        self.general.blur_background = data.blur_background;
        self.general.enable_zoom_scroll_ctrl = data.enable_zoom_scroll_ctrl;
        self.save_general();
        let imported_shortcuts = self.apply_imported_shortcuts(&data.shortcuts);

        let profile = self
            .profiles
            .get(&profile_uuid)
            .cloned()
            .unwrap_or_else(|| self.profiles.default_profile().clone());
        Ok(ThemeReport {
            source_schema: data.schema_id,
            profile_uuid,
            profile_label: profile.label.clone(),
            palette_id: profile.palette.clone(),
            font_description: if profile.use_system_font {
                format!("{} (system monospace)", system_monospace_font())
            } else {
                profile.font_name.clone()
            },
            interface_style: data.interface_style,
            import: {
                import.imported_shortcuts = imported_shortcuts;
                import
            },
        })
    }

    fn read_upstream(default_source: &gio::SettingsSchemaSource) -> Result<UpstreamData, String> {
        let candidates = [
            ("org.gnome.Ptyxis", "/org/gnome/Ptyxis/"),
            ("org.gnome.Ptyxis.Devel", "/org/gnome/Ptyxis/Devel/"),
            // Flatpak stable uses this app ID; its schema ID may still be
            // org.gnome.Ptyxis, which is covered above. Note the Flatpak
            // sandbox keeps its own dconf database, so host reads may only
            // see defaults there; palette discovery from the Flatpak binary
            // still works (see crate::installed).
            ("app.devsuite.Ptyxis", "/app/devsuite/Ptyxis/"),
        ];

        for (schema_id, base_path) in candidates {
            let Some(app_schema) = default_source.lookup(schema_id, true) else {
                continue;
            };
            let profile_schema_id = format!("{schema_id}.Profile");
            let Some(profile_schema) = default_source.lookup(&profile_schema_id, true) else {
                continue;
            };
            let upstream =
                gio::Settings::new_full(&app_schema, None::<&gio::SettingsBackend>, None);
            let uuids: Vec<String> = upstream
                .value("profile-uuids")
                .get::<Vec<String>>()
                .unwrap_or_default();
            if uuids.is_empty() {
                continue;
            }
            let upstream_default = upstream.string("default-profile-uuid").to_string();

            let mut profiles = Vec::new();
            for uuid in uuids {
                if uuid.trim().is_empty() || uuid.contains('/') {
                    // Keep an invalid entry so it is counted as skipped.
                    profiles.push(Profile::new(uuid, "Default"));
                    continue;
                }
                let path = format!("{base_path}Profiles/{uuid}/");
                let settings = gio::Settings::new_full(
                    &profile_schema,
                    None::<&gio::SettingsBackend>,
                    Some(&path),
                );
                let mut profile = read_upstream_profile(&settings);
                profile.uuid = uuid;
                profiles.push(profile);
            }

            // Effective appearance values (user value or upstream default):
            // applying the theme means matching what upstream shows now.
            let string_key = |key: &str, fallback: &str| {
                if app_schema.has_key(key) {
                    upstream.string(key).to_string()
                } else {
                    fallback.to_string()
                }
            };
            let bool_key = |key: &str, fallback: bool| {
                if app_schema.has_key(key) {
                    upstream.boolean(key)
                } else {
                    fallback
                }
            };
            return Ok(UpstreamData {
                schema_id: schema_id.to_string(),
                default_uuid: upstream_default,
                profiles,
                interface_style: string_key("interface-style", "dark"),
                scrollbar_policy: string_key("scrollbar-policy", "system"),
                text_blink_mode: string_key("text-blink-mode", "always"),
                blur_background: bool_key("blur-background", false),
                use_system_font: bool_key("use-system-font", true),
                font_name: string_key("font-name", "Monospace 10"),
                cursor_shape: CursorShape::from_str(&string_key("cursor-shape", "block")),
                cursor_blink_mode: CursorBlinkMode::from_str(&string_key(
                    "cursor-blink-mode",
                    "system",
                )),
                audible_bell: bool_key("audible-bell", true),
                visual_bell: bool_key("visual-bell", false),
                enable_zoom_scroll_ctrl: bool_key("enable-zoom-scroll-ctrl", true),
                shortcuts: read_upstream_shortcuts(default_source, schema_id, base_path),
            });
        }

        Err(
            "no installed Ptyxis GSettings schema with profiles was found; \
             nothing was changed"
                .to_string(),
        )
    }
}

/// User-set values from the upstream Shortcuts schema
/// (`{schema}.Shortcuts` at `{base}Shortcuts/`). Missing schema or
/// uncustomized keys yield nothing; defaults already match ours.
fn read_upstream_shortcuts(
    default_source: &gio::SettingsSchemaSource,
    schema_id: &str,
    base_path: &str,
) -> Vec<(String, String)> {
    let shortcuts_schema_id = format!("{schema_id}.Shortcuts");
    let Some(schema) = default_source.lookup(&shortcuts_schema_id, true) else {
        return Vec::new();
    };
    let path = format!("{base_path}Shortcuts/");
    let settings = gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, Some(&path));
    SHORTCUT_KEYS
        .iter()
        .filter(|(key, _, _)| schema.has_key(key) && settings.user_value(key).is_some())
        .map(|(key, _, _)| (key.to_string(), settings.string(key).to_string()))
        .collect()
}

/// Profile equality ignoring UUID and label. Used to recognize an imported
/// copy even after the user renames it.
fn profile_content_eq(a: &Profile, b: &Profile) -> bool {
    let mut a = a.clone();
    let mut b = b.clone();
    a.uuid.clear();
    b.uuid.clear();
    a.label.clear();
    b.label.clear();
    a == b
}

fn fnv1a64(bytes: &[u8], mut hash: u64) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // splitmix64 finalizer for better bit spread in the UUID.
    hash ^= hash >> 30;
    hash = hash.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash ^= hash >> 27;
    hash = hash.wrapping_mul(0x94d0_49bb_1331_11eb);
    hash ^ (hash >> 31)
}

/// Deterministic UUID for an imported copy of a colliding profile. Derived
/// from the source schema, original UUID, and profile content (not the
/// label), so repeating the same import finds the same copy instead of
/// creating another one.
fn derived_import_uuid(source_schema: &str, profile: &Profile, attempt: u32) -> String {
    let mut content = profile.clone();
    content.uuid.clear();
    content.label.clear();
    let seed = format!("{source_schema}\0{}\0{attempt}\0{content:?}", profile.uuid);
    let hi = fnv1a64(seed.as_bytes(), 0xcbf2_9ce4_8422_2325);
    let lo = fnv1a64(seed.as_bytes(), 0x8422_2325_cbf2_9ce4);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&hi.to_be_bytes());
    bytes[8..].copy_from_slice(&lo.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x50; // version 5 style
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // RFC 4122 variant
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

fn read_upstream_profile(settings: &gio::Settings) -> Profile {
    // Upstream font/cursor/bell are app-global, not per-profile. Imported
    // profiles keep this app's defaults for those fields. Only keys with a
    // user value upstream are copied; unset keys keep local defaults, the
    // same semantics as upstream profile duplication.
    let mut profile = Profile::new("", "Default");
    let has = |key: &str| settings.user_value(key).is_some();
    if has("label") {
        profile.label = settings.string("label").to_string();
    }
    if has("palette") {
        profile.palette = settings.string("palette").to_string();
    }
    if has("opacity") {
        profile.opacity = settings.double("opacity");
    }
    if has("limit-scrollback") {
        profile.limit_scrollback = settings.boolean("limit-scrollback");
    }
    if has("scrollback-lines") {
        profile.scrollback_lines = settings.int("scrollback-lines");
    }
    if has("scroll-on-output") {
        profile.scroll_on_output = settings.boolean("scroll-on-output");
    }
    if has("scroll-on-keystroke") {
        profile.scroll_on_keystroke = settings.boolean("scroll-on-keystroke");
    }
    if has("login-shell") {
        profile.login_shell = settings.boolean("login-shell");
    }
    if has("use-custom-command") {
        profile.use_custom_command = settings.boolean("use-custom-command");
    }
    if has("custom-command") {
        profile.custom_command = settings.string("custom-command").to_string();
    }
    if has("preserve-directory") {
        profile.preserve_directory =
            PreserveDirectory::from_str(settings.string("preserve-directory").as_str());
    }
    if has("exit-action") {
        profile.exit_action = ExitAction::from_str(settings.string("exit-action").as_str());
    }
    if has("cell-width-scale") {
        profile.cell_width_scale = settings.double("cell-width-scale");
    }
    if has("cell-height-scale") {
        profile.cell_height_scale = settings.double("cell-height-scale");
    }
    if has("cjk-ambiguous-width") {
        profile.cjk_ambiguous_width = match settings.string("cjk-ambiguous-width").as_str() {
            "wide" => 2,
            _ => 1,
        };
    }
    if has("backspace-binding") {
        profile.backspace_binding =
            EraseBinding::from_str(settings.string("backspace-binding").as_str());
    }
    if has("delete-binding") {
        profile.delete_binding = EraseBinding::from_str(settings.string("delete-binding").as_str());
    }
    if has("default-container") {
        profile.default_container = settings.string("default-container").to_string();
    }
    if has("preserve-container") {
        profile.preserve_container = settings.string("preserve-container").as_str() != "never";
    }
    if has("use-proxy") {
        profile.use_proxy = settings.boolean("use-proxy");
    }
    if has("bold-is-bright") {
        profile.bold_is_bright = settings.boolean("bold-is-bright");
    }
    if has("custom-links") {
        profile.custom_links = settings
            .value("custom-links")
            .get::<Vec<(String, String)>>()
            .unwrap_or_default();
    }
    profile.sanitize();
    profile
}

/// The system monospace font description (`org.gnome.desktop.interface`
/// `monospace-font-name`), as upstream uses for `use-system-font`. The
/// schema is looked up first so a missing desktop schema falls back
/// instead of aborting; the fallback matches the schema default.
pub fn system_monospace_font() -> String {
    const FALLBACK: &str = "Monospace 10";
    let Some(source) = gio::SettingsSchemaSource::default() else {
        return FALLBACK.to_string();
    };
    let Some(schema) = source.lookup("org.gnome.desktop.interface", true) else {
        return FALLBACK.to_string();
    };
    if !schema.has_key("monospace-font-name") {
        return FALLBACK.to_string();
    }
    let settings = gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None);
    let font = settings.string("monospace-font-name").to_string();
    if font.trim().is_empty() {
        FALLBACK.to_string()
    } else {
        font
    }
}

/// Effective font description for a profile before zoom is applied.
pub fn profile_font_description(profile: &Profile) -> String {
    if profile.use_system_font {
        system_monospace_font()
    } else {
        profile.font_name.clone()
    }
}

pub fn user_palette_dir() -> PathBuf {
    glib::user_data_dir().join(APP_SCHEMA_ID).join("palettes")
}

/// Read-only locations where an installed Ptyxis keeps user palettes.
/// Upstream built-in palettes are compiled into its binary as GResources and
/// are not present as files, so they cannot be discovered this way.
pub fn installed_palette_dirs() -> Vec<PathBuf> {
    let data = glib::user_data_dir();
    let home = glib::home_dir();
    vec![
        data.join("org.gnome.Ptyxis").join("palettes"),
        data.join("org.gnome.Ptyxis.Devel").join("palettes"),
        home.join(".var/app/app.devsuite.Ptyxis/data/app.devsuite.Ptyxis/palettes"),
        home.join(".var/app/org.gnome.Ptyxis.Devel/data/org.gnome.Ptyxis.Devel/palettes"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_backend() -> gio::SettingsBackend {
        unsafe { glib::translate::from_glib_full(gio::ffi::g_memory_settings_backend_new()) }
    }

    #[test]
    fn gsettings_profile_round_trip_with_memory_backend() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend.clone())).unwrap();
        assert_eq!(settings.profiles.profiles().len(), 1);

        let mut profile = settings.profiles.default_profile().clone();
        profile.label = "Work".to_string();
        profile.palette = "ptyxis-rust".to_string();
        profile.scrollback_lines = 4321;
        assert!(settings.save_profile(profile));

        let created = settings.create_profile("Second");
        assert!(settings.set_default_profile(&created.uuid));

        let reloaded = AppSettings::load_with_backend(Some(backend)).unwrap();
        assert_eq!(reloaded.profiles.profiles().len(), 2);
        assert_eq!(reloaded.profiles.default_uuid(), created.uuid);
        let work = reloaded
            .profiles
            .profiles()
            .iter()
            .find(|profile| profile.label == "Work")
            .unwrap();
        assert_eq!(work.palette, "ptyxis-rust");
        assert_eq!(work.scrollback_lines, 4321);
    }

    #[test]
    fn general_settings_round_trip() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend.clone())).unwrap();
        settings.general.interface_style = "dark".to_string();
        settings.general.restore_session = false;
        settings.save_general();

        let reloaded = AppSettings::load_with_backend(Some(backend)).unwrap();
        assert_eq!(reloaded.general.interface_style, "dark");
        assert!(!reloaded.general.restore_session);
    }
    fn imported_default() -> Profile {
        let mut profile = Profile::new(crate::profile::DEFAULT_PROFILE_UUID, "Imported Default");
        profile.palette = "ptyxis-rust".to_string();
        profile.scrollback_lines = 4321;
        profile
    }

    #[test]
    fn import_default_collision_merges_into_pristine_profile() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend)).unwrap();
        assert!(settings.profiles.default_profile().is_pristine());

        let report = settings.import_profiles(
            "org.gnome.Ptyxis",
            Some(crate::profile::DEFAULT_PROFILE_UUID),
            vec![imported_default()],
        );
        assert_eq!(report.merged_profiles, 1);
        assert_eq!(report.imported_profiles, 0);
        assert_eq!(settings.profiles.profiles().len(), 1);
        assert_eq!(
            settings.profiles.default_profile().label,
            "Imported Default"
        );
        assert_eq!(settings.profiles.default_profile().palette, "ptyxis-rust");
        assert_eq!(settings.profiles.default_profile().scrollback_lines, 4321);

        // Repeating the same import is a no-op.
        let report = settings.import_profiles(
            "org.gnome.Ptyxis",
            Some(crate::profile::DEFAULT_PROFILE_UUID),
            vec![imported_default()],
        );
        assert_eq!(report.skipped_profiles, 1);
        assert_eq!(report.merged_profiles, 0);
        assert_eq!(settings.profiles.profiles().len(), 1);
    }

    #[test]
    fn import_upstream_default_merges_into_pristine_placeholder() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend)).unwrap();
        let mut upstream = imported_default();
        upstream.uuid = "11111111-2222-4333-8444-555555555555".to_string();

        let report = settings.import_profiles(
            "org.gnome.Ptyxis",
            Some("11111111-2222-4333-8444-555555555555"),
            vec![upstream],
        );
        assert_eq!(report.merged_profiles, 1);
        assert_eq!(settings.profiles.profiles().len(), 1);
        assert_eq!(
            settings.profiles.default_uuid(),
            crate::profile::DEFAULT_PROFILE_UUID
        );
        assert_eq!(
            settings.profiles.default_profile().label,
            "Imported Default"
        );

        // Repeating the import must not add a duplicate under the
        // upstream UUID: the merged placeholder already holds it.
        let mut upstream = imported_default();
        upstream.uuid = "11111111-2222-4333-8444-555555555555".to_string();
        let report = settings.import_profiles(
            "org.gnome.Ptyxis",
            Some("11111111-2222-4333-8444-555555555555"),
            vec![upstream],
        );
        assert_eq!(report.skipped_profiles, 1);
        assert_eq!(report.imported_profiles, 0);
        assert_eq!(settings.profiles.profiles().len(), 1);
    }

    #[test]
    fn import_custom_collision_creates_idempotent_copy() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend)).unwrap();
        let mut custom = settings.profiles.default_profile().clone();
        custom.label = "Mine".to_string();
        custom.palette = "gnome".to_string();
        custom.scrollback_lines = 999;
        assert!(settings.save_profile(custom));

        let report = settings.import_profiles(
            "org.gnome.Ptyxis",
            Some(crate::profile::DEFAULT_PROFILE_UUID),
            vec![imported_default()],
        );
        assert_eq!(report.copied_profiles, 1);
        assert_eq!(settings.profiles.profiles().len(), 2);
        // The customized profile is untouched and stays default.
        assert_eq!(settings.profiles.default_profile().label, "Mine");
        assert_eq!(settings.profiles.default_profile().scrollback_lines, 999);
        let copy = settings
            .profiles
            .profiles()
            .iter()
            .find(|profile| profile.label == "Imported Default (Imported)")
            .expect("imported copy");
        assert_ne!(copy.uuid, crate::profile::DEFAULT_PROFILE_UUID);
        assert_eq!(copy.palette, "ptyxis-rust");

        // Repeating the same import finds the copy instead of duplicating.
        let report = settings.import_profiles(
            "org.gnome.Ptyxis",
            Some(crate::profile::DEFAULT_PROFILE_UUID),
            vec![imported_default()],
        );
        assert_eq!(report.skipped_profiles, 1);
        assert_eq!(report.copied_profiles, 0);
        assert_eq!(settings.profiles.profiles().len(), 2);
    }

    #[test]
    fn import_without_upstream_schema_fails_without_changes() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend)).unwrap();
        // Schema source containing only this app's embedded schema.
        let directory = concat!(env!("OUT_DIR"), "/schema");
        let source =
            gio::SettingsSchemaSource::from_directory(std::path::Path::new(directory), None, true)
                .unwrap();
        let before = settings.profiles.profiles().to_vec();
        let result = settings.import_upstream_profiles_from(&source);
        assert!(result.is_err());
        assert_eq!(settings.profiles.profiles(), before.as_slice());
    }

    fn upstream_theme_data() -> UpstreamData {
        let mut profile = Profile::new(crate::profile::DEFAULT_PROFILE_UUID, "Upstream");
        profile.palette = "fake-theme".to_string();
        profile.opacity = 0.9;
        UpstreamData {
            schema_id: "org.gnome.Ptyxis".to_string(),
            default_uuid: crate::profile::DEFAULT_PROFILE_UUID.to_string(),
            profiles: vec![profile],
            interface_style: "light".to_string(),
            scrollbar_policy: "never".to_string(),
            text_blink_mode: "never".to_string(),
            blur_background: true,
            use_system_font: false,
            font_name: "JetBrains Mono 12".to_string(),
            cursor_shape: CursorShape::IBeam,
            cursor_blink_mode: CursorBlinkMode::Off,
            audible_bell: false,
            visual_bell: true,
            enable_zoom_scroll_ctrl: true,
            shortcuts: vec![
                ("copy-clipboard".to_string(), "<ctrl>c".to_string()),
                ("search".to_string(), "<ctrl>f".to_string()),
                ("zoom-out".to_string(), "<ctrl>underscore".to_string()),
                ("tab-overview".to_string(), "<ctrl><shift>o".to_string()),
            ],
        }
    }

    #[test]
    fn apply_theme_merges_and_selects_default() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend)).unwrap();
        let report = settings
            .apply_theme_data(upstream_theme_data(), &|id| id == "fake-theme")
            .unwrap();
        assert_eq!(report.palette_id, "fake-theme");
        assert_eq!(report.profile_label, "Upstream");
        assert_eq!(report.font_description, "JetBrains Mono 12");
        assert_eq!(report.interface_style, "light");
        assert_eq!(report.import.merged_profiles, 1);
        let default = settings.profiles.default_profile();
        assert_eq!(default.palette, "fake-theme");
        assert_eq!(default.opacity, 0.9);
        assert!(!default.use_system_font);
        assert_eq!(default.cursor_shape, CursorShape::IBeam);
        assert_eq!(settings.general.interface_style, "light");
        assert_eq!(settings.general.scrollbar_policy, "never");

        // Applying again is idempotent.
        let report = settings
            .apply_theme_data(upstream_theme_data(), &|id| id == "fake-theme")
            .unwrap();
        assert_eq!(report.import.skipped_profiles, 1);
        assert_eq!(settings.profiles.profiles().len(), 1);
    }

    #[test]
    fn apply_theme_custom_collision_copies_and_switches() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend)).unwrap();
        let mut custom = settings.profiles.default_profile().clone();
        custom.label = "Mine".to_string();
        custom.palette = "gnome".to_string();
        assert!(settings.save_profile(custom));

        let report = settings
            .apply_theme_data(upstream_theme_data(), &|id| id == "fake-theme")
            .unwrap();
        assert_eq!(report.import.copied_profiles, 1);
        assert_eq!(settings.profiles.profiles().len(), 2);
        // Customized profile untouched; imported copy is the new default.
        let mine = settings
            .profiles
            .get(crate::profile::DEFAULT_PROFILE_UUID)
            .unwrap();
        assert_eq!(mine.label, "Mine");
        assert_eq!(mine.palette, "gnome");
        assert_eq!(settings.profiles.default_profile().palette, "fake-theme");
        assert_eq!(
            settings.profiles.default_profile().label,
            "Upstream (Imported)"
        );
        assert_eq!(report.profile_uuid, settings.profiles.default_uuid());
    }

    #[test]
    fn apply_theme_same_uuid_customized_default_switches_to_copy() {
        // Regression (0.2.5 field report): the local default profile already
        // carries the upstream default UUID but a different palette (nord).
        // Apply must not leave that profile as default; the imported copy
        // (upstream palette/opacity) becomes default, nord stays untouched,
        // and repeating apply is skipped with the same default.
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend.clone())).unwrap();
        let upstream_uuid = "11111111-2222-3333-4444-555555555555";
        let mut existing = Profile::new(upstream_uuid, "zsh");
        existing.palette = "nord".to_string();
        existing.opacity = 0.9;
        assert!(settings.add_profile(existing));
        assert!(settings.set_default_profile(upstream_uuid));

        let mut data = upstream_theme_data();
        data.default_uuid = upstream_uuid.to_string();
        data.profiles[0].uuid = upstream_uuid.to_string();
        data.profiles[0].opacity = 0.85;
        let report = settings
            .apply_theme_data(data.clone(), &|id| id == "fake-theme")
            .unwrap();
        assert_eq!(report.import.copied_profiles, 1);
        let default = settings.profiles.default_profile();
        assert_eq!(default.palette, "fake-theme");
        assert_eq!(default.opacity, 0.85);
        assert_eq!(report.profile_uuid, default.uuid);
        assert_ne!(default.uuid, upstream_uuid);
        let nord = settings.profiles.get(upstream_uuid).unwrap();
        assert_eq!(nord.palette, "nord");

        // Persisted default (what the next launch reads) is the copy.
        let reloaded = AppSettings::load_with_backend(Some(backend)).unwrap();
        assert_eq!(reloaded.profiles.default_profile().palette, "fake-theme");
        assert_eq!(reloaded.profiles.default_profile().opacity, 0.85);

        let count = settings.profiles.profiles().len();
        let report = settings
            .apply_theme_data(data, &|id| id == "fake-theme")
            .unwrap();
        assert_eq!(report.import.skipped_profiles, 1);
        assert_eq!(settings.profiles.profiles().len(), count);
        assert_eq!(settings.profiles.default_profile().palette, "fake-theme");
    }

    #[test]
    fn apply_theme_imports_user_shortcuts_and_zoom_scroll() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend.clone())).unwrap();
        // Defaults before import.
        assert_eq!(settings.shortcut("copy-clipboard"), "<ctrl><shift>c");
        let report = settings
            .apply_theme_data(upstream_theme_data(), &|id| id == "fake-theme")
            .unwrap();
        assert_eq!(report.import.imported_shortcuts, 4);
        assert_eq!(settings.shortcut("copy-clipboard"), "<ctrl>c");
        assert_eq!(settings.shortcut("search"), "<ctrl>f");
        assert_eq!(settings.shortcut("zoom-out"), "<ctrl>underscore");
        // Unimplemented actions keep their imported value.
        assert_eq!(settings.shortcut("tab-overview"), "<ctrl><shift>o");
        // Untouched keys keep local values.
        assert_eq!(settings.shortcut("new-tab"), "<ctrl><shift>t");
        assert!(settings.general.enable_zoom_scroll_ctrl);
        // Persisted: a fresh load sees the imported bindings.
        let reloaded = AppSettings::load_with_backend(Some(backend)).unwrap();
        assert_eq!(reloaded.shortcut("copy-clipboard"), "<ctrl>c");
        assert_eq!(reloaded.shortcut("search"), "<ctrl>f");
    }

    #[test]
    fn apply_theme_unresolvable_palette_changes_nothing() {
        let backend = memory_backend();
        let mut settings = AppSettings::load_with_backend(Some(backend)).unwrap();
        let before_profiles = settings.profiles.profiles().to_vec();
        let before_general = settings.general.clone();
        let result = settings.apply_theme_data(upstream_theme_data(), &|_| false);
        assert!(result.is_err());
        assert_eq!(settings.profiles.profiles(), before_profiles.as_slice());
        assert_eq!(settings.general, before_general);
    }
}
