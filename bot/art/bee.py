"""The Jarvis bee: model, light and every render the landing uses.

  blender -b --factory-startup -P art/bee.py -- <shot> <out dir> [first] [last] [scale] [samples]

Shots: hero (idle wing loop), dive (camera goes from the side into the visor),
parts (the bee comes apart), rest (still for the download section).
The bee looks along -Y, up is +Z. Colours are the project's own: honey, white, black.
"""
import math
import random
import sys

import bpy
from mathutils import Euler, Matrix, Vector

args = sys.argv[sys.argv.index("--") + 1 :]
SHOT, OUT = args[0], args[1]
FIRST = int(args[2]) if len(args) > 2 else 0
LAST = int(args[3]) if len(args) > 3 else 0
SCALE = int(args[4]) if len(args) > 4 else 100
SAMPLES = int(args[5]) if len(args) > 5 else 96

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
V = Vector


# ---------------------------------------------------------------- materials
def material(name, color, rough=0.4, metal=0.0, coat=0.0, emit=0.0, **extra):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*color, 1)
    b.inputs["Roughness"].default_value = rough
    b.inputs["Metallic"].default_value = metal
    b.inputs["Coat Weight"].default_value = coat
    b.inputs["Coat Roughness"].default_value = 0.08
    if emit:
        b.inputs["Emission Color"].default_value = (*color, 1)
        b.inputs["Emission Strength"].default_value = emit
    for key, value in extra.items():
        b.inputs[key.replace("_", " ")].default_value = value
    return m


HONEY = (1.0, 0.52, 0.0)  # #ffc700 after the view transform and light
honey = material("honey", HONEY, 0.32, coat=0.7)
satin = material("satin", (0.006, 0.006, 0.0065), 0.34, coat=0.2)
rubber = material("rubber", (0.02, 0.02, 0.021), 0.62)
glass = material("visor", (0.002, 0.002, 0.002), 0.06, coat=1.0)
steel = material("steel", (0.62, 0.62, 0.64), 0.24, metal=1.0)
white = material("white", (0.86, 0.86, 0.86), 0.35, coat=0.4)
light = material("eyes", (1.0, 0.571, 0.0), 0.4, emit=1.0)  # exactly #ffc700 on screen
light.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0, 0, 0, 1)
light.node_tree.nodes["Principled BSDF"].inputs["Specular IOR Level"].default_value = 0
fur = material("fur", (1.0, 0.60, 0.015), 0.55)

wing_mat = bpy.data.materials.new("wing")
wing_mat.use_nodes = True
nt = wing_mat.node_tree
nt.nodes.clear()
out = nt.nodes.new("ShaderNodeOutputMaterial")
mix = nt.nodes.new("ShaderNodeMixShader")
clear = nt.nodes.new("ShaderNodeBsdfTransparent")
clear.inputs[0].default_value = (0.93, 0.93, 0.93, 1)
gloss = nt.nodes.new("ShaderNodeBsdfPrincipled")
gloss.inputs["Base Color"].default_value = (0.9, 0.9, 0.92, 1)
gloss.inputs["Roughness"].default_value = 0.16
fres = nt.nodes.new("ShaderNodeLayerWeight")
fres.inputs[0].default_value = 0.32
ramp = nt.nodes.new("ShaderNodeMapRange")
ramp.inputs["To Min"].default_value = 0.14
ramp.inputs["To Max"].default_value = 0.8
nt.links.new(fres.outputs["Facing"], ramp.inputs["Value"])
nt.links.new(ramp.outputs[0], mix.inputs[0])
nt.links.new(clear.outputs[0], mix.inputs[1])
nt.links.new(gloss.outputs[0], mix.inputs[2])
nt.links.new(mix.outputs[0], out.inputs[0])


# ---------------------------------------------------------------- geometry
root = bpy.data.objects.new("bee", None)
scene.collection.objects.link(root)


def group(name, at=(0, 0, 0), parent=root):
    o = bpy.data.objects.new(name, None)
    o.location = at
    o.parent = parent
    scene.collection.objects.link(o)
    return o


