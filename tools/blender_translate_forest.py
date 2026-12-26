"""Translate a CUBES Blender export into a .velascene.

    python tools/blender_translate_forest.py --export-dir <dir> --project <dir> \
        [--scene scenes/pine_forest.velascene] [--force]

The export manifest comes from tools/blender_export_forest.py and the baked
PBR maps from tools/blender_bake_materials.py (plus alpha compositing for the
cutout foliage materials). This tool:

* copies GLB primitives and `.veinst` sidecars into the project under neutral
  asset keys (so CUBES' material/wind heuristics cannot alter the imported
  geometry),
* builds ORM maps (R=AO=1, G=roughness, B=metallic=0) from the bakes,
* rotates the equirectangular HDRI to the Blender world's mapping rotation,
* writes one scene entity per (prototype primitive) with an `Instances`
  component referencing the prototype's sidecar, one entity per static
  primitive, plus the original camera, sun and world environment.

The original .blend and ZIP are never touched. Existing scenes are not
overwritten unless --force is given (the previous scene is backed up to .bak).
"""

from __future__ import annotations

import argparse
import json
import math
import shutil
from pathlib import Path

import numpy as np
from PIL import Image

# Materials whose Blender node tree is a constant Principled BSDF (0.8 grey,
# roughness 0.5) with no textures at all (the scene's LOD proxies).
FLAT_MATERIALS = {
    "branch_proxy", "branch_proxy_lod1", "dead_tree_proxy", "dead_tree_proxy_lod1",
    "fern_proxy", "grass_proxy", "grass_proxy_lod1", "moss_proxy", "moss_proxy_lod1",
    "rock_proxy", "rock_proxy_lod1", "tree_trunk.001", "tree_trunk_lod_0",
    "tree_trunk_lod_1", "tree_trunk_proxy_lod1",
}

# The alpha masks composited into these materials' baked base maps.
CUTOUT_MATERIALS = {
    "fir_twig", "pine_twig", "pine_cover", "fern_02", "grass_medium_01", "moss_01",
}

# river_flow is driven by named curve attributes and procedural noise in
# Blender; it cannot be baked into a static map. Use a dark reflective PBR
# surface instead and record the limitation in the docs.
WATER_MATERIALS = {"river_flow"}


def matrix_to_quat(matrix):
    """Decomposes a 3x3 orthonormal rotation matrix into [x, y, z, w] (glam order)."""
    m = [[float(matrix[row][col]) for col in range(3)] for row in range(3)]
    trace = m[0][0] + m[1][1] + m[2][2]
    if trace > 0.0:
        s = math.sqrt(trace + 1.0) * 2.0
        w = 0.25 * s
        x = (m[2][1] - m[1][2]) / s
        y = (m[0][2] - m[2][0]) / s
        z = (m[1][0] - m[0][1]) / s
    elif m[0][0] > m[1][1] and m[0][0] > m[2][2]:
        s = math.sqrt(1.0 + m[0][0] - m[1][1] - m[2][2]) * 2.0
        w = (m[2][1] - m[1][2]) / s
        x = 0.25 * s
        y = (m[0][1] + m[1][0]) / s
        z = (m[0][2] + m[2][0]) / s
    elif m[1][1] > m[2][2]:
        s = math.sqrt(1.0 + m[1][1] - m[0][0] - m[2][2]) * 2.0
        w = (m[0][2] - m[2][0]) / s
        x = (m[0][1] + m[1][0]) / s
        y = 0.25 * s
        z = (m[1][2] + m[2][1]) / s
    else:
        s = math.sqrt(1.0 + m[2][2] - m[0][0] - m[1][1]) * 2.0
        w = (m[1][0] - m[0][1]) / s
        x = (m[0][2] + m[2][0]) / s
        y = (m[1][2] + m[2][1]) / s
        z = 0.25 * s
    norm = math.sqrt(x * x + y * y + z * z + w * w)
    if norm == 0:
        return [0.0, 0.0, 0.0, 1.0]
    return [x / norm, y / norm, z / norm, w / norm]


def component(kind, properties):
    return {"type": kind, "properties": properties}


def transform_component(translation=(0.0, 0.0, 0.0), rotation=(0.0, 0.0, 0.0, 1.0), scale=(1.0, 1.0, 1.0)):
    return component(
        "transform",
        {
            "translation": [float(v) for v in translation],
            "rotation": [float(v) for v in rotation],
            "scale": [float(v) for v in scale],
        },
    )


