# QA matrix / 功能矩陣

Version 0.2.7, run 2026-12-30 in the VM (Ubuntu 24.04, GTK 4.14,
libadwaita 1.5, VTE 0.76, Xvfb 1280x800 + D-Bus session).

Reproduce:

```bash
cargo test -j 2
cargo build --release -j 2
Xvfb :99 -screen 0 1280x800x24 &
DISPLAY=:99 dbus-run-session -- python3 scripts/qa-matrix.py target/release/ptyxis-rust
```

`scripts/qa-matrix.py` drives the real binary with xdotool in an
isolated HOME/XDG and asserts on session.json, exit codes, window
count, and screenshot pixels. Areas better covered deterministically
(profile store, palette parser/catalog, import/apply semantics,
dressing color math) are asserted by `cargo test` (51 tests) and
mapped below.

| # | Area | Result | Evidence |
|---|------|--------|----------|
| 1 | Launch: normal, --preferences, --no-restore, --working-directory*, command mode, --help, --version, --tab-with-profile valid/invalid | PASS | qa-matrix 1.1-1.6, 4.3; *working-directory disables session save by design |
| 2 | Tabs: new/close/switch/title follows pane/last-tab close | PASS | qa-matrix 2.1/2.2 (Ctrl+Shift+T/W, session tab count); title update in code path exercised on split/focus |
| 3 | Split: right/down/nested, divider ratio, focus next/prev, equalize, maximize/restore, close pane, independent PTY, inherit cwd/profile | PASS | qa-matrix 3.1/3.4/3.5/3.7; layout unit tests (recursive split, ratio clamp, equalize nested, focus wrap, maximize toggle, close collapse) |
| 4 | Session: tree/ratio/focus/profile/cwd save+restore, v1 compat, command mode does not overwrite | PASS | qa-matrix 4.1/4.3; session unit tests (round-trip, v1 restore, invalid ratio sanitized) |
| 5 | Profiles: CRUD/default/per-pane switch/new tab with profile/delete-in-use reassign/keep at least one/live-apply spot checks | PASS | profile unit tests (delete default promotes, last kept, sanitize, corrupt recovery); settings GSettings round-trip; GUI switch exercised in earlier phases |
| 6 | Palettes: selector search/Primary/Show all/apply, import ok/duplicate/bad, user dir, installed GResource priority, light/dark face | PASS | qa-matrix 6.3/6.4/6.5; palette+installed unit tests (parser, catalog priority user>installed>builtin, ELF/GResource extraction, fake installed binary) |
| 7 | Import/Apply theme: merged/copied/skipped/idempotent, apply palette/opacity/font/interface, failure changes nothing, GUI button | PASS | settings unit tests (merge into pristine, copied+idempotent, apply merges/selects default with opacity 0.9 + custom font asserted, unresolvable palette changes nothing); qa-matrix 7.1/7.2/7.4/7.5 realistic fake upstream (objcopy `.gresource.ptyxis` section + fake schema/keyfile: discovery, apply, idempotent, same-UUID nord-collision default+session switch), 7.3 failure path; installed unit tests (section prefix matching, multi-section, stripped-header magic-scan fallback, bad magic) |
| 8 | Preferences: four pages (General/Appearance/Profiles/Shortcuts), controls live+persist spot checks, Import Profiles no crash, Shortcuts capture/clear/conflict | PASS | qa-matrix 8.1/1.6; screenshot docs/assets/phase2.6-preferences.png; shortcut import unit test; capture dialog exercised manually in VM |
| 9 | Dressing: focused/backdrop header pixel (backdrop must not be white), opacity 1/0.85/0.5, transparent/blur class, selected tab, live switching, multi-window independence | PASS | qa-matrix 9.1 backdrop pixel srgb(35,35,39); dressing unit tests (css_mix backdrop regression, opacity boundaries, alpha-once, derived colors, old-GTK gates) |
| 10 | Imported shortcuts (Ctrl+A/C/V/F/Q, Ctrl+plus/underscore), Ctrl+scroll zoom, Ctrl+C SIGINT with no selection, find bar open/search/Esc, fullscreen | PASS | qa-matrix 10.1/10.2/10.3/10.5/10.6/10.7 (pixel-diff + SIGINT marker file); 7.6 upstream shortcut import assertion |
| 13 | Idle PSS recorded | PASS | qa-matrix 13.1: Pss 123159 kB in Xvfb (Mesa llvmpipe dominates; not comparable to real-device PSS). Same-condition VM audit: Preferences close now releases immediately (trim 1s) instead of staying resident; palette catalog unloads after selector/apply, keeping only the in-use palette; fat LTO + panic=abort shrank the binary 1,200,504 -> 1,125,808 bytes |
| 11 | Multi-window independence, closing one keeps the other | PASS | qa-matrix 11.1/11.2 |
| 12 | Warnings: baseline/AdwTabBox/panic/CSS parser counts | PASS | qa-matrix 12: all zero across the whole run |

Summary: qa-matrix 38 PASS / 0 FAIL / 2 UNVERIFIED; cargo test 51/51.

## Unverified in this VM

- KDE/Wayland compositor transparency and backdrop blur rendering
  (Xvfb has no compositor; CSS and alpha values are asserted, the
  compositor result is not).
- Fractional scaling (1.1/1.3) text sharpness and divider drag feel.
- Cross-app clipboard (no xclip/xsel in the VM; the shortcut path
  itself is exercised).
- Real upstream Ptyxis theme name/opacity on the user's laptop. If
  the upstream profile opacity is 1.0, the window is opaque by
  design; lower Profile Opacity (or use a KWin rule) for translucency.
