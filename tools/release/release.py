#!/usr/bin/env python3
"""Release helper for .github/workflows/release.yml (ADR-0035).

Commands:

  plan   Decide what the release workflow does for one commit and print
         `key=value` lines for $GITHUB_OUTPUT.
  notes  Write the release notes: the CHANGELOG.md section of a version,
         followed by the download table.
  plist  Print the Info.plist of Open Record.app for a version.

Only the standard library is used, so the workflow needs no install step.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# SemVer 2.0.0, without build metadata: a release tag is v<version>.
SEMVER = re.compile(
    r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)"
    r"(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?$"
)

# The version that means "no release yet".
UNRELEASED_VERSION = "0.0.0"


def fail(message: str) -> None:
    print(f"::error::{message}", file=sys.stderr)
    sys.exit(1)


def workspace_version(root: Path = ROOT) -> str:
    with (root / "Cargo.toml").open("rb") as manifest:
        data = tomllib.load(manifest)
    try:
        version = data["workspace"]["package"]["version"]
    except KeyError:
        fail("Cargo.toml has no [workspace.package] version")
    if not SEMVER.match(version):
        fail(f"the workspace version {version!r} is not a SemVer version")
    return version


def numeric_version(version: str) -> str:
    """The three numbers of a version, without its pre-release part.

    Windows and macOS want a version of numbers only.
    """
    match = SEMVER.match(version)
    if match is None:
        fail(f"{version!r} is not a SemVer version")
    return ".".join(match.group(i) for i in (1, 2, 3))


def is_prerelease(version: str) -> bool:
    """A 0.x version or one with a pre-release part is a GitHub pre-release."""
    match = SEMVER.match(version)
    return match is not None and (match.group(1) == "0" or match.group(4) is not None)


def changelog_section(text: str, name: str) -> str | None:
    """The body of the `## [name]` section, without link definitions.

    Returns None when the section is missing. The heading may carry a date
    after the bracket (`## [0.1.0] - 2026-12-13`).
    """
    heading = re.compile(rf"^## \[{re.escape(name)}\](?:\s|$)")
    lines: list[str] = []
    found = False
    inside = False
    for line in text.splitlines():
        if line.startswith("## "):
            if inside:
                break
            inside = bool(heading.match(line))
            found = found or inside
            continue
        if inside and not re.match(r"^\[[^\]]+\]: ", line):
            lines.append(line)
    if not found:
        return None
    return "\n".join(lines).strip()


def tag_exists(tag: str) -> bool:
    """Whether the tag is on the remote. A failed query stops the run."""
    result = subprocess.run(
        ["git", "ls-remote", "--exit-code", "--tags", "origin", f"refs/tags/{tag}"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode == 0:
        return True
    if result.returncode == 2:
        return False
    fail(f"git ls-remote failed ({result.returncode}): {result.stderr.strip()}")
    return False


def plan(event: str, sha: str, exists: str, root: Path = ROOT) -> dict[str, str]:
    version = workspace_version(root)
    tag = f"v{version}"
    out = {
        "version": version,
        "numeric": numeric_version(version),
        "tag": tag,
        "sha": sha,
        "prerelease": str(is_prerelease(version)).lower(),
        "build": "false",
        "publish": "false",
        "label": version,
    }
    if event == "workflow_dispatch":
        # A dry run: build and keep the archives, never publish.
        out["build"] = "true"
        out["label"] = f"{version}-{sha[:7]}"
        return out
    if version == UNRELEASED_VERSION:
        print(f"::notice::The workspace version is {version}: nothing to release.", file=sys.stderr)
        return out
    already = tag_exists(tag) if exists == "auto" else exists == "true"
    if already:
        print(f"::notice::{tag} is already tagged: nothing to release.", file=sys.stderr)
        return out
    changelog = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    if not changelog_section(changelog, version):
        fail(f"CHANGELOG.md has no non-empty '## [{version}]' section for {tag}")
    out["build"] = "true"
    out["publish"] = "true"
    return out


# What the notes say of signatures. The macOS app is never notarized: there
# is no Apple Developer ID (ADR-0325).
UNSIGNED = """- Nothing is code-signed (the macOS app has only an ad-hoc signature).
  Windows SmartScreen warns about an unknown publisher; on macOS, remove
  the quarantine flag with `xattr -dr com.apple.quarantine "/Applications/Open Record.app"`."""
WINDOWS_SIGNED = """- The Windows program and installer are code-signed. The Linux program is
  not signed, and the macOS app has only an ad-hoc signature: on macOS,
  remove the quarantine flag with
  `xattr -dr com.apple.quarantine "/Applications/Open Record.app"`."""


def downloads(label: str, windows_signed: bool = False) -> str:
    signatures = WINDOWS_SIGNED if windows_signed else UNSIGNED
    return f"""
