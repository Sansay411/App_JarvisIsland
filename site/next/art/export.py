"""Rendered PNG frames -> src/bee/{l,s}/*.webp.  python art/export.py <frames dir>"""
import pathlib
import sys
from concurrent.futures import ThreadPoolExecutor

from PIL import Image

src, out = pathlib.Path(sys.argv[1]), pathlib.Path(__file__).parent.parent / "src" / "bee"


def one(png):
    im = Image.open(png).convert("RGBA")
    shot = png.stem.split("-")[0]
    small = {"parts": 1000, "fly": 256}.get(shot, 800)
    for folder, width in (("l", im.width), ("s", small)):
        if shot == "fly" and folder == "l":
            continue
        (out / folder).mkdir(parents=True, exist_ok=True)
        size = (width, round(im.height * width / im.width))
        im.resize(size, Image.LANCZOS).save(out / folder / f"{png.stem}.webp", quality=78, alpha_quality=85, method=5)


with ThreadPoolExecutor(6) as pool:
    list(pool.map(one, sorted(src.glob("*.png"))))
for folder in ("l", "s"):
    files = list((out / folder).glob("*.webp"))
    print(folder, len(files), round(sum(f.stat().st_size for f in files) / 1e6, 2), "MB")
