// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

//! Read-only discovery of palettes built into an installed Ptyxis.
//!
//! Upstream compiles its palette collection into the `ptyxis` binary as a
//! GResource section (`.gresource.ptyxis` — `gnome.compile_resources`
//! names the section after the `c_name` — resources under
//! `/org/gnome/Ptyxis/palettes/`). The per-file provenance of that
//! collection is not uniformly documented, so this project does not copy
//! or redistribute any of it. Instead, at runtime we locate the user's own
//! installed Ptyxis binary, parse its ELF section headers in pure Rust,
//! load the embedded GResource blob with `gio::Resource::from_data`, and
//! parse the palettes in memory. Nothing is written to disk.

use crate::palette::{parse_palette, Palette, PaletteOrigin};
use gtk::{gio, glib};
use std::path::{Path, PathBuf};

/// Environment override pointing at an installed Ptyxis binary. Useful for
/// non-standard installs and for tests with a fake binary.
pub const INSTALLED_PTYXIS_ENV: &str = "PTYXIS_RUST_INSTALLED_PTYXIS";

const PALETTE_RESOURCE_PREFIX: &str = "/org/gnome/Ptyxis/palettes";

#[derive(Debug, Default)]
pub struct InstalledPalettes {
    pub palettes: Vec<Palette>,
    /// Binary the palettes were read from, when discovery succeeded.
    pub source: Option<PathBuf>,
    /// Human-readable notes about candidates that were skipped or failed.
    /// Surfaced in Preferences/CLI reports instead of stderr warnings.
    pub notes: Vec<String>,
}

/// Whether an ELF section name holds a compiled GResource blob.
/// `glib-compile-resources --generate-source --c-name=ptyxis` (what
/// `gnome.compile_resources(c_name: 'ptyxis')` runs) emits the blob into
/// a section named `.gresource.ptyxis`; a bare `.gresource` section also
/// occurs. `.gresourcefoo` must not match.
pub fn is_gresource_section(name: &str) -> bool {
    name == ".gresource" || name.starts_with(".gresource.")
}

/// Extract every GResource section payload from an ELF image.
///
/// Pure Rust: handles ELF32/ELF64 in either byte order, including the
/// extended section-numbering escape (`e_shnum == 0` / `SHN_XINDEX`).
/// Returns an error string for non-ELF or truncated input; a valid ELF
/// without the section yields an empty vector.
pub fn elf_gresource_sections(data: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if data.len() < 16 || &data[0..4] != b"\x7fELF" {
        return Err("not an ELF file".to_string());
    }
    let is_64 = match data[4] {
        1 => false,
        2 => true,
        class => return Err(format!("unknown ELF class {class}")),
    };
    let little_endian = match data[5] {
        1 => true,
        2 => false,
        encoding => return Err(format!("unknown ELF data encoding {encoding}")),
    };
    let read_u16 = |offset: usize| -> Result<u16, String> {
        let bytes = data
            .get(offset..offset + 2)
            .ok_or_else(|| "truncated ELF header".to_string())?;
        Ok(if little_endian {
            u16::from_le_bytes([bytes[0], bytes[1]])
        } else {
            u16::from_be_bytes([bytes[0], bytes[1]])
        })
    };
    let read_u32 = |offset: usize| -> Result<u32, String> {
        let bytes = data
            .get(offset..offset + 4)
            .ok_or_else(|| "truncated ELF header".to_string())?;
        Ok(if little_endian {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        } else {
            u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        })
    };
    let read_u64 = |offset: usize| -> Result<u64, String> {
        let bytes = data
            .get(offset..offset + 8)
            .ok_or_else(|| "truncated ELF header".to_string())?;
        Ok(if little_endian {
            u64::from_le_bytes(bytes.try_into().unwrap())
        } else {
            u64::from_be_bytes(bytes.try_into().unwrap())
        })
    };

    // ELF header layout differs between classes after e_ident.
    let (section_offset, section_entry_size, section_count_field, shstrndx_field) = if is_64 {
        (
            read_u64(0x28)? as usize,
            read_u16(0x3a)? as usize,
            read_u16(0x3c)? as usize,
            read_u16(0x3e)? as usize,
        )
    } else {
        (
            read_u32(0x20)? as usize,
            read_u16(0x2e)? as usize,
            read_u16(0x30)? as usize,
            read_u16(0x32)? as usize,
        )
    };
    if section_offset == 0 || section_entry_size == 0 {
        return Ok(Vec::new());
    }

    // Section header fields we need: sh_name, sh_offset, sh_size, sh_link.
    let section = |index: usize| -> Result<(u32, usize, usize, u32), String> {
        let base = section_offset
            .checked_add(
                index
                    .checked_mul(section_entry_size)
                    .ok_or("ELF overflow")?,
            )
            .ok_or("ELF overflow")?;
        if base + section_entry_size > data.len() {
            return Err("truncated ELF section headers".to_string());
        }
        let name = read_u32(base)?;
        let (offset, size, link) = if is_64 {
            (
                read_u64(base + 0x18)? as usize,
                read_u64(base + 0x20)? as usize,
                read_u32(base + 0x28)?,
            )
        } else {
            (
                read_u32(base + 0x10)? as usize,
                read_u32(base + 0x14)? as usize,
                read_u32(base + 0x18)?,
            )
        };
        Ok((name, offset, size, link))
    };

    let (_, _, first_size, first_link) = section(0)?;
    let section_count = if section_count_field == 0 {
        first_size
    } else {
        section_count_field
    };
    let shstrndx = if shstrndx_field == 0xffff {
        first_link as usize
    } else {
        shstrndx_field
    };
    if section_count == 0 || shstrndx >= section_count {
        return Ok(Vec::new());
    }
    let (_, strings_offset, strings_size, _) = section(shstrndx)?;
    let strings = data
        .get(strings_offset..strings_offset.saturating_add(strings_size))
        .ok_or_else(|| "truncated ELF section name table".to_string())?;
    let section_name = |name_offset: u32| -> &str {
        let start = name_offset as usize;
        if start >= strings.len() {
            return "";
        }
        let end = strings[start..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| start + position)
            .unwrap_or(strings.len());
        std::str::from_utf8(&strings[start..end]).unwrap_or("")
    };

    let mut sections = Vec::new();
    for index in 0..section_count {
        let (name_offset, offset, size, _) = section(index)?;
        if !is_gresource_section(section_name(name_offset)) || size == 0 {
            continue;
        }
        let payload = data
            .get(offset..offset.checked_add(size).ok_or("ELF overflow")?)
            .ok_or_else(|| "truncated GResource section".to_string())?;
        sections.push(payload.to_vec());
    }
    Ok(sections)
}