def mesh(name, verts, faces, mat, parent, smooth=True, bevel=0.0, subdiv=0):
    me = bpy.data.meshes.new(name)
    me.from_pydata([tuple(v) for v in verts], [], faces)
    me.update()
    me.materials.append(mat)
    if smooth:
        me.shade_smooth()
    o = bpy.data.objects.new(name, me)
    o.parent = parent
    scene.collection.objects.link(o)
    if bevel:
        b = o.modifiers.new("bevel", "BEVEL")
        b.width, b.segments, b.limit_method, b.angle_limit = bevel, 4, "ANGLE", math.radians(35)
        o.modifiers.new("normals", "WEIGHTED_NORMAL")
    if subdiv:
        s = o.modifiers.new("subdiv", "SUBSURF")
        s.levels = s.render_levels = subdiv
    return o


def lathe(name, profile, mat, parent, steps=128):
    """Turns [(y, radius), ...] around the Y axis."""
    verts, faces = [], []
    for y, r in profile:
        for i in range(steps):
            a = math.tau * i / steps
            verts.append((math.cos(a) * r, y, math.sin(a) * r))
    for j in range(len(profile) - 1):
        for i in range(steps):
            k = (i + 1) % steps
            faces.append((j * steps + i, (j + 1) * steps + i, (j + 1) * steps + k, j * steps + k))
    return mesh(name, verts, faces, mat, parent)


def superellipsoid(name, size, e1, e2, mat, parent, at=(0, 0, 0), n=96):
    """size: half extents; e < 1 makes it boxier."""
    power = lambda c, e: math.copysign(abs(c) ** e, c)
    verts, faces = [], []
    for j in range(n + 1):
        v = -math.pi / 2 + math.pi * j / n
        for i in range(2 * n):
            u = -math.pi + math.tau * i / (2 * n)
            verts.append(
                (
                    at[0] + size[0] * power(math.cos(v), e1) * power(math.cos(u), e2),
                    at[1] + size[1] * power(math.sin(v), e1),
                    at[2] + size[2] * power(math.cos(v), e1) * power(math.sin(u), e2),
                )
            )
    w = 2 * n
    for j in range(n):
        for i in range(w):
            k = (i + 1) % w
            faces.append((j * w + i, (j + 1) * w + i, (j + 1) * w + k, j * w + k))
    return mesh(name, verts, faces, mat, parent)


def tube(name, points, radii, mat, parent, order=4):
    cu = bpy.data.curves.new(name, "CURVE")
    cu.dimensions, cu.bevel_depth, cu.bevel_resolution, cu.resolution_u = "3D", 1.0, 8, 24
    cu.use_fill_caps = True
    s = cu.splines.new("NURBS")
    s.points.add(len(points) - 1)
    for p, co, r in zip(s.points, points, radii):
        p.co, p.radius = (*co, 1), r
    s.use_endpoint_u, s.order_u = True, min(order, len(points))
    cu.materials.append(mat)
    o = bpy.data.objects.new(name, cu)
    o.parent = parent
    scene.collection.objects.link(o)
    return o


def ball(name, at, r, mat, parent):
    return superellipsoid(name, (r, r, r), 1, 1, mat, parent, at, n=24)


# Head: the shell, a black glass visor (the island itself) and two eyes.
head = group("head", (0, -1.42, 0.10))
superellipsoid("head-shell", (0.86, 0.56, 0.66), 0.72, 0.72, satin, head)
superellipsoid("head-band", (0.875, 0.10, 0.675), 0.35, 0.72, honey, head, (0, 0.12, 0))
superellipsoid("visor", (0.70, 0.30, 0.45), 0.55, 0.62, glass, head, (0, -0.36, 0.0))
eyes = group("eyes", (0, -0.655, 0.02), head)
for side in (-1, 1):
    superellipsoid("eye", (0.072, 0.03, 0.155), 0.9, 0.95, light, eyes, (side * 0.235, 0, 0), n=48)
antennae = group("antennae", (0, 0, 0), head)
for side in (-1, 1):
    tube(
        "antenna",
        [(side * 0.27, -0.1, 0.58), (side * 0.33, -0.2, 0.92), (side * 0.46, -0.5, 1.20), (side * 0.60, -0.92, 1.16)],
        [0.036, 0.030, 0.026, 0.026],
        satin,
        antennae,
    )
    superellipsoid("tip", (0.075, 0.075, 0.075), 1, 1, honey, antennae, (side * 0.60, -0.93, 1.16), n=32)
    lathe("socket", [(-0.03, 0.0), (-0.03, 0.085), (0.03, 0.085), (0.03, 0.0)], steel, antennae).matrix_local = (
        Matrix.Translation((side * 0.27, -0.1, 0.60)) @ Matrix.Rotation(math.pi / 2, 4, "X")
    )

