"""Bake the parrotlet's body form from a CC0 sculpt into src/body.sdf.

    blender -b --factory-startup -P tools/bake_bird.py -- lovebird-parrot.glb src/body.sdf

The sculpt is "Lovebird Parrot" by Mint, CC0 1.0: https://mint.gg/free-3d-models/lovebird-parrot
Only the shape of the head and body is used. Block, feet, beak and tail are cut away here; the
app adds its own, along with plumage, wings, eyes and the skeleton.
Output: i16 distances (1 = 1/100000 unit), x from 0 up, then y, then z, after a header of
three u16 sizes and four f32 (spacing and origin), little-endian.
"""
import colorsys, math, struct, sys
import bmesh, bpy, numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

src, out = sys.argv[sys.argv.index("--") + 1:][:2]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=src)
ob = next(o for o in bpy.data.objects if o.type == "MESH")
im = bpy.data.images["diffuse"]
W, H = im.size
px = np.array(im.pixels[:], dtype=np.float32).reshape(H, W, 4)

bm = bmesh.new()
bm.from_mesh(ob.data)
bm.transform(ob.matrix_world)
uv = bm.loops.layers.uv.active
# Blender's z-up, facing -y  ->  the app's y-up, facing +z, feet at the origin, sat up 10 degrees.
SCALE = 0.864
lean = Matrix.Rotation(math.radians(-10), 4, "X")
app = lambda p: lean @ (Vector((p.x, p.z + 0.536, -(p.y + 0.083))) * SCALE)
kinds = {"beak": [], "feet": [], "block": [], "pupil": []}
doomed = []
for f in bm.faces:
    u = sum((l[uv].uv for l in f.loops), Vector((0, 0))) / len(f.loops)
    r, g, b, _ = px[int(u.y * H) % H, int(u.x * W) % W]
    h, s, v = colorsys.rgb_to_hsv(r, g, b)
    c = f.calc_center_median()
    kind = None
    if c.z < -0.33 and s < 0.35:
        kind = "block" if v > 0.6 else "feet"
    elif c.z > 0.1 and c.y < -0.55 and (h > 0.955 or h < 0.012) and s > 0.72:
        kind = "beak"
    elif c.z > 0.3 and v < 0.2 and abs(c.x) > 0.12:
        kind = "pupil"
    if kind:
        kinds[kind].append(app(c))
        if kind != "pupil":
            doomed.append(f)
for k, pts in kinds.items():
    a = np.array([p[:] for p in pts]) if pts else np.zeros((1, 3))
    if k == "pupil":
        a = a[a[:, 0] > 0]
    print("LANDMARK", k, len(pts), "min", a.min(0).round(3), "max", a.max(0).round(3), "median", np.median(a, 0).round(3))

bmesh.ops.delete(bm, geom=doomed, context="FACES")
bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=0.0004)
# Keep the biggest piece; crumbs of beak and feet go.
seen, parts = set(), []
for v0 in bm.verts:
    if v0 in seen:
        continue
    stack, part = [v0], []
    seen.add(v0)
    while stack:
        v1 = stack.pop()
        part.append(v1)
        for e in v1.link_edges:
            w = e.other_vert(v1)
            if w not in seen:
                seen.add(w)
                stack.append(w)
    parts.append(part)
parts.sort(key=len, reverse=True)
print("PARTS", [len(p) for p in parts[:8]])
bmesh.ops.delete(bm, geom=[v for p in parts[1:] for v in p], context="VERTS")
for v0 in bm.verts:
    v0.co = app(v0.co)
