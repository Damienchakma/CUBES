"""Export an original Blender environment scene for the CUBES engine.

Run with the scene as the background file:

    blender --background <scene.blend> --python tools/blender_export_forest.py -- \
        --output <export-dir> [--limit N]

The export is faithful by construction:

* Rendered geometry comes from the *render* depsgraph (a RenderEngine sees
  exactly what a render would draw), not from the preview scene.
* Geometry-nodes instances (1.1M of them in the Pine Forest) are exported as
  binary sidecars (`.veinst`), one per prototype object. CUBES expands them
  with frustum culling at draw time. The GLBs hold each prototype exactly
  once, welds vertices, and keeps the original UVs and split normals.
* Static (non-instanced) meshes are exported with their world transforms
  baked into the vertices, one GLB per (object, material).
* Vertex colors are *not* exported: the CUBES materials are baked from the
  evaluated materials (see tools/blender_bake_materials.py), which is where
  the vertex colours actually show up.
* `manifest.json` carries the camera, lights, world settings and the file
  lists the CUBES scene translator consumes.

The .blend file is never modified; nothing is saved back to it.
"""

import argparse
import hashlib
import json
import os
import struct
import sys
import time

import bpy
import numpy as np

# ---------------------------------------------------------------------------
# usdz/gltf axis conversion: glTF is +Y up, Blender is +Z up.
# (x, y, z)_gltf = C * (x, y, z)_blender with C = [[1,0,0],[0,0,1],[0,-1,0]].
# ---------------------------------------------------------------------------
C_AXIS = np.array([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]], dtype=np.float64)

SIDECAR_MAGIC = b"VEINST01"
SIDECAR_VERSION = 1


def log(message):
    print(f"EXPORT {message}", flush=True)


def sanitize(name: str) -> str:
    cleaned = "".join(c if (c.isalnum() or c in "._-") else "_" for c in name)
    return cleaned or "unnamed"


# ---------------------------------------------------------------------------
# Minimal GLB writer (single mesh, single primitive, one material).
# ---------------------------------------------------------------------------

def _pad4(data: bytes, pad: bytes = b"\x00") -> bytes:
    while len(data) % 4:
        data += pad
    return data


