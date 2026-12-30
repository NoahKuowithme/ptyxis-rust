#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Ptyxis Rust contributors
set -euo pipefail

# Smoke/relative benchmark for Ptyxis Rust.
#
# This intentionally measures the application process only (not shell
# children). Run it on the target desktop session for meaningful numbers;
# Xvfb and VM results are useful for regressions and shape comparisons, not
# for claiming superiority over upstream Ptyxis.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${1:-$ROOT/target/release/ptyxis-rust}"
SETTLE_SECONDS="${PTYXIS_RUST_BENCH_SETTLE:-2}"
WORKDIR="$(mktemp -d)"
XVFB_PID=""

cleanup() {
  if [[ -n "$XVFB_PID" ]]; then
    kill "$XVFB_PID" 2>/dev/null || true
  fi
  rm -rf "$WORKDIR"
}
trap cleanup EXIT

if [[ ! -x "$BIN" ]]; then
  echo "benchmark: binary not found or not executable: $BIN" >&2
  echo "Build it first: cargo build --release" >&2
  exit 1
fi

if [[ -z "${DISPLAY:-}" ]]; then
  if ! command -v Xvfb >/dev/null 2>&1; then
    echo "benchmark: DISPLAY is unset and Xvfb is not installed" >&2
    exit 1
  fi
  Xvfb :99 -screen 0 1280x800x24 >"$WORKDIR/xvfb.log" 2>&1 &
  XVFB_PID=$!
  export DISPLAY=:99
  sleep 0.5
fi

# Isolate settings/session/palettes so benchmark shapes start from defaults
# and never touch the developer's real profile.
export XDG_CONFIG_HOME="$WORKDIR/config"
export XDG_DATA_HOME="$WORKDIR/data"
export XDG_CACHE_HOME="$WORKDIR/cache"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
export PTYXIS_RUST_STANDALONE=1
export PTYXIS_RUST_STARTUP_LOG=1
export GDK_BACKEND="${GDK_BACKEND:-x11}"

read_kb() {
  local pid="$1" key="$2" file="$3"
  awk -v key="$key" '$1 == key { print $2; found=1; exit } END { if (!found) print "n/a" }' \
    "/proc/$pid/$file" 2>/dev/null || echo "n/a"
}

find_app_pid() {
  local wrapper_pid="$1"
  local pid exe
  for _ in $(seq 1 50); do
    for pid in $(pgrep -P "$wrapper_pid" 2>/dev/null || true); do
      exe="$(readlink "/proc/$pid/exe" 2>/dev/null || true)"
      if [[ "$exe" == "$(readlink -f "$BIN")" ]]; then
        echo "$pid"
        return 0
      fi
      # dbus-run-session may exec through a shell; check grandchildren too.
      for child in $(pgrep -P "$pid" 2>/dev/null || true); do
        exe="$(readlink "/proc/$child/exe" 2>/dev/null || true)"
        if [[ "$exe" == "$(readlink -f "$BIN")" ]]; then
          echo "$child"
          return 0
        fi
      done
    done
    sleep 0.1
  done
  return 1
}

run_shape() {
  local label="$1" panes="$2" tabs="$3"
  local log="$WORKDIR/$label.log"
  local start_ns end_ns wrapper_pid app_pid first_frame pss rss

  start_ns="$(date +%s%N)"
  PTYXIS_RUST_BENCH_PANES="$panes" \
  PTYXIS_RUST_BENCH_TABS="$tabs" \
    dbus-run-session -- "$BIN" --no-restore >"$log" 2>&1 &
  wrapper_pid=$!

  app_pid="$(find_app_pid "$wrapper_pid")" || {
    echo "$label: failed to find application process" >&2
    cat "$log" >&2
    kill "$wrapper_pid" 2>/dev/null || true
    return 1
  }

  for _ in $(seq 1 100); do
    grep -q 'first-frame-ms=' "$log" 2>/dev/null && break
    sleep 0.05
  done
  end_ns="$(date +%s%N)"
  first_frame="$(sed -n 's/.*first-frame-ms=//p' "$log" | head -n 1)"
  [[ -n "$first_frame" ]] || first_frame="n/a"

  sleep "$SETTLE_SECONDS"
  pss="$(read_kb "$app_pid" "Pss:" smaps_rollup)"
  rss="$(read_kb "$app_pid" "VmRSS:" status)"

  printf '%-18s panes=%s tabs=%s first-frame-ms=%s wall-to-log-ms=%s idle-PSS-KiB=%s idle-RSS-KiB=%s\n' \
    "$label" "$panes" "$tabs" "$first_frame" \
    "$(( (end_ns - start_ns) / 1000000 ))" "$pss" "$rss"

  kill "$app_pid" 2>/dev/null || true
  kill "$wrapper_pid" 2>/dev/null || true
  wait "$wrapper_pid" 2>/dev/null || true
  sleep 0.3
}

run_output() {
  local log="$WORKDIR/output.log"
  local start_ns end_ns wrapper_pid
  start_ns="$(date +%s%N)"
  dbus-run-session -- "$BIN" --no-restore -- \
    /bin/sh -c 'seq 1 2000000' >"$log" 2>&1 &
  wrapper_pid=$!
  wait "$wrapper_pid" 2>/dev/null || true
  end_ns="$(date +%s%N)"
  printf '%-18s command="seq 1 2000000" wall-ms=%s\n' \
    "large-output" "$(( (end_ns - start_ns) / 1000000 ))"
}

# Warm up schema/icon/font caches in the isolated benchmark profile so the
# first measured shape does not pay one-time cache creation costs.
PTYXIS_RUST_EXIT_AFTER_MS=800 dbus-run-session -- "$BIN" --no-restore >/dev/null 2>&1 || true
sleep 0.5

echo "Ptyxis Rust benchmark (application process only)"
echo "binary=$BIN display=$DISPLAY settle=${SETTLE_SECONDS}s"
run_shape "1-pane-1-tab" 1 1
run_shape "2-panes-1-tab" 2 1
run_shape "4-panes-1-tab" 4 1
run_shape "1-pane-4-tabs" 1 4
run_output
echo "Note: compare with upstream Ptyxis under the same session, font, scrollback, window size, and shell before drawing conclusions."
