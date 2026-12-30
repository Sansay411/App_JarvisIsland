"""Animated custom emoji for Telegram out of the same props and the bee:
VP9 WebM, 100x100, transparent, two-second loops, at most 64 KB each.

python bot/art/emoji.py <assets dir> <out dir> [name,...]
"""
import math, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from PIL import Image, ImageChops, ImageEnhance, ImageFilter

FPS, N, S, SS = 30, 60, 100, 4
BIG = S * SS
tau = 2 * math.pi
sin = lambda t, k=1: math.sin(tau * k * t)


def burst(t, a=0.0, b=0.6):
    """0..1 inside [a, b], None outside: action, then rest, so a line of them stays calm."""
    return (t - a) / (b - a) if a <= t < b else None


# Every motion: t in 0..1 -> dx, dy (in px of 100), degrees, scale x, scale y. Loops are seamless.
def bob(t): return 0, -3.5 * sin(t), 3 * sin(t + 0.25), 1, 1
def sway(t): return 0, 0, 9 * sin(t), 1, 1
def ring(t):
    p = burst(t, 0, 0.7)
    return (0, 0, 0, 1, 1) if p is None else (0, 0, 20 * math.sin(tau * 3.5 * p) * (1 - p), 1, 1)
def beat(t):
    k = sum(math.exp(-(((t - c + 0.5) % 1 - 0.5) / 0.045) ** 2) * a for c, a in ((0.2, 1), (0.38, 0.7)))
    return 0, 0, 0, 0.93 + 0.13 * k, 0.93 + 0.13 * k
def drop(t):
    d = abs(math.sin(math.pi * 2 * t))
    q = max(0, 1 - d * 5) * 0.12
    return 0, 7 - 13 * d + 4 * q, 0, 1 + q, 1 - q
def hop(t):
    p = burst(t)
    if p is None: return 0, 0, 0, 1, 1
    q = math.sin(math.pi * p)
    return 0, 2 - 7 * q, 7 * math.sin(tau * p), 1 - 0.05 * q, 1 + 0.05 * q
def write(t): return 5 * sin(t), 2.5 * sin(t, 4), 5 * sin(t, 2), 1, 1
def shake(t):
    p = burst(t, 0, 0.55)
    return (0, 0, 0, 1, 1) if p is None else (1.8 * math.sin(tau * 5 * p) * (1 - p), 0, -8 * math.sin(math.pi * p), 1 + 0.08 * math.sin(math.pi * p), 1 + 0.08 * math.sin(math.pi * p))
def turn(t): return 0, 0, 0, max(abs(math.cos(tau * t)), 0.06) * 0.98, 0.98
def spin(teeth): return lambda t: (0, 0, -360 / teeth * 2 * t, 1, 1)
def pop(t):
    p = burst(t, 0, 0.5)
    k = 1 if p is None else 1 + 0.16 * math.sin(tau * 1.5 * p) * (1 - p)
    return 0, 0, 0, 0.96 * k, 0.96 * k
def click(t):
    k = sum(math.exp(-((t - c) / 0.05) ** 2) for c in (0.3, 0.5))
    return -5 * k, -5 * k, 0, 1 - 0.13 * k, 1 - 0.13 * k
def twist(t): return 0, 0, -24 * (0.5 - 0.5 * math.cos(tau * t)) + 10, 1, 1
def grow(t):
    k = 0.5 - 0.5 * math.cos(tau * t)
    return 0, 9 * k, 0, 1, 1 - 0.2 * k
def fly(t):
    # Leaves through the top right corner and comes back from the bottom left.
    p = burst(t, 0.45, 1)
    if p is None: return 0, -2.5 * sin(t / 0.45), 0, 1, 1
    x = 110 * (p / 0.5) ** 2 if p < 0.5 else -110 * (1 - (p - 0.5) / 0.5) ** 2
    return x, -0.75 * x, 0, 1, 1


