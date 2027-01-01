"""The film of the landing: a line of glass writes «jarvis», straightens into a voice wave,
flows into the island, and comes out as the blue cursor that fills the screen.

  blender -b --factory-startup -P art/film.py -- <shot> <out dir> [wide|tall] [frames] [scale] [samples]

Shots: film (the whole scroll), blink (the word closes its eyes), face (the island for the
download section, its eyes are drawn by the page), key (the Esc key going down), and the objects
that turn inside the text: mic, screen, cursor, knot, cloud.
Frames: "0-125", "0,30,60" or "all". Right is +X, up is +Z, the camera looks along +Y.
"""
import math
import os
import sys

import bpy
import numpy as np
from mathutils import Euler, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from line import DOTS, N, WORD, even, relax, smooth, spline  # noqa: E402

args = sys.argv[sys.argv.index("--") + 1 :]
SHOT, OUT = args[0], args[1]
TALL = len(args) > 2 and args[2] == "tall"
FRAMES = args[3] if len(args) > 3 else "all"
SCALE = int(args[4]) if len(args) > 4 else 100
SAMPLES = int(args[5]) if len(args) > 5 else 96

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
TURN = 24
COUNT = {"film": 126, "blink": 3, "face": 1, "key": 7}.get(SHOT, TURN)


def clamp(x, a=0.0, b=1.0):
    return max(a, min(b, x))


def span(f, a, b):
    return clamp((f - a) / (b - a))


def ease(x):
    return x * x * x * (x * (6 * x - 15) + 10)


def out(x):
    return 1 - (1 - x) ** 3


def mix(a, b, k):
    return a + (b - a) * k


