#!/bin/bash
# try-mac.sh <program> <folder>: opens the app, clicks, keeps pictures and files.
set -u
bin=$1; out=$2; mkdir -p "$out"
cat > /tmp/click.swift <<'S'
import CoreGraphics
import Foundation
let a = CommandLine.arguments
let p = CGPoint(x: Double(a[1])!, y: Double(a[2])!)
for (kind, wait) in [(CGEventType.mouseMoved, 200_000), (.leftMouseDown, 80_000), (.leftMouseUp, 0)] {
    CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: p, mouseButton: .left)!.post(tap: .cghidEventTap)
    usleep(UInt32(wait))
}
usleep(100_000)
S
swiftc -O /tmp/click.swift -o /tmp/click || exit 1
# Nothing of a trial reaches the real server: no reports, no statistics.
echo "127.0.0.1 api.openrecord.studio" | sudo tee -a /etc/hosts >/dev/null
sudo dscacheutil -flushcache; sudo killall -HUP mDNSResponder
if curl -s -m 5 -o /dev/null https://api.openrecord.studio/; then echo "the server can still be reached"; exit 1; fi
system_profiler SPDisplaysDataType > "$out/displays.txt"
case " ${KEYS:-} " in *" type:"*) # A stream is tried: a server on this Mac receives it.
  command -v ffmpeg >/dev/null || HOMEBREW_NO_AUTO_UPDATE=1 brew install -q ffmpeg >/dev/null 2>&1
  ffmpeg -loglevel info -listen 1 -i rtmp://127.0.0.1:1935/live/test -c copy -y "$out/received.mkv" >"$out/listen.log" 2>&1 & ;;
esac
shot() { screencapture -x "$out/$1.png" || true; }
RUST_LOG=info,openrecord=debug "$bin" >"$out/app.log" 2>&1 &
app=$!
python3 - <<'P'
import math, struct, wave
w = wave.open("/tmp/tone.wav", "wb"); w.setparams((2, 2, 48000, 0, "NONE", ""))
w.writeframes(b"".join(struct.pack("<hh", *[int(9000 * math.sin(math.tau * 440 * i / 48000))] * 2) for i in range(48000 * 120)))
P
(afplay /tmp/tone.wav || echo "no sound could be played") >"$out/tone.log" 2>&1 &
sleep "${WAIT:-15}"; shot 1-start
n=2
for key in ${KEYS:-}; do
  case $key in
    sleep*) sleep "${key#sleep}" ;;
    click*) IFS=, read -r x y <<<"${key#click}"; /tmp/click "$x" "$y" ;;
    displayoff) pmset displaysleepnow ;;
    displayon) caffeinate -u -t 3 ;;
    lock) osascript -e 'tell application "System Events" to keystroke "q" using {control down, command down}' ;;
    type:*) osascript -e "tell application \"System Events\" to keystroke \"${key#type:}\"" ;;
    return) osascript -e 'tell application "System Events" to key code 36' ;;
  esac
  sleep 1; shot "$n-$(printf %s "$key" | tr -c "a-zA-Z0-9," _ | cut -c1-24)"; n=$((n+1))
done
kill -0 $app 2>/dev/null && echo "still running" || echo "the app ended"
kill $app; sleep 4
find "$HOME/Movies" "$HOME/Library/Application Support" "$HOME/Videos" \( -name '*.mp4' -o -name '*.mkv' -o -name '*.webm' \) 2>/dev/null | while read -r f; do echo "$f"; ls -l "$f"; cp "$f" "$out/"; done
sed 's/\x1b\[[0-9;]*m//g' "$out/app.log" | tail -n 60
