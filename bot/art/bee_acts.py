"""The bee's acting for the bot's animations: one seamless loop per screen.

  blender -b --factory-startup -P bot/art/bee_acts.py -- <act|all> <out dir> [samples] [step]

The model, materials and light rigs come from the landing (site/next/art/bee.py),
so the bee is the same everywhere. Frames are transparent PNG; `compose.py`
puts them together with the Codex props.
"""
import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
MODEL = os.path.join(HERE, "..", "..", "site", "next", "art", "bee.py")
own = sys.argv[sys.argv.index("--") + 1 :]
ACT, DEST = own[0], own[1]
QUALITY = int(own[2]) if len(own) > 2 else 32
STEP = int(own[3]) if len(own) > 3 else 1
sys.argv = ["blender", "--", "rest", DEST]
source = open(MODEL, encoding="utf-8").read().split('SHOTS = {"hero"')[0]
exec(compile(source, MODEL, "exec"))

N = 96  # 3.2 s at 30 fps, twelve wing beats
TAU = math.tau


def honey_card():
    """For the yellow cards: neutral light, so black stays black and white stays white."""
    sky.inputs[0].default_value = (1.0, 0.86, 0.55, 1)
    sky.inputs[1].default_value = 0.28
    area("key", (-4, -7, 6), (0, 0, 0), 3, 950)
    area("fill", (5, -7, 1), (0, 0, 0), 4, 260)
    area("rim", (5, 4, 5), (0, 0, 0), 3, 900)
    area("strip", (-6, -2, 2), (0, 0, 0), 0.6, 420, size_y=5)


def wave(t, turns=1, shift=0.0):
    return math.sin(TAU * (t * turns + shift))


def bump(t, a, b):
    """0 outside [a, b], a smooth hill inside."""
    return math.sin(math.pi * (t - a) / (b - a)) ** 2 if a < t < b else 0.0


def blink(t, *moments):
    return max([0.0] + [bump(t, m, m + 0.055) ** 0.5 for m in moments])


def cam_at(azimuth, height=0.6, distance=10.2, target=(0, 0.1, 0.25), lens=50, roll=0.0):
    a = math.radians(azimuth)
    c = V(target)
    look(c + V((math.sin(a) * distance, -math.cos(a) * distance, height)), c, lens, math.radians(roll))


def body(t, pitch=0.0, yaw=0.0, roll=0.0):
    root.rotation_euler = Euler([math.radians(x) for x in (pitch, roll, yaw)], "XYZ")


def face(pitch=0.0, yaw=0.0, roll=0.0, look_x=0.0, look_z=0.0, squint=0.0):
    head.rotation_euler = Euler([math.radians(x) for x in (pitch, roll, yaw)], "XYZ")
    eyes.location = HOME[eyes] + V((look_x, 0.02 * abs(look_x) / 0.1, look_z))
    eyes.scale = (1 + 0.25 * squint, 1, max(1 - squint, 0.07))


def alive(t):
    flap(t * 12, 0.95)
    antennae.rotation_euler = Euler((math.radians(4 * wave(t, 2)), math.radians(3 * wave(t, 1, 0.2)), 0), "XYZ")
    for leg, side, i in legs:
        leg.rotation_euler = Euler((math.radians(4 * wave(t, 1, 0.12 * i)), 0, 0), "XYZ")
    abdomen.rotation_euler = Euler((math.radians(-13 + 3 * wave(t, 1, 0.3)), 0, 0), "XYZ")


def home(t):
    cam_at(-26, 0.9)
    body(t, 2 * wave(t), 5 * wave(t))
    face(0, 6 * wave(t, 1, 0.1), 9 * wave(t), 0.05 * wave(t), 0, blink(t, 0.30, 0.38, 0.82))


def download(t):
    cam_at(16, 2.0)
    body(t, 9 + 2 * wave(t), -4)
    face(16 + 5 * wave(t), 8, 0, 0.05, -0.09, blink(t, 0.55))


def news(t):
    cam_at(38, 0.8)
    body(t, 2 * wave(t, 2), 3 * wave(t))
    face(6 * wave(t, 2), 4 * wave(t), 5 * wave(t), 0.02, 0.02, 0.35 * bump(t, 0.2, 0.7))