def write_glb(path: str, positions, normals, uvs, indices, material_name: str):
    positions = np.ascontiguousarray(positions, dtype=np.float32)
    normals = np.ascontiguousarray(normals, dtype=np.float32)
    uvs = np.ascontiguousarray(uvs, dtype=np.float32)
    indices64 = np.ascontiguousarray(
        indices, dtype=np.uint32 if indices.max(initial=0) > 65535 else np.uint16
    ).reshape(-1)

    bin_parts = []
    buffer_views = []
    accessors = []
    offset = 0

    def add_view(data: bytes, target: int | None):
        nonlocal offset
        pad = (4 - offset % 4) % 4
        if pad:
            bin_parts.append(b"\x00" * pad)
            offset += pad
        view = {"buffer": 0, "byteOffset": offset, "byteLength": len(data)}
        if target is not None:
            view["target"] = target
        bin_parts.append(data)
        buffer_views.append(view)
        offset += len(data)
        return len(buffer_views) - 1

    def add_accessor(view: int, component_type: int, count: int, atype: str,
                     maxv=None, minv=None):
        accessor = {
            "bufferView": view,
            "componentType": component_type,
            "count": int(count),
            "type": atype,
        }
        if maxv is not None:
            accessor["max"] = [float(v) for v in maxv]
            accessor["min"] = [float(v) for v in minv]
        accessors.append(accessor)
        return len(accessors) - 1

    pos_bytes = positions.tobytes()
    nor_bytes = normals.tobytes()
    uv_bytes = uvs.tobytes()
    idx_bytes = indices64.tobytes()

    ARRAY_BUFFER = 34962
    ELEMENT_ARRAY_BUFFER = 34963

    min_pos = positions.min(axis=0)
    max_pos = positions.max(axis=0)

    pos_view = add_view(pos_bytes, ARRAY_BUFFER)
    pos_accessor = add_accessor(pos_view, 5126, len(positions), "VEC3", max_pos, min_pos)
    nor_view = add_view(nor_bytes, ARRAY_BUFFER)
    nor_accessor = add_accessor(nor_view, 5126, len(normals), "VEC3")
    uv_view = add_view(uv_bytes, ARRAY_BUFFER)
    uv_accessor = add_accessor(uv_view, 5126, len(uvs), "VEC2")
    idx_view = add_view(idx_bytes, ELEMENT_ARRAY_BUFFER)
    idx_accessor = add_accessor(idx_view, 5123 if indices64.dtype == np.uint16 else 5125,
                                len(indices64), "SCALAR")

    bin_blob = b"".join(bin_parts)
    bin_blob = _pad4(bin_blob)

    gltf = {
        "asset": {"version": "2.0", "generator": "cubes-blender-export"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": material_name}],
        "meshes": [
            {
                "primitives": [
                    {
                        "attributes": {
                            "POSITION": pos_accessor,
                            "NORMAL": nor_accessor,
                            "TEXCOORD_0": uv_accessor,
                        },
                        "indices": idx_accessor,
                        "material": 0,
                    }
                ],
                "name": material_name,
            }
        ],
        "materials": [
            {
                "name": material_name,
                "pbrMetallicRoughness": {
                    "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                    "metallicFactor": 0.0,
                    "roughnessFactor": 1.0,
                },
                "doubleSided": True,
            }
        ],
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{"byteLength": len(bin_blob)}],
    }

    json_bytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
    json_bytes = _pad4(json_bytes, b" ")
    total = 12 + 8 + len(json_bytes) + 8 + len(bin_blob)
    with open(path, "wb") as handle:
        handle.write(struct.pack("<III", 0x46546C67, 2, total))  # 'glTF', version 2
        handle.write(struct.pack("<I4s", len(json_bytes), b"JSON"))
        handle.write(json_bytes)
        handle.write(struct.pack("<I4s", len(bin_blob), b"BIN\0"))
        handle.write(bin_blob)


# ---------------------------------------------------------------------------
# Geometry extraction from an evaluated mesh, welded by exact vertex bits.
# ---------------------------------------------------------------------------

def _weld(corner_pos, corner_nor, corner_uv):
    stacked = np.empty((corner_pos.shape[0], 8), dtype=np.float32)
    stacked[:, 0:3] = corner_pos
    stacked[:, 3:6] = corner_nor
    stacked[:, 6:8] = corner_uv
    keys = stacked.view(np.int32).reshape(len(stacked), 8)
    order = np.lexsort(keys.T[::-1])
    sorted_keys = keys[order]
    change = np.any(sorted_keys[1:] != sorted_keys[:-1], axis=1)
    starts = np.concatenate(([0], np.nonzero(change)[0] + 1))
    unique = stacked[order[starts]]
    inverse = np.empty(len(stacked), dtype=np.int64)
    inverse[order] = np.repeat(np.arange(len(starts), dtype=np.int64), np.diff(np.r_[starts, len(stacked)]))
    return unique, inverse.astype(np.uint32)


