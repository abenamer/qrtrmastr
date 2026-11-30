#!/usr/bin/env python3
"""Draws the icon of the desktop window and writes each size that Tauri bundles.

    python3 scripts/app_icon.py      writes app/src-tauri/icons/

The icon is a green square with rounded corners and a pale Q. It is drawn here so that no
image comes from another place. The script needs the Pillow library. No check runs it: the
icons are committed, and a new run is for a new drawing.
"""
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "app" / "src-tauri" / "icons"
GREEN = (47, 111, 79, 255)
PALE = (244, 242, 236, 255)


def draw(size: int) -> Image.Image:
    """One icon of `size` pixels, drawn four times larger and made smaller for smooth edges."""
    side = size * 4
    image = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    pen = ImageDraw.Draw(image)
    pen.rounded_rectangle([0, 0, side - 1, side - 1], radius=int(side * 0.22), fill=GREEN)
    width = max(2, int(side * 0.09))
    margin = int(side * 0.24)
    pen.ellipse([margin, margin, side - margin, side - margin], outline=PALE, width=width)
    pen.line(
        [int(side * 0.58), int(side * 0.58), int(side * 0.80), int(side * 0.80)],
        fill=PALE,
        width=width,
    )
    return image.resize((size, size), Image.LANCZOS)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    draw(32).save(OUT / "32x32.png")
    draw(128).save(OUT / "128x128.png")
    draw(256).save(OUT / "256x256.png")
    big = draw(1024)
    big.save(OUT / "icon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (256, 256)])
    big.save(OUT / "icon.icns")


if __name__ == "__main__":
    main()