# Thorax: a velvet collar over a dark body.
thorax = group("thorax", (0, -0.12, 0.05))
body = superellipsoid("thorax-body", (0.80, 0.74, 0.76), 0.9, 0.95, rubber, thorax)
velvet = superellipsoid("velvet", (0.79, 0.73, 0.75), 0.9, 0.95, fur, thorax, n=48)
velvet.data.materials.append(fur)
ps = velvet.modifiers.new("fur", "PARTICLE_SYSTEM").particle_system.settings
ps.type, ps.count, ps.hair_length, ps.hair_step = "HAIR", 9000, 0.17, 4
ps.child_type, ps.rendered_child_count, ps.child_length = "INTERPOLATED", 14, 1.0
ps.child_radius, ps.roughness_1, ps.roughness_2, ps.roughness_endpoint = 0.08, 0.012, 0.03, 0.02
ps.root_radius, ps.tip_radius, ps.radius_scale = 0.55, 0.10, 0.012
ps.render_step = 4
ps.brownian_factor = 0.012
velvet.show_instancer_for_render = True

# Core: what sits between the thorax and the abdomen when the bee is apart.
core = group("core", (0, 0.42, 0.0))
superellipsoid("core-light", (0.27, 0.27, 0.27), 1, 1, light, core, n=48)
for i, y in enumerate((-0.24, 0.0, 0.24)):
    r = (0.36, 0.42, 0.36)[i]
    lathe("core-ring", [(y - 0.035, r - 0.05), (y - 0.035, r), (y + 0.035, r), (y + 0.035, r - 0.05), (y - 0.035, r - 0.05)], steel, core).modifiers.new("b", "BEVEL").width = 0.01
for i in range(6):
    a = math.tau * i / 6
    tube("core-rod", [(math.cos(a) * 0.36, -0.27, math.sin(a) * 0.36), (math.cos(a) * 0.36, 0.27, math.sin(a) * 0.36)], [0.018, 0.018], satin, core)

# Abdomen: telescoping shells, black and honey in turn.
abdomen = group("abdomen", (0, 0.62, 0.02))
abdomen.rotation_euler = (math.radians(-13), 0, 0)
SHAPE = [(0, 0.50), (0.14, 0.74), (0.32, 0.90), (0.50, 0.90), (0.68, 0.74), (0.84, 0.48), (1.0, 0.13)]
LENGTH = 2.35


def radius(t):
    for (a, ra), (b, rb) in zip(SHAPE, SHAPE[1:]):
        if t <= b:
            k = (t - a) / (b - a)
            i = SHAPE.index((a, ra))
            before = SHAPE[max(i - 1, 0)]
            after = SHAPE[min(i + 2, len(SHAPE) - 1)]
            m0 = (rb - before[1]) / (b - before[0]) * (b - a)
            m1 = (after[1] - ra) / (after[0] - a) * (b - a)
            return (2 * k**3 - 3 * k**2 + 1) * ra + (k**3 - 2 * k**2 + k) * m0 + (3 * k**2 - 2 * k**3) * rb + (k**3 - k**2) * m1
    return SHAPE[-1][1]


CUTS = [0, 0.17, 0.35, 0.53, 0.70, 0.86, 1.0]
segments = []
for n, (a, b) in enumerate(zip(CUTS, CUTS[1:])):
    seg = group(f"segment-{n}", (0, a * LENGTH, 0), abdomen)
    span, c = (b - a) * LENGTH, 0.045
    ring = []
    ys = [i / 14 for i in range(15)]
    outer = [(c + k * (span - 2 * c), radius(a + (b - a) * k) + 0.022 * (1 - k)) for k in ys]
    r0, r1 = outer[0][1], outer[-1][1]
    arc = [math.pi / 2 * i / 6 for i in range(7)]
    front = [(c - c * math.sin(math.pi / 2 - x) , r0 - c + c * math.sin(x)) for x in arc]
    back = [(span - c + c * math.sin(x), r1 - c + c * math.cos(x)) for x in arc]
    ring = [(0.10, 0.0), (0.10, max(r0 - 0.16, 0.02)), (0.0, max(r0 - 0.15, 0.03))] + front + outer[1:-1] + back
    ring += [(span, max(r1 - 0.15, 0.02)), (span - 0.10, max(r1 - 0.16, 0.01)), (span - 0.10, 0.0)]
    lathe("shell", ring, honey if n % 2 else satin, seg)
    segments.append(seg)
