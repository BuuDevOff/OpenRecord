#!/usr/bin/env bash
# Puts one platform's files together in a folder (release workflow,
# ADR-0035). Every platform gets the documents: LICENSE, NOTICE,
# README.md, CHANGELOG.md and THIRD-PARTY-NOTICES.html.
#
#   windows-x64   openrecord.exe, or.exe (the command, apps/cli, ADR-0448), the virtual camera component
#                 (openrecord_virtual_camera_source.dll, built next to the
#                 program by `cargo run -p xtask -- camera-source`; the app
#                 installs it from there, ADR-0033) and the documents (the
#                 icon is embedded by apps/desktop/build.rs)
#   linux-x64     openrecord, or, openrecord.png, fr.buudevoff.openrecord.desktop and the
#                 documents
#   macos-arm64   Open Record.app with the documents in Contents/Resources,
#                 ad-hoc signed (needs macOS: codesign, plutil); `or` is
#                 beside the program, in Contents/MacOS
#
# `or` is taken from next to the built program.
#
# Usage: stage.sh <platform> <built program> <version> <notices.html> <output folder>
set -euo pipefail

platform=$1
program=$2
version=$3
notices=$4
out=$5

root=$(cd "$(dirname "$0")/../.." && pwd)
assets="$root/apps/desktop/assets"
docs=("$root/LICENSE" "$root/NOTICE" "$root/README.md" "$root/CHANGELOG.md" "$notices")
case "$platform" in windows-*) command=or.exe ;; *) command=or ;; esac
command="$(dirname "$program")/$command"
if [ ! -f "$command" ]; then
  echo "missing $command: run cargo build --release -p openrecord-cli" >&2
  exit 1
fi
mkdir -p "$out"

case "$platform" in
  windows-x64)
    camera="$(dirname "$program")/openrecord_virtual_camera_source.dll"
    if [ ! -f "$camera" ]; then
      echo "missing $camera: run cargo run -p xtask -- camera-source --next-to $program" >&2
      exit 1
    fi
    cp "$program" "$out/openrecord.exe"
    cp "$command" "$out/or.exe"
    cp "$camera" "$out/"
    cp "${docs[@]}" "$out/"
    ;;
  linux-x64)
    cp "$program" "$out/openrecord"
    cp "$command" "$out/or"
    chmod 755 "$out/openrecord" "$out/or"
    cp "$assets/openrecord.png" "$root/tools/release/fr.buudevoff.openrecord.desktop" "$out/"
    cp "${docs[@]}" "$out/"
    ;;
  macos-arm64)
    app="$out/Open Record.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$program" "$app/Contents/MacOS/openrecord"
    cp "$command" "$app/Contents/MacOS/or"
    chmod 755 "$app/Contents/MacOS/openrecord" "$app/Contents/MacOS/or"
    cp "$assets/openrecord.icns" "$app/Contents/Resources/openrecord.icns"
    cp "${docs[@]}" "$app/Contents/Resources/"
    python3 "$root/tools/release/release.py" plist --version "$version" > "$app/Contents/Info.plist"
    plutil -lint "$app/Contents/Info.plist"
    # No certificate: an ad-hoc signature seals the bundle so that macOS
    # accepts it once the quarantine flag is removed. It is not a
    # Developer ID signature and the app is not notarized.
    codesign --force --deep --sign - "$app"
    codesign --verify --deep --strict --verbose=2 "$app"
    ;;
  *)
    echo "unknown platform: $platform" >&2
    exit 1
    ;;
esac

ls -lR "$out"