/// Magic every compiled GResource blob starts with.
const GRESOURCE_MAGIC: &[u8] = b"GVariant\0";

/// Upper bound on magic-scan candidates tried per binary. The magic can
/// also appear in unrelated strings; each candidate is validated by
/// actually loading it as a resource and enumerating the palettes path,
/// so false positives only cost a failed parse.
const MAX_BLOB_CANDIDATES: usize = 32;

/// Largest slice handed to `gio::Resource::from_data` for one scanned
/// candidate. A palette collection is far below this; the cap keeps a
/// pathological binary from making us copy unbounded data.
const MAX_BLOB_BYTES: usize = 64 * 1024 * 1024;

/// Offsets of GResource magic occurrences in `data`, capped. This is the
/// fallback for binaries whose section headers were stripped: the blob
/// is still in the file, just no longer named by a section.
pub fn gresource_blob_offsets(data: &[u8]) -> Vec<usize> {
    let mut offsets = Vec::new();
    if data.len() < GRESOURCE_MAGIC.len() {
        return offsets;
    }
    let mut start = 0;
    while offsets.len() < MAX_BLOB_CANDIDATES {
        let Some(position) = data[start..]
            .windows(GRESOURCE_MAGIC.len())
            .position(|window| window == GRESOURCE_MAGIC)
        else {
            break;
        };
        offsets.push(start + position);
        start += position + GRESOURCE_MAGIC.len();
    }
    offsets
}