## Downloads

One file to download and open per platform:

| File | Platform | State |
|---|---|---|
| `OpenRecord-{label}-windows-x64-setup.exe` | Windows 10 and 11, x64 | Installer: installs Open Record for you (no administrator rights needed), with a Start menu shortcut and an uninstaller. The app has been run on Windows 11. |
| `OpenRecord-{label}-macos-arm64.dmg` | macOS on Apple silicon | Disk image: drag `Open Record.app` to Applications. Built and checked in CI, never run as an app. No capture or recording on macOS yet. |
| `OpenRecord-{label}-linux-x64.AppImage` | Linux x64, built on Ubuntu 24.04 | One program: make it executable (`chmod +x`) and run it. It uses the system's graphics and font libraries (fontconfig, Wayland or X11, xkbcommon). Built and checked in CI, never run as an app. No capture or recording on Linux yet. |

Without installing:

| File | Platform |
|---|---|
| `OpenRecord-{label}-windows-x64.zip` | `openrecord.exe`, to run from any folder. |
| `OpenRecord-{label}-linux-x64.tar.gz` | `openrecord` with `openrecord.desktop` and its icon. |
| `OpenRecord-{label}-<platform>.cdx.json` | The bill of materials (SBOM, CycloneDX 1.6) of that platform's program: every Rust crate in it, with its version, license and checksum. |
| `SHA256SUMS.txt` | SHA-256 of every file above. |

Each download holds `LICENSE`, `NOTICE`, `README.md`, `CHANGELOG.md` and
`THIRD-PARTY-NOTICES.html` (the licenses of the bundled dependencies). The
AppImage also holds the license of the AppImage runtime.

- This is a pre-alpha build: settings files and interfaces can still change.
  Do not rely on it for recordings you cannot afford to lose.
{signatures}
- Every file above carries an attestation that this repository's workflow
  built it from the tagged commit:
  `gh attestation verify <file> --repo BuuDevOff/OpenRecord`.
- The license is a draft (`LICENSE`): source available, not open source.
"""


# Bundle identifier of Open Record.app (ADR-0035, proposed).
BUNDLE_IDENTIFIER = "fr.buudevoff.openrecord"


def plist(version: str) -> str:
    """The Info.plist of Open Record.app.

    macOS wants a version of up to three numbers, so a pre-release part
    (`-rc.1`) is left out of the bundle versions.
    """
    numbers = numeric_version(version)
    entries = {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": "Open Record",
        "CFBundleExecutable": "openrecord",
        "CFBundleIconFile": "openrecord",
        "CFBundleIdentifier": BUNDLE_IDENTIFIER,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": "Open Record",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": numbers,
        "CFBundleVersion": numbers,
        "NSHumanReadableCopyright": "Copyright (c) 2026 BuuDevOff",
    }
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN"'
        ' "http://www.apple.com/DTDs/PropertyList-1.0.dtd">',
        '<plist version="1.0">',
        "<dict>",
    ]
    for key, value in entries.items():
        lines.append(f"\t<key>{key}</key>")
        lines.append(f"\t<string>{value}</string>")
    lines.append("\t<key>NSHighResolutionCapable</key>")
    lines.append("\t<true/>")
    lines += ["</dict>", "</plist>", ""]
    return "\n".join(lines)


def notes(section: str, label: str, windows_signed: bool = False, root: Path = ROOT) -> str:
    changelog = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    body = changelog_section(changelog, section)
    if body is None:
        fail(f"CHANGELOG.md has no '## [{section}]' section")
    return f"{body}\n{downloads(label, windows_signed)}"


def main(argv: list[str]) -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)

    plan_parser = commands.add_parser("plan")
    plan_parser.add_argument("--event", required=True)
    plan_parser.add_argument("--sha", required=True)
    plan_parser.add_argument("--tag-exists", choices=["auto", "true", "false"], default="auto")

    notes_parser = commands.add_parser("notes")
    notes_parser.add_argument("--section", required=True, help="a version, or Unreleased")
    notes_parser.add_argument("--label", required=True, help="the version in the file names")
    notes_parser.add_argument("--windows-signed", action="store_true", help="the Windows files carry a valid signature")
    notes_parser.add_argument("--out", required=True)

    plist_parser = commands.add_parser("plist")
    plist_parser.add_argument("--version", required=True)

    args = parser.parse_args(argv)
    if args.command == "plan":
        for key, value in plan(args.event, args.sha, args.tag_exists).items():
            print(f"{key}={value}")
    elif args.command == "plist":
        sys.stdout.write(plist(args.version))
    else:
        Path(args.out).write_text(notes(args.section, args.label, args.windows_signed), encoding="utf-8")


if __name__ == "__main__":
    main(sys.argv[1:])