tail = group("tail", (0, LENGTH - 0.02, 0), abdomen)
lathe("sting", [(0, 0.0), (0, 0.075), (0.10, 0.06), (0.34, 0.006), (0.35, 0.0)], steel, tail)

# Honeycomb plate: hidden inside, shown when apart.
comb = group("comb", (0, 0.40, 0), abdomen)
hexes = []
for q in range(-3, 4):
    for r in range(-3, 4):
        if abs(q + r) <= 3:
            hexes.append((0.155 * (q + r / 2) * 1.0, 0.155 * r * math.sqrt(3) / 2, abs(q) + abs(r) + abs(q + r)))
random.seed(7)
for x, z, ringno in hexes:
    lit = random.random() < 0.38
    depth = 0.07 if lit else 0.045
    vs, s = [], 0.079
    for y in (-depth, depth):
        for i in range(6):
            a = math.pi / 6 + math.pi / 3 * i
            vs.append((x + math.cos(a) * s, y, z + math.sin(a) * s))
    fs = [(5, 4, 3, 2, 1, 0), (6, 7, 8, 9, 10, 11)] + [(i, (i + 1) % 6, (i + 1) % 6 + 6, i + 6) for i in range(6)]
    mesh("cell", vs, fs, honey if lit else satin, comb, smooth=False, bevel=0.010)
comb.scale = (0.98, 1, 0.98)

# Legs: jointed rods, folded back as in flight.
legs = []
for side in (-1, 1):
    for i, (y, reach, back) in enumerate(((-0.42, 0.62, -0.28), (-0.05, 0.72, 0.16), (0.30, 0.66, 0.62))):
        leg = group(f"leg-{side}-{i}", (0, 0, 0), thorax)
        hip = V((side * 0.42, y, -0.55))
        knee = hip + V((side * reach * 0.72, back * 0.35, -0.10))
        ankle = knee + V((side * 0.10, back * 0.75 + 0.05, -0.62))
        toe = ankle + V((side * -0.08, back * 0.35 + 0.16, -0.30))
        tube("femur", [hip, (hip + knee) / 2 + V((0, 0, 0.06)), knee], [0.085, 0.075, 0.055], satin, leg, 3)
        tube("tibia", [knee, (knee + ankle) / 2 + V((side * 0.05, 0, 0)), ankle], [0.058, 0.05, 0.034], satin, leg, 3)
        tube("tarsus", [ankle, (ankle + toe) / 2, toe], [0.034, 0.028, 0.016], satin, leg, 3)
        ball("hip", hip, 0.115, steel, leg)
        ball("knee", knee, 0.078, honey, leg)
        ball("ankle", ankle, 0.046, steel, leg)
        legs.append((leg, side, i))


# Wings: clear film with dark veins.
def wing(name, side, length, width, at, rest):
    pivot = group(name, at, thorax)
    pivot.rotation_mode = "XYZ"
    pts = []
    for i in range(72):
        a = math.tau * i / 72
        x = (1 - math.cos(a)) / 2
        w = -math.sin(a) * width * (0.16 + 0.95 * x**0.8) * (0.42 if math.sin(a) > 0 else 1.15)
        pts.append(V((side * x * length, w, 0.045 * length * math.sin(x * math.pi))))
    centre = [V((side * (0.02 + 0.96 * k) * length, -0.13 * width * math.sin(k * math.pi), 0.045 * length * math.sin(k * math.pi))) for k in [i / 35 for i in range(36)]]
    verts, faces = list(pts), []
    base = len(verts)
    verts += centre
    top = lambda i: i
    low = lambda i: (72 - i) % 72
    for i in range(35):
        faces.append((top(i), top(i + 1), base + i + 1, base + i))
        faces.append((base + i, base + i + 1, low(i + 1), low(i)))
    faces.append((top(35), 36, base + 35))
    faces.append((base + 35, 36, low(35)))
    mesh("film", verts, faces, wing_mat, pivot)
    rim = tube("rim", pts + pts[:1], [0.017 if 0 < i < 38 else 0.009 for i in range(73)], satin, pivot)
    rim.data.splines[0].use_endpoint_u = True
    tube("vein", centre[:34], [0.020 - 0.0004 * i for i in range(34)], satin, pivot)
    for f, up in ((0.50, 1), (0.72, 1), (0.10, -1), (0.30, -1), (0.52, -1)):
        i = int(f * 35)
        j = min(i + (5 if up > 0 else 11), 34)
        end = pts[top(j)] if up > 0 else pts[low(j)]
        mid = (centre[i] + end) / 2 + V((side * 0.05, 0, 0))
        tube("vein", [centre[i], mid, end], [0.010, 0.008, 0.005], satin, pivot, 3)
    ball("joint", (0, 0, 0), 0.075, steel, pivot)
    pivot["rest"] = rest
    pivot["side"] = side
    return pivot


