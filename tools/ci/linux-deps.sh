#!/usr/bin/env bash
# Install what the ci workflow needs on a Linux runner:
#
#   bash tools/ci/linux-deps.sh [more packages]
#
# GPUI's Linux back-end links against fontconfig, Wayland, XCB and
# xkbcommon, and the software AV1 encoder's assembly needs nasm (ADR-0396).
# Mirrors zed-industries/gpui .github/actions/linux-deps, minus
# the runtime Vulkan driver: the workflow builds and tests, it does not
# open windows. release.yml installs the same list.
set -euo pipefail

for attempt in 1 2 3; do
  if sudo apt-get update; then
    break
  fi
  if [ "$attempt" -eq 3 ]; then
    echo "apt-get update failed after $attempt attempts" >&2
    exit 1
  fi
  echo "apt-get update failed (attempt $attempt), retrying in 30s..."
  sleep 30
done
sudo apt-get install -y --no-install-recommends \
  build-essential \
  cmake \
  libfontconfig-dev \
  libwayland-dev \
  libx11-xcb-dev \
  libxcb-randr0-dev \
  libxcb-xfixes0-dev \
  libxkbcommon-dev \
  libxkbcommon-x11-dev \
  nasm \
  pkg-config \
  "$@"