# Keep the root of the tail, for the feathers to lie on.
TAIL_AT, TAIL_DIR = Vector((0, -0.24, -0.72)), Vector((0, -0.90, -0.435)).normalized()
bmesh.ops.bisect_plane(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:], plane_co=TAIL_AT, plane_no=TAIL_DIR, clear_outer=True)
bmesh.ops.holes_fill(bm, edges=[e for e in bm.edges if e.is_boundary], sides=0)
bmesh.ops.triangulate(bm, faces=bm.faces)
bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
me = bpy.data.meshes.new("form")
bm.to_mesh(me)
form = bpy.data.objects.new("form", me)
bpy.context.scene.collection.objects.link(form)
m = form.modifiers.new("r", "REMESH")
m.mode, m.voxel_size = "VOXEL", 0.012
m = form.modifiers.new("s", "SMOOTH")
m.factor, m.iterations = 0.5, 10  # wrinkles go, form stays
dg = bpy.context.evaluated_depsgraph_get()
ev = form.evaluated_get(dg)
solid = ev.to_mesh()
co = np.array([v.co[:] for v in solid.vertices])
print("FORM verts", len(co), "min", co.min(0).round(3), "max", co.max(0).round(3))
assert len(co) > 20000, "the form is not watertight"
tree = BVHTree.FromPolygons([v.co for v in solid.vertices], [p.vertices[:] for p in solid.polygons])

STEP = 0.02
lo = np.array([-0.06, co[:, 1].min() - 0.07, co[:, 2].min() - 0.07])
hi = np.array([max(co[:, 0].max(), -co[:, 0].min()) + 0.07, co[:, 1].max() + 0.07, co[:, 2].max() + 0.07])
n = np.ceil((hi - lo) / STEP).astype(int) + 1


def signed(p):
    q, normal, _, d = tree.find_nearest(p)
    return d if (p - q).dot(normal) > 0 else -d


def smooth(a, b, x):
    t = min(max((x - a) / (b - a), 0), 1)
    return t * t * (3 - 2 * t)


d = np.zeros(n[::-1])
for k in range(n[2]):
    for j in range(n[1]):
        for i in range(n[0]):
            x, y, z = lo + np.array([i, j, k]) * STEP
            d[k, j, i] = (signed(Vector((x, y, z))) + signed(Vector((-x, y, z)))) / 2  # made symmetrical
            # A full chin where the open bill was, and a tail root that thins out under the feathers.
            t = min(max((0.96 - y) / 0.18, 0), 1)
            chin = math.dist((x, y, z), (0, 0.96 - 0.18 * t, 0.265 - 0.025 * t)) - 0.120
            h = max(0.06 - abs(d[k, j, i] - chin), 0) / 0.06
            d[k, j, i] = min(d[k, j, i], chin) - h * h * 0.015
            d[k, j, i] += 0.11 * smooth(0.12, -0.27, y) * smooth(-0.25, -0.42, z)
            # A parrotlet's throat is one smooth curve from chin to breast: take off the sculpt's ridge.
            front = np.interp(y, (0.60, 0.70, 0.80, 0.90, 1.00, 1.06, 1.10), (0.330, 0.355, 0.369, 0.374, 0.380, 0.390, 0.405))
            if 0.6 < y < 1.1:
                d[k, j, i] = max(d[k, j, i], z - front + 1.2 * x * x)
            # Nothing of the head but the bill reaches this far: clip off what is left of it.
            d[k, j, i] = max(d[k, j, i], z - 0.405)
with open(out, "wb") as f:
    f.write(struct.pack("<3H4f", *n, STEP, *lo))
    f.write(np.clip(d * 1e5, -32767, 32767).astype("<i2").tobytes())
print("BAKED", n, lo.round(4), d.size * 2 // 1024, "KB")
# A table of cross-sections, for placing wings and bones.
for y in np.arange(0.05, 1.2, 0.1):
    s = co[abs(co[:, 1] - y) < 0.02]
    if len(s):
        print("SLICE y=%.2f halfwidth %.3f  z %.3f .. %.3f" % (y, abs(s[:, 0]).max(), s[:, 2].min(), s[:, 2].max()))
bpy.ops.wm.obj_export(filepath=out + ".obj") if "--obj" in sys.argv else None