def mesh_corner_arrays(mesh):
    """Per-corner arrays of an evaluated mesh, plus triangulated loops."""
    loop_count = len(mesh.loops)
    loop_vertex = np.empty(loop_count, dtype=np.int64)
    mesh.loops.foreach_get("vertex_index", loop_vertex)

    vertex_positions = np.empty(len(mesh.vertices) * 3, dtype=np.float32)
    mesh.vertices.foreach_get("co", vertex_positions)
    vertex_positions = vertex_positions.reshape(-1, 3)

    loop_normals = np.empty(loop_count * 3, dtype=np.float32)
    try:
        mesh.corner_normals.foreach_get("vector", loop_normals)
    except Exception:
        mesh.calc_normals()
        mesh.corner_normals.foreach_get("vector", loop_normals)
    loop_normals = loop_normals.reshape(-1, 3)

    uv_layer = mesh.uv_layers.active
    if uv_layer is not None:
        loop_uv = np.empty(loop_count * 2, dtype=np.float32)
        uv_layer.data.foreach_get("uv", loop_uv)
        loop_uv = loop_uv.reshape(-1, 2)
    else:
        # Geometry-nodes curve-to-mesh output stores its UVs as a plain
        # FLOAT_VECTOR corner attribute named "UVMap", not as a UV layer.
        uv_attr = mesh.attributes.get("UVMap")
        if uv_attr is None:
            uv_attr = next(
                (
                    attribute
                    for attribute in mesh.attributes
                    if attribute.domain == "CORNER" and attribute.data_type == "FLOAT_VECTOR"
                ),
                None,
            )
        if uv_attr is not None and len(uv_attr.data) == loop_count:
            raw = np.empty(loop_count * 3, dtype=np.float32)
            uv_attr.data.foreach_get("vector", raw)
            loop_uv = raw.reshape(-1, 3)[:, :2].copy()
        else:
            loop_uv = np.zeros((loop_count, 2), dtype=np.float32)

    poly_material = np.empty(len(mesh.polygons), dtype=np.int64)
    mesh.polygons.foreach_get("material_index", poly_material)

    mesh.calc_loop_triangles()
    tri_loops = np.empty(len(mesh.loop_triangles) * 3, dtype=np.int64)
    mesh.loop_triangles.foreach_get("loops", tri_loops)
    tri_loops = tri_loops.reshape(-1, 3)
    tri_poly = np.empty(len(mesh.loop_triangles), dtype=np.int64)
    mesh.loop_triangles.foreach_get("polygon_index", tri_poly)
    tri_slots = poly_material[tri_poly]

    return vertex_positions, loop_vertex, loop_normals, loop_uv, tri_loops, tri_slots


def extract_primitives(mesh):
    """Splits the mesh into per-material primitives with welded vertices."""
    vertex_positions, loop_vertex, loop_normals, loop_uv, tris, tri_slots = (
        mesh_corner_arrays(mesh)
    )
    primitives = []
    for slot in sorted({int(s) for s in tri_slots}):
        corners = tris[tri_slots == slot].reshape(-1)  # loop indices, flattened
        if len(corners) == 0:
            continue
        corner_pos = vertex_positions[loop_vertex[corners]]
        corner_nor = loop_normals[corners]
        corner_uv = loop_uv[corners]
        welded, remap = _weld(corner_pos, corner_nor, corner_uv)
        triangles = remap.reshape(-1, 3)
        material = slot_material_name(mesh, slot)
        primitives.append(
            {
                "slot": slot,
                "material": material,
                "positions": welded[:, 0:3].astype(np.float32),
                "normals": welded[:, 3:6].astype(np.float32),
                "uvs": welded[:, 6:8].astype(np.float32),
                "indices": triangles.astype(np.uint32),
            }
        )
    return primitives


def slot_material_name(mesh, slot):
    try:
        material = mesh.materials[slot]
    except IndexError:
        return "unassigned"
    return material.name if material else "unassigned"


# ----------------------------------------------------------------------------
# Instance sidecars
# ----------------------------------------------------------------------------

def change_of_basis(matrix):
    """C 4x4 from a 4x4 Blender matrix, as a numpy array (C-contiguous)."""
    out = np.eye(4)
    out[:3, :3] = C_AXIS @ matrix[:3, :3] @ C_AXIS.T
    out[:3, 3] = C_AXIS @ matrix[:3, 3]
    return out


def blender_dir_to_gltf(direction):
    return C_AXIS @ np.asarray(direction, dtype=np.float64)


def change_of_basis_pure(basis=C_AXIS):
    """A pure axis change (not conjugated): maps Blender local points into glTF."""
    out = np.eye(4)
    out[:3, :3] = basis
    return out


