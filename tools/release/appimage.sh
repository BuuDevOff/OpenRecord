#!/usr/bin/env bash
# Makes the Linux AppImage, one file that runs Open Record (release
# workflow, ADR-0035), from the folder stage.sh wrote. Checks it by
# extracting it and listing the libraries the program needs from the
# system. Needs Linux x86_64 and curl.
#
# appimagetool and the AppImage runtime are pinned to a release and its
# SHA-256. The runtime becomes part of the AppImage: it is MIT licensed and
# links musl, libfuse (LGPL-2.1), squashfuse, zstd and zlib statically. Its
# license file goes into the AppImage as APPIMAGE-RUNTIME-LICENSE.
#
# Usage: appimage.sh <staged folder> <output .AppImage>
set -euo pipefail

stage=$1
out=$(realpath -m "$2")

TOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
TOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
RUNTIME_LICENSE_URL=https://raw.githubusercontent.com/AppImage/type2-runtime/20251108/LICENSE
RUNTIME_LICENSE_SHA256=aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() {
  local url=$1 sha=$2 file=$3
  curl --fail --location --silent --show-error --retry 3 --output "$file" "$url"
  echo "$sha  $file" | sha256sum --check --strict -
}
fetch "$TOOL_URL" "$TOOL_SHA256" "$work/appimagetool"
fetch "$RUNTIME_URL" "$RUNTIME_SHA256" "$work/runtime"
fetch "$RUNTIME_LICENSE_URL" "$RUNTIME_LICENSE_SHA256" "$work/runtime-license"
chmod 755 "$work/appimagetool"

app="$work/OpenRecord.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/doc/openrecord"
cp "$stage/openrecord" "$app/usr/bin/openrecord"
# The command runs the plugins that are scripts, and is looked for beside
# the program (ADR-0454).
cp "$stage/or" "$app/usr/bin/or"
chmod 755 "$app/usr/bin/openrecord" "$app/usr/bin/or"
cp "$stage/fr.buudevoff.openrecord.desktop" "$stage/openrecord.png" "$app/"
ln -s openrecord.png "$app/.DirIcon"
ln -s usr/bin/openrecord "$app/AppRun"
for doc in LICENSE NOTICE README.md CHANGELOG.md THIRD-PARTY-NOTICES.html; do
  cp "$stage/$doc" "$app/usr/share/doc/openrecord/"
done
cp "$work/runtime-license" "$app/usr/share/doc/openrecord/APPIMAGE-RUNTIME-LICENSE"

# The runners have no FUSE: appimagetool, itself an AppImage, runs
# extracted.
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$work/appimagetool" --no-appstream \
  --runtime-file "$work/runtime" "$app" "$out"
chmod 755 "$out"

check=$(mktemp -d)
(cd "$check" && "$out" --appimage-extract >/dev/null)
ls -lR "$check/squashfs-root" | head -40
echo "Libraries the program takes from the system:"
ldd "$check/squashfs-root/usr/bin/openrecord"
"$check/squashfs-root/usr/bin/or" --version
rm -rf "$check"
ls -l "$out"
