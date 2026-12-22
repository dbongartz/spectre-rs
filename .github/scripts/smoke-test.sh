#!/usr/bin/env bash
# Starts the GUI and checks that it is still running after a few seconds. A build without a usable
# graphics backend compiles fine, but exits as soon as it is started.
#
# Usage: smoke-test.sh <path to spectre-rs-gui>
set -euo pipefail

app=$1
seconds=10

if [[ "$(uname -s)" == Linux ]]; then
  # No display on the runners: use a headless compositor, and Mesa's software renderer.
  XDG_RUNTIME_DIR=$(mktemp -d)
  export XDG_RUNTIME_DIR WAYLAND_DISPLAY=smoke-test
  weston --backend=headless --socket="$WAYLAND_DISPLAY" --idle-time=0 &
  compositor=$!
  trap 'kill "$compositor" 2>/dev/null || true' EXIT
  for _ in {1..50}; do
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
    sleep 0.1
  done
fi

RUST_LOG=warn "$app" &
pid=$!
for ((i = 0; i < seconds; i++)); do
  sleep 1
  if ! kill -0 "$pid" 2>/dev/null; then
    wait "$pid" && status=0 || status=$?
    echo "The app exited after about $((i + 1)) s with status $status" >&2
    exit 1
  fi
done
kill "$pid"
echo "Still running after $seconds s"
