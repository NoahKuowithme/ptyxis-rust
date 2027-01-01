# Performance and memory measurement

Phase 1 includes measurement hooks, not a claim that the Rust rewrite is
already faster or smaller than upstream Ptyxis. GTK4, libadwaita, VTE, font
caches, scrollback, and GPU resources dominate terminal cost.

## Included measurements

`scripts/benchmark.sh` measures the application process only:

- first frame timestamp reported by the app (`PTYXIS_RUST_STARTUP_LOG=1`)
- idle PSS and RSS after a settle period for:
  - 1 pane / 1 tab
  - 2 panes / 1 tab
  - 4 panes / 1 tab
  - 1 pane / 4 tabs
- wall time for a large-output command (`seq 1 2000000`)

The shape hooks are explicit environment variables and are inert in normal
use:

```bash
PTYXIS_RUST_BENCH_PANES=2
PTYXIS_RUST_BENCH_TABS=1
PTYXIS_RUST_EXIT_AFTER_MS=3000
```

## Method for a fair upstream comparison

Use the same machine and desktop session for both binaries and keep these
constant:

- window size and scale factor
- font family and size
- scrollback lines (10,000 by default)
- shell and startup files
- working directory
- light/dark style and palette
- number of tabs and panes
- settle time before reading PSS/RSS

Report at least:

1. cold start to first frame, repeated and summarized with median/min/max
2. idle PSS/RSS for the application process
3. incremental PSS per additional pane and per additional tab
4. large-output throughput and CPU time
5. input latency and resize behavior on the real compositor

Xvfb and VM numbers are smoke/relative data only. They do not establish
real-desktop input latency, GPU behavior, fractional-scaling behavior, or
superiority over upstream.

## Phase 1 implementation choices

- No polling in unfocused panes.
- Window-level shared font size and color application.
- Non-core upstream features are not initialized in Phase 1.
- Session saves are debounced.
- Closing a pane/tab drops its Rust and GTK references; a delayed
  `malloc_trim` returns free heap pages outside input/resize paths.
- Scrollback remains 10,000 lines. Reducing it would be a quality change,
  not an optimization claim.

## Phase 1 VM smoke result (2026-12-30)

Environment: Ubuntu 24.04 VM, Xvfb 1280x800, Cairo renderer, release build,
2-second settle. These are smoke/relative numbers only; they are not a
comparison with upstream and do not predict real-desktop behavior.

| Shape | First frame | Idle PSS | Idle RSS |
|---|---:|---:|---:|
| 1 pane / 1 tab | 534 ms | 95,904 KiB | 119,920 KiB |
| 2 panes / 1 tab | 720 ms | 96,569 KiB | 120,624 KiB |
| 4 panes / 1 tab | 589 ms | 100,319 KiB | 125,652 KiB |
| 1 pane / 4 tabs | 713 ms | 96,316 KiB | 120,356 KiB |

Derived from that single run: the second pane added 665 KiB PSS; four panes
versus one added 4,415 KiB PSS; four tabs versus one added 412 KiB PSS.
`seq 1 2000000` completed with a 4,595 ms wall time including application
startup. Repeat on the target laptop, in the real compositor session and
against upstream under identical conditions, before drawing conclusions.

## Phase 2 VM smoke result (2026-12-30)

Same Xvfb method, with isolated XDG config/data/cache directories and a
warm-up run so the first shape does not pay one-time schema/icon/font cache
creation. Two runs; first-frame times varied widely under VM load, while idle
PSS was stable:

| Shape | First frame (2 runs) | Idle PSS (2 runs) |
|---|---:|---:|
| 1 pane / 1 tab | 488-1,175 ms | 92,671-94,398 KiB |
| 2 panes / 1 tab | 468-1,517 ms | 93,525-93,880 KiB |

Phase 1 single-run VM numbers were 534 ms / 95,904 KiB (1 pane) and
720 ms / 96,569 KiB (2 panes). The Phase 2 PSS range is not higher, but the
shell, home directory, and cache isolation differ, so this does not establish
a memory improvement. Palette discovery remains lazy (selector open only),
Preferences is created on demand and released on close, and no idle polling
was added. Repeat on the target laptop against upstream before drawing
conclusions.

## 0.2.14 idle optimization (2027-01-01)

Changes, all behavior-preserving:

- Scarf poll: /proc reads go into stack buffers with a borrowing
  parser (no String/formatted-path allocation per poll), the
  idle-shell result is cached keyed by pid+starttime+comm so the
  common idle poll is one stat read instead of stat+status, and the
  500ms timer runs at low priority.
- Dressing CSS reloads only when the generated CSS changes;
  focus/tab switches with the same focused profile no longer make
  GTK re-parse CSS and invalidate window styles.
- Window/tab titles are pushed to GTK only when title or cwd
  changed.
- Preferences edits coalesce into one apply on idle; accelerator
  installation skips unchanged bindings.

VM smoke (Xvfb 1280x800, isolated XDG, 1 pane, window focused via
xdotool, 10s idle window after 3s settle; same method both builds):

| Build | Idle CPU | Idle PSS |
|---|---:|---:|
| 0.2.13 | 20 ms / 10 s | 102,539 KiB |
| 0.2.14 | 10-30 ms / 10 s (2 runs) | 101,951-102,018 KiB |

Idle CPU is at clock-tick resolution noise in this VM, so this does
not establish a measured idle-CPU improvement; it establishes no
regression. The wins are per-poll syscall/allocation counts and
avoided CSS/title invalidation on interaction paths, which need a
real desktop session to quantify. Functional check: cargo test
58/58, qa-matrix 38 PASS / 0 FAIL / 2 UNVERIFIED (KDE compositor
transparency/blur, cross-app clipboard).