def lin(h):
    c = [int(h[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    return tuple(x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c)


BLUE = lin("#0b57ff")


# ---------------------------------------------------------------- materials
def principled(name, color, rough, **extra):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*color, 1)
    b.inputs["Roughness"].default_value = rough
    for k, v in extra.items():
        b.inputs[k.replace("_", " ")].default_value = v
    return m, b


def nodes(name):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    m.node_tree.nodes.clear()
    return m, m.node_tree, m.node_tree.nodes.new, m.node_tree.links.new


def clear_glass(name, tint, depth, film=0.0, rough=0.0, spread=0.022):
    """Real glass: red, green and blue bend differently, thick places are deeper in colour."""
    m, t, new, join = nodes(name)
    total = None
    for i, c in enumerate(((1, 0, 0), (0, 1, 0), (0, 0, 1))):
        b = new("ShaderNodeBsdfGlass")
        b.inputs["Color"].default_value = (*c, 1)
        b.inputs["Roughness"].default_value = rough
        b.inputs["IOR"].default_value = 1.46 + (i - 1) * spread
        if "Thin Film Thickness" in b.inputs:
            b.inputs["Thin Film Thickness"].default_value = film
            b.inputs["Thin Film IOR"].default_value = 1.33
        if total is None:
            total = b
        else:
            add = new("ShaderNodeAddShader")
            join(total.outputs[0], add.inputs[0])
            join(b.outputs[0], add.inputs[1])
            total = add
    out = new("ShaderNodeOutputMaterial")
    join(total.outputs[0], out.inputs["Surface"])
    v = new("ShaderNodeVolumeAbsorption")
    v.inputs["Color"].default_value = (*lin(tint), 1)
    v.inputs["Density"].default_value = depth
    join(v.outputs[0], out.inputs["Volume"])
    return m


glass = clear_glass("voice", "#2f7bff", float(os.environ.get("DENSE", 0.7)), film=330)
body = clear_glass("cursor glass", "#3d80ff", 0.9, film=0, spread=0.012)


def lit(name, stops, low=0.62, high=1.12, rim=0.25, twist=0.0):
    """Colour under clear glass, the way Murano glass is made. Light does not get through glass
    here (no caustics), so the core carries its own: brighter on top, deeper at the edges."""
    m, t, new, join = nodes(name)
    geo, sep, mr, face = new("ShaderNodeNewGeometry"), new("ShaderNodeSeparateXYZ"), new("ShaderNodeMapRange"), new("ShaderNodeLayerWeight")
    join(geo.outputs["Normal"], sep.inputs[0])
    join(sep.outputs["Z"], mr.inputs["Value"])
    mr.inputs["From Min"].default_value = -1
    mr.inputs["To Min"].default_value, mr.inputs["To Max"].default_value = low, high
    face.inputs["Blend"].default_value = 0.35
    edge, power = new("ShaderNodeMath"), new("ShaderNodeMath")
    edge.operation, power.operation = "MULTIPLY_ADD", "MULTIPLY"
    edge.inputs[1].default_value, edge.inputs[2].default_value = -rim, 1
    join(face.outputs["Facing"], edge.inputs[0])
    join(mr.outputs[0], power.inputs[0])
    join(edge.outputs[0], power.inputs[1])
    a, ramp = new("ShaderNodeAttribute"), new("ShaderNodeValToRGB")
    a.attribute_name = "along"
    for i, (at, c) in enumerate(stops):
        e = ramp.color_ramp.elements[i] if i < 2 else ramp.color_ramp.elements.new(at)
        e.position, e.color = at, (*lin(c), 1)
    join(a.outputs["Fac"], ramp.inputs[0])
    e, o = new("ShaderNodeEmission"), new("ShaderNodeOutputMaterial")
    color = ramp.outputs[0]
    if twist:  # fine threads wound around the core, they turn while he listens
        r, s, at2 = new("ShaderNodeAttribute"), new("ShaderNodeSeparateXYZ"), new("ShaderNodeMath")
        r.attribute_name = "round"
        join(r.outputs["Vector"], s.inputs[0])
        at2.operation = "ARCTAN2"
        join(s.outputs["Y"], at2.inputs[0])
        join(s.outputs["X"], at2.inputs[1])
        for turns, width, hue, k in ((3, 0.9, "#ffffff", 0.75), (2, 0.955, "#0b3fd0", 0.5)):
            wind, both, wave, line, mixer = new("ShaderNodeMath"), new("ShaderNodeMath"), new("ShaderNodeMath"), new("ShaderNodeMapRange"), new("ShaderNodeMix")
            wind.operation, both.operation, wave.operation = "MULTIPLY_ADD", "MULTIPLY_ADD", "COSINE"
            wind.inputs[1].default_value, wind.name = twist * turns, f"wind{turns}"
            both.inputs[1].default_value = turns
            join(a.outputs["Fac"], wind.inputs[0])
            join(at2.outputs[0], both.inputs[0])
            join(wind.outputs[0], both.inputs[2])
            join(both.outputs[0], wave.inputs[0])
            line.inputs["From Min"].default_value, line.inputs["From Max"].default_value = width, min(1.0, width + 0.05)
            line.inputs["To Max"].default_value = k
            join(wave.outputs[0], line.inputs["Value"])
            mixer.data_type = "RGBA"
            join(line.outputs[0], mixer.inputs["Factor"])
            join(color, mixer.inputs[6])
            mixer.inputs[7].default_value = (*lin(hue), 1)
            color = mixer.outputs[2]
    join(color, e.inputs[0])
    join(power.outputs[0], e.inputs[1])
    join(e.outputs[0], o.inputs[0])
    return m


core_glass = lit("core", [(0.0, "#0b57ff"), (0.28, "#2f7bff"), (0.48, "#8dbaff"), (0.68, "#cfe2ff"), (0.84, "#8dbaff"), (1.0, "#1f6bff")], 0.78, 1.16, 0.22, twist=70.0)
inner_blue = lit("cursor core", [(0.0, "#0b57ff"), (1.0, "#0b57ff")], 0.72, 1.25, 0.2)


def lacquer(name, color, rough, coat=1.0, scratch=0.012):
    """Polished surface with the faint unevenness a real one has."""
    m, b = principled(name, color, rough, Coat_Weight=coat, Coat_Roughness=0.02)
    t = m.node_tree
    tex, n, mr = t.nodes.new("ShaderNodeTexCoord"), t.nodes.new("ShaderNodeTexNoise"), t.nodes.new("ShaderNodeMapRange")
    n.inputs["Scale"].default_value, n.inputs["Detail"].default_value = 3.2, 9
    mr.inputs["To Min"].default_value, mr.inputs["To Max"].default_value = 0.015, 0.015 + scratch * 9
    t.links.new(tex.outputs["Object"], n.inputs["Vector"])
    t.links.new(n.outputs[0], mr.inputs["Value"])
    t.links.new(mr.outputs[0], b.inputs["Coat Roughness"])
    return m


black = lacquer("island", (0.0016, 0.0017, 0.002), 0.28)
plate = lacquer("plate", (0.0004, 0.0004, 0.0006), 0.05, scratch=0.004)
steel, _ = principled("steel", lin("#9fb0c8"), 0.16, Metallic=1.0)
dark, _ = principled("dark steel", lin("#2a2f38"), 0.3, Metallic=1.0)
hole, _ = principled("hole", (0, 0, 0), 0.9, Specular_IOR_Level=0.0)
blue = lacquer("cursor", BLUE, 0.3)
white = lacquer("white", lin("#e9eef5"), 0.35)
lamp, _ = principled("lamp", BLUE, 0.3, Emission_Color=(*lin("#4d8dff"), 1), Emission_Strength=6.0)


def eye_material():
    """Black lacquer as a dot of the letter; a lit display as an eye of the island."""
    m, b = principled("eye", (0.0005, 0.0005, 0.0006), 0.06, Coat_Weight=1.0, Coat_Roughness=0.01)
    t = m.node_tree
    new, join = t.nodes.new, t.links.new
    tex, sep = new("ShaderNodeTexCoord"), new("ShaderNodeSeparateXYZ")
    join(tex.outputs["Object"], sep.inputs[0])
    far = new("ShaderNodeVectorMath")
    far.operation = "LENGTH"
    flat = new("ShaderNodeCombineXYZ")
    join(sep.outputs["X"], flat.inputs["X"])
    join(sep.outputs["Z"], flat.inputs["Z"])
    join(flat.outputs[0], far.inputs[0])
    ramp = new("ShaderNodeValToRGB")
    for i, (at, c) in enumerate([(0.0, "#ffffff"), (0.6, "#f3f8ff"), (0.9, "#bcd6ff"), (1.0, "#7fb0ff")]):
        e = ramp.color_ramp.elements[i] if i < 2 else ramp.color_ramp.elements.new(at)
        e.position, e.color = at, (*lin(c), 1)
    join(far.outputs["Value"], ramp.inputs[0])
    join(ramp.outputs[0], b.inputs["Emission Color"])
    return m, b


eye, eb = eye_material()


# ---------------------------------------------------------------- objects
def link(o):
    scene.collection.objects.link(o)
    return o


SIDES = 40


def tube(name, mat):
    """An empty tube mesh; lay() puts it along a line."""
    me = bpy.data.meshes.new(name)
    faces = [
        (i * SIDES + j, i * SIDES + (j + 1) % SIDES, (i + 1) * SIDES + (j + 1) % SIDES, (i + 1) * SIDES + j)
        for i in range(N - 1)
        for j in range(SIDES)
    ]
    faces += [tuple(reversed(range(SIDES))), tuple((N - 1) * SIDES + j for j in range(SIDES))]
    me.from_pydata([(i * 0.01, j * 0.01, 0) for i in range(N) for j in range(SIDES)], [], faces)
    me.shade_smooth()
    me.attributes.new("along", "FLOAT", "POINT")
    a = np.linspace(0, 2 * np.pi, SIDES, endpoint=False)
    ring = np.stack([np.cos(a), np.sin(a), 0 * a], 1)
    me.attributes.new("round", "FLOAT_VECTOR", "POINT").data.foreach_set("vector", np.tile(ring, (N, 1)).reshape(-1).astype(np.float32))
    me.materials.append(mat)
    return link(bpy.data.objects.new(name, me))


def lay(o, p, radius, along=(0.0, 1.0), closed=False):
    """p: N points (x, y, z). Round ends (none on a closed line), no twist."""
    step = np.linalg.norm(np.diff(p, axis=0), axis=1)
    s = np.r_[0, np.cumsum(step)]
    o.hide_render = bool(s[-1] < 0.05)
    if o.hide_render:
        return
    t = np.gradient(p, axis=0)
    if closed:
        t[0] = t[-1] = p[1] - p[-2]
    t /= np.linalg.norm(t, axis=1)[:, None] + 1e-9
    n = np.zeros_like(p)
    v = np.cross(t[0], (0.0, 1.0, 0.0))
    n[0] = v / (np.linalg.norm(v) + 1e-9)
    for i in range(1, N):  # parallel transport
        v = n[i - 1] - t[i] * np.dot(n[i - 1], t[i])
        n[i] = v / (np.linalg.norm(v) + 1e-9)
    b = np.cross(t, n)
    r = np.broadcast_to(radius, (N,)).copy()
    for d in () if closed else (s, s[-1] - s):
        k = np.clip(d / r, 0, 1)
        r = r * np.sqrt(np.clip(1 - (1 - k) ** 2, 0.0004, 1))
    a = np.linspace(0, 2 * np.pi, SIDES, endpoint=False)
    ring = np.cos(a)[None, :, None] * n[:, None] + np.sin(a)[None, :, None] * b[:, None]
    co = p[:, None] + ring * r[:, None, None]
    me = o.data
    me.vertices.foreach_set("co", co.reshape(-1).astype(np.float32))
    me.attributes["along"].data.foreach_set("value", np.repeat(np.linspace(*along, N), SIDES).astype(np.float32))
    me.update()


class Voice:
    """The line: clear glass over a coloured core."""

    def __init__(self):
        self.parts = [tube("outer", glass), tube("core", core_glass)]
        self.size = (1, 0.52)

    def lay(self, p, radius, along=(0.0, 1.0), closed=False):
        n = len(p)
        gap = 0 if closed else max(1, int(n * 0.06 / max(0.3, float(np.linalg.norm(np.diff(p, axis=0), axis=1).sum()))))
        q = p if n < 4 * gap else even(p[gap : n - gap])
        for i, (o, k) in enumerate(zip(self.parts, self.size)):
            lay(o, q if i else p, radius * k, along, closed)


def pill(name, size, mat, squash=1.0):
    bpy.ops.mesh.primitive_cube_add(size=1)
    o = bpy.context.object
    o.name = name
    o.scale = size
    bpy.ops.object.transform_apply(scale=True)
    m = o.modifiers.new("b", "BEVEL")
    m.width, m.segments, m.limit_method = min(size) * 0.499 * squash, 24, "NONE"
    o.data.materials.append(mat)
    o.data.shade_smooth()
    return o


def ball(name, mat):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=1)
    o = bpy.context.object
    o.name = name
    o.data.materials.append(mat)
    o.data.shade_smooth()
    return o


ARROW = [(-0.5, 0.52), (0.62, 0.09), (0.06, -0.09), (-0.12, -0.66)]


def outline(points, grow, n=14, inner=0.16):
    """The polygon grown by `grow`: round outer corners, the notch filleted."""
    res = []
    area = sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(points, points[1:] + points[:1]))
    for i, p in enumerate(points):
        p = Vector(p)
        u = (Vector(points[i - 1]) - p).normalized()
        v = (Vector(points[(i + 1) % len(points)]) - p).normalized()
        convex = (u.x * v.y - u.y * v.x) * area < 0
        bis, half = (u + v).normalized(), u.angle(v) / 2
        mid = math.atan2(-bis.y, -bis.x)
        turn = math.pi - 2 * half
        if convex:
            c, r, way = p, grow, 1 if area > 0 else -1
        else:
            c = p + bis * ((BULGE + inner) / math.sin(half))
            r, way = BULGE + inner - grow, -1 if area > 0 else 1
        for j in range(n):
            a = mid + way * turn * (j / (n - 1) - 0.5)
            res.append((c.x + r * math.cos(a), c.y + r * math.sin(a)))
    return res