/// Parse every palette in one GResource blob. Invalid palette files are
/// counted in the returned notes and skipped, never fatal.
pub fn palettes_from_gresource(blob: &[u8]) -> Result<(Vec<Palette>, Vec<String>), String> {
    let bytes = glib::Bytes::from_owned(blob.to_vec());
    let resource = gio::Resource::from_data(&bytes)
        .map_err(|error| format!("cannot load embedded GResource: {error}"))?;
    let children = resource
        .enumerate_children(PALETTE_RESOURCE_PREFIX, gio::ResourceLookupFlags::NONE)
        .map_err(|error| format!("no palettes in embedded GResource: {error}"))?;
    let mut palettes = Vec::new();
    let mut notes = Vec::new();
    for child in children {
        let name = child.as_str();
        let Some(id) = name.strip_suffix(".palette").filter(|id| !id.is_empty()) else {
            continue;
        };
        let path = format!("{PALETTE_RESOURCE_PREFIX}/{name}");
        let data = match resource.lookup_data(&path, gio::ResourceLookupFlags::NONE) {
            Ok(data) => data,
            Err(error) => {
                notes.push(format!("{name}: {error}"));
                continue;
            }
        };
        let text = match std::str::from_utf8(&data) {
            Ok(text) => text,
            Err(_) => {
                notes.push(format!("{name}: not valid UTF-8"));
                continue;
            }
        };
        match parse_palette(id, text) {
            Ok(mut palette) => {
                palette.origin = PaletteOrigin::InstalledPtyxis;
                palette.source_path = None;
                palettes.push(palette);
            }
            Err(error) => notes.push(format!("{name}: {error}")),
        }
    }
    palettes.sort_by(|left, right| left.id.cmp(&right.id));
    Ok((palettes, notes))
}

/// Candidate locations for an installed Ptyxis binary, in priority order:
/// explicit override, `PATH`, system prefixes, then Flatpak (user and
/// system, both the current and the legacy app ID).
pub fn candidate_paths(
    override_path: Option<&Path>,
    path_env: Option<&str>,
    home: &Path,
    data_home: &Path,
) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        if !candidates.contains(&path) {
            candidates.push(path);
        }
    };
    if let Some(path) = override_path {
        push(path.to_path_buf());
    }
    if let Some(path_env) = path_env {
        for directory in std::env::split_paths(path_env) {
            if !directory.as_os_str().is_empty() {
                push(directory.join("ptyxis"));
            }
        }
    }
    push(PathBuf::from("/usr/bin/ptyxis"));
    push(PathBuf::from("/usr/local/bin/ptyxis"));
    for app_id in ["org.gnome.Ptyxis", "app.devsuite.Ptyxis"] {
        push(
            data_home
                .join("flatpak/app")
                .join(app_id)
                .join("current/active/files/bin/ptyxis"),
        );
        push(
            home.join(".local/share/flatpak/app")
                .join(app_id)
                .join("current/active/files/bin/ptyxis"),
        );
        push(
            PathBuf::from("/var/lib/flatpak/app")
                .join(app_id)
                .join("current/active/files/bin/ptyxis"),
        );
    }
    candidates
}

fn is_own_binary(path: &Path) -> bool {
    if path
        .file_name()
        .map(|name| name == "ptyxis-rust")
        .unwrap_or(false)
    {
        return true;
    }
    if let (Ok(candidate), Ok(current)) = (
        std::fs::canonicalize(path),
        std::env::current_exe().and_then(std::fs::canonicalize),
    ) {
        return candidate == current;
    }
    false
}

/// Read palettes from one binary. Errors are returned as notes so callers
/// can degrade quietly and report the reason in the UI/CLI.
pub fn palettes_from_binary(path: &Path) -> Result<(Vec<Palette>, Vec<String>), String> {
    let data =
        std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    // Section headers first (exact blob boundaries); a non-ELF or
    // truncated header table is not fatal because the magic scan below
    // can still find the blob.
    let sections = elf_gresource_sections(&data).unwrap_or_default();
    let mut palettes = Vec::new();
    let mut notes = Vec::new();
    let mut last_error = None;
    for section in &sections {
        match palettes_from_gresource(section) {
            Ok((mut found, mut section_notes)) => {
                palettes.append(&mut found);
                notes.append(&mut section_notes);
            }
            Err(error) => last_error = Some(error),
        }
    }
    if palettes.is_empty() {
        // Fallback: section headers stripped or section named
        // unexpectedly. Scan for the GResource magic and validate each
        // candidate by loading it and enumerating the palettes path.
        // `gio::Resource::from_data` tolerates trailing bytes after the
        // blob (verified against glib-compile-resources output), so the
        // slice runs to end-of-file, capped.
        for offset in gresource_blob_offsets(&data) {
            let end = data.len().min(offset + MAX_BLOB_BYTES);
            match palettes_from_gresource(&data[offset..end]) {
                Ok((mut found, mut blob_notes)) if !found.is_empty() => {
                    palettes.append(&mut found);
                    notes.append(&mut blob_notes);
                }
                Ok(_) => {}
                Err(error) => last_error = Some(error),
            }
        }
    }
    if palettes.is_empty() {
        return Err(last_error.unwrap_or_else(|| {
            format!(
                "{} has no .gresource section and no embedded GResource \
                 blob with palettes (not an installed Ptyxis binary?)",
                path.display()
            )
        }));
    }
    // The same blob can be found via its section and via the scan, and
    // several sections may repeat an id; keep the first of each.
    palettes.sort_by(|left, right| left.id.cmp(&right.id));
    palettes.dedup_by(|left, right| left.id == right.id);
    Ok((palettes, notes))
}

