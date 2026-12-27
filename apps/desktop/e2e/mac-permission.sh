#!/bin/bash
# A person lets one version of Yozma type. Does the next version still may? With one certificate it must;
# without one macOS takes it for another program. Only for a machine nobody uses: it writes the
# permission straight into the system's list, which only a test machine allows.
set -euo pipefail
[ -n "${CI:-}" ] || { echo "This writes to the system's permissions. It is for a test machine."; exit 1; }
probe=${1:?the built permission_probe}
work=$(mktemp -d)
list="/Library/Application Support/com.apple.TCC/TCC.db"
bundle=app.yozma.probe

make() { # a version, signed with
  local app="$work/$1/Probe.app"
  mkdir -p "$app/Contents/MacOS"
  cp "$probe" "$app/Contents/MacOS/Probe"
  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$bundle</string><key>CFBundleExecutable</key><string>Probe</string>
<key>CFBundleVersion</key><string>$1</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>
PLIST
  codesign --force --sign "$2" --timestamp=none "$app" 2> /dev/null
}
allow() { # the version in this folder, as the switch in System Settings does
  # Of an app with no certificate it is told as a remark: "# designated => cdhash ...".
  codesign -d -r- "$work/$1/Probe.app" 2> /dev/null | sed -n 's/^#* *designated => //p' | csreq -r- -b "$work/requirement"
  sudo sqlite3 "$list" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, csreq, flags) \
    VALUES ('kTCCServiceAccessibility', '$bundle', 0, 2, 3, 1, X'$(xxd -p "$work/requirement" | tr -d '\n')', 0)"
  sudo pkill -x tccd || true
  sleep 1
}
may() { # through `open`, so that macOS asks about the app itself and not about this shell
  rm -f "$work/answer"
  open -n -W --stdout "$work/answer" "$work/$1/Probe.app"
  cat "$work/answer"
}
is() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected $2, got $3"; exit 1; fi; }

make plain1 -
make plain2 -
allow plain1
is "the version that was allowed may type" All "$(may plain1)"
is "without a certificate the next one may not" No "$(may plain2)"

make signed1 "$CERTIFICATE"
make signed2 "$CERTIFICATE"
allow signed1
is "signed, the version that was allowed may type" All "$(may signed1)"
is "and so may the next one" All "$(may signed2)"
sudo sqlite3 "$list" "DELETE FROM access WHERE client = '$bundle'"