# name: (prop, the emoji it stands for, motion)
EMOJI = {
    "bee": ("bee:home", "🐝", None),
    "face": ("bee:think", "🤖", None),
    "box": ("download-0", "📦", hop),
    "down": ("download-1", "⬇️", drop),
    "laptop": ("download-2", "💻", bob),
    "mail": ("feedback-0", "✉️", hop),
    "pencil": ("feedback-1", "✏️", write),
    "heart": ("feedback-2", "💛", beat),
    "list": ("feedback-3", "📋", sway),
    "book": ("help-0", "📖", bob),
    "ask": ("help-1", "❓", ring),
    "bulb": ("help-2", "💡", "glow"),
    "voice": ("home-0", "🗣️", pop),
    "mic": ("home-1", "🎤", sway),
    "chat": ("home-2", "💬", pop),
    "horn": ("news-0", "📢", shake),
    "star": ("news-1", "⭐", turn),
    "paper": ("news-2", "📰", sway),
    "bell": ("reply-0", "🔔", ring),
    "love": ("reply-1", "💌", beat),
    "plane": ("sent-0", "✈️", fly),
    "check": ("sent-1", "✅", pop),
    "toggle": ("settings-0", "🎚️", sway),
    "tune": ("settings-1", "🎛️", bob),
    "wrench": ("settings-2", "🔧", twist),
    "chart": ("settings-3", "📊", grow),
    "crown": ("settings-4", "👑", hop),
    "cursor": ("skills-0", "👆", click),
    "music": ("skills-1", "🎵", sway),
    "window": ("skills-2", "🖥️", bob),
    "timer": ("skills-3", "⏱️", ring),
    "sound": ("skills-4", "🔊", pop),
    "calendar": ("skills-5", "📅", hop),
    "gear": ("think-0", "⚙️", spin(8)),
}
# The bee is drawn small in its frames: what part of them to show, share of the bee's box.
CROP = {"home": None, "think": "head"}


def outlined(im, width=3.2):
    """A thin white edge keeps black props visible on dark themes and blue buttons."""
    a = im.getchannel("A")
    r = int(width * SS)
    edge = a.filter(ImageFilter.GaussianBlur(r * 0.55)).point(lambda v: min(255, int(v * 5)) if v > 14 else 0)
    base = Image.new("RGBA", im.size, (255, 255, 255, 0))
    base.putalpha(ImageChops.lighter(edge.filter(ImageFilter.GaussianBlur(1.5)), a))
    return Image.alpha_composite(base, im)