/// Discover palettes from the first installed Ptyxis binary that yields
/// any. Missing or unreadable installs degrade to an empty result with
/// explanatory notes; this never panics and never writes to disk.
pub fn discover_installed_palettes() -> InstalledPalettes {
    let override_path = std::env::var_os(INSTALLED_PTYXIS_ENV).map(PathBuf::from);
    let path_env = std::env::var("PATH").ok();
    let candidates = candidate_paths(
        override_path.as_deref(),
        path_env.as_deref(),
        &glib::home_dir(),
        &glib::user_data_dir(),
    );
    discover_from_candidates(&candidates)
}

pub fn discover_from_candidates(candidates: &[PathBuf]) -> InstalledPalettes {
    let mut result = InstalledPalettes::default();
    let mut seen: Vec<PathBuf> = Vec::new();
    for candidate in candidates {
        if !candidate.is_file() || is_own_binary(candidate) {
            continue;
        }
        let canonical = std::fs::canonicalize(candidate).unwrap_or_else(|_| candidate.clone());
        if seen.contains(&canonical) {
            continue;
        }
        seen.push(canonical);
        match palettes_from_binary(candidate) {
            Ok((palettes, notes)) => {
                result.notes.extend(notes);
                result.palettes = palettes;
                result.source = Some(candidate.clone());
                return result;
            }
            Err(note) => result.notes.push(note),
        }
    }
    if result.notes.is_empty() {
        result.notes.push(
            "no installed Ptyxis binary was found (checked PATH, /usr/bin, \
             /usr/local/bin and Flatpak locations)"
                .to_string(),
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic ELF64 little-endian image with one section per
    /// `(name, payload)` pair, plus a section-name string table.
    fn synthetic_elf64_sections(sections: &[(&str, &[u8])]) -> Vec<u8> {
        let mut strings = vec![0u8];
        let mut name_offsets = Vec::new();
        for (name, _) in sections {
            name_offsets.push(strings.len() as u32);
            strings.extend_from_slice(name.as_bytes());
            strings.push(0);
        }
        let shstrtab_name_offset = strings.len() as u32;
        strings.extend_from_slice(b".shstrtab\0");

        let header_size = 64usize;
        let mut payload_offsets = Vec::new();
        let mut cursor = header_size;
        for (_, payload) in sections {
            payload_offsets.push(cursor);
            cursor += payload.len();
        }
        let strings_offset = cursor;
        let sections_offset = strings_offset + strings.len();
        let section_size = 64usize;
        let section_count = sections.len() + 2;
        let mut data = vec![0u8; sections_offset + section_size * section_count];
        data[0..4].copy_from_slice(b"\x7fELF");
        data[4] = 2; // ELFCLASS64
        data[5] = 1; // little endian
        data[6] = 1; // version
        data[0x28..0x30].copy_from_slice(&(sections_offset as u64).to_le_bytes());
        data[0x34..0x36].copy_from_slice(&(header_size as u16).to_le_bytes());
        data[0x3a..0x3c].copy_from_slice(&(section_size as u16).to_le_bytes());
        data[0x3c..0x3e].copy_from_slice(&(section_count as u16).to_le_bytes());
        data[0x3e..0x40].copy_from_slice(&((section_count - 1) as u16).to_le_bytes());
        for (index, (_, payload)) in sections.iter().enumerate() {
            let offset = payload_offsets[index];
            data[offset..offset + payload.len()].copy_from_slice(payload);
        }
        data[strings_offset..strings_offset + strings.len()].copy_from_slice(&strings);
        let mut write_section = |index: usize, name: u32, offset: usize, size: usize| {
            let base = sections_offset + index * section_size;
            data[base..base + 4].copy_from_slice(&name.to_le_bytes());
            data[base + 0x18..base + 0x20].copy_from_slice(&(offset as u64).to_le_bytes());
            data[base + 0x20..base + 0x28].copy_from_slice(&(size as u64).to_le_bytes());
        };
        for (index, (_, payload)) in sections.iter().enumerate() {
            write_section(
                index + 1,
                name_offsets[index],
                payload_offsets[index],
                payload.len(),
            );
        }
        write_section(
            section_count - 1,
            shstrtab_name_offset,
            strings_offset,
            strings.len(),
        );
        data
    }

    /// Synthetic ELF with the real upstream section name:
    /// `gnome.compile_resources(c_name: 'ptyxis')` emits
    /// `.gresource.ptyxis`, not `.gresource`.
    fn synthetic_elf64(payload: &[u8]) -> Vec<u8> {
        synthetic_elf64_sections(&[(".gresource.ptyxis", payload)])
    }

    #[test]
    fn extracts_gresource_section_from_synthetic_elf() {
        let payload = b"fake-gresource-payload";
        let elf = synthetic_elf64(payload);
        let sections = elf_gresource_sections(&elf).unwrap();
        assert_eq!(sections, vec![payload.to_vec()]);
    }

    #[test]
    fn section_name_matching_accepts_c_name_suffix_only() {
        assert!(is_gresource_section(".gresource"));
        assert!(is_gresource_section(".gresource.ptyxis"));
        assert!(is_gresource_section(".gresource.anything.else"));
        assert!(!is_gresource_section(".gresourcefoo"));
        assert!(!is_gresource_section(".rodata"));
        assert!(!is_gresource_section("gresource.ptyxis"));
    }

    #[test]
    fn extracts_every_gresource_prefixed_section() {
        let elf = synthetic_elf64_sections(&[
            (".rodata", b"not a resource"),
            (".gresource.ptyxis", b"first"),
            (".gresource.other", b"second"),
            (".gresourcefoo", b"decoy"),
        ]);
        let sections = elf_gresource_sections(&elf).unwrap();
        assert_eq!(sections, vec![b"first".to_vec(), b"second".to_vec()]);
    }

    #[test]
    fn rejects_non_elf_and_truncated_input() {
        assert!(elf_gresource_sections(b"#!/bin/sh\n").is_err());
        assert!(elf_gresource_sections(b"").is_err());
        let mut elf = synthetic_elf64(b"payload");
        elf.truncate(40);
        assert!(elf_gresource_sections(&elf).is_err());
    }

    #[test]
    fn elf_without_gresource_section_yields_empty() {
        let mut elf = synthetic_elf64(b"payload");
        // Rename the section in the string table.
        let position = elf
            .windows(10)
            .position(|window| window == b".gresource")
            .unwrap();
        elf[position + 1] = b'x';
        assert!(elf_gresource_sections(&elf).unwrap().is_empty());
    }

    /// GResource blob compiled with glib-compile-resources from a
    /// self-made test palette (not an upstream palette file):
    /// /org/gnome/Ptyxis/palettes/fake-theme.palette, "Fake Theme".
    const FAKE_GRESOURCE_HEX: &str = concat!(
        "4756617269616e74000000000000000018000000c800000000000028060000000000000000000000020000000500000005000000050000004b50900b02000000c800000004004c00cc000000d0000000c1eec85403000000d000000009004c00dc000000e0000000d4b50200ffffffffe000000001004c00e4000000e800000010c7adc104000000e800000007004c00f0000000f4000000b0b7243000000000f400000006004c00fc0000000001000055141838010000000001000012007600180100007a0200006f72672f0400000070616c65747465732f000000050000002f000000000000005074797869732f0001000000676e6f6d652f00000300000066616b652d7468656d652e70616c6574746500000000000052010000000000005b50616c657474655d0a4e616d653d46616b65205468656d650a5072696d6172793d747275650a466f726567726f756e643d236565656565650a4261636b67726f756e643d233130313431380a437572736f723d236666383830300a436f6c6f72303d233030303030300a436f6c6f72313d236161303030300a436f6c6f72323d233030616130300a436f6c6f72333d236161353530300a436f6c6f72343d233030303061610a436f6c6f72353d236161303061610a436f6c6f72363d233030616161610a436f6c6f72373d236161616161610a436f6c6f72383d233535353535350a436f6c6f72393d236666353535350a436f6c6f7231303d233535666635350a436f6c6f7231313d236666666635350a436f6c6f7231323d233535353566660a436f6c6f7231333d236666353566660a436f6c6f7231343d233535666666660a436f6c6f7231353d236666666666660a0000287575617929"
    );

    fn fake_gresource() -> Vec<u8> {
        (0..FAKE_GRESOURCE_HEX.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&FAKE_GRESOURCE_HEX[index..index + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn enumerates_and_parses_palettes_from_gresource() {
        let (palettes, notes) = palettes_from_gresource(&fake_gresource()).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(palettes.len(), 1);
        let palette = &palettes[0];
        assert_eq!(palette.id, "fake-theme");
        assert_eq!(palette.name, "Fake Theme");
        assert!(palette.primary);
        assert_eq!(palette.origin, PaletteOrigin::InstalledPtyxis);
        assert_eq!(palette.variant(true).background, "#101418");
        assert_eq!(palette.variant(true).cursor(), "#ff8800");
    }

    #[test]
    fn reads_palettes_from_fake_installed_binary() {
        let elf = synthetic_elf64(&fake_gresource());
        let directory =
            std::env::temp_dir().join(format!("ptyxis-rust-installed-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let binary = directory.join("ptyxis");
        std::fs::write(&binary, &elf).unwrap();

        let discovered = discover_from_candidates(std::slice::from_ref(&binary));
        assert_eq!(discovered.palettes.len(), 1);
        assert_eq!(discovered.source.as_deref(), Some(binary.as_path()));

        // Missing candidates degrade quietly with a note.
        let missing = discover_from_candidates(&[directory.join("nope")]);
        assert!(missing.palettes.is_empty());
        assert_eq!(missing.notes.len(), 1);

        let _ = std::fs::remove_dir_all(directory);
    }

    fn write_temp_binary(name: &str, data: &[u8]) -> (PathBuf, PathBuf) {
        let directory = std::env::temp_dir().join(format!(
            "ptyxis-rust-installed-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let binary = directory.join("ptyxis");
        std::fs::write(&binary, data).unwrap();
        (directory, binary)
    }

    #[test]
    fn stripped_section_headers_fall_back_to_magic_scan() {
        // Section headers removed (e_shoff = 0, as after strip): the blob
        // is still in the file and must be found by magic scan. Trailing
        // bytes after the blob are tolerated by Resource::from_data.
        let mut elf = synthetic_elf64(&fake_gresource());
        elf[0x28..0x30].copy_from_slice(&0u64.to_le_bytes());
        elf.extend_from_slice(b"trailing-bytes-after-the-blob");
        assert!(elf_gresource_sections(&elf).unwrap().is_empty());

        let (directory, binary) = write_temp_binary("stripped", &elf);
        let (palettes, _) = palettes_from_binary(&binary).unwrap();
        assert_eq!(palettes.len(), 1);
        assert_eq!(palettes[0].id, "fake-theme");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn bad_magic_candidates_do_not_crash() {
        // Magic followed by garbage, and magic at end of file: both must
        // degrade to an error, never a panic.
        let mut data = b"\x7fELF".to_vec();
        data.extend_from_slice(b"GVariant\0");
        data.extend_from_slice(&[0xff; 256]);
        data.extend_from_slice(b"GVariant\0");
        let (directory, binary) = write_temp_binary("badmagic", &data);
        assert!(palettes_from_binary(&binary).is_err());
        let _ = std::fs::remove_dir_all(directory);

        assert!(gresource_blob_offsets(b"").is_empty());
        assert!(gresource_blob_offsets(b"no magic here").is_empty());
        let many = b"GVariant\0".repeat(100);
        assert_eq!(gresource_blob_offsets(&many).len(), MAX_BLOB_CANDIDATES);
    }

    #[test]
    fn candidate_paths_cover_path_system_and_flatpak() {
        let candidates = candidate_paths(
            None,
            Some("/opt/bin:/usr/bin"),
            Path::new("/home/example"),
            Path::new("/home/example/.local/share"),
        );
        let rendered: Vec<String> = candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        assert!(rendered.contains(&"/opt/bin/ptyxis".to_string()));
        assert!(rendered.contains(&"/usr/local/bin/ptyxis".to_string()));
        assert!(rendered
            .iter()
            .any(|path| path
                .contains("flatpak/app/org.gnome.Ptyxis/current/active/files/bin/ptyxis")));
        assert!(rendered
            .iter()
            .any(|path| path
                .contains("flatpak/app/app.devsuite.Ptyxis/current/active/files/bin/ptyxis")));
        assert!(rendered
            .iter()
            .any(|path| path.starts_with("/var/lib/flatpak/app/")));
        // No duplicates even though PATH already contained /usr/bin.
        let mut unique = rendered.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), rendered.len());
    }
}
