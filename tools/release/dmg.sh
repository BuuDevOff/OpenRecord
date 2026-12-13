#!/usr/bin/env bash
# Makes the macOS disk image: Open Record.app and a link to Applications,
# so the app is installed by dragging it there (release workflow,
# ADR-0035). Checks the image by mounting it and verifying the app's
# signature. Needs macOS (hdiutil, codesign).
#
# Usage: dmg.sh <Open Record.app> <output .dmg>
set -euo pipefail

app=$1
out=$2

root=$(mktemp -d)
mount=$(mktemp -d)
trap 'hdiutil detach "$mount" -quiet 2>/dev/null || true; rm -rf "$root"' EXIT

ditto "$app" "$root/Open Record.app"
ln -s /Applications "$root/Applications"
# hdiutil sometimes fails with "Resource busy" on hosted runners: retry.
for attempt in 1 2 3 4 5; do
  if hdiutil create -volname "Open Record" -srcfolder "$root" -fs HFS+ -format UDZO -ov "$out"; then
    break
  fi
  if [ "$attempt" -eq 5 ]; then
    echo "hdiutil create failed $attempt times" >&2
    exit 1
  fi
  echo "hdiutil create failed (attempt $attempt), retrying in 10s..."
  sleep 10
done

hdiutil attach "$out" -nobrowse -readonly -mountpoint "$mount" -quiet
ls -l "$mount"
codesign --verify --deep --strict --verbose=2 "$mount/Open Record.app"
hdiutil detach "$mount" -quiet
ls -l "$out"
