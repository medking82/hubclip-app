#!/usr/bin/env python3
"""Draws windows.ico from the SVG files here. Needs Google Chrome and Pillow.

usage: icons/draw.py [folder for a PNG of every size]
"""
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
WINDOWS = {16: "small", 20: "small", 24: "small", 32: "small",
           40: "windows", 48: "windows", 64: "windows", 128: "windows", 256: "windows"}


def draw(wanted):
    """Draws (name, size) pairs in one go: a page of them, then cut apart."""
    html, places, y = "<style>*{margin:0}svg{position:absolute;left:0}</style>", [], 0
    for name, size in wanted:
        svg = (HERE / f"{name}.svg").read_text().split(">", 1)
        box = svg[0].split('viewBox="')[1].split('"')[0]
        html += (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}" '
                 f'style="top:{y}px;width:{size}px;height:{size}px">{svg[1]}')
        places.append((0, y, size, y + size))
        y += size
    with tempfile.TemporaryDirectory() as folder:
        page, shot = Path(folder, "page.html"), Path(folder, "shot.png")
        page.write_text(html)
        subprocess.run(["google-chrome", "--headless", f"--user-data-dir={folder}/profile",
                        "--default-background-color=00000000", "--force-device-scale-factor=1",
                        f"--window-size=600,{y}", f"--screenshot={shot}", page.as_uri()],
                       check=True, capture_output=True, timeout=60)
        with Image.open(shot) as image:
            sheet = image.convert("RGBA")
    return [sheet.crop(place) for place in places]


pictures = draw([(name, size) for size, name in WINDOWS.items()])
pictures[-1].save(HERE / "windows.ico", append_images=pictures[:-1],
                  sizes=[p.size for p in pictures])
if len(sys.argv) > 1:
    out = Path(sys.argv[1])
    for size, picture in zip(WINDOWS, pictures):
        picture.save(out / f"win-{size}.png")
    others = [("linux", n) for n in (48, 64, 128, 256)] + [("small", n) for n in (16, 24, 32)] + [("symbolic", n) for n in (16, 64)]
    for (name, size), picture in zip(others, draw(others)):
        picture.save(out / f"{name[:3]}-{size}.png")
