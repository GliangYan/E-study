"""blender -b -t 4 --factory-startup --python-exit-code 1 -P tools/world/build.py -- --preview"""

import argparse
import hashlib
import json
import math
import random
import sys
from pathlib import Path

import bpy
from mathutils import Vector

HERE = Path(__file__).resolve().parent
# Historical procedural preview only. Never overwrite the scanned meshes.
OUT = HERE / ".cache/legacy"
OUT.mkdir(parents=True, exist_ok=True)
TEXTURES = HERE.parents[1] / "web/public/world"
STEPS = [
    # seed, depth, height, chipped edge amplitude
    (145, 0.64, 0.46, 0.13),
    (211, 0.57, 0.42, 0.17),
    (382, 0.68, 0.47, 0.14),
    (467, 0.62, 0.43, 0.15),
]
SIDES = 32
PROFILE = [
    (-0.73, 0.24),
    (-0.51, 0.56),
    (-0.23, 0.83),
    (-0.11, 0.86),
    (-0.08, 0.95),
    (0.16, 1),
    (0.23, 0.96),
    (0.26, 0.81),
    (0.27, 0.45),
]


def carve(index, seed, depth, height, chip):
    """Fractured shale with a broad, shallow tread. Local X spans about two units."""
    rng = random.Random(seed)
    vertices, faces = [], []
    angles = [(i + rng.uniform(-0.27, 0.27)) * math.tau / SIDES for i in range(SIDES)]
    outline = [rng.uniform(1 - chip, 1 + chip) for _ in angles]
    lean = rng.uniform(-0.38, 0.38)
    for level, (z, radius) in enumerate(PROFILE):
        for i, angle in enumerate(angles):
            r = radius * (outline[i] + rng.uniform(-0.055, 0.055))
            x, y = math.cos(angle), math.sin(angle)
            dz = rng.uniform(-1, 1) * (
                0.018 if level >= 6 else 0.045 if level >= 3 else 0.115
            )
            vertices.append((r * x + lean * z, r * y * depth, (z + dz) * height * 1.72))
            if level:
                a = (level - 1) * SIDES + i
                b = (level - 1) * SIDES + (i + 1) % SIDES
                faces.extend([(a, b, a + SIDES), (b, b + SIDES, a + SIDES)])
    for start, z, reverse in [(0, -0.79, True), (len(vertices) - SIDES, 0.27, False)]:
        center = len(vertices)
        vertices.append((lean * z, 0, z * height * 1.72))
        for i in range(SIDES):
            face = (center, start + i, start + (i + 1) % SIDES)
            faces.append(face[::-1] if reverse else face)
    mesh = bpy.data.meshes.new(f"Shale_{index}")
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    uv = mesh.uv_layers.new()
    for face in mesh.polygons:
        axes = sorted(range(3), key=lambda i: abs(face.normal[i]))[:2]
        u, v = sorted(axes)
        for loop in face.loop_indices:
            point = vertices[mesh.loops[loop].vertex_index]
            uv.data[loop].uv = (point[u] * 0.46 + 0.5, point[v] * 0.46 + 0.5)
    obj = bpy.data.objects.new(mesh.name, mesh)
    bpy.context.collection.objects.link(obj)
    return obj


def export(index, params, force):
    path = OUT / f"step-{index}.glb"
    # The cache lives beside the generated files, but only GLBs need to ship.
    marker = HERE / ".cache" / f"step-{index}"
    key = hashlib.sha256(json.dumps([params, SIDES, PROFILE, 1]).encode()).hexdigest()
    if not force and path.exists() and marker.exists() and marker.read_text() == key:
        print("Reuse", path)
        return
    rock = carve(index, *params)
    rock.select_set(True)
    bpy.context.view_layer.objects.active = rock
    bpy.ops.export_scene.gltf(
        filepath=str(path),
        use_selection=True,
        export_format="GLB",
        export_materials="NONE",
        export_animations=False,
        export_extras=False,
    )
    bpy.data.objects.remove(rock, do_unlink=True)
    marker.parent.mkdir(exist_ok=True)
    marker.write_text(key)


def textured(name, image):
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    graph = material.node_tree
    shader = graph.nodes.get("Principled BSDF")

    def texture(file):
        node = graph.nodes.new("ShaderNodeTexImage")
        node.image = bpy.data.images.load(str(TEXTURES / file), check_existing=True)
        return node.outputs[0]

    color = texture(image)
    if name == "Earth":
        mix = graph.nodes.new("ShaderNodeMixRGB")
        graph.links.new(texture("clouds.jpg"), mix.inputs[0])
        graph.links.new(color, mix.inputs[1])
        mix.inputs[2].default_value = (0.95, 0.98, 1, 1)
        color = mix.outputs[0]
    else:
        normal = graph.nodes.new("ShaderNodeNormalMap")
        source = texture("nor_gl.jpg")
        source.node.image.colorspace_settings.name = "Non-Color"
        graph.links.new(source, normal.inputs[1])
        graph.links.new(normal.outputs[0], shader.inputs["Normal"])
    graph.links.new(color, shader.inputs["Base Color"])
    return material


def preview():
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.samples = 8
    scene.cycles.use_denoising = True
    scene.render.resolution_x = 768
    scene.render.resolution_y = 512
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = True
    scene.render.filepath = str(OUT / "preview.png")
    bpy.ops.object.camera_add(location=(0, -10, 0), rotation=(math.pi / 2, 0, 0))
    scene.camera = bpy.context.object
    scene.camera.data.type = "ORTHO"
    scene.camera.data.ortho_scale = 6
    bpy.ops.mesh.primitive_uv_sphere_add(segments=96, ring_count=64, radius=1.29)
    earth = bpy.context.object
    earth.rotation_euler = (0.18, -0.18, -1.1)
    earth.data.materials.append(textured("Earth", "daymap.jpg"))
    bpy.ops.object.shade_smooth()
    stone = textured("Stone", "diff.jpg")
    for i in range(4):
        bpy.ops.import_scene.gltf(filepath=str(OUT / f"step-{i}.glb"))
        obj = bpy.context.selected_objects[0]
        angle = 0.48 + i * math.pi / 2
        obj.location = (
            2.17 * math.cos(angle),
            -0.8 * math.sin(angle),
            1.6 * math.sin(angle),
        )
        obj.scale = (0.5,) * 3
        obj.rotation_euler = (0.54, 0.1, angle * 0.25)
        obj.data.materials.append(stone)
        obj.visible_shadow = False
    for direction, energy, color in [
        ((0, -3, 0), 0.68, (0.34, 0.5, 0.87)),
        ((-4, -2, 4), 8, (1, 0.92, 0.81)),
        ((2, 1, 2), 4, (0.39, 0.62, 1)),
    ]:
        bpy.ops.object.light_add(type="SUN")
        lamp = bpy.context.object
        lamp.rotation_euler = Vector(direction).to_track_quat("Z", "Y").to_euler()
        lamp.data.energy, lamp.data.color = energy, color
    bpy.ops.render.render(write_still=True)


parser = argparse.ArgumentParser()
parser.add_argument("--only", type=int, choices=range(4))
parser.add_argument("--force", action="store_true")
parser.add_argument("--preview", action="store_true")
args = parser.parse_args(
    sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
)
bpy.ops.wm.read_factory_settings(use_empty=True)
for i, config in enumerate(STEPS):
    if args.only is None or i == args.only:
        export(i, config, args.force)
if args.preview:
    preview()
