"""Bake a Blender scene's materials into PBR maps for CUBES.

    blender --background <scene.blend> --python tools/blender_bake_materials.py -- \
        --output <dir> [--max 512] [--samples 1] [--margin 4] \
        [--only material_a,material_b] \
        [--include-all] [--representative mat=object,mat=PLANE]

CUBES renders PBR texture maps; Blender renders shader node graphs. This
bakes the graph's *appearance* into the maps CUBES understands - base colour,
roughness, normal - with Cycles in CPU mode only (the GPU is never used by
this script), so the original materials are represented rather than
approximated from their source texture links.

Representatives are normally meshes in the active view layer. `--include-all`
also accepts meshes from excluded collections (temporarily linking them for
the bake, never saving the .blend), and `--representative mat=PLANE` bakes a
UV-mapped material into a temporary unit plane whose UVs cover the whole map
- the right representative for material graphs that sample their textures in
UV space and whose only users are curves or prototype objects.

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


def make_plane(material):
    """A unit quad with 0..1 UVs carrying `material` (for full-map bakes)."""
    mesh = bpy.data.meshes.new("_bake_plane_mesh")
    mesh.from_pydata(
        [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 1.0, 0.0), (0.0, 1.0, 0.0)],
        [],
        [(0, 1, 2, 3)],
    )
    uv = mesh.uv_layers.new(name="UVMap")
    for loop, co in zip(uv.data, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]):
        loop.uv = co
    mesh.materials.append(material)
    mesh.update()
    obj = bpy.data.objects.new("_bake_plane", mesh)
    return obj


def polygon_count(obj) -> int:
    if obj.type == "MESH":
        return len(obj.data.polygons)
    return 0


def choose_representative(material_name, overrides, view_layer_representative, all_objects, include_all):
    """(object, temporary_plane) for one material, or (None, False)."""
    choice = overrides.get(material_name)
    if choice == "PLANE":
        return None, True
    if choice:
        return bpy.data.objects.get(choice), False
    if material_name in view_layer_representative:
        return bpy.data.objects.get(view_layer_representative[material_name]), False
    if include_all:
        material = bpy.data.materials.get(material_name)
        candidates = [
            bpy.data.objects.get(name)
            for name in all_objects.get(material_name, ())
        ]
        candidates = [obj for obj in candidates if obj and obj.type == "MESH"]
        if candidates:
            return min(candidates, key=polygon_count), False
    return None, False


def main() -> None:
    argv = arguments()
    output = setting(argv, "--output")
    if not output:
        raise SystemExit("--output <dir> is required")
    size = int(setting(argv, "--max", "512"))
    only = setting(argv, "--only")
    wanted = {name.strip() for name in only.split(",")} if only else None
    include_all = "--include-all" in argv
    overrides = {}
    for pair in filter(None, (setting(argv, "--representative", "") or "").split(",")):
        material_name, _, target = pair.partition("=")
        overrides[material_name.strip()] = target.strip()
    os.makedirs(output, exist_ok=True)

    scene = bpy.context.scene
    view_layer = bpy.context.view_layer
    # CPU only: this script never touches the GPU.
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    # The baked passes (diffuse colour, roughness, normal) are noise-free on
    # broad UV islands: one sample is enough there and sixteen made the bake
    # hours long. Thin needle UV islands can miss their texel centre at higher
    # resolutions, so --samples lets a resumable re-bake cover them.
    scene.cycles.samples = max(1, int(setting(argv, "--samples", "1")))
    scene.render.bake.margin = max(0, int(setting(argv, "--margin", "4")))
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"

    # A representative object per material: baking needs UVs, a surface and
    # an object that can be selected in the view layer.
    representative = {}
    for obj in view_layer.objects:
        if obj.type != "MESH":
            continue
        for slot in obj.material_slots:
            if slot.material and slot.material.name not in representative:
                representative[slot.material.name] = obj.name
    all_objects = {}
    for obj in bpy.data.objects:
        if obj.type != "MESH":
            continue
        for slot in obj.material_slots:
            if slot.material:
                all_objects.setdefault(slot.material.name, []).append(obj.name)

    passes = {
        # The base image carries alpha, which Cycles' DIFFUSE/COLOR bake writes
        # from the shader's alpha socket when the target image has an alpha
        # channel (foliage cutouts read it from this same texture at runtime).
        "base": ("DIFFUSE", {"pass_filter": {"COLOR"}}),
        "rough": ("ROUGHNESS", {}),
        "normal": ("NORMAL", {}),
    }

    material_names = sorted(set(representative) | set(all_objects) | set(overrides))
    print(f"BAKE {len(material_names)} materials at {size}px into {output}")
    temp_collection = None
    for material_name in material_names:
        if wanted is not None and material_name not in wanted:
            continue
        targets = {name: os.path.join(output, f"{material_name}-{name}.png") for name in passes}
        if all(os.path.exists(path) for path in targets.values()):
            print(f"BAKE skip (exists) {material_name}")
            continue
        material = bpy.data.materials.get(material_name)
        if not material or not material.use_nodes:
            print(f"BAKE skip (no nodes) {material_name}")
            continue
        obj, needs_plane = choose_representative(
            material_name, overrides, representative, all_objects, include_all
        )
        temp_plane = None
        if needs_plane:
            temp_plane = make_plane(material)
            obj = temp_plane
        if obj is None or obj.type != "MESH":
            print(f"BAKE skip (no mesh representative) {material_name}")
            continue

        linked_temporarily = False
        previous_state = {}
        # Bake needs the representative's faces to carry the material being
        # baked: Cycles only writes into the image node of the material on
        # the surface being baked. Swap the object's slots over for the
        # bake and restore them afterwards.
        saved_slots = None
        if temp_plane is None:
            saved_slots = [slot.material for slot in obj.material_slots]
            if saved_slots:
                for slot in obj.material_slots:
                    slot.material = material
            else:
                obj.data.materials.append(material)
                saved_slots = [None]
        if temp_collection is None:
            temp_collection = bpy.data.collections.new("_bake_temp")
            scene.collection.children.link(temp_collection)
        if obj.name not in view_layer.objects:
            temp_collection.objects.link(obj)
            linked_temporarily = True
        previous_state = {
            "hide_render": obj.hide_render,
            "hide_viewport": obj.hide_viewport,
            "in_view_layer": obj.name in view_layer.objects,
        }
        try:
            obj.hide_render = False
            obj.hide_viewport = False
            try:
                obj.hide_set(False)
            except RuntimeError:
                pass
            bpy.context.view_layer.update()
            bpy.ops.object.select_all(action="DESELECT")
            obj.select_set(True)
            view_layer.objects.active = obj
            # Baking does not need the rest of the forest in the render
            # depsgraph: hiding it avoids rebuilding/traversing millions of
            # unrelated faces for every material. Restore afterwards.
            hidden_states = [(other, other.hide_render) for other in scene.objects if other != obj]
            for other, _ in hidden_states:
                other.hide_render = True
            tree = material.node_tree
            image_node = tree.nodes.new("ShaderNodeTexImage")
            try:
                for pass_name, (bake_type, options) in passes.items():
                    target = targets[pass_name]
                    if os.path.exists(target):
                        continue
                    image = bpy.data.images.new(
                        f"bake-{material_name}-{pass_name}",
                        size,
                        size,
                        alpha=pass_name == "base",
                    )
                    image.colorspace_settings.name = "sRGB" if pass_name == "base" else "Non-Color"
                    image_node.image = image
                    for node in tree.nodes:
                        node.select = False
                    image_node.select = True
                    tree.nodes.active = image_node
                    try:
                        bpy.ops.object.bake(type=bake_type, **options)
                        image.filepath_raw = target
                        image.file_format = "PNG"
                        image.save()
                        print(f"BAKE wrote {target}")
                    finally:
                        bpy.data.images.remove(image)
            finally:
                tree.nodes.remove(image_node)
                for other, was_hidden in hidden_states:
                    other.hide_render = was_hidden
        finally:
            if saved_slots is not None:
                for index, slot_material in enumerate(saved_slots):
                    if index < len(obj.material_slots):
                        obj.material_slots[index].material = slot_material
                    else:
                        obj.data.materials.append(slot_material)
            if linked_temporarily:
                temp_collection.objects.unlink(obj)
            elif temp_plane is None:
                obj.hide_render = previous_state.get("hide_render", False)
                obj.hide_viewport = previous_state.get("hide_viewport", False)
            if temp_plane is not None:
                mesh = temp_plane.data
                bpy.data.objects.remove(temp_plane, do_unlink=True)
                bpy.data.meshes.remove(mesh)
            bpy.context.view_layer.update()
    if temp_collection is not None and not temp_collection.objects:
        bpy.data.collections.remove(temp_collection)
    print("BAKE done")


main()