wings = []
for side in (-1, 1):
    wings.append((wing("wing-front", side, 2.55, 0.62, (side * 0.36, -0.10, 0.66), 0), side, 0))
    wings.append((wing("wing-back", side, 1.75, 0.46, (side * 0.34, 0.24, 0.62), 1), side, 1))


# ---------------------------------------------------------------- poses
def ease(x):
    x = min(max(x, 0.0), 1.0)
    return x * x * x * (x * (6 * x - 15) + 10)


def flap(phase, spread=1.0):
    """phase in turns: wings beat up and down, the back pair a little later."""
    for w, side, back in wings:
        p = math.sin(math.tau * (phase - 0.08 * back))
        lift = math.radians(24 + 24 * p) * spread + math.radians(6) * back
        sweep = math.radians(16 + 26 * back)
        twist = math.radians(12 * math.cos(math.tau * phase))
        w.rotation_euler = Euler((twist, -side * lift, side * sweep), "XYZ")


HOME = {o: o.location.copy() for o in [head, thorax, core, abdomen, comb, tail, antennae, eyes, *segments, *[w[0] for w in wings], *[leg[0] for leg in legs]]}


def explode(k):
    """0 whole, 1 fully apart along the body axis."""
    for o, home in HOME.items():
        o.location = home
    head.location.y -= 1.45 * k
    antennae.location += V((0, -0.28, 0.30)) * k
    thorax.location.y -= 0.62 * k
    core.location += V((0, 0.12, 0)) * k
    abdomen.location.y += 0.62 * k
    abdomen.rotation_euler.x = math.radians(-13 * (1 - k))
    comb.location = V((0, 0.40 - 0.18 * k, 0))
    for i, seg in enumerate(segments):
        seg.location.y += (0.28 + 0.27 * i) * k + (0.38 * k if i > 0 else -0.28 * k)
    comb.location.y = HOME[comb].y + 0.24 * k
    # Turn the interesting faces towards the camera.
    comb.rotation_euler.z = math.radians(-48 * k)
    head.rotation_euler.z = math.radians(-42 * k)
    tail.location.y += 2.12 * k
    for w, side, back in wings:
        w.location += V((side * 0.10, 0.10 * back, 0.46)) * k
    for leg, side, i in legs:
        leg.location += V((side * 0.16, (i - 1) * 0.16, -0.42)) * k


# ---------------------------------------------------------------- light and camera
def area(name, at, target, size, power, color=(1, 1, 1), size_y=None):
    d = bpy.data.lights.new(name, "AREA")
    d.energy, d.color, d.size = power, color, size
    if size_y:
        d.shape, d.size_y = "RECTANGLE", size_y
    o = bpy.data.objects.new(name, d)
    o.location = at
    o.rotation_euler = (V(target) - V(at)).to_track_quat("-Z", "Y").to_euler()
    o.visible_camera = False
    scene.collection.objects.link(o)
    return o


world = bpy.data.worlds.new("world")
scene.world = world
world.use_nodes = True
sky = world.node_tree.nodes["Background"]

cam_data = bpy.data.cameras.new("cam")
cam = bpy.data.objects.new("cam", cam_data)
scene.collection.objects.link(cam)
scene.camera = cam
cam_data.sensor_width = 36


def look(at, target, lens=70, roll=0.0):
    cam.location = at
    q = (V(target) - V(at)).to_track_quat("-Z", "Y")
    cam.rotation_euler = (q.to_matrix().to_4x4() @ Matrix.Rotation(roll, 4, "Z")).to_euler()
    cam_data.lens = lens


def dark_studio():
    sky.inputs[0].default_value = (0.02, 0.02, 0.022, 1)
    area("key", (-5, -5, 6), (0, 0, 0), 5, 520)
    area("rim-back", (3.5, 6, 4.5), (0, 0.5, 0), 3, 900)
    area("rim-side", (6, 0.5, 1), (0, 0.4, 0), 1.0, 700, size_y=5)
    area("strip", (-6, 1.5, 1.5), (0, 0.4, 0), 0.7, 500, size_y=5)
    area("under", (0, -1, -5), (0, 0, 0), 4, 170, (1, 0.62, 0.1))


