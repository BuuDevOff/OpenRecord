#!/usr/bin/env python3
"""Make the picture the virtual camera shows without a program picture.

Writes crates/virtual-camera/src/shared/standby.bin from docs/assets/logo.png:
the logo over the name, as drawn on a 1080-line frame. The bytes are BT.709
limited range Y'CbCr 4:2:0: WIDTH x HEIGHT of luma, then interleaved Cb and Cr.
Around it `placeholder.rs` fills the frame with BACKGROUND, the same colour.

The name is set in Geologica (SIL Open Font License 1.1), the website's font:
give the path of its variable font file. Only the drawn letters are kept.

Needs Pillow. Run it again when the logo changes and commit the file:

    python tools/virtual-camera/standby.py geologica-latin-wght-normal.woff2
"""

from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "release"))
from icons import LOGO, square  # noqa: E402

OUT = ROOT / "crates" / "virtual-camera" / "src" / "shared" / "standby.bin"

# Even sizes, on a 1080-line frame. The same numbers are in `placeholder.rs`.
WIDTH, HEIGHT = 400, 340
LOGO_SIDE = 232
NAME_SIZE = 54
BACKGROUND = (12, 10, 20)
NAME = (236, 233, 246)
SCALE = 4


def ycbcr(rgb: tuple[int, int, int]) -> tuple[float, float, float]:
    """BT.709 R'G'B' in limited-range Y'CbCr."""
    r, g, b = (value / 255 for value in rgb)
    y = 0.2126 * r + 0.7152 * g + 0.0722 * b
    return 16 + 219 * y, 128 + 224 * (b - y) / 1.8556, 128 + 224 * (r - y) / 1.5748


def draw(font_path: str) -> Image.Image:
    size = (WIDTH * SCALE, HEIGHT * SCALE)
    picture = Image.new("RGBA", size, (*BACKGROUND, 255))
    side = LOGO_SIDE * SCALE
    logo = square(Image.open(LOGO).convert("RGBA")).resize((side, side), Image.Resampling.LANCZOS)
    picture.alpha_composite(logo, ((size[0] - side) // 2, 0))
    font = ImageFont.truetype(font_path, NAME_SIZE * SCALE)
    font.set_variation_by_axes([600 if axis["name"] in (b"Weight", "Weight") else axis["default"]
                                for axis in font.get_variation_axes()])
    ImageDraw.Draw(picture).text(
        (size[0] // 2, size[1] - 24 * SCALE), "Open Record", font=font, fill=NAME, anchor="ms"
    )
    return picture.convert("RGB").resize((WIDTH, HEIGHT), Image.Resampling.LANCZOS)


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    picture = draw(sys.argv[1])
    pixels = [ycbcr(pixel) for pixel in picture.getdata()]
    luma = bytes(round(y) for y, _, _ in pixels)
    chroma = bytearray()
    for y in range(0, HEIGHT, 2):
        for x in range(0, WIDTH, 2):
            block = [pixels[(y + dy) * WIDTH + x + dx] for dy in (0, 1) for dx in (0, 1)]
            chroma += bytes(round(sum(p[c] for p in block) / 4) for c in (1, 2))
    OUT.write_bytes(luma + bytes(chroma))
    background = tuple(round(value) for value in ycbcr(BACKGROUND))
    corners = {luma[0], luma[WIDTH - 1], luma[-1]}
    if corners != {background[0]}:
        raise SystemExit(f"the edge {corners} is not the background {background}")
    print(f"{OUT.name}: {OUT.stat().st_size} bytes, background {background}")


if __name__ == "__main__":
    main()
