// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

//! Parser and catalog for Ptyxis-compatible `.palette` files.
//!
//! The upstream palette collection is not copied into this repository: its
//! per-file provenance is not uniformly documented. This module therefore
//! provides a compatible parser, a small built-in palette, user imports, and
//! read-only discovery of palettes already installed for Ptyxis.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteOrigin {
    BuiltIn,
    User,
    InstalledPtyxis,
}

impl PaletteOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::BuiltIn => "Built-in",
            Self::User => "User",
            Self::InstalledPtyxis => "Installed Ptyxis",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PaletteVariant {
    pub foreground: String,
    pub background: String,
    pub cursor_background: Option<String>,
    pub cursor_foreground: Option<String>,
    pub highlight_foreground: Option<String>,
    pub highlight_background: Option<String>,
    pub titlebar_foreground: Option<String>,
    pub titlebar_background: Option<String>,
    pub selected_tab_background: Option<String>,
    pub selected_tab_hover_background: Option<String>,
    pub selected_tab_active_background: Option<String>,
    pub bell_foreground: Option<String>,
    pub bell_background: Option<String>,
    pub superuser_foreground: Option<String>,
    pub superuser_background: Option<String>,
    pub remote_foreground: Option<String>,
    pub remote_background: Option<String>,
    pub colors: [String; 16],
}

impl PaletteVariant {
    pub fn cursor(&self) -> &str {
        self.cursor_background
            .as_deref()
            .unwrap_or(&self.foreground)
    }

    pub fn is_dark(&self) -> bool {
        color_luminance(&self.background)
            .map(|value| value <= 0.5)
            .unwrap_or(true)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub use_system_accent: bool,
    pub author: Option<String>,
    pub source: Option<String>,
    pub license: Option<String>,
    pub light: Option<PaletteVariant>,
    pub dark: Option<PaletteVariant>,
    pub has_light_face: bool,
    pub has_dark_face: bool,
    pub origin: PaletteOrigin,
    pub source_path: Option<PathBuf>,
}

impl Palette {
    pub fn variant(&self, dark: bool) -> &PaletteVariant {
        if dark {
            self.dark
                .as_ref()
                .or(self.light.as_ref())
                .expect("palette always has at least one variant")
        } else {
            self.light
                .as_ref()
                .or(self.dark.as_ref())
                .expect("palette always has at least one variant")
        }
    }

    pub fn has_light(&self) -> bool {
        self.has_light_face
    }

    pub fn has_dark(&self) -> bool {
        self.has_dark_face
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteError(pub String);

impl fmt::Display for PaletteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PaletteError {}

fn error(message: impl Into<String>) -> PaletteError {
    PaletteError(message.into())
}

pub fn is_valid_color(value: &str) -> bool {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8)
            && hex.chars().all(|character| character.is_ascii_hexdigit());
    }
    if (value.starts_with("rgb(")
        || value.starts_with("rgba(")
        || value.starts_with("hsl(")
        || value.starts_with("hsla("))
        && value.ends_with(')')
    {
        return value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "().,% ".contains(character));
    }
    // GdkRGBA also accepts CSS color names. Keep the parser permissive for
    // those, while rejecting obvious non-color garbage and shell-like text.
    !value.is_empty()
        && value.len() <= 32
        && value
            .chars()
            .all(|character| character.is_ascii_alphabetic() || character == '-')
}

fn color_luminance(value: &str) -> Option<f64> {
    let hex = value.trim().strip_prefix('#')?;
    let (red, green, blue) = match hex.len() {
        3 | 4 => {
            let mut chars = hex.chars();
            let red = chars.next()?.to_digit(16)? as f64 / 15.0;
            let green = chars.next()?.to_digit(16)? as f64 / 15.0;
            let blue = chars.next()?.to_digit(16)? as f64 / 15.0;
            (red, green, blue)
        }
        6 | 8 => {
            let red = u8::from_str_radix(&hex[0..2], 16).ok()? as f64 / 255.0;
            let green = u8::from_str_radix(&hex[2..4], 16).ok()? as f64 / 255.0;
            let blue = u8::from_str_radix(&hex[4..6], 16).ok()? as f64 / 255.0;
            (red, green, blue)
        }
        _ => return None,
    };
    Some((0.299 * red * red + 0.587 * green * green + 0.114 * blue * blue).sqrt())
}

type Sections = HashMap<String, HashMap<String, String>>;

