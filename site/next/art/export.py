"""Renders -> WebP for the page.  python art/export.py <renders dir> [<island screens dir>]

Renders: wide/ and tall/ hold film-*.png and blink-*.png, one/ holds the single objects.
Screens: nook, tray, ask-work, event-soon .png from /qa/notch-showcase.html, 900 px wide at 3x.
Sets of the film: w for wide screens, t for phones.
"""
import pathlib
import sys
from concurrent.futures import ThreadPoolExecutor

import numpy as np
from PIL import Image, ImageFilter

src = pathlib.Path(sys.argv[1])
out = pathlib.Path(__file__).parent.parent / "src"
(out / "art").mkdir(parents=True, exist_ok=True)


def save(im, path, **options):
    path.parent.mkdir(parents=True, exist_ok=True)
    im.save(path, method=6, **{"quality": 86, **options})


def develop(im):
    """What a lens adds: highlights bleed a little into the air around them."""
    a = np.asarray(im, np.float32) / 255
    light = np.clip((a.min(2) - 0.93) / 0.07, 0, 1)
    sky = np.asarray(im.convert("L").filter(ImageFilter.GaussianBlur(im.width / 90)), np.float32) / 255
    spark = light * np.clip((a.mean(2) - sky - 0.10) / 0.2, 0, 1)  # bright against its surroundings: not a cloud
    glow = np.zeros_like(spark)
    for size, k in ((im.width / 900, 0.55), (im.width / 260, 0.35), (im.width / 90, 0.22)):
        glow += k * np.asarray(Image.fromarray((spark * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(size)), np.float32) / 255
    a = 1 - (1 - a) * (1 - np.clip(glow, 0, 1)[..., None] * np.array([0.86, 0.93, 1.0], np.float32))
    return Image.fromarray((np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8))


def frame(job):
    png, sets = job
    shot, n = png.stem.split("-")
    name = f"0b{n[-1]}" if shot == "blink" else n
    full = develop(Image.open(png).convert("RGB"))
    for folder, width, quality in sets:
        im = full if width == full.width else full.resize((width, round(full.height * width / full.width)), Image.LANCZOS)
        im = im.filter(ImageFilter.UnsharpMask(0.8, 55, 1))
        save(im, out / "film" / folder / f"{name}.webp", quality=quality)


def sheet(shot, width, height, cols, **options):
    """All frames of one object in rows; the page moves the background (`cell` in scroll.js)."""
    files = sorted((src / "one").glob(f"{shot}-*.png"))
    grid = Image.new("RGBA", (width * cols, height * -(-len(files) // cols)))
    for i, f in enumerate(files):
        im = Image.open(f).convert("RGBA").resize((width, height), Image.LANCZOS)
        grid.paste(im, (i % cols * width, i // cols * height))
    save(grid, out / "art" / f"{shot}.webp", **options)


WIDE, TALL = (("w", 2048, 84),), (("t", 900, 84),)
if "--objects" not in sys.argv:
    jobs = [(f, sets) for name, sets in (("wide", WIDE), ("tall", TALL)) for f in sorted((src / name).glob("*.png"))]
    with ThreadPoolExecutor(8) as pool:
        list(pool.map(frame, jobs))
    # the sky alone: nothing is written in the first frame yet
    save(Image.open(src / "wide" / "film-000.png").convert("RGB").resize((1920, 1080), Image.LANCZOS), out / "art" / "sky.webp", quality=84)

for shot in ("mic", "screen", "cursor", "knot", "cloud"):
    sheet(shot, 320, 320, 6)
sheet("key", 1200, 1008, 4)
save(Image.open(src / "one" / "face-000.png").convert("RGBA"), out / "art" / "face.webp", quality=88)
arrow = Image.open(src / "one" / "cursor-001.png").convert("RGBA")
arrow = arrow.crop(arrow.getbbox())
save(arrow.resize((260, round(arrow.height * 260 / arrow.width)), Image.LANCZOS), out / "art" / "arrow.webp", quality=90)

screens = [a for a in sys.argv[2:] if not a.startswith("--")]
if screens:
    for name, shot, w, h in (("nook", "nook", 640, 280), ("tray", "tray", 640, 280), ("work", "ask-work", 640, 449), ("event", "event-soon", 548, 108)):
        im = Image.open(pathlib.Path(screens[0]) / f"{shot}.png").convert("RGBA")
        x = (900 - w) / 2
        cut = im.crop((round(x * 3), 0, round((x + w) * 3), h * 3))
        flat = Image.new("RGBA", cut.size, "#000")
        flat.alpha_composite(cut)
        save(flat.convert("RGB"), out / "art" / f"ui-{name}.webp", quality=90)

for folder in ("film/w", "film/t", "art"):
    files = list((out / folder).glob("*.webp"))
    print(folder, len(files), round(sum(f.stat().st_size for f in files) / 1e6, 2), "MB")
