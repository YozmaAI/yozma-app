#!/bin/bash
# Signs the finished Mac app with Yozma's own certificate, always the same one: macOS keeps what a person
# allowed (typing, the microphone) for the certificate, so an update does not ask for it again. It is not
# Apple's, so the first opening still goes through "Open Anyway".
#
#     MAC_CERT_P12 (base64) MAC_CERT_PASSWORD   sign.sh <folder with one .dmg and Yozma.app.tar.gz, at any depth>
#
# MAC_CERT_SHA1, when it is given, is the only certificate that will do: with another one, or with none, every
# person on a Mac would lose what they allowed. Without it and without a certificate everything stays as it
# was built. Runs only where the keys may be: see release.yml.
set -euo pipefail
folder=$(cd "${1:?the folder with the built files}" && pwd)
if [ -z "${MAC_CERT_P12:-}" ]; then
  [ -z "${MAC_CERT_SHA1:-}" ] || { echo "MAC_CERT_P12 is missing in the release-signing environment."; exit 1; }
  echo "::warning::No certificate for the Mac app: every update will ask for the permissions again."
  exit 0
fi

image=$(find "$folder" -name '*.dmg')
archive=$(find "$folder" -name 'Yozma.app.tar.gz')
[ -f "$image" ] && [ -f "$archive" ] || { ls -R "$folder"; echo "one disk image and one archive are needed"; exit 1; }

# By its real path: the temporary folder is behind a link, and the keychain is looked for by its name.
work=$(cd "$(mktemp -d)" && pwd -P)
chain="$work/sign.keychain-db"
before=$(security list-keychains -d user | tr -d ' "')
finish() {
  hdiutil detach "$work/image" -quiet 2> /dev/null || true
  # shellcheck disable=SC2086
  security list-keychains -d user -s $before
  security delete-keychain "$chain" 2> /dev/null || true
  rm -rf "$work"
}
trap finish EXIT

printf %s "$MAC_CERT_P12" | base64 -d > "$work/certificate.p12"
pass=$(uuidgen)
security create-keychain -p "$pass" "$chain"
security set-keychain-settings "$chain"
security unlock-keychain -p "$pass" "$chain"
security import "$work/certificate.p12" -k "$chain" -P "$MAC_CERT_PASSWORD" -T /usr/bin/codesign > /dev/null
rm "$work/certificate.p12"
security set-key-partition-list -S apple-tool:,apple: -s -k "$pass" "$chain" > /dev/null
# shellcheck disable=SC2086
security list-keychains -d user -s "$chain" $before
identity=$(security find-identity -p codesigning "$chain" | awk '/^ *1\)/ { print $2; exit }')
[ -n "$identity" ] || { echo "the certificate cannot sign programs"; exit 1; }
[ "${MAC_CERT_SHA1:-$identity}" = "$identity" ] || { echo "The certificate is $identity, not Yozma's own."; exit 1; }

tar -xzf "$archive" -C "$work"
app="$work/Yozma.app"
codesign --force --sign "$identity" --keychain "$chain" --timestamp=none --preserve-metadata=identifier,entitlements,flags,runtime "$app"
codesign --verify --strict "$app"
codesign -d -r- "$app" 2> /dev/null | tee "$work/requirement"
grep -q 'certificate ' "$work/requirement" || { echo "macOS would still take each version for another program"; exit 1; }
codesign -d --entitlements - --xml "$app" 2> /dev/null | grep -q com.apple.security.device.audio-input || { echo "the microphone's entitlement is gone"; exit 1; }

(cd "$work" && COPYFILE_DISABLE=1 tar -czf "$archive" Yozma.app)

# The disk image keeps its looks: only the app inside is replaced.
hdiutil convert "$image" -quiet -format UDRW -o "$work/writable.dmg"
size=$(hdiutil resize -limits "$work/writable.dmg" | awk 'END { print $2 }')
hdiutil resize -quiet -sectors "$((size + 40960))" "$work/writable.dmg"
hdiutil attach "$work/writable.dmg" -quiet -nobrowse -noautoopen -mountpoint "$work/image"
rm -rf "$work/image/Yozma.app"
ditto "$app" "$work/image/Yozma.app"
codesign --verify --strict "$work/image/Yozma.app"
hdiutil detach "$work/image" -quiet
rm "$image"
hdiutil convert "$work/writable.dmg" -quiet -format UDZO -imagekey zlib-level=9 -o "$image"
hdiutil verify -quiet "$image"
echo "Signed with $identity: $(basename "$image"), $(basename "$archive")"
