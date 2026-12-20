"""Decimate a glTF mesh with Blender and export a lighter glTF.

    blender --background --python tools/decimate_gltf.py -- <in.gltf> <out.gltf> <ratio>

Used for the Poly Haven hero trees, whose raw meshes are millions of
triangles: the decimated copy keeps the 2k PBR maps (re-exported next to
the output) and a fraction of the geometry.
"""

import sys

import bpy

args = sys.argv[sys.argv.index("--") + 1:]
source, target, ratio = args[0], args[1], float(args[2])

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=source)
meshes = [obj for obj in bpy.context.scene.objects if obj.type == "MESH"]
if not meshes:
    raise SystemExit("no meshes imported")
bpy.ops.object.select_all(action="DESELECT")
for obj in meshes:
    obj.select_set(True)
bpy.context.view_layer.objects.active = meshes[0]
if len(meshes) > 1:
    bpy.ops.object.join()
obj = bpy.context.view_layer.objects.active
before = len(obj.data.polygons)
modifier = obj.modifiers.new("decimate", "DECIMATE")
modifier.ratio = ratio
bpy.ops.object.modifier_apply(modifier=modifier.name)
after = len(obj.data.polygons)
bpy.ops.export_scene.gltf(
    filepath=target,
    export_format="GLTF_SEPARATE",
    export_texture_dir="textures",
    export_yup=True,
)
print(f"DECIMATED {before} -> {after} polygons")