BULGE = 0.13


def arrow(name, mat, thick=0.07, bulge=None, inset=0.0):
    """`bulge` is the round edge; `inset` shrinks the whole shape (the core inside the glass)."""
    bulge = BULGE if bulge is None else bulge
    rings = []
    for side in (1, -1):
        for j in range(13):
            a = math.pi / 2 * j / 12
            a = a if side < 0 else math.pi / 2 - a
            rings.append([(x, y, side * (thick + bulge * math.sin(a))) for x, y in outline(ARROW, BULGE - inset - bulge + bulge * math.cos(a))])
    hub = Vector((-0.12, 0.14))
    inner = lambda ring: [(*(Vector((x, y)).lerp(hub, 0.05)), z) for x, y, z in ring]
    rings = [inner(rings[0]), *rings, inner(rings[-1])]
    k = len(rings[0])
    faces = [
        (i * k + j, i * k + (j + 1) % k, (i + 1) * k + (j + 1) % k, (i + 1) * k + j)
        for i in range(len(rings) - 1)
        for j in range(k)
    ]
    last, top = (len(rings) - 1) * k, len(rings) * k
    faces += [(top, (j + 1) % k, j) for j in range(k)] + [(top + 1, last + j, last + (j + 1) % k) for j in range(k)]
    me = bpy.data.meshes.new(name)
    me.from_pydata([v for r in rings for v in r] + [(*hub, rings[0][0][2]), (*hub, rings[-1][0][2])], [], faces)
    me.shade_smooth()
    me.materials.append(mat)
    o = link(bpy.data.objects.new(name, me))
    o.modifiers.new("n", "WEIGHTED_NORMAL")
    bpy.context.view_layer.objects.active = o
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.normals_make_consistent(inside=False)
    bpy.ops.object.mode_set(mode="OBJECT")
    return o


def stadium(length, height, n=48):
    """Outline of the island, anticlockwise, as (x, z)."""
    r, c = height / 2, length / 2 - height / 2
    a = np.linspace(-np.pi / 2, np.pi / 2, n)
    right = np.stack([c + r * np.cos(a), r * np.sin(a)], 1)
    return np.vstack([right, -right])


def slab(name, mat, length, height, depth, edge, dome=0.0):
    """A stadium with rounded edges; `dome` lifts the middle of the front a little."""
    rings = []
    for side in (-1, 1):
        steps = [(edge * (1 - math.sin(a)), depth / 2 - edge * (1 - math.cos(a))) for a in np.linspace(math.pi / 2, 0, 14)]
        more = [(edge + (height / 2 - edge) * k, depth / 2 + (dome * (1 - (1 - k) ** 2) if side < 0 else 0)) for k in (0.03, 0.12, 0.3, 0.6, 0.96)]
        half = [(d, side * y) for d, y in steps + more]
        rings += half[::-1] if side < 0 else half
    verts = []
    for inset, y in rings:
        verts += [(x, y, z) for x, z in stadium(length - 2 * inset, max(0.002, height - 2 * inset))]
    k = len(verts) // len(rings)
    faces = [(i * k + j, i * k + (j + 1) % k, (i + 1) * k + (j + 1) % k, (i + 1) * k + j) for i in range(len(rings) - 1) for j in range(k)]
    faces += [tuple(reversed(range(k))), tuple((len(rings) - 1) * k + j for j in range(k))]
    me = bpy.data.meshes.new(name)
    me.from_pydata(verts, [], faces)
    me.shade_smooth()
    me.materials.append(mat)
    return link(bpy.data.objects.new(name, me))


def wire(name, mat, points, radius):
    o = tube(name, mat)
    lay(o, even(np.vstack([points, points[:1]])), radius, closed=True)
    return o


def halo():
    """Light of an eye on the glass around it."""
    m, t, new, join = nodes("halo")
    tex, far, fall = new("ShaderNodeTexCoord"), new("ShaderNodeVectorMath"), new("ShaderNodeMapRange")
    far.operation = "LENGTH"
    join(tex.outputs["Object"], far.inputs[0])
    fall.inputs["From Min"].default_value, fall.inputs["From Max"].default_value = 1.0, 0.25
    fall.interpolation_type = "SMOOTHERSTEP"
    join(far.outputs["Value"], fall.inputs["Value"])
    e, clear, add, o = new("ShaderNodeEmission"), new("ShaderNodeBsdfTransparent"), new("ShaderNodeAddShader"), new("ShaderNodeOutputMaterial")
    e.inputs[0].default_value = (*lin("#3f7dff"), 1)
    power = new("ShaderNodeMath")
    power.operation, power.name = "MULTIPLY", "power"
    join(fall.outputs[0], power.inputs[0])
    join(power.outputs[0], e.inputs[1])
    join(e.outputs[0], add.inputs[0])
    join(clear.outputs[0], add.inputs[1])
    join(add.outputs[0], o.inputs[0])
    return m, power