fn parse_key_file(text: &str) -> Result<Sections, PaletteError> {
    let mut sections: Sections = HashMap::new();
    let mut current: Option<String> = None;

    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            if !line.ends_with(']') || line.len() < 3 {
                return Err(error(format!("line {}: invalid section header", index + 1)));
            }
            let name = line[1..line.len() - 1].trim().to_string();
            if name.is_empty() {
                return Err(error(format!("line {}: empty section name", index + 1)));
            }
            sections.entry(name.clone()).or_default();
            current = Some(name);
            continue;
        }

        let Some(section) = current.as_ref() else {
            return Err(error(format!("line {}: key outside a section", index + 1)));
        };
        let Some((key, value)) = line.split_once('=') else {
            return Err(error(format!("line {}: expected Key=Value", index + 1)));
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(error(format!("line {}: empty key", index + 1)));
        }
        sections
            .entry(section.clone())
            .or_default()
            .insert(key.to_string(), value.trim().to_string());
    }

    Ok(sections)
}

fn required_color(sections: &Sections, section: &str, key: &str) -> Result<String, PaletteError> {
    let value = sections
        .get(section)
        .and_then(|values| values.get(key))
        .ok_or_else(|| error(format!("missing {key} in [{section}]")))?;
    if !is_valid_color(value) {
        return Err(error(format!(
            "invalid color for {key} in [{section}]: {value}"
        )));
    }
    Ok(value.clone())
}

fn optional_color(
    sections: &Sections,
    section: &str,
    keys: &[&str],
) -> Result<Option<String>, PaletteError> {
    for key in keys {
        if let Some(value) = sections.get(section).and_then(|values| values.get(*key)) {
            if is_valid_color(value) {
                return Ok(Some(value.clone()));
            }
            // Upstream derives defaults for invalid optional colors, except
            // SelectedTab* keys, whose invalid values fail the whole file.
            if key.starts_with("SelectedTab") {
                return Err(error(format!(
                    "invalid color for {key} in [{section}]: {value}"
                )));
            }
            return Ok(None);
        }
    }
    Ok(None)
}

fn parse_variant(sections: &Sections, section: &str) -> Result<PaletteVariant, PaletteError> {
    if !sections.contains_key(section) {
        return Err(error(format!("missing [{section}] section")));
    }
    let mut colors: [String; 16] = Default::default();
    for index in 0..16 {
        colors[index] = required_color(sections, section, &format!("Color{index}"))?;
    }
    Ok(PaletteVariant {
        foreground: required_color(sections, section, "Foreground")?,
        background: required_color(sections, section, "Background")?,
        cursor_background: optional_color(sections, section, &["CursorBackground", "Cursor"])?,
        cursor_foreground: optional_color(sections, section, &["CursorForeground"])?,
        highlight_foreground: optional_color(
            sections,
            section,
            &["HighlightForeground", "SelectionForeground"],
        )?,
        highlight_background: optional_color(
            sections,
            section,
            &["HighlightBackground", "SelectionBackground", "Highlight"],
        )?,
        titlebar_foreground: optional_color(sections, section, &["TitlebarForeground"])?,
        titlebar_background: optional_color(sections, section, &["TitlebarBackground"])?,
        selected_tab_background: optional_color(sections, section, &["SelectedTabBackground"])?,
        selected_tab_hover_background: optional_color(
            sections,
            section,
            &["SelectedTabHoverBackground"],
        )?,
        selected_tab_active_background: optional_color(
            sections,
            section,
            &["SelectedTabActiveBackground"],
        )?,
        bell_foreground: optional_color(sections, section, &["BellForeground"])?,
        bell_background: optional_color(sections, section, &["BellBackground"])?,
        superuser_foreground: optional_color(sections, section, &["SuperuserForeground"])?,
        superuser_background: optional_color(sections, section, &["SuperuserBackground"])?,
        remote_foreground: optional_color(sections, section, &["RemoteForeground"])?,
        remote_background: optional_color(sections, section, &["RemoteBackground"])?,
        colors,
    })
}