def mesh_component(asset, cast_shadow=True):
    return component(
        "mesh",
        {
            "asset": asset,
            "primitive": "cube",
            "visible": True,
            "castShadow": bool(cast_shadow),
        },
    )


def material_component(name, baked_dir, baked_rel):
    if name in FLAT_MATERIALS:
        return component(
            "material",
            {
                "baseColor": [0.8, 0.8, 0.8, 1.0],
                "metallic": 0.0,
                "roughness": 0.5,
                "emissive": [0.0, 0.0, 0.0],
                "emissiveFactor": [0.0, 0.0, 0.0],
                "water": False,
                "alphaCutout": False,
                "sway": False,
            },
        )
    if name in WATER_MATERIALS:
        # The original river_flow shader reads named curve attributes and
        # procedural noise, so it cannot be baked into static maps. CUBES' own
        # animated water shader supplies the ripples and Fresnel reflection;
        # patch_river_depth_uv sets the river's UV.y to a plausible depth.
        return component(
            "material",
            {
                "baseColor": [0.035, 0.055, 0.060, 1.0],
                "metallic": 0.0,
                "roughness": 0.12,
                "emissive": [0.0, 0.0, 0.0],
                "emissiveFactor": [0.0, 0.0, 0.0],
                "water": True,
                "alphaCutout": False,
                "sway": False,
            },
        )
    base = baked_dir / f"{name}-base.png"
    normal = baked_dir / f"{name}-normal.png"
    orm = baked_dir / f"{name}-orm.png"
    has_bake = base.is_file()
    return component(
        "material",
        {
            "baseColor": [1.0, 1.0, 1.0, 1.0] if has_bake else [0.28, 0.26, 0.24, 1.0],
            "metallic": 0.0,
            "roughness": 1.0 if has_bake else 0.9,
            "emissive": [0.0, 0.0, 0.0],
            "emissiveFactor": [0.0, 0.0, 0.0],
            "baseColorTexture": f"{baked_rel.as_posix()}/{name}-base.png" if has_bake else None,
            "normalTexture": f"{baked_rel.as_posix()}/{name}-normal.png" if normal.is_file() else None,
            "metallicRoughnessTexture": f"{baked_rel.as_posix()}/{name}-orm.png" if orm.is_file() else None,
            "water": False,
            "alphaCutout": name in CUTOUT_MATERIALS,
            "alphaThreshold": 0.35,
            "twoSided": name in CUTOUT_MATERIALS,
            "sway": False,
        },
    )


def ensure_orm_maps(baked_dir):
    """Builds ORM textures (G = Blender's baked roughness) once per material."""
    count = 0
    for rough in sorted(baked_dir.glob("*-rough.png")):
        orm = baked_dir / rough.name.replace("-rough.png", "-orm.png")
        if orm.is_file():
            continue
        r = np.asarray(Image.open(rough).convert("L"))
        out = np.empty((r.shape[0], r.shape[1], 3), dtype=np.uint8)
        out[..., 0] = 255  # ambient occlusion = 1
        out[..., 1] = r    # roughness from the Cycles roughness bake
        out[..., 2] = 0    # metallic = 0
        Image.fromarray(out, "RGB").save(orm)
        count += 1
    return count


def rotate_hdri(source: Path, target: Path, angle_radians: float, linear_scale: float = 1.0, force: bool = False, tint=(1.0, 1.0, 1.0)):
    """Bakes the Blender world's Z rotation into an equirectangular HDRI.

    `linear_scale` multiplies the linear-light values, so the LDR HDRI can be
    darkened to the strength the original world used (0.2 for camera rays)
    since CUBES uses the same image for the visible sky and the IBL. `tint`
    warms the cool daylight HDRI towards the sunset lighting the original
    world derived from its Nishita sky texture.
    """
    if target.is_file() and not force:
        return False
    image = Image.open(source).convert("RGB")
    width, height = image.size
    shift = int(round((angle_radians / (2.0 * math.pi)) * width)) % width
    pixels = np.asarray(image).astype(np.float64) / 255.0
    if shift:
        pixels = np.roll(pixels, shift, axis=1)
    linear = np.where(pixels <= 0.04045, pixels / 12.92, ((pixels + 0.055) / 1.055) ** 2.4)
    linear *= max(linear_scale, 0.0)
    linear *= np.asarray(tint, dtype=np.float64).reshape(1, 1, 3)
    linear = np.clip(linear, 0.0, 1.0)
    pixels = np.where(linear <= 0.0031308, linear * 12.92, 1.055 * (linear ** (1.0 / 2.4)) - 0.055)
    Image.fromarray((np.clip(pixels, 0.0, 1.0) * 255.0 + 0.5).astype(np.uint8), "RGB").save(target)
    return True


