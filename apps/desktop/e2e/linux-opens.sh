#!/bin/bash
# Opens a finished build, a package's program or an AppImage, and waits for its first page.
#
#     linux-opens.sh <the program> <picture to leave>
set -euo pipefail
program=$(realpath "$1")
picture=$2
home=$(mktemp -d)
export HOME="$home" XDG_RUNTIME_DIR="$home" XDG_SESSION_TYPE=x11 LIBGL_ALWAYS_SOFTWARE=1
unset WAYLAND_DISPLAY
xvfb-run -a -s "-screen 0 1280x800x24" dbus-run-session -- bash -euo pipefail -c '
  openbox > /dev/null 2>&1 &
  "$0" > "$HOME/out.log" 2>&1 &
  app=$!
  for _ in $(seq 60); do
    window=$(xdotool search --name "^Yozma$" 2> /dev/null | tail -1 || true)
    [ -z "$window" ] || break
    kill -0 "$app" 2> /dev/null || { cat "$HOME/out.log"; echo "it closed by itself"; exit 1; }
    sleep 0.5
  done
  [ -n "$window" ] || { cat "$HOME/out.log"; echo "no window came up"; exit 1; }
  sleep 8
  import -window root "$1"
  # An empty page is one colour all over: count how many there are where the page is.
  colours=$(convert "$1" -crop 700x400+290+200 -format "%k" info:)
  echo "the window is there, $colours colours on its page"
  kill "$app"
  [ "$colours" -gt 40 ] || { cat "$HOME/out.log"; echo "its page is empty"; exit 1; }
' "$program" "$picture"
