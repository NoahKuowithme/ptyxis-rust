// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let schema = manifest.join("data/dev.ptyxis.Rust.gschema.xml");
    println!("cargo:rerun-if-changed={}", schema.display());

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let source_dir = out.join("schema-src");
    let target_dir = out.join("schema");
    std::fs::create_dir_all(&source_dir).expect("create schema source directory");
    std::fs::create_dir_all(&target_dir).expect("create schema target directory");
    std::fs::copy(&schema, source_dir.join("dev.ptyxis.Rust.gschema.xml"))
        .expect("copy GSettings schema");

    let status = Command::new("glib-compile-schemas")
        .arg("--strict")
        .arg("--targetdir")
        .arg(&target_dir)
        .arg(&source_dir)
        .status()
        .expect(
            "glib-compile-schemas is required to build the embedded GSettings schema; \
             install libglib2.0-dev-bin (Debian/Ubuntu) or glib2-devel",
        );
    assert!(status.success(), "glib-compile-schemas failed");
}