def write_sidecar(path, matrices_g, local_center, local_radius):
    """Writes the instance sidecar in the VEINST01 format.

    matrices_g: iterable of 4x4 numpy arrays already in glTF space.
    """
    matrices = list(matrices_g)
    count = len(matrices)
    with open(path, "wb") as handle:
        handle.write(SIDECAR_MAGIC)
        handle.write(struct.pack("<I", SIDECAR_VERSION))
        handle.write(struct.pack("<I", 0))  # flags
        handle.write(struct.pack("<Q", count))
        handle.write(struct.pack("<3f", float(local_center[0]), float(local_center[1]), float(local_center[2])))
        handle.write(struct.pack("<f", float(local_radius)))
        if count:
            block = np.stack(matrices).astype("<f4")  # (N, 4, 4)
            out = np.empty((count, 12), dtype="<f4")
            out[:, 0:3] = block[:, 0:3, 0]   # x axis
            out[:, 3:6] = block[:, 0:3, 1]   # y axis
            out[:, 6:9] = block[:, 0:3, 2]   # z axis
            out[:, 9:12] = block[:, 0:3, 3]  # translation
            out.tofile(handle)
    return count


def local_bounding_sphere(positions):
    mins = positions.min(axis=0)
    maxs = positions.max(axis=0)
    center = (mins + maxs) * 0.5
    radius = float(np.sqrt(((positions - center) ** 2).sum(axis=1)).max()) if len(positions) else 0.0
    return center, radius


def apply_matrix_to_primitives(primitives, matrix):
    rotation = matrix[:3, :3]
    normal_matrix = np.linalg.inv(rotation).T
    offset = matrix[:3, 3]
    for primitive in primitives:
        primitive["positions"] = (primitive["positions"] @ rotation.T) + offset
        normals = primitive["normals"] @ normal_matrix.T
        lengths = np.linalg.norm(normals, axis=1, keepdims=True)
        lengths = np.where(lengths == 0.0, 1.0, lengths)
        primitive["normals"] = (normals / lengths).astype(np.float32)
        primitive["positions"] = primitive["positions"].astype(np.float32)
    return primitives



