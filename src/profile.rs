// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

//! Profile model and in-memory store rules.
//!
//! Persistence lives in the GSettings layer. Keeping CRUD and sanitization
//! here makes the safety rules testable without a display or dconf service.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CursorShape {
    Block,
    IBeam,
    Underline,
}

impl CursorShape {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::IBeam => "ibeam",
            Self::Underline => "underline",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "ibeam" => Self::IBeam,
            "underline" => Self::Underline,
            _ => Self::Block,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CursorBlinkMode {
    System,
    On,
    Off,
}

impl CursorBlinkMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "on" => Self::On,
            "off" => Self::Off,
            _ => Self::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EraseBinding {
    Auto,
    AsciiBackspace,
    AsciiDelete,
    DeleteSequence,
    Tty,
}

impl EraseBinding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::AsciiBackspace => "ascii-backspace",
            Self::AsciiDelete => "ascii-delete",
            Self::DeleteSequence => "delete-sequence",
            Self::Tty => "tty",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "auto" => Self::Auto,
            "ascii-backspace" => Self::AsciiBackspace,
            "delete-sequence" => Self::DeleteSequence,
            "tty" => Self::Tty,
            _ => Self::AsciiDelete,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExitAction {
    None,
    Restart,
    Close,
}

impl ExitAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Restart => "restart",
            Self::Close => "close",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "none" => Self::None,
            "restart" => Self::Restart,
            _ => Self::Close,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PreserveDirectory {
    Never,
    Safe,
    Always,
}

impl PreserveDirectory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Safe => "safe",
            Self::Always => "always",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "never" => Self::Never,
            "always" => Self::Always,
            _ => Self::Safe,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub uuid: String,
    pub label: String,
    pub palette: String,
    pub use_system_font: bool,
    pub font_name: String,
    pub opacity: f64,
    pub limit_scrollback: bool,
    pub scrollback_lines: i32,
    pub scroll_on_output: bool,
    pub scroll_on_keystroke: bool,
    pub cursor_shape: CursorShape,
    pub cursor_blink_mode: CursorBlinkMode,
    pub audible_bell: bool,
    pub visual_bell: bool,
    pub allow_bold: bool,
    pub bold_is_bright: bool,
    pub login_shell: bool,
    pub use_custom_command: bool,
    pub custom_command: String,
    pub initial_directory: String,
    pub preserve_directory: PreserveDirectory,
    pub exit_action: ExitAction,
    pub cell_width_scale: f64,
    pub cell_height_scale: f64,
    pub cjk_ambiguous_width: i32,
    pub backspace_binding: EraseBinding,
    pub delete_binding: EraseBinding,
    pub default_container: String,
    pub preserve_container: bool,
    pub use_proxy: bool,
    pub custom_links: Vec<(String, String)>,
}

impl Profile {
    pub fn new(uuid: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            uuid: uuid.into(),
            label: label.into(),
            palette: "gnome".to_string(),
            use_system_font: true,
            font_name: "Monospace 10".to_string(),
            opacity: 1.0,
            limit_scrollback: true,
            scrollback_lines: 10_000,
            scroll_on_output: false,
            scroll_on_keystroke: true,
            cursor_shape: CursorShape::Block,
            cursor_blink_mode: CursorBlinkMode::System,
            audible_bell: true,
            visual_bell: true,
            allow_bold: true,
            bold_is_bright: false,
            login_shell: false,
            use_custom_command: false,
            custom_command: String::new(),
            initial_directory: String::new(),
            preserve_directory: PreserveDirectory::Safe,
            exit_action: ExitAction::Close,
            cell_width_scale: 1.0,
            cell_height_scale: 1.0,
            cjk_ambiguous_width: 1,
            backspace_binding: EraseBinding::AsciiDelete,
            delete_binding: EraseBinding::DeleteSequence,
            default_container: "session".to_string(),
            preserve_container: true,
            use_proxy: true,
            custom_links: Vec::new(),
        }
    }

    pub fn sanitize(&mut self) {
        if self.label.trim().is_empty() {
            self.label = "Default".to_string();
        }
        if self.palette.trim().is_empty() {
            self.palette = "gnome".to_string();
        }
        if self.font_name.trim().is_empty() {
            self.font_name = "Monospace 10".to_string();
        }
        if !self.opacity.is_finite() {
            self.opacity = 1.0;
        }
        self.opacity = self.opacity.clamp(0.0, 1.0);
        self.scrollback_lines = self.scrollback_lines.max(0);
        if !self.cell_width_scale.is_finite() {
            self.cell_width_scale = 1.0;
        }
        if !self.cell_height_scale.is_finite() {
            self.cell_height_scale = 1.0;
        }
        self.cell_width_scale = self.cell_width_scale.clamp(1.0, 2.0);
        self.cell_height_scale = self.cell_height_scale.clamp(1.0, 2.0);
        self.cjk_ambiguous_width = if self.cjk_ambiguous_width == 2 { 2 } else { 1 };
        if self.default_container.trim().is_empty() {
            self.default_container = "session".to_string();
        }
        self.custom_links
            .retain(|(pattern, target)| !pattern.trim().is_empty() && !target.trim().is_empty());
    }

    /// A factory-default profile that the user has not customized. Import
    /// may merge into such a profile; customized profiles are never
    /// overwritten by import.
    pub fn is_pristine(&self) -> bool {
        *self == Profile::new(&self.uuid, "Default")
    }

    pub fn duplicate(&self, uuid: impl Into<String>) -> Self {
        let mut copy = self.clone();
        copy.uuid = uuid.into();
        copy.label = format!("{} Copy", self.label);
        copy
    }
}