def patch_river_depth_uv(path: Path, depth_metres: float = 0.6):
    """Sets UV.y (CUBES' water depth in metres) on a river GLB in place."""
    data = bytearray(path.read_bytes())
    if data[:4] != b"glTF":
        return False
    json_length = int.from_bytes(data[12:16], "little")
    document = json.loads(bytes(data[20 : 20 + json_length]))
    bin_start = 28 + json_length
    changed = False
    for mesh in document.get("meshes", []):
        for primitive in mesh.get("primitives", []):
            attributes = primitive.get("attributes", {})
            if "TEXCOORD_0" not in attributes:
                continue
            accessor = document["accessors"][attributes["TEXCOORD_0"]]
            view = document["bufferViews"][accessor["bufferView"]]
            start = bin_start + view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
            count = accessor["count"]
            uvs = np.frombuffer(data, dtype="<f4", count=count * 2, offset=start).reshape(count, 2).copy()
            uvs[:, 1] = depth_metres
            data[start : start + count * 8] = np.ascontiguousarray(uvs, dtype="<f4").tobytes()
            changed = True
    if changed:
        path.write_bytes(bytes(data))
    return changed


def camera_fov(camera):
    lens = camera["lens_mm"]
    fit = str(camera.get("sensor_fit", "AUTO"))
    w, h = camera.get("original_resolution", camera.get("resolution", [1920, 1080]))[:2]
    aspect = max(0.01, w / max(1, h))
    if fit == "VERTICAL":
        return 2.0 * math.degrees(math.atan(camera["sensor_height"] / (2.0 * lens)))
    tan_half_h = camera["sensor_width"] / (2.0 * lens)
    return 2.0 * math.degrees(math.atan(tan_half_h / aspect))