def export_primitives(primitives, out_dir, prefix):
    """Writes one GLB per (material) primitive; returns the manifest entries."""
    os.makedirs(out_dir, exist_ok=True)
    entries = []
    for index, primitive in enumerate(primitives):
        material = sanitize(primitive["material"])
        filename = f"{prefix}__{index}_{material}.glb"
        path = os.path.join(out_dir, filename)
        write_glb(
            path,
            primitive["positions"],
            primitive["normals"],
            primitive["uvs"],
            primitive["indices"],
            primitive["material"],
        )
        entries.append(
            {
                "file": filename,
                "material": primitive["material"],
                "vertices": int(len(primitive["positions"])),
                "triangles": int(primitive["indices"].size // 3),
            }
        )
    return entries


# ----------------------------------------------------------------------------
# Export driver
# ----------------------------------------------------------------------------

def gather(render_depsgraph):
    """Splits render objects into instances and statics from the render depsgraph."""
    instances = {}
    raw_statics = []
    for inst in render_depsgraph.object_instances:
        obj = inst.object
        original = obj.original
        if inst.is_instance:
            instances.setdefault(original.name, {"object": original, "matrices": []})[
                "matrices"
            ].append(np.array(inst.matrix_world, dtype=np.float64))
        else:
            if original.type in {"MESH", "CURVE"}:
                raw_statics.append(
                    {
                        "object": original,
                        "matrix": np.array(inst.matrix_world, dtype=np.float64),
                    }
                )
    # Objects that are emitted as both a non-instanced entry and an identical
    # instance (for example a single-instance modifier output or a prototype
    # object left visible in the view layer) would otherwise be exported and
    # drawn twice. Drop any static whose transform already appears among the
    # instances of the same object, or whose object is a hidden-from-render
    # prototype.
    statics = []
    dropped = 0
    for item in raw_statics:
        obj = item["object"]
        entry = instances.get(obj.name)
        if entry and (
            getattr(obj, "hide_render", False)
            or any(
                np.allclose(item["matrix"], m, atol=1e-3, rtol=1e-4)
                for m in entry["matrices"]
            )
        ):
            dropped += 1
            continue
        statics.append(item)
    if dropped:
        log(f"dropped {dropped} static duplicate(s) already present as instances")
    return instances, statics


def export_object_meshes(obj, out_dir, prefix, transform=None):
    """Exports the evaluated mesh of an object, split per material.

    `transform`, when given, is baked into the vertices (statics); prototypes
    export in local space instead.
    """
    depsgraph_eval = obj.evaluated_get(_render_depsgraph)
    mesh = depsgraph_eval.to_mesh()
    if mesh is None:
        return [], None
    try:
        primitives = extract_primitives(mesh)
    finally:
        depsgraph_eval.to_mesh_clear()

    if transform is None:
        # Prototype-local vertices still need the Z-up -> Y-up change of basis.
        basis = np.eye(4)
        basis[:3, :3] = C_AXIS
        transform = basis
    primitives = apply_matrix_to_primitives(primitives, transform)

    local_mins = [p["positions"].min(axis=0) for p in primitives]
    local_maxs = [p["positions"].max(axis=0) for p in primitives]
    if local_mins:
        bounds_min = np.min(np.stack(local_mins), axis=0)
        bounds_max = np.max(np.stack(local_maxs), axis=0)
        all_pos = np.concatenate([p["positions"] for p in primitives])
        center, radius = local_bounding_sphere(all_pos)
    else:
        bounds_min = bounds_max = np.zeros(3)
        center, radius = np.zeros(3), 0.0
    entries = export_primitives(primitives, out_dir, prefix)
    return entries, (bounds_min, bounds_max, center, radius)




_render_depsgraph = None
ORIGINAL_RESOLUTION = [3840, 2160, 50]


def collect_scene_metadata():
    """Camera, lights and world settings, converted to glTF axes."""
    scene = bpy.context.scene
    meta = {"frame": int(scene.frame_current)}

    camera = scene.camera
    if camera is not None:
        matrix = np.array(camera.matrix_world, dtype=np.float64)
        g = change_of_basis(matrix)
        data = camera.data
        meta["camera"] = {
            "name": camera.name,
            "location": [float(v) for v in g[:3, 3]],
            # In glTF/CUBES axes, the entity's rotation is C @ R_blender:
            # CUBES takes forward = rotation * (0,0,-1), as Blender does.
            "rotation_matrix": [
                [float(v) for v in row] for row in (C_AXIS @ matrix[:3, :3])
            ],
            "lens_mm": float(data.lens),
            "sensor_width": float(data.sensor_width),
            "sensor_height": float(data.sensor_height),
            "sensor_fit": str(data.sensor_fit),
            "clip_start": float(data.clip_start),
            "clip_end": float(data.clip_end),
            "resolution": [int(scene.render.resolution_x), int(scene.render.resolution_y)],
            "resolution_percentage": int(scene.render.resolution_percentage),
            "original_resolution": list(ORIGINAL_RESOLUTION),
        }

    suns = []
    for obj in scene.objects:
        if obj.type != "LIGHT" or obj.data.type != "SUN":
            continue
        matrix = np.array(obj.matrix_world, dtype=np.float64)
        to_sun = C_AXIS @ (matrix[:3, :3] @ np.array([0.0, 0.0, 1.0]))
        norm = np.linalg.norm(to_sun)
        if norm > 0:
            to_sun = to_sun / norm
        suns.append(
            {
                "name": obj.name,
                "direction": [float(v) for v in to_sun],
                "rotation_matrix": [
                    [float(v) for v in row] for row in (C_AXIS @ matrix[:3, :3])
                ],
                "color": [float(v) for v in obj.data.color],
                "energy": float(obj.data.energy),
                "angle": float(obj.data.angle),
            }
        )
    meta["suns"] = suns

    world = bpy.context.scene.world
    world_meta = {}
    if world and world.node_tree:
        for node in world.node_tree.nodes:
            if node.type == "TEX_SKY":
                sky = {}
                for socket in node.inputs:
                    value = getattr(socket, "default_value", None)
                    try:
                        sky[socket.name] = (
                            [float(v) for v in value]
                            if isinstance(value, (list, tuple))
                            else float(value)
                        )
                    except (TypeError, ValueError):
                        sky[socket.name] = str(value)
                world_meta["sky_texture"] = {"type": str(node.sky_type), "values": sky}
            elif node.type == "TEX_ENVIRONMENT":
                image = node.image
                world_meta["environment_texture"] = {
                    "name": image.name if image else None,
                    "filepath": image.filepath if image else None,
                    "packed": bool(image.packed_file) if image else False,
                    "size": list(image.size) if image else None,
                }
            elif node.type == "MAPPING":
                world_meta["mapping"] = {
                    "rotation": [float(v) for v in node.inputs["Rotation"].default_value],
                    "scale": [float(v) for v in node.inputs["Scale"].default_value],
                    "location": [float(v) for v in node.inputs["Location"].default_value],
                }
            elif node.type == "BACKGROUND":
                strength = node.inputs.get("Strength")
                color = node.inputs.get("Color")
                world_meta.setdefault("backgrounds", []).append(
                    {
                        "strength": float(strength.default_value) if strength else None,
                        "color_linked": bool(color and color.is_linked),
                    }
                )
            elif node.type == "MIX_SHADER":
                world_meta.setdefault("mix_factors", []).append(
                    float(node.inputs[0].default_value)
                )
            elif node.type == "LIGHT_PATH":
                world_meta["light_path"] = True
    meta["world"] = world_meta

    meta["render"] = {
        "look": str(bpy.context.scene.view_settings.look),
        "exposure": float(bpy.context.scene.view_settings.exposure),
        "gamma": float(bpy.context.scene.view_settings.gamma),
        "view_transform": str(bpy.context.scene.view_settings.view_transform),
        "fps": float(bpy.context.scene.render.fps),
    }
    return meta


def run_export(depsgraph, output, limit, only, skip_statics):
    """All depsgraph work happens here, inside the render engine callback."""
    global _render_depsgraph
    _render_depsgraph = depsgraph
    proto_dir = os.path.join(output, "protos")
    static_dir = os.path.join(output, "statics")
    sidecar_dir = os.path.join(output, "instances")
    for path in (proto_dir, static_dir, sidecar_dir):
        os.makedirs(path, exist_ok=True)

    instances, statics = gather(depsgraph)
    log(f"instances: {len(instances)} prototypes, statics: {len(statics)} objects")

    prototype_entries = []
    for index, (name, data) in enumerate(sorted(instances.items())):
        if only is not None and name not in only:
            continue
        if limit is not None and index >= limit:
            break
        obj = data["object"]
        matrices = data["matrices"]
        prefix = sanitize(name)
        started = time.time()
        entries, bounds = export_object_meshes(obj, proto_dir, prefix)
        if bounds is None:
            log(f"prototype {name}: evaluated to an empty mesh, skipped")
            continue
        bounds_min, bounds_max, center, radius = bounds
        sidecar = os.path.join(sidecar_dir, f"{prefix}.veinst")
        conjugated = [change_of_basis(m) for m in matrices]
        write_sidecar(sidecar, conjugated, center, radius)
        total_tris = sum(e["triangles"] for e in entries)
        prototype_entries.append(
            {
                "name": name,
                "object": obj.name,
                "type": obj.type,
                "materials": [s.material.name if s.material else None for s in obj.material_slots],
                "instances": len(matrices),
                "sidecar": f"instances/{prefix}.veinst",
                "local_bounds": {
                    "min": [float(v) for v in bounds_min],
                    "max": [float(v) for v in bounds_max],
                    "sphere_center": [float(v) for v in center],
                    "sphere_radius": float(radius),
                },
                "primitives": entries,
                "triangles": int(total_tris),
            }
        )
        log(
            f"prototype {name}: {len(matrices)} instances, "
            f"{total_tris} tris, {len(entries)} material(s), {time.time() - started:.1f}s"
        )

    static_entries = []
    for item in ([] if skip_statics else statics):
        obj = item["object"]
        # World-baked static vertices need the change of basis applied to the
        # full world matrix: (C * M) * p_local, not C * M * C^T * p_local.
        matrix_gltf = np.eye(4)
        matrix_gltf[:3, :3] = C_AXIS @ item["matrix"][:3, :3]
        matrix_gltf[:3, 3] = C_AXIS @ item["matrix"][:3, 3]
        prefix = sanitize(obj.name)
        entries, bounds = export_object_meshes(obj, static_dir, prefix, transform=matrix_gltf)
        if bounds is None or not entries:
            continue
        static_entries.append(
            {
                "name": obj.name,
                "type": obj.type,
                "primitives": entries,
                "triangles": int(sum(e["triangles"] for e in entries)),
            }
        )
        log(f"static {obj.name}: {sum(e['triangles'] for e in entries)} tris")

    with open(bpy.data.filepath, "rb") as handle:
        blend_hash = hashlib.sha256(handle.read()).hexdigest()[:16]
    manifest = {
        "version": 1,
        "source": {
            "blend": os.path.basename(bpy.data.filepath),
            "sha256": blend_hash,
            "frame": int(bpy.context.scene.frame_current),
        },
        "scene": collect_scene_metadata(),
        "prototypes": prototype_entries,
        "statics": static_entries,
    }
    with open(os.path.join(output, "manifest.json"), "w", encoding="utf-8") as handle:
        json.dump(manifest, handle, indent=1)
    log(f"manifest written: {len(prototype_entries)} prototypes, {len(static_entries)} statics")


def main():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    output = None
    limit = None
    only = None
    skip_statics = False
    for index, token in enumerate(argv):
        if token == "--output" and index + 1 < len(argv):
            output = argv[index + 1]
        elif token == "--limit" and index + 1 < len(argv):
            limit = int(argv[index + 1])
        elif token == "--only" and index + 1 < len(argv):
            only = {name.strip() for name in argv[index + 1].split(",") if name.strip()}
        elif token == "--skip-statics":
            skip_statics = True
    if not output:
        raise SystemExit("--output <dir> is required")
    os.makedirs(output, exist_ok=True)
    global ORIGINAL_RESOLUTION
    ORIGINAL_RESOLUTION = [
        int(bpy.context.scene.render.resolution_x),
        int(bpy.context.scene.render.resolution_y),
        int(bpy.context.scene.render.resolution_percentage),
    ]

    class ExportEngine(bpy.types.RenderEngine):
        bl_idname = "CUBES_EXPORT"
        bl_label = "CUBES Export Engine"
        bl_use_preview = False

        def render(self, depsgraph):
            if depsgraph.view_layer.name != "main_scene":
                log(f"skipping view layer {depsgraph.view_layer.name!r}")
                return
            run_export(depsgraph, output, limit, only, skip_statics)

    bpy.utils.register_class(ExportEngine)
    scene = bpy.context.scene
    scene.render.engine = "CUBES_EXPORT"
    scene.render.resolution_x = 16
    scene.render.resolution_y = 16
    scene.render.resolution_percentage = 100
    scene.render.filepath = os.path.join(output, "_probe.png")
    bpy.ops.render.render()
    bpy.utils.unregister_class(ExportEngine)
    log("done")


if __name__ == "__main__":
    main()
