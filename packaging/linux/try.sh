#!/bin/sh
# Starts the program on a screen of its own with an empty home, and fails unless it is still running after ten seconds.
set -eu
home=$(mktemp -d)
code=0
HOME="$home" XDG_RUNTIME_DIR="$home" WAYLAND_DISPLAY='' \
    timeout 10 dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" "$@" || code=$?
rm -rf "$home"
[ "$code" -eq 124 ] || { echo "$1 ended early with code $code"; exit 1; }
echo "$1 starts."
