#!/usr/bin/env python3
"""Make the program icons from the logo (ADR-0035).

Writes, from docs/assets/logo.png:

  apps/desktop/assets/openrecord.ico   Windows: embedded in openrecord.exe
  apps/desktop/assets/openrecord.icns  macOS: the icon of Open Record.app
  apps/desktop/assets/openrecord.png   Linux: the icon of fr.buudevoff.openrecord.desktop

The logo's rounded square sits in a transparent 1254 x 1254 canvas with a
glow around it; the icons keep a 1024 x 1024 square centred on it.

Needs Pillow (`pip install pillow`); run it again when the logo changes and
commit the three files.
"""

from __future__ import annotations

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
LOGO = ROOT / "docs" / "assets" / "logo.png"
OUT = ROOT / "apps" / "desktop" / "assets"

SIDE = 1024
ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]


def square(logo: Image.Image) -> Image.Image:
    """The SIDE x SIDE square centred on the logo's visible pixels."""
    visible = logo.getchannel("A").point(lambda alpha: 255 if alpha > 40 else 0)
    box = visible.getbbox()
    if box is None:
        raise SystemExit("the logo has no visible pixels")
    centre_x = (box[0] + box[2]) // 2
    centre_y = (box[1] + box[3]) // 2
    left = centre_x - SIDE // 2
    top = centre_y - SIDE // 2
    return logo.crop((left, top, left + SIDE, top + SIDE))


def main() -> None:
    logo = Image.open(LOGO).convert("RGBA")
    icon = square(logo)
    OUT.mkdir(parents=True, exist_ok=True)
    icon.save(OUT / "openrecord.ico", sizes=[(size, size) for size in ICO_SIZES])
    icon.save(OUT / "openrecord.icns")
    icon.resize((512, 512), Image.Resampling.LANCZOS).save(OUT / "openrecord.png", optimize=True)
    for name in ("openrecord.ico", "openrecord.icns", "openrecord.png"):
        print(f"{name}: {(OUT / name).stat().st_size} bytes")


if __name__ == "__main__":
    main()
