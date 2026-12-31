#!/usr/bin/env python3
"""Make the package of the Microsoft Store from the staged files (ADR-0472).

  python tools/release/windows/store/pack.py <staged folder> <output folder>
      [--identity NAME --publisher CN=... --publisher-name NAME]

The staged folder is the one tools/release/stage.sh makes. The output folder
gets `package`, the files of the package, which a computer in developer mode
can register as they are, and `OpenRecord-<version>-store.msix`, for Partner
Center. It is not signed: the Store signs it.

The three names are those Partner Center gives for the reserved app (Product
identity). Without them the package is only good for a try on this computer.

Needs makeappx.exe and makepri.exe, of the Windows SDK, for the .msix alone.
"""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]

# The component of the virtual camera stays out: only an administrator can
# install it, which the Store refuses.
FILES = ["openrecord.exe", "or.exe"]
LEFT_OUT = ["openrecord_virtual_camera_source.dll"]

STAGES = {"alpha": 0, "beta": 300, "rc": 600}


def package_version(version: str) -> str:
    """The four numbers Windows wants, the last one 0 as the Store asks.

    A test version comes before its stable one: 1.0.0-beta.1.1 is 1.0.311.0
    and 1.0.0 is 1.0.999.0.
    """
    found = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(?:-(alpha|beta|rc)\.(\d+)(?:\.(\d+))?)?", version)
    if not found:
        raise ValueError(f"{version} has no number in the Store")
    major, minor, patch, stage, first, second = found.groups()
    if int(major) == 0:
        raise ValueError("the Store takes no version 0")
    within = 999
    if stage:
        if int(first) > 29 or int(second or 0) > 9:
            raise ValueError(f"{version} has too large a number for the Store")
        within = STAGES[stage] + int(first) * 10 + int(second or 0)
    build = int(patch) * 1000 + within
    if build > 65535:
        raise ValueError(f"{version} has too large a number for the Store")
    return f"{major}.{minor}.{build}.0"


def manifest(version: str, identity: str, publisher: str, publisher_name: str) -> str:
    text = (HERE / "AppxManifest.xml").read_text(encoding="utf-8")
    words = {
        "VERSION": package_version(version),
        "IDENTITY": identity,
        "PUBLISHER": publisher,
        "PUBLISHER_NAME": publisher_name,
    }
    for word, value in words.items():
        text = text.replace(f"@{word}@", escape(value, {'"': "&quot;"}))
    left = re.search(r"@[A-Z_]+@", text)
    if left:
        raise ValueError(f"{left.group()} is not filled in")
    return text


def workspace_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    section = text.split("[workspace.package]", 1)[1]
    return re.search(r'^version = "([^"]+)"', section, re.M).group(1)


def sdk_tool(name: str) -> str:
    kits = Path("C:/Program Files (x86)/Windows Kits/10/bin")
    found = sorted(kits.glob(f"10.*/x64/{name}"))
    if not found:
        raise SystemExit(f"{name} is missing: install the Windows SDK")
    return str(found[-1])


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("staged", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--identity", default="BuuDevOff.OpenRecord.Try")
    parser.add_argument("--publisher", default="CN=OpenRecord-Try")
    parser.add_argument("--publisher-name", default="BuuDevOff")
    given = parser.parse_args()

    version = workspace_version()
    text = manifest(version, given.identity, given.publisher, given.publisher_name)
    package = given.out / "package"
    if package.exists():
        raise SystemExit(f"{package} exists already: give an empty folder")
    package.mkdir(parents=True)
    for name in FILES:
        shutil.copy2(given.staged / name, package / name)
    for path in given.staged.iterdir():
        if path.is_file() and path.name not in FILES + LEFT_OUT:
            shutil.copy2(path, package / path.name)
    shutil.copytree(HERE / "Assets", package / "Assets")
    (package / "AppxManifest.xml").write_text(text, encoding="utf-8")

    # The index of the pictures, which finds their sizes.
    config = given.out / "priconfig.xml"
    pri = sdk_tool("makepri.exe")
    subprocess.run([pri, "createconfig", "/cf", config, "/dq", "en-US", "/o"], check=True)
    # One index for every size, not one for each package of a bundle.
    text = config.read_text(encoding="utf-8-sig")
    text = re.sub(r"<packaging>.*?</packaging>", "", text, flags=re.S)
    config.write_text(text, encoding="utf-8")
    subprocess.run(
        [pri, "new", "/pr", package, "/cf", config, "/mn", package / "AppxManifest.xml",
         "/of", package / "resources.pri", "/o"],
        check=True,
    )
    msix = given.out / f"OpenRecord-{version}-store.msix"
    subprocess.run([sdk_tool("makeappx.exe"), "pack", "/d", package, "/p", msix, "/o"], check=True)
    print(f"{msix}: {msix.stat().st_size} bytes", file=sys.stderr)


if __name__ == "__main__":
    main()