def centred(im, fill=0.84):
    im = im.crop(im.getchannel("A").point(lambda v: 255 if v > 40 else 0).getbbox())
    k = BIG * fill / max(im.size)
    im = im.resize((round(im.width * k), round(im.height * k)), Image.LANCZOS)
    out = Image.new("RGBA", (BIG, BIG))
    out.alpha_composite(im, ((BIG - im.width) // 2, (BIG - im.height) // 2))
    return out


def frame(sprite, dx, dy, deg, sx, sy):
    c, a = BIG / 2, math.radians(deg)
    cos, sn = math.cos(a), math.sin(a)
    x0, y0 = c + dx * SS, c + dy * SS
    m = (cos / sx, sn / sx, c - (cos * x0 + sn * y0) / sx, -sn / sy, cos / sy, c - (-sn * x0 + cos * y0) / sy)
    return sprite.transform((BIG, BIG), Image.AFFINE, m, Image.BICUBIC).resize((S, S), Image.LANCZOS)


def bee_frames(assets, act):
    folder = os.path.join(assets, "bee", act)
    files = sorted(f for f in os.listdir(folder) if f.endswith(".png"))
    ims = [Image.open(os.path.join(folder, files[int(i * len(files) / N)])).convert("RGBA") for i in range(N)]
    boxes = [i.getchannel("A").point(lambda v: 255 if v > 60 else 0).getbbox() for i in ims]
    x0, y0, x1, y1 = min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes), max(b[3] for b in boxes)
    if CROP[act] == "head":
        w = x1 - x0
        x0, x1 = x0 + w * 0.14, x1 - w * 0.14
    side = max(x1 - x0, y1 - y0) * 1.06
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    box = tuple(round(v) for v in (cx - side / 2, cy - side / 2, cx + side / 2, cy + side / 2))
    return [outlined(i.crop(box).resize((BIG, BIG), Image.LANCZOS), 2.2).resize((S, S), Image.LANCZOS) for i in ims]


def frames(assets, name):
    prop, _, motion = EMOJI[name]
    if prop.startswith("bee:"):
        return bee_frames(assets, prop[4:])
    im = Image.open(os.path.join(assets, "cut", prop + ".png")).convert("RGBA")
    if name == "star":
        tint = ImageChops.multiply(im.convert("RGB"), Image.new("RGB", im.size, (255, 204, 20)))
        tint.putalpha(im.getchannel("A"))
        im = tint
    sprite = centred(im, 0.8 if motion in (ring, sway, twist, write, hop) else 0.86)
    if motion == "glow":
        out = []
        for i in range(N):
            k = 0.5 - 0.5 * math.cos(tau * i / N)
            warm = ImageChops.multiply(sprite.convert("RGB"), Image.new("RGB", sprite.size, (255, 255 - int(40 * k), 255 - int(190 * k))))
            warm = ImageEnhance.Brightness(warm).enhance(1 + 0.12 * k)
            warm.putalpha(sprite.getchannel("A"))
            out.append(frame(outlined(warm), 0, 0, 5 * sin(i / N), 1, 1))
        return out
    sprite = outlined(sprite)
    return [frame(sprite, *motion(i / N)) for i in range(N)]


def encode(ims, path):
    with tempfile.TemporaryDirectory() as tmp:
        for i, im in enumerate(ims):
            im.save(f"{tmp}/{i:03}.png")
        for crf in (18, 26, 34, 42, 50, 58):
            subprocess.run(
                ["ffmpeg", "-v", "error", "-y", "-framerate", str(FPS), "-i", f"{tmp}/%03d.png", "-c:v", "libvpx-vp9", "-pix_fmt", "yuva420p",
                 "-crf", str(crf), "-b:v", "0", "-deadline", "good", "-cpu-used", "1", "-auto-alt-ref", "0", "-threads", "2", "-an", path],
                check=True,
            )
            if os.path.getsize(path) <= 62_000:
                return crf
    raise SystemExit(f"{path}: over 64 KB")


if __name__ == "__main__":
    assets, out = sys.argv[1:3]
    names = sys.argv[3].split(",") if len(sys.argv) > 3 else list(EMOJI)
    os.makedirs(out, exist_ok=True)

    def one(name):
        ims = frames(assets, name)
        crf = encode(ims, os.path.join(out, name + ".webm"))
        return name, ims, crf

    with ThreadPoolExecutor(4) as pool:
        done = list(pool.map(one, names))
    # A contact sheet: big on light and dark, and at the size people really see.
    sheet = Image.new("RGB", (len(done[:17]) * 110, 2 * 270), "white")
    for i, (name, ims, _) in enumerate(done[:34]):
        x, y = i % 17 * 110, i // 17 * 270
        sheet.paste((23, 33, 43), (x, y + 105, x + 110, y + 270))
        sheet.paste(ims[6], (x + 5, y + 3), ims[6])
        sheet.paste(ims[18], (x + 5, y + 108), ims[18])
        small = ims[0].resize((22, 22), Image.LANCZOS)
        sheet.paste((46, 134, 222), (x + 55, y + 215, x + 105, y + 262))
        sheet.paste(small, (x + 15, y + 228), small)
        sheet.paste(small, (x + 69, y + 228), small)
    sheet.save(os.path.join(out, "sheet.png"))
    print(", ".join(f"{n} {os.path.getsize(os.path.join(out, n + '.webm')) // 1024}K/{c}" for n, _, c in done))