def dots(mat, color, size=26.0, power=0.05):
    """The unlit points of a display, seen only from near."""
    t = mat.node_tree
    new, join = t.nodes.new, t.links.new
    tex, mul, fr, off, far, cmp_, e = new("ShaderNodeTexCoord"), new("ShaderNodeVectorMath"), new("ShaderNodeVectorMath"), new("ShaderNodeVectorMath"), new("ShaderNodeVectorMath"), new("ShaderNodeMapRange"), None
    mul.operation, fr.operation, off.operation, far.operation = "MULTIPLY", "FRACTION", "SUBTRACT", "LENGTH"
    mul.inputs[1].default_value = (size, 0, size)
    off.inputs[1].default_value = (0.5, 0, 0.5)
    join(tex.outputs["Object"], mul.inputs[0])
    join(mul.outputs[0], fr.inputs[0])
    join(fr.outputs[0], off.inputs[0])
    join(off.outputs[0], far.inputs[0])
    cmp_.inputs["From Min"].default_value, cmp_.inputs["From Max"].default_value = 0.3, 0.2
    cmp_.inputs["To Max"].default_value = power
    join(far.outputs["Value"], cmp_.inputs["Value"])
    b = t.nodes["Principled BSDF"]
    b.inputs["Emission Color"].default_value = (*lin(color), 1)
    join(cmp_.outputs[0], b.inputs["Emission Strength"])


dots(plate, "#6f9dff", power=0.018)


def device(length=4.3, height=1.5, depth=1.15):
    """The island as a thing one could hold. Returns its root."""
    root = link(bpy.data.objects.new("island", None))
    front = -depth / 2
    edge = 0.3
    parts = [slab("case", black, length, height, depth, edge)]
    ring = stadium(length - 2 * edge + 0.06, height - 2 * edge + 0.06)
    parts.append(wire("rim", steel, np.stack([ring[:, 0], np.full(len(ring), front + 0.002), ring[:, 1]], 1), 0.017))
    glassy = slab("plate", plate, length - 2 * edge + 0.03, height - 2 * edge + 0.03, 0.05, 0.02, dome=0.02)
    glassy.location.y = front + 0.005
    parts.append(glassy)
    seam = stadium(length + 0.002, height + 0.002)
    parts.append(wire("seam", dark, np.stack([seam[:, 0], np.full(len(seam), 0.1), seam[:, 1]], 1), 0.008))

    def dot(x, a, r, mat):  # on the rounded lower (or upper) edge of the front
        o = ball("dot", mat)
        o.scale = (r, r, r)
        o.location = (x, front + edge - edge * math.cos(a), math.copysign(height / 2 - edge + edge * abs(math.sin(a)), a))
        parts.append(o)

    for i in range(31):
        dot((i - 15) * 0.062, -0.95, 0.0165, hole)
    for x in (-1.0, -0.94, 0.94, 1.0):
        dot(x * 1.32, -0.95, 0.0165, hole)
    led = ball("led", lamp)
    led.scale, led.location = (0.022, 0.012, 0.022), (length / 2 - edge - 0.34, front - 0.022, 0)
    parts.append(led)
    for x, w in ((0.98, 0.5), (1.42, 0.2)):
        b = pill("button", (w, 0.16, 0.07), steel, 0.9)
        b.location = (x, 0.0, height / 2 + 0.012)
        parts.append(b)
    for o in parts:
        o.parent = root
    return root, parts


def pointer3d():
    """Blue ceramic in a thick drop of glass."""
    root = link(bpy.data.objects.new("cursor", None))
    shell = arrow("shell", body, 0.06, 0.13)
    core = arrow("core", inner_blue, 0.03, 0.03, inset=0.125)
    for o in (shell, core):
        o.parent = root
    return root, [shell, core]


# ---------------------------------------------------------------- light and sky
def studio(name="studio_small_08", turn=0.0, strength=1.0, tint="#ffffff"):
    """A photographed studio lights and is reflected (Poly Haven, CC0). Fetched once."""
    file = os.path.join(os.path.expanduser("~"), ".cache", "jarvis-art", f"{name}_2k.exr")
    if not os.path.exists(file):
        import urllib.request

        os.makedirs(os.path.dirname(file), exist_ok=True)
        req = urllib.request.Request(f"https://dl.polyhaven.org/file/ph-assets/HDRIs/exr/2k/{name}_2k.exr", headers={"User-Agent": "jarvis-art"})
        with urllib.request.urlopen(req) as r, open(file, "wb") as f:
            f.write(r.read())
    world = bpy.data.worlds.new("studio")
    scene.world = world
    world.use_nodes = True
    w = world.node_tree
    new, join = w.nodes.new, w.links.new
    tc, mp, env, mul = new("ShaderNodeTexCoord"), new("ShaderNodeMapping"), new("ShaderNodeTexEnvironment"), new("ShaderNodeMix")
    env.image = bpy.data.images.load(file)
    mp.inputs["Rotation"].default_value = (0, 0, math.radians(turn))
    mul.data_type, mul.blend_type = "RGBA", "MULTIPLY"
    mul.inputs["Factor"].default_value = 1
    mul.inputs[7].default_value = (*lin(tint), 1)
    join(tc.outputs["Generated"], mp.inputs[0])
    join(mp.outputs[0], env.inputs[0])
    join(env.outputs[0], mul.inputs[6])
    # What the glass bends is open sky, what it mirrors is the studio.
    sep, mr, ramp, pick, path_ = new("ShaderNodeSeparateXYZ"), new("ShaderNodeMapRange"), new("ShaderNodeValToRGB"), new("ShaderNodeMix"), new("ShaderNodeLightPath")
    join(tc.outputs["Generated"], sep.inputs[0])
    mr.inputs["From Min"].default_value = -1
    join(sep.outputs["Z"], mr.inputs["Value"])
    join(mr.outputs[0], ramp.inputs[0])
    for i, (at, c) in enumerate([(0.0, "#1d5fe0"), (0.35, "#7fb4f7"), (0.6, "#dcebfb"), (0.85, "#ffffff")]):
        e = ramp.color_ramp.elements[i] if i < 2 else ramp.color_ramp.elements.new(at)
        e.position, e.color = at, (*lin(c), 1)
    pick.data_type = "RGBA"
    join(path_.outputs["Is Transmission Ray"], pick.inputs["Factor"])
    join(mul.outputs[2], pick.inputs[6])
    join(ramp.outputs[0], pick.inputs[7])
    join(pick.outputs[2], w.nodes["Background"].inputs[0])
    w.nodes["Background"].inputs[1].default_value = strength


def softbox(at, to, size, power, color=(1, 1, 1)):
    li = bpy.data.lights.new("box", "AREA")
    li.shape, li.size, li.size_y, li.energy, li.color = "RECTANGLE", *size, power, color
    o = link(bpy.data.objects.new("box", li))
    o.location = at
    o.rotation_euler = (Vector(to) - Vector(at)).to_track_quat("-Z", "Y").to_euler()
    o.visible_camera = o.visible_transmission = False
    return o


studio(turn=float(os.environ.get("TURN", 10)), strength=float(os.environ.get("LIGHT", 1.1)))
softbox((-3, -7, 9), (0, 0, 0.5), (16, 0.7), 1300)
softbox((9, -3, 2), (0, 0, 0.5), (0.5, 7), 260, lin("#dbe9ff"))
fill = softbox((-3, -13, 9), (0, 0, 0), (9, 9), 3600)  # for the cores only: it is never mirrored
fill.visible_glossy = False


