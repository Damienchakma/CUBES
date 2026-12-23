"""Deep report of a Blender scene, for the CUBES Blender compatibility adapter.

    blender --background <scene.blend> --python tools/blender_scene_report.py -- [--json <out.json>]

Prints (and optionally writes as JSON) everything the adapter has to
represent: the collection tree, every object with its type, parent and
transform, every material with the node types of its graph, every image with
its colour space, the world's nodes and settings, cameras and lights.

It reads the file only: nothing is saved, nothing is rendered.
"""

import json
import sys

import bpy


def arguments() -> list[str]:
    argv = sys.argv
    return argv[argv.index("--") + 1 :] if "--" in argv else []


def node_summary(tree) -> dict:
    if tree is None:
        return {}
    types = {}
    for node in tree.nodes:
        types[node.type] = types.get(node.type, 0) + 1
    return {"nodes": types, "links": len(tree.links)}


def collection_tree(collection, depth=0) -> list[str]:
    lines = [f"{'  ' * depth}- {collection.name} ({len(collection.objects)} objects)"]
    for child in collection.children:
        lines.extend(collection_tree(child, depth + 1))
    return lines


def main() -> None:
    argv = arguments()
    scene = bpy.context.scene
    report = {"scene": scene.name, "collections": [], "objects": [], "materials": [],
              "images": [], "world": {}, "cameras": [], "lights": []}

    report["collections"] = collection_tree(scene.collection)
    for obj in scene.objects:
        entry = {
            "name": obj.name,
            "type": obj.type,
            "parent": obj.parent.name if obj.parent else None,
            "collections": [collection.name for collection in obj.users_collection],
            "location": [round(v, 3) for v in obj.matrix_world.translation],
            "scale": [round(v, 3) for v in obj.matrix_world.to_scale()],
            "materials": [slot.material.name for slot in getattr(obj, "material_slots", []) if slot.material],
            "instanced": bool(obj.instance_type),
            "instance_type": obj.instance_type,
            "vertex_count": len(obj.data.vertices) if obj.type == "MESH" else None,
        }
        report["objects"].append(entry)
        if obj.type == "CAMERA":
            report["cameras"].append({
                "name": obj.name,
                "lens": obj.data.lens,
                "sensor": obj.data.sensor_width,
                "clip": [obj.data.clip_start, obj.data.clip_end],
                "world_location": [round(v, 3) for v in obj.matrix_world.translation],
            })
        if obj.type == "LIGHT":
            report["lights"].append({
                "name": obj.name,
                "type": obj.data.type,
                "energy": obj.data.energy,
                "colour": [round(v, 3) for v in obj.data.color],
            })

    for material in bpy.data.materials:
        entry = {"name": material.name, "users": material.users,
                 "use_nodes": material.use_nodes, "blend_method": material.blend_method}
        if material.use_nodes:
            entry.update(node_summary(material.node_tree))
        report["materials"].append(entry)

    for image in bpy.data.images:
        if image.name == "Render Result":
            continue
        report["images"].append({
            "name": image.name,
            "size": list(image.size),
            "source": image.source,
            "colorspace": image.colorspace_settings.name,
            "filepath": image.filepath,
        })

    world = scene.world
    if world:
        report["world"] = {
            "name": world.name,
            "use_nodes": world.use_nodes,
            "background": node_summary(world.node_tree) if world.use_nodes else {},
            "color": [round(v, 3) for v in world.color],
        }

    report["render"] = {
        "engine": scene.render.engine,
        "resolution": [scene.render.resolution_x, scene.render.resolution_y],
        "film_transparent": scene.render.film_transparent,
        "view_transform": scene.view_settings.view_transform,
        "look": scene.view_settings.look,
        "exposure": scene.view_settings.exposure,
    }

    text = json.dumps(report, indent=2)
    if "--json" in argv:
        target = argv[argv.index("--json") + 1]
        with open(target, "w", encoding="utf-8") as handle:
            handle.write(text)
        print(f"SCENE-REPORT written to {target}")
    else:
        print(text)


main()
