#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Ptyxis Rust contributors
set -euo pipefail

# Build a Debian package (.deb) for Ptyxis Rust from a clean staging tree.
#
# Usage: scripts/build-deb.sh [OUTPUT_DIR]
#   OUTPUT_DIR defaults to ./dist in the project root.
#
# The package installs side by side with the original Ptyxis: distinct
# binary name (ptyxis-rust), application ID (dev.ptyxis.Rust) and settings
# schema, so no Conflicts/Replaces are declared.
#
# The GSettings schema is compiled at build time and embedded in the
# binary (see build.rs), so the package deliberately does NOT install a
# system schema under /usr/share/glib-2.0/schemas and needs no
# glib-compile-schemas trigger or maintainer script.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUTPUT_DIR="${1:-$ROOT/dist}"
APP_ID="dev.ptyxis.Rust"
PACKAGE="ptyxis-rust"

# rustup installs cargo outside the default PATH on some systems.
if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
if [[ -z "$VERSION" ]]; then
  echo "build-deb: could not read version from Cargo.toml" >&2
  exit 1
fi
ARCH="$(dpkg --print-architecture)"

echo "build-deb: building release binary (version $VERSION, arch $ARCH)"
(cd "$ROOT" && cargo build --release -j 2)
BIN="$ROOT/target/release/ptyxis-rust"
if [[ ! -x "$BIN" ]]; then
  echo "build-deb: release binary not found: $BIN" >&2
  exit 1
fi

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
PKG="$STAGE/pkg"

install -d -m 0755 \
  "$PKG/DEBIAN" \
  "$PKG/usr/bin" \
  "$PKG/usr/share/applications" \
  "$PKG/usr/share/dbus-1/services" \
  "$PKG/usr/share/icons/hicolor/scalable/apps" \
  "$PKG/usr/share/metainfo" \
  "$PKG/usr/share/doc/$PACKAGE"

# Release profile already strips symbols (Cargo.toml [profile.release]).
install -m 0755 "$BIN" "$PKG/usr/bin/ptyxis-rust"
install -m 0644 "$ROOT/data/$APP_ID.desktop" \
  "$PKG/usr/share/applications/$APP_ID.desktop"
install -m 0644 "$ROOT/data/$APP_ID.service" \
  "$PKG/usr/share/dbus-1/services/$APP_ID.service"
install -m 0644 "$ROOT/data/$APP_ID.svg" \
  "$PKG/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
install -m 0644 "$ROOT/data/$APP_ID.metainfo.xml" \
  "$PKG/usr/share/metainfo/$APP_ID.metainfo.xml"
install -m 0644 "$ROOT/packaging/debian/copyright" \
  "$PKG/usr/share/doc/$PACKAGE/copyright"
install -m 0644 "$ROOT/README.md" "$PKG/usr/share/doc/$PACKAGE/README.md"
install -m 0644 "$ROOT/README.zh-TW.md" \
  "$PKG/usr/share/doc/$PACKAGE/README.zh-TW.md"
gzip -9 -n -c "$ROOT/packaging/debian/changelog" \
  > "$PKG/usr/share/doc/$PACKAGE/changelog.gz"
chmod 0644 "$PKG/usr/share/doc/$PACKAGE/changelog.gz"

# Derive Depends from the binary's actual shared-library requirements.
# dpkg-shlibdeps needs a debian/control in the working directory.
SHLIB_DIR="$STAGE/shlibdeps"
mkdir -p "$SHLIB_DIR/debian"
cat > "$SHLIB_DIR/debian/control" <<EOF
Source: $PACKAGE
Package: $PACKAGE
Architecture: $ARCH
EOF
DEPENDS="$(cd "$SHLIB_DIR" && dpkg-shlibdeps -O -e "$PKG/usr/bin/ptyxis-rust" \
  | sed -n 's/^shlibs:Depends=//p')"
if [[ -z "$DEPENDS" ]]; then
  echo "build-deb: dpkg-shlibdeps produced no Depends" >&2
  exit 1
fi
# Raise floors to the API levels the code is compiled against
# (Cargo.toml features: gtk4 v4_14, libadwaita v1_5, vte4 v0_76).
# dpkg-shlibdeps alone only sees the oldest symbol versions used.
DEPENDS="$(printf '%s' "$DEPENDS" | sed -E \
  -e 's/libgtk-4-1 \(>= [^)]*\)/libgtk-4-1 (>= 4.14)/' \
  -e 's/libadwaita-1-0 \(>= [^)]*\)/libadwaita-1-0 (>= 1.5)/' \
  -e 's/libvte-2\.91-gtk4-0 \(>= [^)]*\)/libvte-2.91-gtk4-0 (>= 0.76)/')"
echo "build-deb: Depends: $DEPENDS"

INSTALLED_SIZE="$(du -sk "$PKG/usr" | cut -f1)"

cat > "$PKG/DEBIAN/control" <<EOF
Package: $PACKAGE
Version: $VERSION
Architecture: $ARCH
Section: x11
Priority: optional
Maintainer: Ptyxis Rust contributors <ptyxis-rust@localhost>
Installed-Size: $INSTALLED_SIZE
Depends: $DEPENDS
Description: Unofficial Rust rewrite of the Ptyxis terminal, with split panes
 Ptyxis Rust is an independent, unofficial Rust rewrite of the
 application logic of Ptyxis, the GNOME terminal developed by Christian
 Hergert and its contributors. It keeps the same native stack as
 upstream (GTK4, libadwaita and VTE) and adds recursive split panes:
 every tab can hold multiple terminals, each with its own shell.
 .
 Features include tabs, profiles with per-pane assignment, terminal
 color palettes with a searchable selector and import, a preferences
 window, session layout restore, and read-only import of profiles from
 an installed Ptyxis.
 .
 It installs side by side with the original Ptyxis (own binary name,
 application ID and settings) and is not affiliated with, endorsed by,
 or released by the Ptyxis project, its author, or GNOME. It is not yet
 a complete replacement for upstream Ptyxis.
EOF
chmod 0644 "$PKG/DEBIAN/control"

# Normalize permissions: directories 755, regular files 644 except binary.
find "$PKG" -type d -exec chmod 0755 {} +
find "$PKG" -type f -exec chmod 0644 {} +
chmod 0755 "$PKG/usr/bin/ptyxis-rust"

# Optional validators, only when available on the build machine.
if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$PKG/usr/share/applications/$APP_ID.desktop"
fi
if command -v appstreamcli >/dev/null 2>&1; then
  appstreamcli validate --no-net "$PKG/usr/share/metainfo/$APP_ID.metainfo.xml"
fi

mkdir -p "$OUTPUT_DIR"
DEB="$OUTPUT_DIR/${PACKAGE}_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$PKG" "$DEB" >/dev/null

echo "build-deb: wrote $DEB"
sha256sum "$DEB"