pub const DEFAULT_PROFILE_UUID: &str = "00000000-0000-4000-8000-000000000001";

#[derive(Debug, Clone, PartialEq)]
pub struct ProfileStore {
    profiles: Vec<Profile>,
    default_uuid: String,
}

impl ProfileStore {
    pub fn new(mut profiles: Vec<Profile>, default_uuid: &str) -> Self {
        profiles.retain(|profile| !profile.uuid.trim().is_empty());
        let mut seen = std::collections::HashSet::new();
        profiles.retain(|profile| seen.insert(profile.uuid.clone()));
        for profile in &mut profiles {
            profile.sanitize();
        }
        if profiles.is_empty() {
            profiles.push(Profile::new(DEFAULT_PROFILE_UUID, "Default"));
        }
        let default_uuid = if profiles.iter().any(|profile| profile.uuid == default_uuid) {
            default_uuid.to_string()
        } else {
            profiles[0].uuid.clone()
        };
        Self {
            profiles,
            default_uuid,
        }
    }

    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn default_uuid(&self) -> &str {
        &self.default_uuid
    }

    pub fn default_profile(&self) -> &Profile {
        self.get(&self.default_uuid).unwrap_or(&self.profiles[0])
    }

    pub fn get(&self, uuid: &str) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.uuid == uuid)
    }

    pub fn get_or_default(&self, uuid: &str) -> &Profile {
        self.get(uuid).unwrap_or_else(|| self.default_profile())
    }

    pub fn add(&mut self, mut profile: Profile) -> bool {
        if profile.uuid.trim().is_empty() || self.get(&profile.uuid).is_some() {
            return false;
        }
        profile.sanitize();
        self.profiles.push(profile);
        true
    }

    pub fn update(&mut self, mut profile: Profile) -> bool {
        let Some(existing) = self
            .profiles
            .iter_mut()
            .find(|candidate| candidate.uuid == profile.uuid)
        else {
            return false;
        };
        profile.sanitize();
        *existing = profile;
        true
    }

    pub fn set_default(&mut self, uuid: &str) -> bool {
        if self.get(uuid).is_none() {
            return false;
        }
        self.default_uuid = uuid.to_string();
        true
    }

    /// Remove a profile. The last profile is never removed. Removing the
    /// default promotes the first remaining profile; panes using the removed
    /// profile are reassigned by the caller to `replacement_uuid`.
    pub fn remove(&mut self, uuid: &str) -> Option<String> {
        if self.profiles.len() <= 1 {
            return None;
        }
        let index = self
            .profiles
            .iter()
            .position(|profile| profile.uuid == uuid)?;
        self.profiles.remove(index);
        if self.default_uuid == uuid {
            self.default_uuid = self.profiles[0].uuid.clone();
        }
        Some(self.default_uuid.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_recovers_from_empty_or_corrupt_input() {
        let store = ProfileStore::new(Vec::new(), "missing");
        assert_eq!(store.profiles().len(), 1);
        assert_eq!(store.default_profile().label, "Default");

        let duplicate = Profile::new("same", "One");
        let store = ProfileStore::new(vec![duplicate.clone(), duplicate], "missing");
        assert_eq!(store.profiles().len(), 1);
        assert_eq!(store.default_uuid(), "same");
    }

    #[test]
    fn delete_default_promotes_replacement_and_last_profile_is_kept() {
        let mut store =
            ProfileStore::new(vec![Profile::new("a", "A"), Profile::new("b", "B")], "a");
        assert_eq!(store.remove("a").as_deref(), Some("b"));
        assert_eq!(store.default_uuid(), "b");
        assert_eq!(store.remove("b"), None);
        assert_eq!(store.profiles().len(), 1);
    }

    #[test]
    fn sanitize_clamps_profile_values() {
        let mut profile = Profile::new("a", " ");
        profile.opacity = 4.0;
        profile.scrollback_lines = -10;
        profile.cell_width_scale = f64::NAN;
        profile.cjk_ambiguous_width = 9;
        profile.sanitize();
        assert_eq!(profile.label, "Default");
        assert_eq!(profile.opacity, 1.0);
        assert_eq!(profile.scrollback_lines, 0);
        assert_eq!(profile.cell_width_scale, 1.0);
        assert_eq!(profile.cjk_ambiguous_width, 1);
    }
}