fn parse_bool(value: Option<&String>) -> bool {
    value
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

pub fn palette_id_from_path(path: &Path) -> Option<String> {
    let file_name = path.file_name()?.to_str()?;
    file_name
        .strip_suffix(".palette")
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// Parse an upstream-compatible palette. `id` is the file stem, matching
/// upstream behavior; the display name comes from `[Palette] Name=`.
pub fn parse_palette(id: &str, text: &str) -> Result<Palette, PaletteError> {
    if id.trim().is_empty() {
        return Err(error("palette id is empty"));
    }
    let sections = parse_key_file(text)?;
    let metadata = sections
        .get("Palette")
        .ok_or_else(|| error("missing [Palette] section"))?;
    let name = metadata
        .get("Name")
        .cloned()
        .ok_or_else(|| error("missing Name in [Palette]"))?;
    let name = if name.trim().is_empty() {
        id.to_string()
    } else {
        name
    };

    let has_light = sections.contains_key("Light");
    let has_dark = sections.contains_key("Dark");
    let (light, dark, has_light_face, has_dark_face) = if !has_light && !has_dark {
        let variant = parse_variant(&sections, "Palette")?;
        let dark_face = variant.is_dark();
        // Upstream copies a single face to both slots for rendering, but
        // remembers which face it really is for selector filtering.
        (Some(variant.clone()), Some(variant), !dark_face, dark_face)
    } else {
        // Upstream requires both faces when either explicit face is present.
        (
            Some(parse_variant(&sections, "Light")?),
            Some(parse_variant(&sections, "Dark")?),
            true,
            true,
        )
    };

    Ok(Palette {
        id: id.to_string(),
        name,
        primary: parse_bool(metadata.get("Primary")),
        use_system_accent: parse_bool(metadata.get("UseSystemAccent")),
        author: metadata.get("Author").cloned(),
        source: metadata
            .get("Source")
            .or_else(|| metadata.get("URL"))
            .cloned(),
        license: metadata.get("License").cloned(),
        light,
        dark,
        has_light_face,
        has_dark_face,
        origin: PaletteOrigin::User,
        source_path: None,
    })
}

pub fn load_palette_file(path: &Path, origin: PaletteOrigin) -> Result<Palette, PaletteError> {
    let id = palette_id_from_path(path)
        .ok_or_else(|| error(format!("{} does not end in .palette", path.display())))?;
    let text = std::fs::read_to_string(path)
        .map_err(|source| error(format!("cannot read {}: {source}", path.display())))?;
    let mut palette = parse_palette(&id, &text)
        .map_err(|source| error(format!("{}: {source}", path.display())))?;
    palette.origin = origin;
    palette.source_path = Some(path.to_path_buf());
    Ok(palette)
}

fn variant(foreground: &str, background: &str, cursor: &str, colors: [&str; 16]) -> PaletteVariant {
    PaletteVariant {
        foreground: foreground.to_string(),
        background: background.to_string(),
        cursor_background: Some(cursor.to_string()),
        cursor_foreground: Some(background.to_string()),
        highlight_foreground: None,
        highlight_background: None,
        titlebar_foreground: None,
        titlebar_background: None,
        selected_tab_background: None,
        selected_tab_hover_background: None,
        selected_tab_active_background: None,
        bell_foreground: None,
        bell_background: None,
        superuser_foreground: None,
        superuser_background: None,
        remote_foreground: None,
        remote_background: None,
        colors: colors.map(str::to_string),
    }
}

/// The GNOME palette already used by phase 1. Its color values are the
/// upstream GNOME palette; no other upstream palette files are bundled.
pub fn builtin_gnome_palette() -> Palette {
    Palette {
        id: "gnome".to_string(),
        name: "GNOME".to_string(),
        primary: true,
        use_system_accent: true,
        author: None,
        source: None,
        license: Some("GPL-3.0-or-later".to_string()),
        light: Some(variant(
            "#1d1d20",
            "#ffffff",
            "#1d1d20",
            [
                "#1d1d20", "#c01c28", "#26a269", "#a2734c", "#12488b", "#a347ba", "#2aa1b3",
                "#cfcfcf", "#5d5d5d", "#f66151", "#33d17a", "#e9ad0c", "#2a7bde", "#c061cb",
                "#33c7de", "#ffffff",
            ],
        )),
        dark: Some(variant(
            "#ffffff",
            "#1c1c1f",
            "#ffffff",
            [
                "#241f31", "#c01c28", "#2ec27e", "#f5c211", "#1e78e4", "#9841bb", "#0ab9dc",
                "#c0bfbc", "#5e5c64", "#ed333b", "#57e389", "#f8e45c", "#51a1ff", "#c061cb",
                "#4fd2fd", "#f6f5f4",
            ],
        )),
        has_light_face: true,
        has_dark_face: true,
        origin: PaletteOrigin::BuiltIn,
        source_path: None,
    }
}

/// A small palette created for this project, so the selector is useful even
/// when no Ptyxis installation or user palettes are present.
pub fn builtin_rust_palette() -> Palette {
    Palette {
        id: "ptyxis-rust".to_string(),
        name: "Ptyxis Rust".to_string(),
        primary: true,
        use_system_accent: false,
        author: Some("Ptyxis Rust contributors".to_string()),
        source: None,
        license: Some("GPL-3.0-or-later".to_string()),
        light: Some(variant(
            "#24292f",
            "#f6f8fa",
            "#b7410e",
            [
                "#24292f", "#cf222e", "#116329", "#9a6700", "#0969da", "#8250df", "#1b7c83",
                "#6e7781", "#57606a", "#a40e26", "#1a7f37", "#bf8700", "#218bff", "#a475f9",
                "#3192aa", "#ffffff",
            ],
        )),
        dark: Some(variant(
            "#e6edf3",
            "#0d1117",
            "#f0883e",
            [
                "#484f58", "#ff7b72", "#3fb950", "#d29922", "#58a6ff", "#bc8cff", "#39c5cf",
                "#b1bac4", "#6e7681", "#ffa198", "#56d364", "#e3b341", "#79c0ff", "#d2a8ff",
                "#56d4dd", "#f0f6fc",
            ],
        )),
        has_light_face: true,
        has_dark_face: true,
        origin: PaletteOrigin::BuiltIn,
        source_path: None,
    }
}

pub fn builtin_palettes() -> Vec<Palette> {
    vec![builtin_gnome_palette(), builtin_rust_palette()]
}

#[derive(Debug, Default)]
pub struct PaletteCatalog {
    palettes: Vec<Palette>,
    loaded: bool,
    pub errors: Vec<String>,
    /// Notes from installed-Ptyxis discovery (where palettes were read
    /// from, or why none were found), shown in Preferences/CLI reports.
    pub discovery_notes: Vec<String>,
    /// Binary the installed palettes were read from, if any.
    pub installed_source: Option<PathBuf>,
}

impl PaletteCatalog {
    pub fn new() -> Self {
        Self {
            palettes: builtin_palettes(),
            loaded: false,
            errors: Vec::new(),
            discovery_notes: Vec::new(),
            installed_source: None,
        }
    }

    pub fn installed_count(&self) -> usize {
        self.palettes
            .iter()
            .filter(|palette| palette.origin == PaletteOrigin::InstalledPtyxis)
            .count()
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn palettes(&self) -> &[Palette] {
        &self.palettes
    }

    pub fn get(&self, id: &str) -> Option<&Palette> {
        self.palettes
            .iter()
            .find(|palette| palette.id.eq_ignore_ascii_case(id))
    }

    fn merge_discovered(&mut self, by_id: &mut HashMap<String, usize>, palette: Palette) {
        // Priority: user > installed Ptyxis > built-in. This also
        // deduplicates by ID instead of showing the same palette twice.
        let key = palette.id.to_ascii_lowercase();
        if let Some(index) = by_id.get(&key).copied() {
            let replace = match (palette.origin, self.palettes[index].origin) {
                (PaletteOrigin::User, _) => true,
                (PaletteOrigin::InstalledPtyxis, PaletteOrigin::BuiltIn) => true,
                _ => false,
            };
            if replace {
                self.palettes[index] = palette;
            }
        } else {
            by_id.insert(key, self.palettes.len());
            self.palettes.push(palette);
        }
    }

    /// Load user palettes, palettes from installed Ptyxis user
    /// directories, and palettes read in memory from an installed Ptyxis
    /// binary's embedded GResource (`installed_palettes`, see
    /// `crate::installed`). This is deliberately not called during normal
    /// startup with a built-in palette; the selector, theme-apply path, or
    /// a profile referencing a non-built-in palette calls it.
    pub fn load_discovered_full(
        &mut self,
        user_dir: &Path,
        installed_dirs: &[PathBuf],
        installed_palettes: Vec<Palette>,
        installed_source: Option<PathBuf>,
        discovery_notes: Vec<String>,
    ) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.installed_source = installed_source;
        self.discovery_notes = discovery_notes;

        let mut by_id: HashMap<String, usize> = self
            .palettes
            .iter()
            .enumerate()
            .map(|(index, palette)| (palette.id.to_ascii_lowercase(), index))
            .collect();

        // Installed built-in palettes first, then installed user
        // directories, then our own user directory (highest priority).
        // Everything is read in place; nothing is copied to disk.
        for palette in installed_palettes {
            self.merge_discovered(&mut by_id, palette);
        }
        for (directory, origin) in installed_dirs
            .iter()
            .map(|directory| (directory.as_path(), PaletteOrigin::InstalledPtyxis))
            .chain(std::iter::once((user_dir, PaletteOrigin::User)))
        {
            let entries = match std::fs::read_dir(directory) {
                Ok(entries) => entries,
                Err(_) => continue,
            };
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .map(|extension| extension == "palette")
                        .unwrap_or(false)
                })
                .collect();
            paths.sort();
            for path in paths {
                match load_palette_file(&path, origin) {
                    Ok(palette) => self.merge_discovered(&mut by_id, palette),
                    Err(source) => self.errors.push(source.to_string()),
                }
            }
        }

        self.palettes.sort_by(|left, right| {
            right.primary.cmp(&left.primary).then_with(|| {
                left.name
                    .to_ascii_lowercase()
                    .cmp(&right.name.to_ascii_lowercase())
            })
        });
    }

    /// Drop every discovered palette, back to the two built-ins. The full
    /// catalog (hundreds of parsed palettes from the installed binary) is
    /// only needed while the selector is open or a theme is being applied;
    /// keeping it resident for the process lifetime is pure idle cost.
    /// Callers keep the one palette they actually use. Reloading is lazy
    /// and idempotent via `load_discovered_full`.
    pub fn unload(&mut self) {
        if !self.loaded {
            return;
        }
        self.palettes = builtin_palettes();
        self.palettes.shrink_to_fit();
        self.loaded = false;
        self.errors.clear();
        self.errors.shrink_to_fit();
        self.discovery_notes.clear();
        self.discovery_notes.shrink_to_fit();
        self.installed_source = None;
    }

    pub fn load_discovered(&mut self, user_dir: &Path, installed_dirs: &[PathBuf]) {
        self.load_discovered_full(user_dir, installed_dirs, Vec::new(), None, Vec::new());
    }

    pub fn insert_user_palette(&mut self, palette: Palette) {
        if let Some(existing) = self
            .palettes
            .iter_mut()
            .find(|candidate| candidate.id.eq_ignore_ascii_case(&palette.id))
        {
            *existing = palette;
        } else {
            self.palettes.push(palette);
        }
        self.palettes.sort_by(|left, right| {
            right.primary.cmp(&left.primary).then_with(|| {
                left.name
                    .to_ascii_lowercase()
                    .cmp(&right.name.to_ascii_lowercase())
            })
        });
    }
}

