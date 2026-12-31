"""The groups the tests of the ci workflow run in, side by side (ADR-0347).

    python3 tools/ci/groups.py packages <group>

prints the `-p` arguments of one group for cargo. It fails, for every
group, when a crate of the workspace is in no group or in two, or when a
group names a crate that is gone: a new crate cannot be left out of the
tests without the whole run failing. Only the standard library.

The groups are balanced on what their tests take on the runners, and keep
together the crates that need the same large dependencies (GPUI and
Wasmtime in `interface`). Add a new crate to the shortest one.
"""

from __future__ import annotations

import json
import subprocess
import sys
from collections.abc import Iterable, Mapping
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

GROUPS: dict[str, list[str]] = {
    "interface": [
        "openrecord-cli",
        "openrecord-desktop",
        "openrecord-plugin-scripts",
        "openrecord-plugins",
        "openrecord-setup",
        "openrecord-ui",
    ],
    "sound": [
        "openrecord-application",
        "openrecord-audio",
        "openrecord-audio-codecs",
        "openrecord-audio-devices",
        "openrecord-domain",
        "openrecord-media-core",
        "openrecord-plugin-kit",
    ],
    "media": [
        "openrecord-capture",
        "openrecord-compositor",
        "openrecord-encoding",
        "openrecord-gpu",
        "openrecord-muxing",
        "openrecord-storage",
    ],
    "pipeline": [
        "openrecord-nvenc",
        "openrecord-platform",
        "openrecord-recovery",
        "openrecord-streaming",
        "openrecord-telemetry",
        "openrecord-tests",
        "openrecord-updates",
        "openrecord-virtual-camera",
        "openrecord-virtual-camera-source",
        "xtask",
    ],
}


def workspace_crates(root: Path = ROOT) -> set[str]:
    """The names of the workspace's crates, as cargo reads the manifests."""
    # `--no-deps` reads the manifests alone: nothing is downloaded.
    output = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=root,
        check=True,
        stdout=subprocess.PIPE,
        encoding="utf-8",
    ).stdout
    return {package["name"] for package in json.loads(output)["packages"]}


def problems(groups: Mapping[str, Iterable[str]], crates: Iterable[str]) -> list[str]:
    """Why these groups do not test each of these crates exactly once."""
    owners: dict[str, list[str]] = {}
    for group, names in groups.items():
        for name in names:
            owners.setdefault(name, []).append(group)
    crates = set(crates)
    found = [f"{name} is in no test group" for name in sorted(crates - owners.keys())]
    for name, listed in sorted(owners.items()):
        if name not in crates:
            found.append(f"{name}, in the group {listed[0]}, is not a crate of the workspace")
        if len(listed) > 1:
            found.append(f"{name} is listed {len(listed)} times: {', '.join(listed)}")
    return found


def main(arguments: list[str]) -> int:
    if len(arguments) != 2 or arguments[0] != "packages" or arguments[1] not in GROUPS:
        print(f"usage: groups.py packages <{'|'.join(GROUPS)}>", file=sys.stderr)
        return 2
    found = problems(GROUPS, workspace_crates())
    for problem in found:
        print(f"::error file=tools/ci/groups.py::{problem}", file=sys.stderr)
    if found:
        return 1
    print(" ".join(f"-p {name}" for name in GROUPS[arguments[1]]))
    return 0


if __name__ == "__main__":
    # The caller is a shell, on Windows too: no carriage return.
    sys.stdout.reconfigure(newline="\n")
    sys.exit(main(sys.argv[1:]))
