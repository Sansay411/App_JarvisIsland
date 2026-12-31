"""Puts the bee and the Codex props together: one silent MP4 (a Telegram GIF) per screen.

  python bot/art/compose.py <assets dir> <out dir> [scene,scene...] [--still]

<assets dir> holds bee/<act>/NNN.png (bee_acts.py) and cut/*.png (cut.py).
Every loop is seamless: all motion is a function of t in [0, 1).
Card colours are the project's: honey, white, black.
"""
import math
import os
import subprocess
import sys
from concurrent.futures import ProcessPoolExecutor
from functools import lru_cache

import cv2
import numpy as np

ROOT, OUT = sys.argv[1:3]
STILL = "--still" in sys.argv
W, H, FPS, N = 1080, 540, 30, 96
HONEY, WHITE, BLACK = (0, 199, 255), (255, 255, 255), (0, 0, 0)  # BGR
TAU = math.tau


# ------------------------------------------------------------------ motion
def wave(t, turns=1, shift=0.0):
    return math.sin(TAU * (t * turns + shift))


def clamp(x):
    return min(max(x, 0.0), 1.0)


def back(x):
    """Ease out with a small overshoot."""
    x = clamp(x) - 1
    return 1 + 2.7 * x**3 + 1.7 * x**2


def smooth(x):
    x = clamp(x)
    return x * x * (3 - 2 * x)


def pop(t, a, b, rise=0.10, fall=0.07):
    """Scale of something that appears at a and leaves by b."""
    if t < a or t > b:
        return 0.0
    return max(back((t - a) / rise) if t < b - fall else smooth((b - t) / fall), 0.0)


# ----------------------------------------------------------------- drawing
@lru_cache(maxsize=None)
def prop(name, size):
    """A prop whose longer side is `size` px, premultiplied float."""
    im = cv2.imdecode(np.fromfile(f"{ROOT}/cut/{name}.png", np.uint8), cv2.IMREAD_UNCHANGED).astype(np.float32) / 255
    im[..., :3] *= im[..., 3:]
    k = size / max(im.shape[:2])
    im = cv2.resize(im, None, fx=k, fy=k, interpolation=cv2.INTER_AREA)
    return cv2.copyMakeBorder(im, 3, 3, 3, 3, cv2.BORDER_CONSTANT, value=0)


@lru_cache(maxsize=4)
def bee_frame(act, i):
    path = f"{ROOT}/bee/{act}/{i:03d}.png"
    im = cv2.imdecode(np.fromfile(path, np.uint8), cv2.IMREAD_UNCHANGED).astype(np.float32) / 255
    im[..., :3] *= im[..., 3:]
    return im