def sky():
    """Far behind everything: high thin clouds combed by the wind."""
    me = bpy.data.meshes.new("sky")
    w, h = 20, 14
    if TALL:
        w, h = 12, 26
    me.from_pydata([(-w, 0, -h), (w, 0, -h), (w, 0, h), (-w, 0, h)], [], [(0, 1, 2, 3)])
    o = link(bpy.data.objects.new("sky", me))
    o.location = (0, 16, 0)
    o.visible_glossy = o.visible_diffuse = False
    m, t, new, join = nodes("sky")
    tex, turn = new("ShaderNodeTexCoord"), new("ShaderNodeMapping")
    turn.inputs["Rotation"].default_value = (0, math.radians(-34), 0)
    turn.inputs["Location"].default_value = (3.1, 0, 1.7)
    join(tex.outputs["Object"], turn.inputs[0])

    def noise(scale, detail, rough, bend, lo, hi):
        mp, n, r = new("ShaderNodeMapping"), new("ShaderNodeTexNoise"), new("ShaderNodeMapRange")
        mp.inputs["Scale"].default_value = scale
        n.inputs["Scale"].default_value, n.inputs["Detail"].default_value = 1.0, detail
        n.inputs["Roughness"].default_value, n.inputs["Distortion"].default_value = rough, bend
        r.interpolation_type = "SMOOTHSTEP"
        r.inputs["From Min"].default_value, r.inputs["From Max"].default_value = lo, hi
        join(turn.outputs[0], mp.inputs[0])
        join(mp.outputs[0], n.inputs["Vector"])
        join(n.outputs[0], r.inputs["Value"])
        return r.outputs[0]

    def math_(op, a, b):
        n = new("ShaderNodeMath")
        n.operation = op
        for i, v in enumerate((a, b)):
            if isinstance(v, (int, float)):
                n.inputs[i].default_value = v
            else:
                join(v, n.inputs[i])
        return n.outputs[0]

    veil = noise((0.055, 1, 0.16), 15, 0.56, 0.5, 0.40, 0.78)
    hair = noise((0.10, 1, 1.5), 12, 0.62, 0.9, 0.30, 0.80)
    puff = noise((0.16, 1, 0.34), 15, 0.64, 0.35, 0.50, 0.80)
    cloud = math_("ADD", math_("MULTIPLY", veil, math_("ADD", 0.45, math_("MULTIPLY", hair, 0.75))), math_("MULTIPLY", puff, 0.4))
    sep, grade, ramp = new("ShaderNodeSeparateXYZ"), new("ShaderNodeMapRange"), new("ShaderNodeValToRGB")
    join(tex.outputs["Object"], sep.inputs[0])
    grade.inputs["From Min"].default_value, grade.inputs["From Max"].default_value = -h * 0.55, h * 0.55
    join(sep.outputs["Z"], grade.inputs["Value"])
    join(grade.outputs[0], ramp.inputs[0])
    for i, (at, c) in enumerate([(0.0, "#cfe4f9"), (0.5, "#a6cdf5"), (1.0, "#78aef0")]):
        e = ramp.color_ramp.elements[i] if i < 2 else ramp.color_ramp.elements.new(at)
        e.position, e.color = at, (*lin(c), 1)
    both = new("ShaderNodeMix")
    both.data_type, both.clamp_factor = "RGBA", True
    join(cloud, both.inputs["Factor"])
    join(ramp.outputs[0], both.inputs[6])
    both.inputs[7].default_value = (*lin("#fbfdff"), 1)
    em, ou = new("ShaderNodeEmission"), new("ShaderNodeOutputMaterial")
    join(both.outputs[2], em.inputs[0])
    join(em.outputs[0], ou.inputs[0])
    me.materials.append(m)


# ---------------------------------------------------------------- camera and render
cam = bpy.data.cameras.new("cam")
camera = link(bpy.data.objects.new("cam", cam))
scene.camera = camera
if "CROP" in os.environ:  # a look at full size: CROP=x0,x1,y0,y1 in shares of the frame
    r = scene.render
    r.use_border = r.use_crop_to_border = True
    r.border_min_x, r.border_max_x, r.border_min_y, r.border_max_y = (float(x) for x in os.environ["CROP"].split(","))
cam.sensor_fit, cam.lens, cam.clip_start = "HORIZONTAL", 50, 0.02
camera.rotation_euler = Euler((math.pi / 2, 0, 0))

scene.render.engine = "CYCLES"
prefs = bpy.context.preferences.addons["cycles"].preferences
prefs.compute_device_type = "OPTIX"
prefs.get_devices()
for d in prefs.devices:
    d.use = d.type == "OPTIX"
cy = scene.cycles
cy.device, cy.samples, cy.use_adaptive_sampling, cy.adaptive_threshold = "GPU", SAMPLES, True, 0.03
cy.use_denoising, cy.denoiser, cy.denoising_use_gpu = True, "OPENIMAGEDENOISE", os.environ.get("OIDN", "gpu") == "gpu"
cy.max_bounces, cy.transmission_bounces, cy.glossy_bounces, cy.transparent_max_bounces = 16, 16, 5, 10
cy.use_auto_tile, cy.tile_size = True, 1024  # fits beside other work on a 6 GB card
cy.caustics_reflective = cy.caustics_refractive = False
cy.sample_clamp_indirect = 6
scene.render.use_persistent_data = True
scene.render.resolution_percentage = SCALE
scene.render.image_settings.file_format = "PNG"
scene.view_settings.view_transform = "Standard"
scene.render.dither_intensity = 1.5


# ---------------------------------------------------------------- the film
R = 0.182
word = relax(spline(WORD), R, 90)
word3 = np.stack([word[:, 0], -word[:, 2], word[:, 1]], 1)  # to Blender's axes
LENGTH = float(np.linalg.norm(np.diff(word3, axis=0), axis=1).sum())
CENTER = np.array([3.5, 0, 0.1])
word3 -= CENTER
S = np.linspace(0, 1, N)
step = np.diff(word3[:, [0, 2]], axis=0)
HEAD = np.unwrap(np.arctan2(step[:, 1], step[:, 0]))
HEAD = np.r_[HEAD, HEAD[-1]]
HOME = np.array([0.0, 0.0, 0.62])  # where the island appears


def unroll(k, phase, loud, gate):
    """The word keeps its length and straightens into a wave, from its end to its start."""
    local = np.array([ease(clamp(k * 1.9 - (1 - s) * 0.9)) for s in S])
    env = np.exp(-(((S - 0.5) / 0.24) ** 2))
    fast = np.sin(2 * np.pi * (S * 8 - phase))
    env *= 1 - gate * np.exp(-(((S - 0.5) / 0.07) ** 4))  # a straight line where it enters the island
    wave = loud * (0.12 + env) * fast * (0.72 + 0.28 * np.sin(2 * np.pi * (S * 4.1 + phase * 0.5)))
    th = HEAD * (1 - local) + wave * local
    d = np.stack([np.cos(th), np.zeros(N), np.sin(th)], 1) * (LENGTH / (N - 1))
    p = np.cumsum(d, axis=0)
    p[:, 1] = word3[:, 1] * (1 - local)
    a = word3.mean(0)
    k2 = ease(k)
    p += mix(a, np.array([0, 0, HOME[2]]), k2) - p.mean(0) * np.array([1, 0, 1])
    return p