/// Validate and copy a palette into the user palette directory. Existing
/// files are never overwritten, matching upstream `--import-palette`.
pub fn import_palette(source: &Path, user_dir: &Path) -> Result<Palette, PaletteError> {
    let palette = load_palette_file(source, PaletteOrigin::User)?;
    std::fs::create_dir_all(user_dir).map_err(|source_error| {
        error(format!(
            "cannot create {}: {source_error}",
            user_dir.display()
        ))
    })?;

    let destination = user_dir.join(format!("{}.palette", palette.id));
    if destination.exists() {
        // Re-importing the exact same file from the user directory is a no-op.
        if std::fs::canonicalize(source).ok() == std::fs::canonicalize(&destination).ok() {
            return load_palette_file(&destination, PaletteOrigin::User);
        }
        return Err(error(format!(
            "{} already exists; remove it before importing again",
            destination.display()
        )));
    }

    std::fs::copy(source, &destination).map_err(|source_error| {
        error(format!(
            "cannot import {} to {}: {source_error}",
            source.display(),
            destination.display()
        ))
    })?;
    load_palette_file(&destination, PaletteOrigin::User)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[Palette]
Name=Sample
Primary=true
Author=Example Author
License=MIT

[Light]
Foreground=#111111
Background=#ffffff
Cursor=#ff0000
Color0=#000000
Color1=#111111
Color2=#222222
Color3=#333333
Color4=#444444
Color5=#555555
Color6=#666666
Color7=#777777
Color8=#888888
Color9=#999999
Color10=#aaaaaa
Color11=#bbbbbb
Color12=#cccccc
Color13=#dddddd
Color14=#eeeeee
Color15=#ffffff

[Dark]
Foreground=#ffffff
Background=#000000
Color0=#000000
Color1=#111111
Color2=#222222
Color3=#333333
Color4=#444444
Color5=#555555
Color6=#666666
Color7=#777777
Color8=#888888
Color9=#999999
Color10=#aaaaaa
Color11=#bbbbbb
Color12=#cccccc
Color13=#dddddd
Color14=#eeeeee
Color15=#ffffff
"#;

    #[test]
    fn parses_light_dark_palette_and_metadata() {
        let palette = parse_palette("sample", SAMPLE).unwrap();
        assert_eq!(palette.name, "Sample");
        assert!(palette.primary);
        assert_eq!(palette.author.as_deref(), Some("Example Author"));
        assert_eq!(palette.variant(false).cursor(), "#ff0000");
        assert_eq!(palette.variant(true).background, "#000000");
        assert!(palette.has_light() && palette.has_dark());
    }

    #[test]
    fn parses_single_face_palette_section() {
        let text = SAMPLE
            .replace("[Light]", "[Ignored]")
            .replace("[Dark]", "[Palette2]");
        // Move the light face keys into [Palette] by using a minimal file.
        let minimal = format!(
            "[Palette]\nName=Single\n{}",
            text.split("[Ignored]")
                .nth(1)
                .unwrap()
                .split("[Palette2]")
                .next()
                .unwrap()
        );
        let palette = parse_palette("single", &minimal).unwrap();
        assert!(palette.has_light());
        assert!(!palette.has_dark());
        assert_eq!(palette.variant(true).background, "#ffffff");
    }

    #[test]
    fn rejects_missing_required_color() {
        let broken = SAMPLE.replace("Color15=#ffffff\n\n[Dark]", "\n[Dark]");
        let error = parse_palette("broken", &broken).unwrap_err();
        assert!(error.to_string().contains("Color15"));
    }

    #[test]
    fn rejects_invalid_color_and_bad_syntax() {
        let invalid = SAMPLE.replace("Foreground=#111111", "Foreground=not a color!");
        assert!(parse_palette("invalid", &invalid).is_err());
        assert!(parse_palette("bad", "[Palette]\nName").is_err());
        assert!(parse_palette("bad", "Name=Outside").is_err());
    }

    #[test]
    fn catalog_is_lazy_and_user_palette_wins() {
        let directory =
            std::env::temp_dir().join(format!("ptyxis-rust-palette-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("sample.palette"), SAMPLE).unwrap();

        let mut catalog = PaletteCatalog::new();
        assert!(!catalog.is_loaded());
        assert!(catalog.get("sample").is_none());
        catalog.load_discovered(&directory, &[]);
        assert!(catalog.is_loaded());
        assert_eq!(catalog.get("sample").unwrap().origin, PaletteOrigin::User);

        let imported = import_palette(&directory.join("sample.palette"), &directory).unwrap();
        assert_eq!(imported.id, "sample");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn catalog_priority_user_over_installed_over_builtin() {
        let directory = std::env::temp_dir().join(format!(
            "ptyxis-rust-palette-priority-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        // User copy of the built-in "gnome" id, renamed.
        std::fs::write(
            directory.join("gnome.palette"),
            SAMPLE.replace("Name=Sample", "Name=User GNOME"),
        )
        .unwrap();

        let mut installed = parse_palette("gnome", SAMPLE).unwrap();
        installed.name = "Installed GNOME".to_string();
        installed.origin = PaletteOrigin::InstalledPtyxis;
        let mut installed_only = parse_palette("installed-only", SAMPLE).unwrap();
        installed_only.origin = PaletteOrigin::InstalledPtyxis;

        let mut catalog = PaletteCatalog::new();
        catalog.load_discovered_full(
            &directory,
            &[],
            vec![installed, installed_only],
            Some(PathBuf::from("/usr/bin/ptyxis")),
            vec!["note".to_string()],
        );
        // User wins over installed and built-in for the same ID, once.
        let gnome: Vec<&Palette> = catalog
            .palettes()
            .iter()
            .filter(|palette| palette.id == "gnome")
            .collect();
        assert_eq!(gnome.len(), 1);
        assert_eq!(gnome[0].name, "User GNOME");
        assert_eq!(gnome[0].origin, PaletteOrigin::User);
        assert_eq!(
            catalog.get("installed-only").unwrap().origin,
            PaletteOrigin::InstalledPtyxis
        );
        assert_eq!(catalog.installed_count(), 1);
        assert_eq!(catalog.discovery_notes, vec!["note".to_string()]);
        let _ = std::fs::remove_dir_all(directory);
    }
}
