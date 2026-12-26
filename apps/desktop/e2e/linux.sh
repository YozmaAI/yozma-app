#!/bin/bash
# Puts up a desktop with no screen and runs linux.py in it: an X server that draws into memory but takes
# its keyboard from the kernel, a window manager, a sound server with a microphone, and a message bus.
#
#     linux.sh <the app> <folder for pictures and logs>
set -euo pipefail
app=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")
here=$(dirname "$(realpath "$0")")

sudo modprobe uinput || { sudo apt-get install -y -q "linux-modules-extra-$(uname -r)" && sudo modprobe uinput; }
sudo chmod 666 /dev/uinput

cat > "$out/xorg.conf" <<'CONF'
Section "Device"
  Identifier "none"
  Driver "dummy"
  VideoRam 64000
EndSection
Section "Monitor"
  Identifier "none"
  HorizSync 5-1000
  VertRefresh 5-200
  Modeline "1280x800" 83.50 1280 1352 1480 1680 800 803 809 831
EndSection
Section "Screen"
  Identifier "none"
  Device "none"
  Monitor "none"
  DefaultDepth 24
  SubSection "Display"
    Depth 24
    Modes "1280x800"
  EndSubSection
EndSection
CONF
export DISPLAY=:9
sudo Xorg "$DISPLAY" -config "$out/xorg.conf" -noreset -novtswitch -sharevts -ac -logfile "$out/xorg.log" > "$out/xorg.out" 2>&1 &
for _ in $(seq 50); do xdpyinfo > /dev/null 2>&1 && break; sleep 0.2; done
xdpyinfo > /dev/null || { tail -40 "$out/xorg.log" "$out/xorg.out"; exit 1; }
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11 LIBGL_ALWAYS_SOFTWARE=1
[ -n "${XDG_RUNTIME_DIR:-}" ] && [ -d "$XDG_RUNTIME_DIR" ] || { export XDG_RUNTIME_DIR="$out/run"; mkdir -p -m 700 "$XDG_RUNTIME_DIR"; }

dbus-run-session -- bash -euo pipefail -c '
  openbox > /dev/null 2>&1 &
  [ -z "${WITH_BLENDING:-}" ] || picom --backend xrender > /dev/null 2>&1 &
  xsetroot -solid "#6d7f8c"
  pulseaudio --start --exit-idle-time=-1
  pactl load-module module-null-sink sink_name=tone > /dev/null
  pactl load-module module-remap-source master=tone.monitor source_name=mic source_properties=device.description=Sinov-mikrofoni > /dev/null
  pactl set-default-source mic
  ffmpeg -loglevel error -y -f lavfi -i "sine=frequency=220:duration=600" -af "volume=0.3" "$0/tone.wav"
  paplay --device=tone "$0/tone.wav" &
  sleep 1
  bad=0
  timeout 200 python3 "$2/linux.py" "$1" "$0" || bad=1
  mkdir -p "$0/wayland"
  AS_ON_WAYLAND=1 timeout 100 python3 "$2/linux.py" "$1" "$0/wayland" || bad=1
  exit $bad
' "$out" "$app" "$here"
