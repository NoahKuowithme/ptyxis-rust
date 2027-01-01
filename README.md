# Ptyxis Rust

> **Unofficial derivative project.** Ptyxis Rust is an independent,
> unofficial Rust rewrite of the application logic of
> [Ptyxis](https://gitlab.gnome.org/chergert/ptyxis), the GNOME terminal
> developed by Christian Hergert and its contributors. This project is not
> affiliated with, endorsed by, or released by the Ptyxis project, its
> author, or GNOME. "Ptyxis" is used here only to identify the upstream
> project this rewrite is based on. Like upstream, this project is licensed
> under GPL-3.0-or-later; see [COPYING](COPYING) and
> [CONTRIBUTING.md](CONTRIBUTING.md) for the attribution and licensing rules
> that apply to contributions. 繁體中文版：[README.zh-TW.md](README.zh-TW.md)。

Ptyxis Rust is a phase-by-phase Rust rewrite of the Ptyxis terminal
application logic. It deliberately keeps the same native stack as upstream:
GTK4, libadwaita, and VTE. The terminal parser/renderer is **not** reimplemented
in Rust, and no custom GTK theme is layered over libadwaita.

The development application ID is `dev.ptyxis.Rust`. The neutral ID avoids
colliding with an installed Ptyxis and does not imply that this is an official
GNOME release.

> Status: Phase 2, version 0.2.6 (profiles, palettes, preferences, one-click apply of the installed Ptyxis theme, window dressing). This is not yet a complete upstream replacement.
> See [docs/PARITY.md](docs/PARITY.md) for the item-by-item status.

Window dressing smoke screenshot (Xvfb, fake palette at opacity 0.85; the
header/tab strip and terminal background share the palette colors):

![Ptyxis Rust window dressing](docs/assets/phase2.3-dressing.png)

## Features

- Native GTK4/libadwaita window and `AdwTabView` tabs
- Recursive split panes in every tab
  - split right and split down
  - draggable dividers
  - close pane, focus next/previous, equalize
  - maximize/restore one pane
  - every pane has an independent VTE widget and PTY
  - new panes and tabs inherit the focused pane's working directory when the
    shell reports it through OSC 7
- Tab and window titles follow the focused pane
- Copy, paste, select all, new tab, new window, close tab/window
- Header, tab-bar, primary-menu, split-menu, and terminal context-menu entries
- 10,000-line scrollback, Monospace 10 by default, zoom controls
- Built-in GNOME terminal palette with light/dark selection following
  libadwaita's `StyleManager`
- Session layout save/restore for tabs, pane tree, split ratios, focused and
  maximized pane, and per-pane working directory
- Benchmark hooks and `scripts/benchmark.sh`
- Profiles with UUIDs, a default profile, create/duplicate/rename/delete
  (at least one profile is always kept; panes using a deleted profile fall
  back to the default), per-pane assignment, inheritance by new tabs/panes,
  header Profiles menu, and per-pane profile UUIDs in the session file
  (Phase 1 session files still restore)
- Per-profile font, palette, opacity, scrollback limit/lines, cursor
  shape/blink, audible/visual bell, bold/bright-bold, scroll on
  output/keystroke, login shell, custom command, initial directory and
  preserve-directory behavior, exit action, cell scales, CJK ambiguous
  width, and erase bindings, applied live without restarting shells
- Compatible `.palette` parser (light/dark faces, cursor/highlight/titlebar
  and other optional colors, metadata), palette selector with search,
  preview swatches, light/dark indication and origin, user palette
  directory, `--import-palette=FILE`, read-only discovery of user palettes
  from an installed Ptyxis, and read-only discovery of the palettes built
  into the installed Ptyxis binary: at runtime the binary's ELF
  `.gresource.ptyxis` section (`.gresource` / `.gresource.*`) is parsed
  and the palettes are loaded in memory (never copied to disk or
  redistributed); if section headers were stripped, the embedded
  GResource blob is found by scanning for its magic and validating it. Palette discovery is lazy: it
  runs when the selector opens, when a profile references a non-built-in
  palette, or when applying the installed theme, not at normal startup.
  Upstream's 244 built-in palettes are not bulk-copied into this project:
  per-file rights evidence is incomplete (see docs/PARITY.md)
- `AdwPreferencesWindow` (Ctrl+comma) with General, Appearance, and
  Profiles pages, created lazily and released on close
- Settings in an own GSettings schema, `dev.ptyxis.Rust`, compiled at build
  time and embedded in the binary so `cargo run` works without installing
  the schema system-wide; it does not collide with an installed Ptyxis
- Read-only import of profiles from an installed Ptyxis
  (`--import-ptyxis-profiles` or Preferences), copying only user-set values.
  Import never overwrites a customized profile: a pristine factory-default
  profile merges the imported values, a customized UUID collision becomes a
  recognizable `(Imported)` copy with a deterministic derived UUID, and
  repeating the import is idempotent. Results report
  imported/merged/copied/skipped counts
- One-click **Apply Installed Ptyxis Theme** (Preferences → Appearance, or
  `--apply-ptyxis-theme`): imports the installed Ptyxis profiles with the
  semantics above, selects the imported default profile as the default
  (switching every current pane in the GUI; the CLI migrates the saved session and a running GUI picks up the external default change live), and applies the supported
  appearance settings: palette, opacity, font, cursor shape/blink, bell,
  scrollback, interface style, scrollbar policy, and text blink. The
  palette must resolve first (built-in, user, or read from the installed
  binary); if the installed Ptyxis or its palette cannot be found, nothing
  changes and the reason is reported
- Window dressing: each window derives its CSS from the focused pane's
  profile palette, opacity, and light/dark face. The window itself is
  painted `alpha(palette background, opacity)` (opaque in fullscreen),
  intermediate containers and the VTE background stay transparent so the
  alpha is applied exactly once, and the header/tab strip use the
  titlebar colors (explicit `Titlebar*`/`SelectedTab*` palette keys, or
  upstream-equivalent shade/mix derivations when absent). Popover,
  banner, visual-bell keyframes, accent (`UseSystemAccent=false` mixes
  Color4 over the background; system accent is never overridden), and
  superuser/remote scarf colors follow the same derivation, and foreground-process tracking denotes sudo/SSH in the headerbar and tab bar like upstream. Opacity
  below 1 adds the `transparent-background` class; with blur enabled the
  window also gets `backdrop-filter: blur(24px)` on GTK 4.24+ (whether
  blur actually happens is up to the compositor). Switching pane, tab,
  profile, palette, interface style, or opacity updates the dressing
  immediately; split panes with different profiles dress the window from
  the focused pane, so a non-focused pane shows the focused pane's
  background. Terminal padding matches upstream (`7px 6px 3px 6px`,
  removable with Disable Padding), header buttons are flat, and the
  Split/Profiles entries stay in the header
- System font: profiles with "use system font" read
  `org.gnome.desktop.interface` `monospace-font-name` (family and size),
  falling back to Monospace 10 when the schema is absent; custom fonts
  use the profile font name. Zoom delta behavior is unchanged, and the
  apply-theme report shows the actual font

## Build on Kubuntu / Ubuntu

Install a current stable Rust toolchain (the GTK bindings require Rust 1.83 or
newer; Ubuntu 24.04's packaged Rust is too old) and the native development
libraries:

```bash
sudo apt update
sudo apt install build-essential pkg-config \
  libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev libglib2.0-dev-bin
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Build and run:

```bash
cargo build --release
./target/release/ptyxis-rust
```

Useful launch forms:

```bash
./target/release/ptyxis-rust --working-directory "$HOME"
./target/release/ptyxis-rust --no-restore
./target/release/ptyxis-rust -- htop
./target/release/ptyxis-rust --standalone
./target/release/ptyxis-rust --present
./target/release/ptyxis-rust --preferences
./target/release/ptyxis-rust --tab-with-profile=UUID
./target/release/ptyxis-rust --import-palette=FILE.palette
./target/release/ptyxis-rust --import-ptyxis-profiles
./target/release/ptyxis-rust --apply-ptyxis-theme
```

Session layout is stored under the XDG config directory as
`dev.ptyxis.Rust/session.json`. `--no-restore` neither loads nor saves it.
Profiles and preferences are stored through GSettings under the
`dev.ptyxis.Rust` schema; user palettes live in the XDG data directory
under `dev.ptyxis.Rust/palettes/`.

## Install the .deb package (Kubuntu / Ubuntu)

A Debian package can be built from this tree:

```bash
scripts/build-deb.sh
sudo apt install ./dist/ptyxis-rust_0.2.13_amd64.deb
```

Remove it with:

```bash
sudo apt remove ptyxis-rust
```

The package installs `/usr/bin/ptyxis-rust`, a desktop entry
(`dev.ptyxis.Rust`, with New Window and Preferences actions), an original
split-pane icon, and AppStream metainfo, so it shows up in KDE
Kickoff/KRunner and Discover. It installs side by side with the original
Ptyxis: distinct binary name, application ID, and settings, so no
conflict is declared. The GSettings schema stays embedded in the binary,
so the package needs no system schema or maintainer scripts. Runtime
dependencies (GTK4, libadwaita, VTE, GLib) are derived with
`dpkg-shlibdeps` at package build time.

## Global shortcut (Meta+Return) and wake-up

The app is single-instance: launching it again presents the existing
window instead of opening a new one. `--present` makes that explicit
and is the intended global-shortcut command (it also starts the app
when it is not running):

```bash
/usr/bin/ptyxis-rust --present
```

On KDE Plasma 6 the reliable binding paths are:

1. The desktop entry declares `X-KDE-Shortcuts=Meta+Return` (the same
   mechanism Konsole uses) and is `DBusActivatable` with an installed
   D-Bus service file, so after installing the .deb, open
   System Settings > Shortcuts and search for "Ptyxis Rust": the
   launch shortcut appears there, can be rebound, and KDE warns about
   conflicts (for example if Meta+Return is already taken by a KWin
   window operation).
2. Or add it manually: System Settings > Shortcuts > Add New >
   Command or Script, command `/usr/bin/ptyxis-rust --present`, then
   assign Meta+Return. This takes effect immediately. Writing
   `kglobalshortcutsrc` with `kwriteconfig6` by hand only takes
   effect after logging out and back in.

Check for existing bindings/conflicts:

```bash
grep -rn 'Meta+Return' ~/.config/kglobalshortcutsrc
grep -i return ~/.config/kglobalshortcutsrc
```

In addition, on startup the app registers its own KGlobalAccel
component/action ("present", default Meta+Return) with the live KDE
daemon. That talks to the running compositor directly, so once the
app is running Meta+Return presents the window even if the `_launch`
service binding in `kglobalshortcutsrc` is stale and KWin never
loaded it (hand-edited config entries and `reloadConfig` are known
to miss this). It never steals a key another action already owns in
the daemon, respects an existing binding or a deliberate unbind in
System Settings, and can be disabled with
`PTYXIS_RUST_NO_GLOBAL_SHORTCUT=1`. It cannot cold-start the app by
itself; keep the `_launch` binding (path 1 or 2 above) for that.
Registration outcome is written to `launch.log` (see below).

Fallback wake-up for an already-running instance over D-Bus
(`org.gtk.Actions`):

```bash
gdbus call --session --dest dev.ptyxis.Rust \
  --object-path /dev/ptyxis/Rust \
  --method org.gtk.Actions.Activate present '[]' '{}'
```

### Diagnosing "the shortcut does nothing"

Every launch appends timestamped stage lines (args, renderer,
session type, activation token, registry window count, KWin
fallback result, panics) to
`~/.local/state/dev.ptyxis.Rust/launch.log` (mirrored to stderr,
rotated past 256 KiB). If pressing the shortcut adds no line, the
shortcut never fired (binding/conflict problem, see above). If a
line appears but no window, the log shows where startup stopped.
Foreground checks:

```bash
ptyxis-rust                 # stderr visible in the terminal
GSK_RENDERER=gl ptyxis-rust # renderer comparison (default: cairo)
ptyxis-rust --no-restore    # session-restore comparison
ldd /usr/bin/ptyxis-rust    # library resolution
tail -n 50 ~/.local/state/dev.ptyxis.Rust/launch.log
```

## Keyboard shortcuts

Shortcuts use the upstream Ptyxis keys and defaults and are fully
customizable in Preferences → Shortcuts (click a row, press the new key,
Esc cancels, Backspace clears; conflicts clear the other binding).
`--apply-ptyxis-theme` and `--import-ptyxis-profiles` also import the
shortcuts you customized in the installed Ptyxis, so bindings such as
Ctrl+C copy / Ctrl+V paste / Ctrl+F search come over as-is. Copy follows
upstream semantics: with a selection the shortcut copies, without one the
key reaches the shell (Ctrl+C still interrupts). Ctrl+scroll zooms the
current tab when "Ctrl-scroll Zoom" is enabled (upstream default), zoom
levels are upstream's -14..+14 (scale 1.2^(level/2)) per tab, and new
tabs inherit the active tab's zoom. Search (Ctrl+Shift+F by default)
opens a find bar with next/previous, Match Case, Whole Words, and Regex.
Split-pane shortcuts are new and use Ctrl+Shift combinations.

| Action | Shortcut |
|---|---|
| New tab | Ctrl+Shift+T |
| New window | Ctrl+Shift+N |
| Close tab | Ctrl+Shift+W |
| Close window | Ctrl+Shift+Q |
| Copy | Ctrl+Shift+C |
| Paste | Ctrl+Shift+V |
| Select all | Ctrl+Shift+A |
| Split right | Ctrl+Shift+D |
| Split down | Ctrl+Shift+E |
| Close pane | Ctrl+Shift+X |
| Focus next pane | Ctrl+Alt+Tab |
| Focus previous pane | Ctrl+Alt+Shift+Tab |
| Equalize panes | Ctrl+Shift+0 |
| Maximize/restore pane | Ctrl+Shift+Enter |
| Zoom in/out/reset | Ctrl+Plus / Ctrl+Minus / Ctrl+0, Ctrl+scroll |
| Search | Ctrl+Shift+F |
| Fullscreen | F11 |
| Preferences | Ctrl+comma |

AdwTabView's built-in tab navigation shortcuts also remain available.

## Performance and memory

Rust alone does not make a GTK/VTE terminal faster: GTK, libadwaita, VTE,
fonts, scrollback, and GPU resources dominate. Phase 1 therefore avoids
polling in unfocused panes, shares window-level font/color state, defers
non-core features, releases pane/tab references on close, and schedules a
delayed `malloc_trim` after closes. The full palette catalog (hundreds
of palettes read from the installed Ptyxis binary) is unloaded after the
selector/Preferences closes, keeping only the palette in use; the
Preferences widget tree is freed on close. Release builds use fat LTO
and panic=abort to shrink resident text/unwind pages. Scrollback remains at the upstream
10,000-line default rather than being reduced to make memory numbers look
better.

Run the smoke/relative benchmark under Xvfb:

```bash
cargo build --release
scripts/benchmark.sh
```

It reports the app's first-frame timestamp, idle PSS/RSS for several tab/pane
shapes, and a large-output run. Xvfb/VM numbers are only smoke and relative
measurements; final performance claims require same-condition measurements
against upstream Ptyxis on the target laptop and desktop session.

## Tests

```bash
cargo test
cargo build --release
```

The pane-tree, session-layout, profile-store, palette-parser, and GSettings persistence models have unit tests. GUI smoke testing can
be done with:

```bash
PTYXIS_RUST_STANDALONE=1 \
PTYXIS_RUST_BENCH_PANES=2 \
PTYXIS_RUST_EXIT_AFTER_MS=3000 \
xvfb-run -a ./target/release/ptyxis-rust --no-restore
```

## Known issues fixed in 0.2.1 / still unverified

- Fixed a crash when clicking "Import Profiles from Installed Ptyxis" in
  Preferences (`RefCell already mutably borrowed`): the import result is now
  taken and the settings borrow dropped before any callback runs. The same
  borrow-across-callback pattern was removed from profile duplicate/delete,
  tab/pane apply paths, paned-position updates, and window/tab teardown.
- Fixed profile import silently skipping the upstream default profile when
  its UUID collided with the factory default (see import semantics above).
- Preferences pages are now built once; only the dynamic Appearance palette
  group and Profiles groups refresh, coalesced on idle, instead of rebuilding
  all three pages on every profile operation. Check marks use text labels
  instead of `GtkImage`, and the tab bar no longer expands tabs (matching
  upstream), which addresses the `AdwTabBox` negative-min-width warning.
- Still unverified on the target laptop (Kubuntu, GTK 4.24 / libadwaita
  1.10): whether the repeated `GtkImage` baseline warnings are gone. They do
  not reproduce on the VM's GTK 4.14 / libadwaita 1.5 (0 warnings before and
  after the same operation sequence), and similar warnings are reported
  against other GTK/libadwaita apps, so they may be upstream/icon-theme
  behavior; the rebuild amplification is removed either way.
- MESA Xe "experimental platform" and at-spi accessibility-bus messages come
  from the environment, not from this app.

## Upstream and license

This project is a derivative rewrite effort based on the design and behavior
of [Ptyxis](https://gitlab.gnome.org/chergert/ptyxis), audited at upstream
commit `fb36d7d`. Palettes from an installed Ptyxis are only read in memory from the user's own installed binary at runtime; they are not copied into this repository or its packages. The built-in GNOME palette values follow upstream's
`src/palettes/gnome.palette`.

Licensed under GPL-3.0-or-later. See [COPYING](COPYING). The rules for
copying upstream material, application IDs, and publishing this repository
are recorded in [CONTRIBUTING.md](CONTRIBUTING.md).

QA matrix: [docs/QA.md](docs/QA.md) (`scripts/qa-matrix.py`, rerunnable under Xvfb).
