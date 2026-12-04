#!/bin/bash
# Runs the controller window in a virtual X server only, never on the live desktop: env -i, a private XDG_RUNTIME_DIR, no inherited
# DISPLAY or WAYLAND_DISPLAY, a private PipeWire with a null sink (nothing audible), openbox as the window manager (scripts/virtual/openbox-rc.xml, no window frames). Two live sources
# run beside it: the drum machine's `route_link send` and `click_source` (25 ms held), and the window connects, mixes, records and
# exports them.
# Usage: scripts/virtual/run-desk.sh OUT_DIR   (CARGO_TARGET_DIR must hold `cargo build --manifest-path desktop/Cargo.toml`, the controller's
#   release examples and the drum machine's: cargo build --release -p controller-core --examples, and in the drum machine
#   cargo build --release -p drummachine-live --example route_link; PROFILE=release picks a release window)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$(realpath -m "${1:?usage: run-desk.sh OUT_DIR}")
rm -rf "$out"; mkdir -p "$out"
bin=${CARGO_TARGET_DIR:?set CARGO_TARGET_DIR}/${PROFILE:-debug}/controller
ex=$CARGO_TARGET_DIR/release/examples
[ -x "$bin" ] && [ -x "$ex/route_link" ] && [ -x "$ex/click_source" ] || { echo "build the window and the release examples first" >&2; exit 2; }
pw=$("$here/private-pipewire.sh")
cleanup() { kill "$(cat "$pw/pid")" "$(cat "$pw/wp.pid")" 2>/dev/null || true; rm -rf "$pw"; }
trap cleanup EXIT
mkdir -p "$pw/home"
env -i PATH=/usr/bin:/bin HOME="$pw/home" XDG_RUNTIME_DIR="$pw" PIPEWIRE_RUNTIME_DIR="$pw" PIPEWIRE_REMOTE=pipewire-dm LANG=C.UTF-8 DESK_COORDS="${DESK_COORDS:-}" \
  xvfb-run -a -s "-screen 0 1280x900x24 -nolisten tcp" dbus-run-session -- "$here/drive-desk.sh" "$out" "$bin" "$ex"
