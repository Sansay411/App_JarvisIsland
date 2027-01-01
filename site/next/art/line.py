"""The line of Jarvis's voice: one stroke that writes the word, then straightens into a wave.
Shared by film.py (Blender) and the quick 2D preview. Units: x-height = 1."""
import numpy as np

# One continuous stroke, written by hand: x, y, z (z only keeps crossings apart).
WORD = [
    (-0.66, 0.40, 0.0), (-0.34, 0.68, 0.0), (0.04, 0.98, 0.02), (0.32, 1.02, 0.05), (0.40, 0.72, 0.08),
    (0.36, 0.10, 0.10), (0.28, -0.55, 0.12), (0.06, -1.12, 0.10), (-0.34, -1.36, 0.0), (-0.68, -1.16, -0.12),
    (-0.60, -0.80, -0.22), (-0.14, -0.44, -0.24), (0.42, -0.10, -0.24), (0.90, 0.28, -0.22),
    # a
    (1.38, 0.74, -0.18), (1.70, 0.98, -0.10), (1.40, 1.08, 0.02), (1.02, 0.86, 0.10), (0.88, 0.44, 0.14), (1.04, 0.04, 0.16), (1.40, 0.00, 0.16),
    (1.70, 0.34, 0.24), (1.87, 0.76, 0.30), (1.95, 1.02, 0.24), (1.98, 1.13, 0.0), (2.01, 1.00, -0.25), (2.01, 0.68, -0.30), (2.00, 0.32, -0.24), (2.08, 0.05, -0.12), (2.34, 0.00, -0.06),
    # r
    (2.62, 0.32, 0.0), (2.78, 0.84, 0.04), (2.88, 1.24, 0.06), (3.08, 1.20, 0.06), (3.24, 0.98, 0.04), (3.50, 0.94, 0.02), (3.60, 0.66, 0.0),
    (3.60, 0.26, 0.0), (3.80, -0.02, -0.02),
    # v
    (4.10, 0.16, 0.0), (4.28, 0.62, 0.02), (4.42, 1.02, 0.04), (4.64, 1.00, 0.05), (4.78, 0.56, 0.05), (4.92, 0.06, 0.04), (5.12, 0.04, 0.02),
    (5.28, 0.52, 0.0), (5.44, 1.02, -0.02), (5.66, 1.12, -0.02), (5.86, 0.98, 0.0),
    # i
    (6.12, 1.00, 0.02), (6.24, 0.78, 0.03), (6.24, 0.34, 0.04), (6.38, 0.02, 0.02), (6.66, 0.02, 0.0),
    # s
    (6.92, 0.36, -0.02), (7.12, 0.86, -0.04), (7.28, 1.20, -0.04), (7.44, 0.94, 0.0), (7.66, 0.58, 0.04), (7.70, 0.18, 0.08),
    (7.42, -0.06, 0.12), (7.06, 0.04, 0.16),
]
DOTS = [(0.42, 1.60), (6.24, 1.60)]  # over j and i: his eyes
N = 900


def spline(points, n=N):
    """Centripetal Catmull-Rom, resampled to even steps along the line."""
    p = np.array(points, float)
    p = np.vstack([2 * p[0] - p[1], p, 2 * p[-1] - p[-2]])
    out = []
    for a, b, c, d in zip(p, p[1:], p[2:], p[3:]):
        t0 = 0.0
        t1 = t0 + np.linalg.norm(b - a) ** 0.5
        t2 = t1 + np.linalg.norm(c - b) ** 0.5
        t3 = t2 + np.linalg.norm(d - c) ** 0.5
        t = np.linspace(t1, t2, 40, endpoint=False)[:, None]
        A1 = (t1 - t) / (t1 - t0) * a + (t - t0) / (t1 - t0) * b
        A2 = (t2 - t) / (t2 - t1) * b + (t - t1) / (t2 - t1) * c
        A3 = (t3 - t) / (t3 - t2) * c + (t - t2) / (t3 - t2) * d
        B1 = (t2 - t) / (t2 - t0) * A1 + (t - t0) / (t2 - t0) * A2
        B2 = (t3 - t) / (t3 - t1) * A2 + (t - t1) / (t3 - t1) * A3
        out.append((t2 - t) / (t2 - t1) * B1 + (t - t1) / (t2 - t1) * B2)
    return even(smooth(even(np.vstack([*out, p[-2:-1]]), n), 9), n)


def relax(p, least, rounds=400):
    """Round off bends tighter than `least`, or a tube along the line would cut into itself."""
    p = p.copy()
    for _ in range(rounds):
        a, b = p[1:-1] - p[:-2], p[2:] - p[1:-1]
        la, lb = np.linalg.norm(a, axis=1), np.linalg.norm(b, axis=1)
        bend = np.linalg.norm(b / lb[:, None] - a / la[:, None], axis=1) / ((la + lb) / 2)
        tight = np.clip(bend * least - 1, 0, 1)
        if tight.max() < 0.02:
            break
        tight = np.convolve(tight, np.hanning(15), "same").clip(0, 1)[:, None]
        p[1:-1] += tight * 0.5 * ((p[:-2] + p[2:]) / 2 - p[1:-1])
        p = even(p, len(p))
    return p


def even(p, n=N):
    s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))]
    u = np.linspace(0, s[-1], n)
    return np.stack([np.interp(u, s, p[:, i]) for i in range(p.shape[1])], 1)


def smooth(p, k):
    if k < 2:
        return p
    w = np.hanning(k + 2)[1:-1]
    w /= w.sum()
    q = np.vstack([2 * p[0] - p[k:0:-1], p, 2 * p[-1] - p[-2 : -k - 2 : -1]])
    return np.stack([np.convolve(q[:, i], w, "same") for i in range(p.shape[1])], 1)[k:-k]


if __name__ == "__main__":
    from PIL import Image, ImageDraw

    w = relax(spline(WORD), 0.172, 90)
    S, W, H = 160, 1560, 760
    im = Image.new("RGB", (W, H), "#dcebf9")
    d = ImageDraw.Draw(im)
    at = lambda x, y: (200 + x * S, 420 - y * S)
    R = 0.172 * S
    for i, (x, y, z) in enumerate(w):
        X, Y = at(x, y)
        c = (30 + int(120 * i / N), 100 + int(60 * i / N), 255)
        d.ellipse((X - R, Y - R, X + R, Y + R), fill=c)
    for x, y, _ in WORD:
        X, Y = at(x, y)
        d.ellipse((X - 3, Y - 3, X + 3, Y + 3), fill="white")
    for x, y in DOTS:
        X, Y = at(x, y)
        d.ellipse((X - R * 0.95, Y - R * 1.3, X + R * 0.95, Y + R * 1.3), fill="black")
    im.save("line.png")
    print("length", np.linalg.norm(np.diff(w, axis=0), axis=1).sum())