def skills(t):
    cam_at(0, 0.5)
    body(t, 0, 5 * wave(t, 1, 0.25))
    face(5 * wave(t), 14 * wave(t, 1, 0.25), 0, 0.10 * wave(t, 1, 0.25), 0.09 * wave(t), blink(t, 0.62))


def helping(t):
    cam_at(-34, 0.7)
    body(t, 2, 3 * wave(t))
    face(-3, 2, 13 + 5 * wave(t), 0.04, 0.05 * wave(t), blink(t, 0.40, 0.47))


def feedback(t):
    cam_at(30, 0.9)
    body(t, 4, 2 * wave(t))
    face(8 + 7 * wave(t, 2), 0, -4 * wave(t), -0.04, -0.05, blink(t, 0.7))


def sent(t):
    cam_at(-58, 0.3, 11)
    body(t, -13 + 4 * wave(t), 0, 4 * wave(t, 1, 0.2))
    face(-6, 6, 0, 0.05, 0.06, 0.45 * bump(t, 0.1, 0.8))


def think(t):
    cam_at(0, 0.2, 8.6, (0, 0, 0.35))
    body(t, -3, 2 * wave(t))
    face(-7 + 2 * wave(t, 2), 7 * wave(t), 5 * wave(t), 0.13 * wave(t), 0.10, 0.25 + 0.2 * wave(t, 2))


def reply(t):
    cam_at(-18, 0.6)
    body(t, 3 * wave(t, 2), 3 * wave(t))
    face(-4 * wave(t, 2), 0, 11 * wave(t, 2, 0.12), 0, 0.03, 0.30 + 0.25 * wave(t, 2))


def settings(t):
    cam_at(-30, 1.2)
    body(t, 3, 2 * wave(t))
    face(6, 5, 4 * wave(t), 0.06, -0.06 + 0.05 * wave(t), blink(t, 0.25, 0.75))


def tickets(t):
    cam_at(26, 1.4)
    body(t, 6, 2 * wave(t))
    face(13, 0, 3 * wave(t), 0.09 * wave(t, 2), -0.08, blink(t, 0.5))


def admin(t):
    cam_at(0, -1.0, 9.8)
    body(t, -2, 3 * wave(t))
    face(-3 + 3 * wave(t), 5 * wave(t), 0, 0.04 * wave(t), 0, blink(t, 0.45))


ACTS = {
    "home": (home, honey_card), "download": (download, dark_studio), "news": (news, honey_card),
    "skills": (skills, dark_studio), "help": (helping, honey_card), "feedback": (feedback, dark_studio),
    "sent": (sent, honey_card), "think": (think, dark_studio), "reply": (reply, honey_card),
    "settings": (settings, dark_studio), "tickets": (tickets, honey_card), "admin": (admin, dark_studio),
}

r = scene.render
r.engine = "CYCLES"
prefs = bpy.context.preferences.addons["cycles"].preferences
prefs.compute_device_type = "OPTIX"
prefs.get_devices()
for d in prefs.devices:
    d.use = d.type == "OPTIX"
scene.cycles.device = "GPU"
scene.cycles.samples = QUALITY
scene.cycles.use_denoising = True
scene.cycles.denoiser = "OPTIX"
scene.cycles.max_bounces = 6
scene.cycles.transparent_max_bounces = 12
r.film_transparent = True
r.use_persistent_data = True
r.resolution_x, r.resolution_y, r.resolution_percentage = 900, 660, 100
r.image_settings.file_format = "PNG"
r.image_settings.color_mode = "RGBA"
r.image_settings.compression = 15
scene.view_settings.view_transform = "Standard"
scene.view_settings.look = "None"

for name in ACTS if ACT == "all" else ACT.split(","):
    pose, studio = ACTS[name]
    for lamp in [o for o in scene.objects if o.type == "LIGHT"]:
        bpy.data.objects.remove(lamp)
    sky.inputs[1].default_value = 1.0
    studio()
    if studio is dark_studio:
        # The black shell has to read on a black card.
        area("rim-left", (-6, 3, 3), (0, 0, 0), 1.2, 700, size_y=5)
        area("front", (2, -9, 5), (0, 0, 0), 4, 260)
    for f in range(0, N, STEP):
        path = f"{DEST}/{name}/{f:03d}.png"
        if os.path.exists(path):
            continue
        t = f / N
        alive(t)
        pose(t)
        r.filepath = path
        bpy.ops.render.render(write_still=True)
