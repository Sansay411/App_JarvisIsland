"""Cuts the Codex sprite sheets into single props: <sheets dir> <out dir>.

Codex leaves a faint halo in the alpha channel, so everything below half
opacity is dropped and the edge is rebuilt. Parts that belong together (the
rays of a sound burst, the waves of a loudspeaker) are joined by distance.
"""
import glob
import os
import sys

import cv2
import numpy as np

src, dst = sys.argv[1:3]
os.makedirs(dst, exist_ok=True)
JOIN = {"news": 49, "skills": 45, "settings": 25}
for path in sorted(glob.glob(f"{src}/*.png")):
    name = os.path.basename(path)[:-4]
    im = cv2.imdecode(np.fromfile(path, np.uint8), cv2.IMREAD_UNCHANGED)
    a = np.clip((im[..., 3].astype(np.float32) - 140) / 100, 0, 1)
    im[..., 3] = (a * 255).astype(np.uint8)
    solid = (a > 0.4).astype(np.uint8)
    k = JOIN.get(name, 13)
    near = cv2.dilate(solid, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (k, k)))
    n, label = cv2.connectedComponents(near)
    boxes = []
    for i in range(1, n):
        m = (label == i) & (solid > 0)
        if m.sum() < 2500:
            continue
        ys, xs = np.where(m)
        boxes.append((ys.min(), ys.max(), xs.min(), xs.max(), i))
    # Reading order: rows first, then left to right.
    h = im.shape[0]
    boxes.sort(key=lambda b: (round((b[0] + b[1]) / 2 / h * 2.2), b[2]))
    for j, (y0, y1, x0, x1, i) in enumerate(boxes):
        y0, x0 = max(y0 - 4, 0), max(x0 - 4, 0)
        part = im[y0 : y1 + 5, x0 : x1 + 5].copy()
        part[..., 3] = np.where(label[y0 : y1 + 5, x0 : x1 + 5] == i, part[..., 3], 0)
        cv2.imencode(".png", part)[1].tofile(f"{dst}/{name}-{j}.png")
    print(name, len(boxes))
