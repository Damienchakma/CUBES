"""Export a Poly Haven Blender scene to glTF for CUBES - run inside Blender.

    blender --background <scene.blend> --python tools/blender_export_gltf.py -- --report
    blender --background <scene.blend> --python tools/blender_export_gltf.py -- --export <dir>

--report (default) writes nothing: it prints the objects, meshes, materials and
images so the scene is understood before it is converted. --export writes a
.gltf (with its .bin and texture files) into <dir>, which the CUBES glTF
importer can then read. It is a CPU-only conversion: nothing is rendered.
"""

import sys

import bpy
import mathutils


def arguments() -> list[str]:
    """The arguments after the `--` separator."""
    argv = sys.argv
    return argv[argv.index("--") + 1 :] if "--" in argv else []


def report() -> None:
    scene = bpy.context.scene
    print(f"BLENDER-REPORT scene={scene.name!r} objects={len(scene.objects)}")
    meshes = [obj for obj in scene.objects if obj.type == "MESH"]
    vertices = sum(len(obj.data.vertices) for obj in meshes)
    polygons = sum(len(obj.data.polygons) for obj in meshes)
    print(f"BLENDER-REPORT meshes={len(meshes)} vertices={vertices} polygons={polygons}")
    libraries = sorted({library.filepath for library in bpy.data.libraries})
    print(f"BLENDER-REPORT linked_libraries={libraries}")
    materials = sorted({slot.material.name for obj in meshes for slot in obj.material_slots if slot.material})
    print(f"BLENDER-REPORT materials={len(materials)} {materials[:20]}")
    images = sorted({(image.name, image.size[0], image.size[1], image.source) for image in bpy.data.images if image.name != "Render Result"})
    for name, width, height, source in images:
        print(f"BLENDER-REPORT image {name!r} {width}x{height} {source}")
    collections = [collection.name for collection in bpy.data.collections]
    print(f"BLENDER-REPORT collections={collections}")
    for obj in scene.objects:
        if obj.type == "CAMERA":
            matrix = obj.matrix_world
            location = tuple(round(value, 2) for value in matrix.translation)
            print(f"BLENDER-REPORT camera {obj.name!r} location={location}")
            forward = -(matrix.to_3x3() @ mathutils.Vector((0.0, 0.0, 1.0)))
            print(f"BLENDER-REPORT camera forward={tuple(round(v, 3) for v in forward)}")
            print(f"BLENDER-REPORT camera lens={obj.data.lens} sensor={obj.data.sensor_width}")
        elif obj.type == "LIGHT":
            data = obj.data
            colour = tuple(round(value, 3) for value in data.color)
            direction = -(obj.matrix_world.to_3x3() @ mathutils.Vector((0.0, 0.0, 1.0)))
            print(
                f"BLENDER-REPORT light {obj.name!r} {data.type} energy={data.energy}"
                f" colour={colour} direction={tuple(round(v, 3) for v in direction)}"
                f" location={tuple(round(v, 2) for v in obj.matrix_world.translation)}"
            )


def export(target: str) -> None:
    bpy.ops.export_scene.gltf(
        filepath=target,
        export_format="GLTF_SEPARATE",
        # Modifiers are NOT applied: a subdivision modifier on 2.8 M polygons
        # could explode the geometry and the machine's memory.
        export_apply=False,
        export_yup=True,
        export_cameras=False,
        export_lights=False,
    )
    print(f"BLENDER-EXPORT wrote {target}")


def main() -> None:
    argv = arguments()
    if argv[:1] == ["--export"] and len(argv) > 1:
        export(argv[1])
    else:
        report()


main()