def white_studio():
    sky.inputs[0].default_value = (0.35, 0.35, 0.36, 1)
    area("top", (-1, -1, 7), (0, 0.5, 0), 6, 900)
    area("key", (-6, -3, 4), (0, 0.5, 0), 2.5, 700)
    area("edge", (6, 5, 3), (0, 0.5, 0), 2, 600)


def yellow_studio():
    sky.inputs[0].default_value = (1.0, 0.62, 0.04, 1)
    sky.inputs[1].default_value = 0.22
    area("key", (-4, -6, 6), (0, 0, 0), 3, 1000)
    area("rim", (5, 4, 5), (0, 0, 0), 3, 900)
    area("strip", (5, -4, 1), (0, 0, 0), 0.6, 350, size_y=5)


# ---------------------------------------------------------------- shots
W, H, FRAMES = 1600, 1000, 1

SIDE = V((-6.8, -6.2, 1.7))


def hero(frame):
    flap(frame / 12)
    look(SIDE, (0.0, 0.3, 0.1), 43)


def dive(frame):
    """0: the hero view. 1: the visor fills the picture."""
    t = frame / 47
    flap(frame * 0.29, 1 - 0.2 * t)
    turn, near = ease(t / 0.62), ease((t - 0.42) / 0.58)
    face = V((0, -2.05, 0.12))
    a0, a1 = math.atan2(SIDE.x, -SIDE.y), 0.0
    a = a0 + (a1 - a0) * turn
    dist = math.hypot(SIDE.x, SIDE.y)
    target = V((0.0, 0.3, 0.1)).lerp(face, max(turn * 0.8, near))
    wide = V((math.sin(a) * dist, -math.cos(a) * dist, SIDE.z * (1 - 0.86 * turn)))
    close = V((0, -2.93, 0.12))
    look(wide.lerp(close, near), target, 43, math.radians(7) * math.sin(math.pi * min(t / 0.7, 1)))


def parts(frame):
    t = frame / 47
    flap(0.02 + 0.05 * math.sin(t * 9), 0.9)
    k = ease(t)
    explode(k)
    a = math.radians(-52 - 26 * k)
    d = 17.5 + 7 * k
    centre = V((0, 0.35 + 0.55 * k, 0.12 + 0.22 * k))
    look(centre + V((math.sin(a) * d, -math.cos(a) * d, 3.4 - 0.4 * k)), centre, 74)


def fly(frame):
    """Small sprite seen from above, nose up."""
    flap(frame / 8)
    for leg, _, _ in legs:
        leg.scale = (1, 1, 0.5)
    look((0, 0.35, 22), (0, 0.351, 0), 110)
    cam.rotation_euler = (0, 0, math.pi)


def rest(frame):
    flap(0.17, 1.0)
    look((4.4, -8.6, 1.5), (0.15, 0.0, 0.42), 40)


SHOTS = {"hero": (hero, dark_studio), "dive": (dive, dark_studio), "parts": (parts, dark_studio), "fly": (fly, white_studio), "rest": (rest, yellow_studio)}
pose, studio = SHOTS[SHOT]
if SHOT == "parts":
    W, H = 2000, 1000
if SHOT == "fly":
    W, H = 512, 512
studio()

r = scene.render
r.engine = "CYCLES"
prefs = bpy.context.preferences.addons["cycles"].preferences
prefs.compute_device_type = "OPTIX"
prefs.get_devices()
for d in prefs.devices:
    d.use = d.type == "OPTIX"
scene.cycles.device = "GPU"
scene.cycles.samples = SAMPLES
scene.cycles.use_denoising = True
scene.cycles.denoiser = "OPTIX"
scene.cycles.max_bounces = 8
scene.cycles.transparent_max_bounces = 16
r.film_transparent = True
r.use_persistent_data = True
r.resolution_x, r.resolution_y, r.resolution_percentage = W, H, SCALE
r.image_settings.file_format = "PNG"
r.image_settings.color_mode = "RGBA"
scene.view_settings.view_transform = "Standard"
scene.view_settings.look = "None"

for f in range(FIRST, LAST + 1):
    pose(f)
    r.filepath = f"{OUT}/{SHOT}-{f:03d}.png"
    bpy.ops.render.render(write_still=True)