def path(points):
    return spline([(x, z, -y) for x, y, z in points])[:, [0, 2, 1]] * np.array([1, -1, 1])


# Out of the island, round and up to the camera. (x, y, z), the camera stands at y = -CAM.
FLIGHT_WIDE = [(0, 0, 0.55), (0.05, -0.1, -0.4), (0.7, -0.5, -1.55), (2.3, -1.2, -1.5), (3.3, -2.2, -0.1), (2.3, -3.6, 1.25), (0.2, -5.0, 0.9), (-0.6, -7.6, 0.1), (-0.2, -11.4, -0.66), (0.0, -14.72, -0.875)]
FLIGHT_TALL = [(0, 0, 0.55), (0.05, -0.1, -0.5), (0.5, -0.5, -2.0), (1.5, -1.2, -2.6), (2.0, -2.2, -1.2), (1.3, -3.8, 0.9), (-0.3, -6.5, 0.9), (-0.6, -10, -0.6), (-0.2, -16.0, -2.9), (0.0, -21.0, -3.435)]


def film(frames):
    global CAM
    CAM = 21.5 if TALL else 15.2
    sky()
    cam.sensor_width = 24 if TALL else 36
    scene.render.resolution_x, scene.render.resolution_y = (900, 1950) if TALL else (2048, 1152)
    line = Voice()
    island, parts = device()
    eyes = [ball(f"eye{i}", eye) for i in range(2)]
    shine, glow = halo()
    halos = []
    for o in eyes:
        bpy.ops.mesh.primitive_circle_add(vertices=48, radius=1, fill_type="NGON", rotation=(math.pi / 2, 0, 0))
        h = bpy.context.object
        bpy.ops.object.transform_apply(rotation=True)
        h.data.materials.append(shine)
        halos.append(h)
    cursor, layers = pointer3d()
    flight = path(FLIGHT_TALL if TALL else FLIGHT_WIDE)
    up = 3.4 if TALL else 0.84  # the page writes its words under the picture
    camera.location = (0, -CAM, -up)

    cam.dof.use_dof = True
    cam.dof.aperture_fstop = 0.5

    for shot in frames:
        f = 29 if SHOT == "blink" else shot
        for turns in (2, 3):
            core_glass.node_tree.nodes[f"wind{turns}"].inputs[2].default_value = -0.16 * turns * max(0, f - 29)
        # the camera walks a little around, so that the glass lives
        side = 1.5 * (ease(span(f, 30, 66)) - ease(span(f, 88, 112)))
        camera.location.x = side
        camera.rotation_euler.z = math.atan2(side, CAM)
        # the line
        if f < 30:
            k = ease(span(f, 0, 25))
            p = even(word3[: max(2, int(k * N))]) if k < 1 else word3
            line.lay(p, R, (0, max(k, 0.02)))
        elif f < 96:
            k = span(f, 30, 58)
            p = unroll(k, (f - 30) * 0.075, 1.42 * ease(span(f, 34, 52)), ease(span(f, 56, 66)))
            half = mix(0.5, 0.0, ease(span(f, 66, 92)))
            i0, i1 = int((0.5 - half) * (N - 1)), int((0.5 + half) * (N - 1))
            line.lay(even(p[i0 : i1 + 1]) if i1 - i0 > 4 else p[:1].repeat(N, 0), R, (0.5 - half, 0.5 + half))
        else:
            head = ease(span(f, 92, 127)) ** 0.92
            tail = clamp(head - 0.34 * (1 - ease(span(f, 104, 117))))
            i0, i1 = int(tail * (N - 1)), int(head * (N - 1))
            line.lay(even(flight[i0 : i1 + 1]) if i1 - i0 > 4 else flight[:1].repeat(N, 0), R * 0.9, (0.0, 0.5))

        # his eyes: the dots of j and i, then the face of the island
        k = ease(span(f, 52, 72))
        white = ease(span(f, 60, 70))
        for i, o in enumerate(eyes):
            x, z = DOTS[i]
            a = Vector((x - CENTER[0], 0, z - CENTER[2]))
            side = -1 if i == 0 else 1
            look = Vector((0, 0, 0))
            look.z = -0.1 * ease(span(f, 90, 98)) * (1 - ease(span(f, 112, 118)))
            look.x = 0.2 * ease(span(f, 100, 110))
            b = Vector((side * 0.47, -0.604, HOME[2])) + look
            arc = Vector((0, -0.9, 0.3)) * math.sin(math.pi * k)
            o.location = a.lerp(b, k) + arc
            pop = 1.0
            if f < 30:
                t = span(f, 20 + i * 3, 26 + i * 3)
                pop = 0.0 if t == 0 else 1 + 0.28 * math.sin(math.pi * t) - (1 - t) ** 2
            blinkz = 1 - 0.92 * math.sin(math.pi * span(f, 93, 99))
            if SHOT == "blink":
                blinkz = (0.5, 0.08, 0.5)[shot - 1000]
            o.scale = Vector((mix(0.19, 0.155, k), mix(0.15, 0.012, k), mix(0.27, 0.285, k) * blinkz)) * max(pop, 0.001)
            o.hide_render = pop < 0.02
            o.rotation_euler = (0, 0, 0)
        eb.inputs["Emission Strength"].default_value = white * 1.25
        glow.inputs[1].default_value = white * 0.09

        # the island grows around them
        k = span(f, 58, 74)
        grow = 1 + 2.2 * (k - 1) ** 3 + 1.2 * (k - 1) ** 2 if k > 0 else 0
        gulp = 0.045 * math.sin(math.pi * span(f, 84, 94)) - 0.05 * math.sin(math.pi * span(f, 94, 102))
        island.scale = (max(grow, 0.001) * (1 + gulp), max(grow, 0.001), max(grow, 0.001) * (1 - gulp))
        for o in parts:
            o.hide_render = k <= 0
        lift = 2.4 * ease(span(f, 106, 126)) + 0.05 * math.sin(f * 0.25)
        island.location = (0, 0.1, HOME[2] + lift * (k > 0))
        for o in eyes:
            o.location.z += lift * ease(span(f, 58, 74))
        for h, o in zip(halos, eyes):
            h.location = o.location + Vector((0, 0.008, 0))
            h.scale = (o.scale.x * 2.9, 1, max(o.scale.z, 0.09) * 2.1)
            h.hide_render = white <= 0

        # the cursor at the tip of the line
        head = ease(span(f, 92, 127)) ** 0.92
        for o in layers:
            o.hide_render = f < 97
        q = flight[int(clamp(head + 0.012) * (N - 1))]
        size = mix(0.25, 0.86, out(span(f, 96, 106)))
        cursor.scale = (size,) * 3
        cursor.location = Vector(q) + Vector((0.1, -0.1, -0.1)) * size
        spin = ease(span(f, 98, 121))
        cursor.rotation_euler = (math.pi / 2 - 0.5 * math.sin(math.pi * spin), math.radians(-34) * math.sin(math.pi * spin), math.radians(44) * math.sin(2 * math.pi * spin))
        cam.dof.focus_distance = mix(CAM - 0.3, max(0.6, cursor.location.y + CAM), ease(span(f, 103, 111)))
        render(shot % 1000)