class Card:
    def __init__(self, dark):
        self.dark = dark
        self.px = np.zeros((H, W, 3), np.float32)
        self.px[:] = np.array(BLACK if dark else HONEY, np.float32) / 255

    def over(self, layer, alpha=1.0):
        self.px = self.px * (1 - layer[..., 3:] * alpha) + layer[..., :3] * alpha

    def hexagon(self, t, x=540, y=270, r=232):
        """The big rounded cell behind the bee: a sixth of a turn per loop."""
        k = 2
        mask = np.zeros((H * k, W * k), np.uint8)
        a0 = TAU / 6 * t + TAU / 12
        inner, corner = r * 0.80, int(r * 0.20)
        pts = np.array([[(x + inner * math.cos(a0 + TAU * i / 6)) * k, (y + inner * math.sin(a0 + TAU * i / 6)) * k] for i in range(6)])
        pts = np.round(pts * 16).astype(np.int32)
        cv2.fillPoly(mask, [pts], 255, cv2.LINE_AA, 4)
        cv2.polylines(mask, [pts], True, 255, corner * 2 * k, cv2.LINE_AA, 4)
        m = cv2.resize(mask, (W, H), interpolation=cv2.INTER_AREA).astype(np.float32)[..., None] / 255
        colour = np.array(HONEY if self.dark else WHITE, np.float32) / 255
        self.px = self.px * (1 - m) + colour * m

    def put(self, im, x, y, scale=1.0, turn=0.0, sx=1.0, sy=1.0, pivot=(0.5, 0.5), alpha=1.0, shadow=True, clip=None):
        """pivot: which point of the picture lands on (x, y)."""
        if scale <= 0.01 or abs(sx) < 0.01:
            return
        h, w = im.shape[:2]
        c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
        a, b, d, e = c * sx * scale, -s * sy * scale, s * sx * scale, c * sy * scale
        px, py = pivot[0] * w, pivot[1] * h
        m = np.array([[a, b, x - a * px - b * py], [d, e, y - d * px - e * py]], np.float32)
        layer = cv2.warpAffine(im, m, (W, H), flags=cv2.INTER_CUBIC if scale > 0.7 else cv2.INTER_LINEAR)
        layer = np.clip(layer, 0, 1)
        if clip is not None:  # nothing below this line (soft)
            fade = np.clip((clip - np.arange(H, dtype=np.float32)) / 10, 0, 1)[:, None, None]
            layer = layer * fade
        if shadow:
            soft = cv2.GaussianBlur(cv2.resize(layer[..., 3], (W // 4, H // 4), interpolation=cv2.INTER_AREA), (0, 0), 4.5)
            soft = cv2.resize(soft, (W, H), interpolation=cv2.INTER_LINEAR)
            soft = np.roll(soft, 14, axis=0)[..., None] * (0.42 if self.dark else 0.24) * alpha
            self.px = self.px * (1 - soft)
        self.over(layer, alpha)

    def bee(self, act, t, x, y, scale=0.82, bob=9, sway=0):
        im = bee_frame(act, int(round(t * N)) % N)
        self.put(im, x + sway * wave(t, 1, 0.25), y + bob * wave(t, 1), scale)


# ------------------------------------------------------------------ scenes
def home(t):
    c = Card(False)
    c.hexagon(t, 500)
    c.put(prop("home-1", 250), 150, 520, 1, 5 * wave(t), pivot=(0.5, 1), sy=1 + 0.015 * wave(t, 2))
    c.bee("home", t, 500, 285)
    c.put(prop("home-2", 190), 880, 420, pop(t, 0.02, 0.50), 3 * wave(t, 2), pivot=(0.12, 0.95))
    beat = 1 + 0.035 * abs(wave(t, 4))
    c.put(prop("home-0", 290), 745, 275, pop(t, 0.36, 1.0) * beat, 2 * wave(t, 2, 0.2), pivot=(0.12, 0.98))
    return c


def download(t):
    c = Card(True)
    c.hexagon(t, 660)
    c.bee("download", t, 670, 265)
    hit = [0.36, 0.86]
    squash = sum(math.exp(-((t - h) / 0.05) * 1.6) * math.sin((t - h) * 62) for h in hit if t >= h)
    squash += math.exp(-((t + 1 - hit[1]) / 0.05) * 1.6) * math.sin((t + 1 - hit[1]) * 62)
    c.put(prop("download-0", 330), 235, 520, 1, 0, 1 + 0.07 * squash, 1 - 0.09 * squash, pivot=(0.5, 1))
    for h in hit:
        k = (t - (h - 0.34)) % 1.0 / 0.34
        if k < 1:
            c.put(prop("download-1", 210), 238, -110 + 460 * k**1.9, 1 - 0.32 * smooth((k - 0.7) / 0.3), 5 * wave(k), clip=318)
    return c


def news(t):
    c = Card(False)
    c.hexagon(t, 600)
    c.bee("news", t, 620, 275)
    shout = abs(wave(t, 3))
    c.put(prop("news-0", 300), 290, 330, 1 + 0.03 * shout, -8 + 4 * wave(t, 3), pivot=(0.6, 0.6))
    for i in range(3):
        k = (t * 3 + i / 3) % 1
        if i == 0:
            c.put(prop("news-3", 95), 92 - 46 * k, 268, 0.55 + 0.6 * k, 0, sx=-1, alpha=1 - k**2, shadow=False)
    c.put(prop("news-2", 215), 945, 425, 1, -6 + 4 * wave(t, 1, 0.3), pivot=(0.5, 0.6))
    c.put(prop("news-1", 120), 925, 150 + 10 * wave(t, 1, 0.5), 1 + 0.08 * wave(t, 2), 14 * wave(t))
    return c


ORBIT = [("skills-0", 122), ("skills-1", 128), ("skills-2", 138), ("skills-3", 128), ("skills-4", 134), ("skills-5", 128)]


def skills(t):
    """Two bee loops long: the tools go round once."""
    c = Card(True)
    c.hexagon((t * 2) % 1, 540)
    ring = []
    for i, (name, size) in enumerate(ORBIT):
        a = TAU * (t + i / 6)
        depth = math.sin(a)  # 1 in front
        ring.append((depth, name, size, 540 + 420 * math.cos(a), 285 + 128 * depth, a))
    ring.sort()
    drawn = False
    for depth, name, size, x, y, a in ring:
        if depth > 0 and not drawn:
            c.bee("skills", (t * 2) % 1, 540, 262, 0.74)
            drawn = True
        c.put(prop(name, size), x, y, 0.92 + 0.26 * depth, 9 * math.sin(2 * a))
    return c


def helping(t):
    c = Card(False)
    c.hexagon(t, 460)
    c.bee("help", t, 450, 275)
    c.put(prop("help-0", 320), 850, 420 + 6 * wave(t, 1, 0.3), 1, 3 * wave(t))
    k = pop(t, 0.03, 0.50)
    c.put(prop("help-1", 210), 855, 285, k, 10 * wave(t, 2), pivot=(0.5, 1))
    k = pop(t, 0.52, 0.99)
    if k > 0:
        glow = np.zeros((H, W), np.float32)
        cv2.circle(glow, (855, 150), int(max(100 * k, 1)), 1.0, -1, cv2.LINE_AA)
        glow = cv2.GaussianBlur(glow, (0, 0), 34)[..., None] * (0.72 + 0.12 * wave(t, 6))
        c.px = c.px * (1 - glow) + glow
    c.put(prop("help-2", 215), 855, 285, k, 4 * wave(t, 2), pivot=(0.5, 1), shadow=False)
    return c


def feedback(t):
    c = Card(True)
    c.hexagon(t, 680)
    c.bee("feedback", t, 690, 275)
    c.put(prop("feedback-0", 330), 250, 360 + 5 * wave(t, 1, 0.2), 1, -5 + 2 * wave(t))
    for i, (dx, size) in enumerate(((-90, 74), (10, 98), (95, 62))):
        k = (t + i / 3) % 1
        c.put(prop("feedback-2", size), 250 + dx + 14 * wave(k, 1.5), 270 - 250 * k, back(k / 0.18) * (1 - smooth((k - 0.75) / 0.25)), 12 * wave(k, 1.5), shadow=False)
    c.put(prop("feedback-1", 215), 300 + 58 * wave(t, 2), 365 + 9 * wave(t, 6), 1, 5 * wave(t, 6, 0.2), pivot=(0.02, 0.98))
    return c


def sent(t):
    c = Card(False)
    c.hexagon(t, 470)
    for i, (y, size, turns) in enumerate(((105, 190, 1), (430, 250, 1), (255, 130, 1))):
        x = W + 200 - ((t * turns + i * 0.37) % 1) * (W + 400)
        c.put(prop("sent-2", size), x, y, 1, 0, alpha=0.96, shadow=i != 2)
    c.bee("sent", t, 430, 300, 0.80, 12, 10)
    c.put(prop("sent-0", 270), 845 + 16 * wave(t, 1, 0.1), 205 + 18 * wave(t, 1, 0.45), 1, -4 + 6 * wave(t, 1, 0.2))
    c.put(prop("sent-1", 128), 905, 405, pop(t, 0.18, 0.96), -8 + 8 * smooth((t - 0.18) / 0.15))
    return c


def think(t):
    c = Card(True)
    c.hexagon(t, 540, 238, 208)
    turn = 45 * t * 2
    c.put(prop("think-0", 250), 165, 225, 1, turn)
    c.put(prop("think-1", 170), 250, 400, 1, -turn * 1 + 11)
    c.put(prop("think-1", 210), 925, 215, 1, -turn)
    c.put(prop("think-0", 165), 850, 392, 1, turn + 14)
    c.bee("think", t, 540, 240, 0.76)
    for i in range(3):
        k = max(0.0, math.sin(TAU * (t * 2 - i * 0.14))) ** 1.5
        c.put(prop("think-3", 58), 540 + (i - 1) * 70, 502 - 18 * k, 1, 0, shadow=False)
        c.put(prop("think-2", 58), 540 + (i - 1) * 70, 502 - 18 * k, 1, 0, alpha=k, shadow=False)
    return c


def reply(t):
    c = Card(False)
    c.hexagon(t, 540)
    ring = math.exp(-3.2 * t) * math.sin(TAU * 6 * t) + math.exp(-3.2 * (t + 1)) * math.sin(TAU * 6 * t)
    c.put(prop("reply-0", 230), 175, 120, 1, 26 * ring, pivot=(0.5, 0.05))
    c.bee("reply", t, 540, 285)
    hop = abs(wave(t, 1)) ** 0.8
    c.put(prop("reply-1", 285), 890, 505 - 46 * hop, 1, 3 * wave(t), 1 - 0.03 * hop, 1 + 0.04 * hop, pivot=(0.5, 1))
    for i in range(3):
        k = (t + i / 3) % 1
        c.put(prop("news-1", 62), 890 + (i - 1) * 66 + 10 * wave(k, 2), 215 - 170 * k, back(k / 0.2) * (1 - smooth((k - 0.7) / 0.3)), 14 * wave(k, 2), shadow=False)
    return c


def settings(t):
    c = Card(True)
    c.hexagon(t, 440)
    c.bee("settings", t, 440, 270)
    c.put(prop("settings-1", 300), 860, 385 + 6 * wave(t), 1, 3 * wave(t, 1, 0.2))
    # The switch turns over around its own axis: on, off, on.
    flip = 1 - 2 * smooth((t - 0.20) / 0.12) + 2 * smooth((t - 0.70) / 0.12)
    c.put(prop("settings-0", 250), 855, 150, 1, -4, sx=flip if abs(flip) > 0.02 else 0.02)
    c.put(prop("settings-2", 200), 150, 420, 1, 24 * wave(t, 2), pivot=(0.72, 0.8))
    return c


def tickets(t):
    c = Card(False)
    c.hexagon(t, 660)
    c.bee("tickets", t, 670, 270)
    c.put(prop("feedback-3", 400), 240, 300 + 7 * wave(t, 1, 0.3), 1, -5 + 2 * wave(t))
    c.put(prop("sent-1", 125), 385, 435, pop(t, 0.12, 0.94), -10 + 10 * smooth((t - 0.12) / 0.15))
    c.put(prop("home-2", 150), 960, 150 + 8 * wave(t), 1, 4 * wave(t, 2))
    return c


def admin(t):
    c = Card(True)
    c.hexagon(t, 540)
    grow = 0.80 + 0.20 * smooth(0.5 + 0.5 * wave(t, 1, -0.25))
    c.put(prop("settings-3", 290), 175, 460, 1, 0, 1, grow, pivot=(0.5, 1))
    c.bee("admin", t, 540, 300)
    c.put(prop("settings-4", 175), 540 + 5 * wave(t), 118 + 13 * wave(t, 1, -0.04), 1, 5 * wave(t))
    c.put(prop("news-1", 150), 910, 200 + 12 * wave(t, 1, 0.4), 1 + 0.06 * wave(t, 2), 14 * wave(t))
    c.put(prop("feedback-0", 190), 905, 410 + 8 * wave(t, 1, 0.1), 1, 5 * wave(t))
    return c


SCENES = {
    "home": home, "download": download, "news": news, "skills": skills, "help": helping, "feedback": feedback,
    "sent": sent, "think": think, "reply": reply, "settings": settings, "tickets": tickets, "admin": admin,
}


def render(name):
    frames = N * 2 if name == "skills" else N
    draw = SCENES[name]
    if STILL:
        rows = [np.hstack([(np.clip(draw(t).px, 0, 1) * 255).astype(np.uint8)[::2, ::2] for t in ts]) for ts in ((0.12, 0.4), (0.62, 0.86))]
        cv2.imwrite(f"{OUT}/{name}.png", np.vstack(rows))
        return name
    ff = subprocess.Popen(
        ["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "bgr24", "-s", f"{W}x{H}", "-r", str(FPS), "-i", "-",
         "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p", "-c:v", "libx264", "-preset", "veryslow", "-crf", "21",
         "-tune", "animation", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-movflags", "+faststart", "-an",
         f"{OUT}/{name}.mp4"],
        stdin=subprocess.PIPE,
    )
    for i in range(frames):
        ff.stdin.write((np.clip(draw(i / frames).px, 0, 1) * 255 + 0.5).astype(np.uint8).tobytes())
    ff.stdin.close()
    if ff.wait():
        raise RuntimeError(name)
    return f"{name} {os.path.getsize(f'{OUT}/{name}.mp4') // 1024} KB"


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    picked = [a for a in sys.argv[3:] if not a.startswith("--")]
    names = picked[0].split(",") if picked else list(SCENES)
    cv2.setNumThreads(2)
    with ProcessPoolExecutor(4) as pool:
        for line in pool.map(render, names):
            print(line, flush=True)
