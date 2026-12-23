"""Bake a Blender scene's materials into PBR maps for CUBES.

    blender --background <scene.blend> --python tools/blender_bake_materials.py -- \
        --output <dir> [--max 512] [--only material_a,material_b]

CUBES renders PBR texture maps; Blender renders shader node graphs. This
bakes the graph's *appearance* into the maps CUBES understands - base colour,
roughness, normal - with Cycles in CPU mode only (the GPU is never used by
this script), so the original materials are represented rather than
approximated from their source texture links.

Resumable: a material whose maps already exist in <dir> is skipped, so a
long bake can be stopped and restarted safely. The .blend is never saved.
"""

import os
import sys

import bpy


def arguments() -> list[str]:
    argv = sys.argv
    return argv[argv.index("--") + 1 :] if "--" in argv else []


def setting(argv: list[str], name: str, default=None):
    return argv[argv.index(name) + 1] if name in argv else default


def main() -> None:
    argv = arguments()
    output = setting(argv, "--output")
    if not output:
        raise SystemExit("--output <dir> is required")
    size = int(setting(argv, "--max", "512"))
    only = setting(argv, "--only")
    wanted = {name.strip() for name in only.split(",")} if only else None
    os.makedirs(output, exist_ok=True)

    scene = bpy.context.scene
    # CPU only: this script never touches the GPU.
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = 16
    scene.render.bake.margin = 4
    scene.render.image_settings.file_format = "PNG"

    # A representative object per material: baking needs UVs, a surface and
    # an object that is actually in the view layer (excluded ones such as the
    # fog volume cannot be selected for a bake).
    representative = {}
    for obj in bpy.context.view_layer.objects:
        if obj.type != "MESH":
            continue
        for slot in obj.material_slots:
            if slot.material and slot.material.name not in representative:
                representative[slot.material.name] = obj.name

    passes = {
        "base": ("DIFFUSE", {"pass_filter": {"COLOR"}}),
        "rough": ("ROUGHNESS", {}),
        "normal": ("NORMAL", {}),
    }

    material_names = sorted(representative)
    print(f"BAKE {len(material_names)} materials at {size}px into {output}")
    for material_name in material_names:
        if wanted is not None and material_name not in wanted:
            continue
        targets = {name: os.path.join(output, f"{material_name}-{name}.png") for name in passes}
        if all(os.path.exists(path) for path in targets.values()):
            print(f"BAKE skip (exists) {material_name}")
            continue
        material = bpy.data.materials.get(material_name)
        obj = bpy.data.objects.get(representative[material_name])
        if not material or not material.use_nodes or not obj:
            print(f"BAKE skip (no nodes or object) {material_name}")
            continue
        bpy.ops.object.select_all(action="DESELECT")
        obj.select_set(True)
        bpy.context.view_layer.objects.active = obj
        tree = material.node_tree
        image_node = tree.nodes.new("ShaderNodeTexImage")
        for pass_name, (bake_type, options) in passes.items():
            target = targets[pass_name]
            if os.path.exists(target):
                continue
            image = bpy.data.images.new(f"bake-{material_name}-{pass_name}", size, size, alpha=False)
            image.colorspace_settings.name = "sRGB" if pass_name == "base" else "Non-Color"
            image_node.image = image
            for node in tree.nodes:
                node.select = False
            image_node.select = True
            tree.nodes.active = image_node
            bpy.ops.object.bake(type=bake_type, **options)
            image.filepath_raw = target
            image.file_format = "PNG"
            image.save()
            bpy.data.images.remove(image)
            print(f"BAKE wrote {target}")
        tree.nodes.remove(image_node)
    print("BAKE done")


main()