def render(n):
    scene.render.filepath = f"{OUT}/{SHOT}-{n:03d}.png"
    bpy.ops.render.render(write_still=True)


def wanted():
    if FRAMES == "all":
        return range(COUNT)
    if "-" in FRAMES:
        a, b = FRAMES.split("-")
        return range(int(a), int(b) + 1)
    return [int(x) for x in FRAMES.split(",")]


# ---------------------------------------------------------------- single objects, no background
def alone(w, h, width, at=(0, 0, 0), high=0.0, dist=14):
    """A camera that sees `width` units around `at`, `high` degrees above it."""
    scene.render.film_transparent = True
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.resolution_x, scene.render.resolution_y = w, h
    cam.sensor_width, cam.lens = 36, 36 * dist / width
    a = math.radians(high)
    camera.location = Vector(at) + Vector((0, -math.cos(a), math.sin(a))) * dist
    camera.rotation_euler = Euler((math.pi / 2 - a, 0, 0))


def face():
    """The island close up for the download section; the page draws the eyes."""
    scene.world.node_tree.nodes["Mapping"].inputs["Rotation"].default_value = (0, 0, math.radians(30))
    root, _ = device(8.6, 2.9, 2.2)
    alone(2600, 1000, 9.0, (0, 0, 0))
    render(0)


