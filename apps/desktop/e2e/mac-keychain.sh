#!/bin/bash
# Two builds of Yozma and one keychain. To macOS each build is another program, so the second would ask
# for the person's password before it reads what the first one kept. Only for a machine nobody uses.
set -euo pipefail
[ -n "${CI:-}" ] || { echo "This writes to the keychain. It is for a test machine."; exit 1; }

probe=${1:?the built keychain_probe}
seen=${2:?a folder for pictures}
work=$(mktemp -d)
mkdir -p "$seen"
folder="$HOME/Library/Application Support/Yozma"
left="$folder/for-the-next-version"
half="$folder/being-kept-anew"

for build in old new; do
  cp "$probe" "$work/$build"
  codesign --force --sign - --identifier "app.yozma.probe.$build" "$work/$build"
done

is() { # what, expected, got
  if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected '$2', got '$3'"; exit 1; fi
}
there() { [ -e "$1" ] && echo there || echo gone; }
old() { "$work/old" "$@"; }
new() { "$work/new" "$@"; }

# A keychain of our own: its password is known, for the window below.
before=$(security default-keychain | tr -d ' "')
chain="$work/test.keychain-db"
security create-keychain -p yozma "$chain"
security set-keychain-settings "$chain"
security unlock-keychain -p yozma "$chain"
security list-keychains -d user -s "$chain" "$before"
security default-keychain -s "$chain"
trap 'security default-keychain -s "$before"; security delete-keychain "$chain"' EXIT

old write key birinchi
is "a build reads its own" birinchi "$(old read key)"
is "another build would have to ask" refused "$(new read key)"
is "and the refused key is still there" birinchi "$(old read key)"
is "one that is not there is not a refusal" absent "$(new read nothing)"

old hand-over key > /dev/null
is "only this person can read what is handed over" 600 "$(stat -f %Lp "$left")"
is "the next version reads it without asking" birinchi "$(new read key)"
is "nothing is left behind" gone "$(there "$left")"
is "and it is its own from then on" birinchi "$(new read key)"
new write key ikkinchi
is "which it can change" ikkinchi "$(new read key)"
old delete key
is "signing out works on another build's too" absent "$(new read key)"
new write key ikkinchi

new hand-over-then-write key uchinchi > /dev/null
is "a sign-in renewed in the last moment comes along" uchinchi "$(old read key)"
old hand-over-then-back key > /dev/null
is "an update that failed leaves nothing" gone "$(there "$left")"

old delete key
printf 'key\tyarim\n' > "$half"
is "a crash half way loses nothing" yarim "$(old read key)"
is "and is put right once" gone "$(there "$half")"

# The window itself, as the person sees it: the password and Return, which is "Allow", good for one read.
export ASK=1
new read-often key > "$work/answer" &
asked=$!
sleep 6
screencapture -x "$seen/asked.png" || true
osascript -e 'tell application "System Events" to keystroke "yozma"' -e 'delay 1' -e 'tell application "System Events" to key code 36' || echo "the window could not be typed into"
for _ in $(seq 1 20); do kill -0 $asked 2> /dev/null || break; sleep 1; done
screencapture -x "$seen/after.png" || true
if kill -0 $asked 2> /dev/null; then kill $asked; echo "FAIL still asking after one answer"; exit 1; fi
is "one answer is enough for five reads" "yarim yarim yarim yarim yarim" "$(tr '\n' ' ' < "$work/answer" | sed 's/ $//')"
unset ASK
is "and for the next start" yarim "$(new read key)"
is "with nothing left behind" gone "$(there "$half")"
new delete key