def build_scene(manifest, project: Path, export_dir: Path, args):
    baked_dir = project / "assets" / "baked"
    baked_rel = Path("assets/baked")
    mesh_dir = project / "assets" / "forest" / "mesh"
    inst_dir = project / "assets" / "forest" / "instances"
    mesh_rel = Path("assets/forest/mesh")
    inst_rel = Path("assets/forest/instances")
    for directory in (baked_dir, mesh_dir, inst_dir, (project / "assets" / "textures")):
        directory.mkdir(parents=True, exist_ok=True)

    if not args.no_orm:
        made = ensure_orm_maps(baked_dir)
        print(f"TRANSLATE ORM maps created: {made}")

    scene_meta = manifest.get("scene", {})
    world = scene_meta.get("world", {})
    mapping = world.get("mapping", {})
    rotation = mapping.get("rotation", [0.0, 0.0, 0.0])
    hdri_source = project / "assets" / "textures" / "evening_road_sky.png"
    hdri_target = project / "assets" / "textures" / "evening_road_sky_rotated.png"
    if hdri_source.is_file():
        angle = float(args.hdri_angle) if args.hdri_angle is not None else float(rotation[2])
        tint = tuple(float(v) for v in args.hdri_tint.split(","))
        rotate_hdri(
            hdri_source,
            hdri_target,
            angle,
            float(args.hdri_scale),
            force=True,
            tint=tint,
        )
        print(
            f"TRANSLATE HDRI rotated by {angle:.4f} rad, scaled x{args.hdri_scale}, tint {tint} -> {hdri_target.name}"
        )
    else:
        raise SystemExit(f"missing HDRI: {hdri_source}")

    entities = {}
    next_id = 1

    def add(name, comps, parent=None):
        nonlocal next_id
        entity_id = next_id
        next_id += 1
        entities[str(entity_id)] = {
            "id": entity_id,
            "name": name,
            "parent": parent,
            "visible": True,
            "locked": False,
            "components": comps,
        }
        return entity_id

    # Components are stored keyed by camelCase kind -> {"type", "properties"}
    root = add("Poly Haven Pine Forest (original .blend)", {"transform": transform_component()})

    mesh_counter = 0
    inst_counter = 0

    def copy_mesh(source: Path, material: str | None = None):
        nonlocal mesh_counter
        key = f"p{mesh_counter:05d}.glb"
        mesh_counter += 1
        target = mesh_dir / key
        if not args.link:
            shutil.copy2(source, target)
        else:
            try:
                target.symlink_to(source.resolve())
            except OSError:
                shutil.copy2(source, target)
        if material in WATER_MATERIALS:
            patch_river_depth_uv(target)
        return f"{mesh_rel.as_posix()}/{key}"

    def copy_sidecar(source: Path):
        nonlocal inst_counter
        key = f"b{inst_counter:05d}.veinst"
        inst_counter += 1
        target = inst_dir / key
        if not args.link:
            shutil.copy2(source, target)
        else:
            try:
                target.symlink_to(source.resolve())
            except OSError:
                shutil.copy2(source, target)
        return f"{inst_rel.as_posix()}/{key}"

    # Static (non-instanced) geometry: vertices already carry world transforms.
    static_count = 0
    for obj in manifest.get("statics", []):
        for prim in obj.get("primitives", []):
            source = export_dir / "statics" / prim["file"]
            if not source.is_file():
                print(f"TRANSLATE WARNING missing static mesh {source}")
                continue
            asset = copy_mesh(source, prim["material"])
            name = f"{obj['name']} [{prim['material']}]"
            comps = {
                "transform": transform_component(),
                "mesh": mesh_component(asset),
                "material": material_component(prim["material"], baked_dir, baked_rel),
            }
            add(name, comps, parent=root)
            static_count += 1

    # Instance batches: one entity per (prototype primitive), sharing the
    # prototype's sidecar. Each draws all instances with frustum culling.
    batch_count = 0
    instance_total = 0
    for proto in manifest.get("prototypes", []):
        sidecar_source = export_dir / proto["sidecar"]
        if not sidecar_source.is_file() or proto.get("instances", 0) == 0:
            continue
        sidecar = copy_sidecar(sidecar_source)
        instance_total += proto["instances"]
        for prim in proto.get("primitives", []):
            source = export_dir / "protos" / prim["file"]
            if not source.is_file():
                print(f"TRANSLATE WARNING missing prototype mesh {source}")
                continue
            asset = copy_mesh(source, prim["material"])
            name = f"{proto['name']} [{prim['material']}] x{proto['instances']}"
            comps = {
                "transform": transform_component(),
                "mesh": mesh_component(asset),
                "material": material_component(prim["material"], baked_dir, baked_rel),
                "instances": component("instances", {"source": sidecar}),
            }
            add(name, comps, parent=root)
            batch_count += 1

    # Camera from the original .blend, at the original frame.
    camera = scene_meta.get("camera")
    if camera:
        quat = matrix_to_quat(camera["rotation_matrix"])
        comps = {
            "transform": transform_component(camera["location"], quat),
            "camera": component(
                "camera",
                {
                    "projection": "perspective",
                    "verticalFovDegrees": camera_fov(camera),
                    "near": camera["clip_start"],
                    "far": camera["clip_end"],
                    "clearColor": [0.0, 0.0, 0.0, 1.0],
                    "controller": "fixed",
                },
            ),
        }
        add(camera["name"], comps, parent=root)

    # CUBES supports one directional light; the original scene's primary sun
    # becomes it, and the secondary sun is folded into the ambient colour.
    suns = scene_meta.get("suns", [])
    ambient = [0.22, 0.20, 0.18]
    if suns:
        primary = suns[0]
        if "rotation_matrix" in primary:
            quat = matrix_to_quat(primary["rotation_matrix"])
        else:
            # Fallback for older manifests: aim the sun's -Z along -direction.
            d = primary["direction"]
            norm = math.sqrt(sum(v * v for v in d)) or 1.0
            travel = [-v / norm for v in d]
            dot = -travel[2]
            axis = [travel[1], -travel[0], 0.0]
            alen = math.sqrt(sum(v * v for v in axis))
            if alen < 1e-8:
                quat = [0.0, 0.0, 0.0, 1.0] if dot > 0 else [1.0, 0.0, 0.0, 0.0]
            else:
                angle = math.acos(max(-1.0, min(1.0, dot)))
                s = math.sin(angle * 0.5) / alen
                quat = [axis[0] * s, axis[1] * s, axis[2] * s, math.cos(angle * 0.5)]
        add(
            primary["name"],
            {
                "transform": transform_component((0.0, 0.0, 0.0), quat),
                "light": component(
                    "light",
                    {
                        "lightType": "directional",
                        "color": [float(v) for v in primary["color"]],
                        "intensity": float(args.sun_intensity),
                        "range": 20.0,
                        "castShadow": True,
                    },
                ),
            },
            parent=root,
        )
        if len(suns) > 1:
            secondary = suns[1]
            energy = float(secondary.get("energy", 1.0)) / max(1.0, float(primary.get("energy", 1.0)))
            ambient = [
                min(1.0, ambient[c] + float(secondary["color"][c]) * energy * 0.25)
                for c in range(3)
            ]

    backgrounds = world.get("backgrounds", [])
    visible_strength = backgrounds[-1].get("strength") if backgrounds else None
    environment = {
        "sky": {
            "mode": "hdri",
            "solidColor": [0.3, 0.46, 0.6],
            "topColor": [0.3, 0.46, 0.6],
            "horizonColor": [0.74, 0.8, 0.84],
            "bottomColor": [0.24, 0.28, 0.22],
            "cloudCoverage": 0.3,
            "atmosphereStrength": 14.0,
            "mieAsymmetry": 0.6,
            "cloudBrightness": 1.0,
            "sunDiscIntensity": 6.0,
            "iblIntensity": float(args.ibl_intensity),
        },
        "ambientColor": ambient,
        "ambientIntensity": float(args.ambient_intensity),
        "exposure": float(args.exposure),
        "toneMapping": str(args.tone_mapping),
        "fogColor": [float(v) for v in args.fog_color.split(",")],
        "fogDensity": float(args.fog_density),
        "fogSkyBlend": 0.5,
        "fogHeightFalloff": 0.04,
        "fogBaseHeight": 0.0,
    }

    scene = {
        "schemaVersion": 1,
        "name": args.name,
        "entities": entities,
        "nextEntityId": next_id,
        "environment": environment,
        "skyHdri": "assets/textures/evening_road_sky_rotated.png",
    }
    print(
        f"TRANSLATE scene: {static_count} static entities, {batch_count} batch entities "
        f"({instance_total} instances), {next_id - 1} entities total"
    )
    return scene


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--export-dir", required=True, type=Path)
    parser.add_argument("--project", required=True, type=Path)
    parser.add_argument("--scene", default="scenes/pine_forest.velascene")
    parser.add_argument("--name", default="Poly Haven Pine Forest")
    parser.add_argument("--force", action="store_true")
    parser.add_argument("--link", action="store_true", help="symlink assets instead of copying")
    parser.add_argument("--no-orm", action="store_true")
    parser.add_argument("--hdri-angle", type=float, default=None)
    parser.add_argument("--hdri-scale", type=float, default=0.3)
    parser.add_argument("--hdri-tint", default="1.0,0.86,0.68")
    parser.add_argument("--sun-intensity", type=float, default=1.6)
    parser.add_argument("--ibl-intensity", type=float, default=0.85)
    parser.add_argument("--ambient-intensity", type=float, default=0.6)
    parser.add_argument("--exposure", type=float, default=1.0)
    parser.add_argument("--tone-mapping", default="aces")
    parser.add_argument("--fog-color", default="0.72,0.62,0.50")
    parser.add_argument("--fog-density", type=float, default=0.0015)
    args = parser.parse_args()

    manifest_path = args.export_dir / "manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    scene = build_scene(manifest, args.project, args.export_dir, args)
    target = args.project / args.scene
    if target.exists():
        if not args.force:
            raise SystemExit(f"{target} exists; use --force to overwrite")
        backup = target.with_suffix(target.suffix + ".bak")
        shutil.copy2(target, backup)
        print(f"TRANSLATE backup -> {backup.name}")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(scene, separators=(",", ":")), encoding="utf-8")
    print(f"TRANSLATE wrote {target} ({target.stat().st_size} bytes)")


main()