def legend(text, size, at, parent, glow=0.0):
    cu = bpy.data.curves.new(text, "FONT")
    cu.body, cu.size, cu.align_x, cu.align_y, cu.extrude = text, size, "CENTER", "CENTER", 0.002
    cu.font = bpy.data.fonts.load(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src", "fonts", "display.woff2"), check_existing=True)
    cu.materials.append(principled("ink", (1, 1, 1), 0.4, Emission_Color=(1, 1, 1, 1), Emission_Strength=glow)[0])
    o = link(bpy.data.objects.new(text, cu))
    o.parent, o.location = parent, at
    return o


def cap(mat):
    """A keycap: narrower on top, soft edges, a shallow dish for the finger."""

    def square(h, c, n=18):
        a = np.linspace(0, np.pi / 2, n)
        q = [np.stack([sx * (h - c) + c * np.cos(a + w), sy * (h - c) + c * np.sin(a + w)], 1) for sx, sy, w in ((1, 1, 0), (-1, 1, np.pi / 2), (-1, -1, np.pi), (1, -1, 3 * np.pi / 2))]
        return np.vstack(q)

    rings = [(0.44, 0.1, -0.16), (0.475, 0.1, -0.15), (0.48, 0.1, -0.13)]
    rings += [(0.48 - 0.085 * k**0.8, 0.1 + 0.03 * k, -0.13 + 0.47 * k) for k in np.linspace(0.05, 1, 16)]
    rings += [(0.395 - 0.06 * (1 - math.cos(a)), 0.13 - 0.02 * math.sin(a), 0.34 + 0.06 * math.sin(a)) for a in np.linspace(0.1, math.pi / 2, 12)]
    rings += [(0.335 * k, 0.11 * k, 0.4 - 0.016 * (1 - k * k)) for k in (0.97, 0.9, 0.75, 0.5, 0.25, 0.02)]
    verts = [(x, y, z) for h, c, z in rings for x, y in square(h, c)]
    k = len(verts) // len(rings)
    faces = [(i * k + j, i * k + (j + 1) % k, (i + 1) * k + (j + 1) % k, (i + 1) * k + j) for i in range(len(rings) - 1) for j in range(k)]
    faces += [tuple((len(rings) - 1) * k + j for j in range(k))]
    me = bpy.data.meshes.new("cap")
    me.from_pydata(verts, [], faces)
    me.shade_smooth()
    me.materials.append(mat)
    return link(bpy.data.objects.new("cap", me))


def key():
    """A corner of the keyboard. Esc goes down, the rest stays."""
    fill.data.energy = 500
    scene.world.node_tree.nodes["Background"].inputs[1].default_value = 0.85
    alone(1500, 1260, 4.0, (0.02, -0.12, -0.14), 47, 20)
    hub = link(bpy.data.objects.new("hub", None))
    hub.rotation_euler.z = math.radians(-18)
    silver, sb = principled("silver", lin("#aebccd"), 0.27, Metallic=1.0)
    case = pill("case", (2.72, 2.72, 0.6), silver, 0.55)
    case.location.z = -0.26
    bed = pill("bed", (2.24, 2.24, 0.14), black, 0.9)
    bed.location.z = 0.0
    lip = square_wire(1.13, 0.1, 0.045, steel)
    chalk = lacquer("cap white", lin("#c3cddb"), 0.45, coat=0.3)
    night = lacquer("cap dark", lin("#14171d"), 0.42, coat=0.45)
    azure = lacquer("cap blue", lin("#0b57ff"), 0.3, coat=1.0)
    move = link(bpy.data.objects.new("esc", None))
    for o in (case, bed, lip, move):
        o.parent = hub
    for name, col, row, mat, size in (("esc", 0, 0, azure, 0.3), ("F1", 1, 0, chalk, 0.25), ("~", 0, 1, night, 0.34), ("1", 1, 1, chalk, 0.27)):
        o = cap(mat)
        o.parent = move if name == "esc" else hub
        o.location = ((col - 0.5) * 1.06, (0.5 - row) * 1.06, 0.2)
        ink = legend(name, size, (o.location.x, o.location.y, 0.6), o.parent, 0.95 if name == "esc" else 0.5)
        if mat is chalk:
            ink.data.materials[0] = principled("ink dark", lin("#1b2027"), 0.5)[0]
    for x in (-1.24, 1.24):
        for y in (-1.24, 1.24):
            o = ball("screw", steel)
            o.scale, o.location, o.parent = (0.05, 0.05, 0.02), (x, y, 0.035), hub
    for f in wanted():
        down = ease(f / (COUNT - 1))
        move.location.z = -0.16 * down
        render(f)


def square_wire(h, c, z, mat):
    a = np.linspace(0, np.pi / 2, 20)
    q = np.vstack([np.stack([sx * (h - c) + c * np.cos(a + w), sy * (h - c) + c * np.sin(a + w), 0 * a + z], 1) for sx, sy, w in ((1, 1, 0), (-1, 1, np.pi / 2), (-1, -1, np.pi), (1, -1, 3 * np.pi / 2))])
    return wire("lip", mat, q, 0.014)


def turning(build, width=2.6, high=8):
    hub = link(bpy.data.objects.new("hub", None))
    for o in build():
        o.parent = hub
    alone(440, 440, width, (0, 0, 0), high)
    for f in wanted():
        hub.rotation_euler = (0, 0, 2 * math.pi * f / COUNT)
        render(f)


def mesh_steel():
    """Woven wire of a microphone."""
    m, b = principled("mesh", lin("#b9c6d8"), 0.25, Metallic=1.0)
    t = m.node_tree
    new, join = t.nodes.new, t.links.new
    tex, total = new("ShaderNodeTexCoord"), None
    for a in (45, -45):
        mp, w = new("ShaderNodeMapping"), new("ShaderNodeTexWave")
        mp.inputs["Rotation"].default_value = (0, math.radians(a), 0)
        w.inputs["Scale"].default_value = 7.5
        join(tex.outputs["Object"], mp.inputs[0])
        join(mp.outputs[0], w.inputs["Vector"])
        if total is None:
            total = w.outputs["Fac"]
        else:
            mx = new("ShaderNodeMath")
            mx.operation = "MAXIMUM"
            join(total, mx.inputs[0])
            join(w.outputs["Fac"], mx.inputs[1])
            total = mx.outputs[0]
    bump, mr, mixer = new("ShaderNodeBump"), new("ShaderNodeMapRange"), new("ShaderNodeMix")
    bump.inputs["Strength"].default_value = 0.7
    join(total, bump.inputs["Height"])
    join(bump.outputs[0], b.inputs["Normal"])
    mr.inputs["From Min"].default_value, mr.inputs["From Max"].default_value = 0.45, 0.75
    join(total, mr.inputs["Value"])
    mixer.data_type = "RGBA"
    join(mr.outputs[0], mixer.inputs["Factor"])
    mixer.inputs[6].default_value, mixer.inputs[7].default_value = (0.004, 0.005, 0.008, 1), (*lin("#c6d2e2"), 1)
    join(mixer.outputs[2], b.inputs["Base Color"])
    return m


def mic():
    head = pill("head", (0.9, 0.9, 1.1), mesh_steel(), 0.98)
    head.location.z = 0.5
    band = pill("band", (0.96, 0.96, 0.16), blue, 0.7)
    band.location.z = 0.2
    foot_ = pill("lower", (0.9, 0.9, 0.62), black, 0.6)
    foot_.location.z = -0.1
    a = np.linspace(math.pi, 2 * math.pi, 60)
    arm = tube("arm", steel)
    lay(arm, even(np.stack([0.66 * np.cos(a), 0 * a, 0.66 * np.sin(a) + 0.16], 1)), 0.05)
    leg = tube("leg", steel)
    lay(leg, even(np.array([(0, 0, -0.48), (0, 0, -0.98)], float)), 0.06)
    foot = pill("foot", (1.0, 0.62, 0.13), black, 0.98)
    foot.location.z = -1.03
    pins = []
    for s in (-1, 1):
        o = ball("pin", steel)
        o.scale, o.location = (0.09, 0.09, 0.09), (0.62 * s, 0, 0.16)
        pins.append(o)
    return [head, band, foot_, arm, leg, foot, *pins]


def screen():
    def box(name, w, h, d, edge, mat, dome=0.0):
        """The island's slab with a flatter outline."""
        global stadium
        keep = stadium

        def soft(length, height, n=48):
            r = min(0.2, height / 2, length / 2)
            a = np.linspace(0, np.pi / 2, n // 2)
            q = []
            for sx, sz, turn in ((1, -1, -np.pi / 2), (1, 1, 0), (-1, 1, np.pi / 2), (-1, -1, np.pi)):
                q.append(np.stack([sx * (length / 2 - r) + r * np.cos(a + turn), sz * (height / 2 - r) + r * np.sin(a + turn)], 1))
            return np.vstack(q)

        stadium = soft
        o = slab(name, mat, w, h, d, edge, dome)
        stadium = keep
        return o

    case = box("case", 2.15, 1.42, 0.2, 0.07, black)
    view = box("view", 2.0, 1.27, 0.04, 0.015, plate, 0.01)
    view.location.y = -0.1
    out_ = [case, view]
    shine, glow = halo()
    glow.inputs[1].default_value = 0.16
    eb.inputs["Emission Strength"].default_value = 1.25
    for i in (-1, 1):
        o = ball("eye", eye)
        o.scale, o.location = (0.13, 0.012, 0.24), (0.3 * i, -0.128, 0.02)
        out_.append(o)
        bpy.ops.mesh.primitive_circle_add(vertices=48, radius=1, fill_type="NGON", rotation=(math.pi / 2, 0, 0))
        h = bpy.context.object
        bpy.ops.object.transform_apply(rotation=True)
        h.data.materials.append(shine)
        h.scale, h.location = (0.36, 1, 0.48), (0.3 * i, -0.125, 0.02)
        out_.append(h)
    leg = pill("leg", (0.3, 0.1, 0.6), steel, 0.5)
    leg.location = (0, 0.1, -0.86)
    foot = pill("foot", (1.0, 0.62, 0.08), steel, 0.95)
    foot.location = (0, 0.04, -1.13)
    out_ += [leg, foot]
    for o in out_:
        o.location.z += 0.2
    return out_


def pointer():
    root, layers = pointer3d()
    for o in layers:
        o.scale = (1.35,) * 3
        o.rotation_euler = (math.pi / 2, 0, 0)
    return layers


def knot():
    """A knot tied in the same glass line: «узелок на память»."""
    a = np.linspace(0, 2 * np.pi, 1200)
    p = np.stack([np.sin(a) + 2 * np.sin(2 * a), -np.sin(3 * a) * 1.15, np.cos(a) - 2 * np.cos(2 * a)], 1) * 0.34
    o = Voice()
    o.lay(even(p), 0.215, (0.0, 0.34), closed=True)
    return o.parts


def cloud():
    """A puff of glass with light inside."""
    parts = [(-0.66, 0, -0.2, 0.46), (0, 0.02, 0.14, 0.68), (0.64, 0, -0.14, 0.5), (0.22, -0.1, -0.24, 0.46), (-0.28, -0.06, -0.26, 0.44)]
    res = []
    for mat, cut_ in ((glass, 0.0), (lit("cloud", [(0.0, "#dbe9ff"), (1.0, "#dbe9ff")], 0.62, 1.15, 0.3), 0.13)):
        balls = []
        for x, y, z, r in parts:
            b = ball("puff", mat)
            r -= cut_
            b.scale, b.location = (r, r * 0.86, r), (x, y, z)
            balls.append(b)
        bpy.ops.object.select_all(action="DESELECT")
        for b in balls:
            b.select_set(True)
        bpy.context.view_layer.objects.active = balls[0]
        bpy.ops.object.join()
        o = bpy.context.object
        bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
        m = o.modifiers.new("r", "REMESH")
        m.mode, m.voxel_size, m.use_smooth_shade = "VOXEL", 0.025, True
        s = o.modifiers.new("s", "SMOOTH")
        s.factor, s.iterations = 0.6, 24
        res.append(o)
    return res


if SHOT == "film":
    film(wanted())
elif SHOT == "blink":
    film([1000 + f for f in wanted()])
elif SHOT in ("face", "key"):
    {"face": face, "key": key}[SHOT]()
else:
    turning({"mic": mic, "screen": screen, "cursor": pointer, "knot": knot, "cloud": cloud}[SHOT])
