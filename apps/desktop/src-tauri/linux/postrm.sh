#!/bin/sh
# What Yozma put in place with the person's password (crates/yozma-win/src/linux/devices.rs) goes with it.
set -e
if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
  rm -f /etc/udev/rules.d/70-yozma.rules /etc/modules-load.d/yozma.conf
  if command -v udevadm > /dev/null 2>&1; then
    udevadm control --reload || true
    udevadm trigger --action=change --subsystem-match=input || true
  fi
fi
