"""Import a licensed Boulder 01 glTF. Keep scanned UVs, close seams and carve a tread."""

import argparse
import sys
from math import cos, sin
from pathlib import Path

import bmesh
import bpy
from mathutils import Vector

# Source orientation, tread height, depth, asymmetric shear, triangles
CUTS = [
    (0.08, 1.16, 0.96, -0.11, 34000),
    (2.78, 1.36, 0.80, 0.28, 29500),
    (-0.62, 1.17, 1.04, -0.38, 25500),
    (3.72, 1.34, 0.88, 0.14, 21500),
]


def prepare(source, out, index):
    angle, height, depth, shear, count = CUTS[index]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(source))
    obj = bpy.context.object
    mesh = obj.data
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.remove_doubles(bm, verts=list(bm.verts), dist=0.00001)
    assert not any(not edge.is_manifold for edge in bm.edges)
    center = sum((Vector(v) for v in obj.bound_box), Vector()) / 8
    for v in bm.verts:
        a, b, h = (v.co - center) * 1.09
        x = b * cos(angle) - a * sin(angle)
        y = -a * cos(angle) - b * sin(angle)
        # Continuous compression preserves detail at the lip; retain fractured lower faces.
        z = h * height
        if z > 0:
            z = z / (1 + 4.1 * z)
        taper = 1 + min(z, 0) * (0.19, 0.24, 0.14, 0.29)[index]
        if index == 1:
            y *= 1 + 0.32 * x
            x += 0.18 * sin(3 * y)
        elif index == 2:
            x *= 1 + 0.23 * y
            z += 0.10 * x * min(z, 0)
        elif index == 3:
            x -= 0.34 * y * y
            y += 0.17 * sin(4 * x)
        # Expose the original fractured base beneath a broad tread.
        if z < 0:
            z *= 1.08 + 0.085 * sin(x * 4 + index) * cos(y * 5)
        v.co = (
            (x + shear * y) * taper + shear * z,
            y * depth * taper,
            z + shear * x * 0.08,
        )
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    if mesh.has_custom_normals:
        bpy.ops.mesh.customdata_custom_splitnormals_clear()
    obj.name = f"Basalt_{index}"
    bpy.ops.object.shade_smooth()
    dec = obj.modifiers.new("Preserve silhouette", "DECIMATE")
    dec.ratio = min(1, count / len(mesh.polygons))
    dec.use_collapse_triangulate = True
    bpy.ops.object.modifier_apply(modifier=dec.name)
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    assert not any(not e.is_manifold for e in bm.edges)
    print(obj.name, len(bm.faces), "triangles", obj.dimensions)
    bm.free()
    bpy.ops.export_scene.gltf(
        filepath=str(out / f"step-{index}.glb"),
        export_format="GLB",
        use_selection=True,
        export_materials="NONE",
        export_animations=False,
        export_extras=False,
    )


parser = argparse.ArgumentParser()
parser.add_argument("source", type=Path)
parser.add_argument("out", type=Path)
parser.add_argument("indices", type=int, nargs="+")
args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
args.out.mkdir(parents=True, exist_ok=True)
for index in args.indices:
    prepare(args.source.resolve(), args.out.resolve(), index)
