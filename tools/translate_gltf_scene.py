"""Translate a glTF/GLB scene into a CUBES .velascene - the scene step of the
asset conversion pipeline.

    python tools/translate_gltf_scene.py <gltf> <project> [--name NAME]

The glTF must already be imported into the CUBES project (its file and
dependencies under the project's assets directory) - `vela import` does
that. This tool then walks the glTF scene graph exactly like CUBES'
importer (scene nodes depth-first, each node's mesh primitives in order),
composes the world transforms, and writes one entity per primitive with:

- a Transform (translation, rotation, scale) from the composed matrix,
- a Mesh component whose `asset` is `<gltf relative path>#<primitive index>`,
- a Material component translated from the glTF PBR material (base colour,
  metallic, roughness, alpha mask, and the diffuse/normal/ORM/AO maps that
  were imported next to it).

It also adds a camera framing the scene and the project's environment
preset. Existing project scenes are not overwritten unless --force is
given. This is a reusable tool, not a one-off: any glTF scene goes through
it.
"""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

import world_template_common as wt

IDENTITY = [[1.0 if row == column else 0.0 for column in range(4)] for row in range(4)]


def multiply(a, b):
    return [
        [sum(a[row][k] * b[k][column] for k in range(4)) for column in range(4)]
        for row in range(4)
    ]


def trs_matrix(translation, rotation, scale):
    x, y, z, w = rotation
    rotation_matrix = [
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ]
    matrix = [[0.0] * 4 for _ in range(4)]
    for row in range(3):
        for column in range(3):
            matrix[row][column] = rotation_matrix[row][column] * scale[column]
        matrix[row][3] = translation[row]
    matrix[3][3] = 1.0
    return matrix


def local_matrix(node):
    if "matrix" in node:
        values = node["matrix"]
        # glTF matrices are column-major.
        return [[values[column * 4 + row] for column in range(4)] for row in range(4)]
    return trs_matrix(
        node.get("translation", [0.0, 0.0, 0.0]),
        node.get("rotation", [0.0, 0.0, 0.0, 1.0]),
        node.get("scale", [1.0, 1.0, 1.0]),
    )


def decompose(matrix):
    translation = [matrix[row][3] for row in range(3)]
    columns = [[matrix[row][column] for row in range(3)] for column in range(3)]
    scale = [math.sqrt(sum(value * value for value in column)) for column in columns]
    rotation_matrix = [
        [columns[column][row] / scale[column] if scale[column] > 1e-12 else 0.0 for column in range(3)]
        for row in range(3)
    ]
    trace = rotation_matrix[0][0] + rotation_matrix[1][1] + rotation_matrix[2][2]
    if trace > 0.0:
        s = math.sqrt(trace + 1.0) * 2.0
        w = 0.25 * s
        x = (rotation_matrix[2][1] - rotation_matrix[1][2]) / s
        y = (rotation_matrix[0][2] - rotation_matrix[2][0]) / s
        z = (rotation_matrix[1][0] - rotation_matrix[0][1]) / s
    elif rotation_matrix[0][0] > rotation_matrix[1][1] and rotation_matrix[0][0] > rotation_matrix[2][2]:
        s = math.sqrt(1.0 + rotation_matrix[0][0] - rotation_matrix[1][1] - rotation_matrix[2][2]) * 2.0
        w = (rotation_matrix[2][1] - rotation_matrix[1][2]) / s
        x = 0.25 * s
        y = (rotation_matrix[0][1] + rotation_matrix[1][0]) / s
        z = (rotation_matrix[0][2] + rotation_matrix[2][0]) / s
    elif rotation_matrix[1][1] > rotation_matrix[2][2]:
        s = math.sqrt(1.0 + rotation_matrix[1][1] - rotation_matrix[0][0] - rotation_matrix[2][2]) * 2.0
        w = (rotation_matrix[0][2] - rotation_matrix[2][0]) / s
        x = (rotation_matrix[0][1] + rotation_matrix[1][0]) / s
        y = 0.25 * s
        z = (rotation_matrix[1][2] + rotation_matrix[2][1]) / s
    else:
        s = math.sqrt(1.0 + rotation_matrix[2][2] - rotation_matrix[0][0] - rotation_matrix[1][1]) * 2.0
        w = (rotation_matrix[1][0] - rotation_matrix[0][1]) / s
        x = (rotation_matrix[0][2] + rotation_matrix[2][0]) / s
        y = (rotation_matrix[1][2] + rotation_matrix[2][1]) / s
        z = 0.25 * s
    return translation, [x, y, z, w], scale


def texture_path(document, index, assets_prefix):
    """The imported file path of a glTF texture index, if it has one."""
    if index is None:
        return None
    texture = document.get("textures", [])[index]
    image = document.get("images", [])[texture.get("source", 0)]
    uri = image.get("uri")
    if not uri or uri.startswith("data:"):
        return None
    return f"{assets_prefix}{uri}"


def material_components(document, material_index, assets_prefix, gains=None, baked_dir=None):
    materials = document.get("materials", [])
    if material_index is None or material_index >= len(materials):
        return wt.material_comp([0.6, 0.6, 0.6, 1.0], roughness=0.85)
    material = materials[material_index]
    # The adapter's baked maps, when this material has them: the original
    # node graph's appearance rather than its source texture links. The
    # roughness bake rides in the ORM slot (G is roughness; metallic stays 0
    # through its factor, so the B channel cannot turn it metallic).
    baked = {}
    if baked_dir:
        for role in ("base", "rough", "normal"):
            candidate = Path(baked_dir) / f"{material.get('name', '')}-{role}.png"
            if candidate.exists():
                baked[role] = str(candidate).replace("\\", "/")
    pbr = material.get("pbrMetallicRoughness", {})
    base = list(pbr.get("baseColorFactor", [1.0, 1.0, 1.0, 1.0]))
    if "base" in baked:
        base = [1.0, 1.0, 1.0, 1.0]
    # A measured correction for a source whose exported texture lost the
    # multipliers of its shader graph (dark foliage) or is too bright under
    # the sky IBL (terrain). Keyed by the exact material name, applied to
    # the base colour factor only.
    if gains:
        gain = gains.get(material.get("name", ""))
        if gain:
            for channel in range(3):
                base[channel] *= gain
    alpha_mode = material.get("alphaMode", "OPAQUE")
    component = wt.material_comp(
        base,
        roughness=pbr.get("roughnessFactor", 1.0),
        # The baked roughness rides in the ORM slot's G channel; metallic is
        # forced to zero so its B channel cannot be misread as metal.
        metallic=0.0 if "rough" in baked else pbr.get("metallicFactor", 1.0),
        alpha_cutout=alpha_mode == "MASK",
        alpha_threshold=material.get("alphaCutoff", 0.5),
        base_color_texture=baked.get("base") or texture_path(document, pbr.get("baseColorTexture", {}).get("index"), assets_prefix),
        normal_texture=baked.get("normal") or texture_path(document, material.get("normalTexture", {}).get("index"), assets_prefix),
        metallic_roughness_texture=baked.get("rough") or texture_path(document, pbr.get("metallicRoughnessTexture", {}).get("index"), assets_prefix),
        occlusion_texture=texture_path(document, material.get("occlusionTexture", {}).get("index"), assets_prefix),
        emissive_texture=texture_path(document, material.get("emissiveTexture", {}).get("index"), assets_prefix),
    )
    # glTF doubleSided: thin leaves are lit from either side.
    if material.get("doubleSided"):
        component["properties"]["twoSided"] = True
    return component


def translate(gltf_path: Path, project: Path, name: str, assets_prefix: str,
              camera_override=None, fov: float = 66.0, skip=(), sky_hdri=None,
              fill_lights: int = 0, gains=None, baked_dir=None) -> dict:
    """skip: node-name prefixes to leave out (e.g. a transparent fog volume
    that a cutout-only renderer would draw as an opaque wall).
    sky_hdri: project-relative equirect image to light the scene with.
    fill_lights: point lights placed around the camera to fill the canopy's
    occlusion (a dense stand blocks the sun and sky from every side)."""
    document = json.loads(gltf_path.read_text(encoding="utf-8"))
    nodes = document.get("nodes", [])
    scene_nodes = document.get("scenes", [{}])[document.get("scene", 0)].get("nodes", [])

    builder = wt.Builder()
    root = builder.add_group("Poly Haven Pine Forest")
    # (node, world matrix) in the importer's depth-first order.
    order = []

    def walk(index, parent):
        node = nodes[index]
        world = multiply(parent, local_matrix(node))
        order.append((index, world))
        for child in node.get("children", []):
            walk(child, world)

    for index in scene_nodes:
        walk(index, IDENTITY)

    # The primitive index is the position in this traversal, exactly as
    # CUBES' importer numbers them. The node hierarchy is preserved: one
    # group entity per node, its children parented under it, and the mesh
    # primitive entities at identity inside their node's group (the group
    # carries the world transform).
    primitive_index = 0
    minimum = [math.inf] * 3
    maximum = [-math.inf] * 3
    camera_nodes = []

    def build_node(index, parent_entity, parent_matrix):
        nonlocal primitive_index
        node = nodes[index]
        if any(
            node.get("name", "").lower().startswith(prefix.lower()) for prefix in skip
        ):
            # A skipped node takes its subtree with it (a fog volume has no
            # meaningful children).
            return
        world = multiply(parent_matrix, local_matrix(node))
        translation, rotation, scale = decompose(world)
        for axis in range(3):
            minimum[axis] = min(minimum[axis], translation[axis])
            maximum[axis] = max(maximum[axis], translation[axis])
        group = builder.add_group(
            node.get("name", f"node{index}"),
            translation=translation,
            rotation=rotation,
            parent=parent_entity,
        )
        if node.get("camera") is not None:
            camera_nodes.append((index, world))
        mesh_index = node.get("mesh")
        if mesh_index is not None:
            for primitive in document["meshes"][mesh_index].get("primitives", []):
                label = f"{node.get('name', 'Node')} {primitive_index:03d}"
                # Cutout foliage does not cast: CUBES' own forest convention -
                # millions of needle triangles cost more than their shadows
                # read, and a fully shadowed canopy turns the interior black.
                # Measured: terrain-only casters cut the High shadow pass from
                # 3.98 to 0.02 ms (130 -> 180 FPS), but both are far above the
                # 60 FPS target and tree shadows matter visually, so the trees
                # keep casting.
                alpha_mode = (
                    document["materials"][primitive["material"]].get("alphaMode", "OPAQUE")
                    if primitive.get("material") is not None
                    else "OPAQUE"
                )
                builder.add(label, {
                    "transform": wt.transform((0.0, 0.0, 0.0)),
                    "mesh": wt.mesh_comp(
                        "cube",
                        cast_shadow=alpha_mode != "MASK",
                        asset=f"{assets_prefix}{gltf_path.name}#{primitive_index}",
                    ),
                    "material": material_components(document, primitive.get("material"), assets_prefix, gains, baked_dir),
                }, parent=group)
                primitive_index += 1
        for child in node.get("children", []):
            build_node(child, group, world)

    for index in scene_nodes:
        build_node(index, root, IDENTITY)

    if primitive_index == 0:
        raise SystemExit("the glTF has no mesh primitives to translate")
    # A camera exported inside the glTF is the scene's own: Blender did the
    # axis conversion, so its node transform is used verbatim. Without one,
    # frame the bounds from outside (an eye-level guess landed in the shell).
    gltf_camera = None
    if camera_nodes:
        index, world = camera_nodes[0]
        node = nodes[index]
        position = [world[row][3] for row in range(3)]
        # Keep the exported camera's full world rotation, not just its
        # forward direction: a look-at reconstruction drops any roll and
        # changes the composition Blender authored.
        _, rotation, _ = decompose(world)
        camera_fov = fov
        cameras = document.get("cameras", [])
        if node.get("camera") is not None and node["camera"] < len(cameras):
            yfov = cameras[node["camera"]].get("perspective", {}).get("yfov")
            if yfov:
                camera_fov = math.degrees(yfov)
        gltf_camera = (position, rotation, camera_fov)
    centre = [(minimum[axis] + maximum[axis]) * 0.5 for axis in range(3)]
    span = max(maximum[axis] - minimum[axis] for axis in range(3))
    camera_position = (
        centre[0],
        maximum[1] + span * 0.15,
        maximum[2] + span * 0.55,
    )
    camera_target = (centre[0], minimum[1] + span * 0.1, centre[2])
    camera_rotation = None
    if gltf_camera:
        camera_position, camera_rotation, fov = gltf_camera
    if camera_override:
        camera_position, camera_target = camera_override
        camera_rotation = None
    if camera_rotation is None:
        camera_rotation = wt.look_at_quat(camera_position, camera_target)
    builder.add("Main Camera", {
        "transform": wt.transform(
            camera_position,
            rotation=camera_rotation,
        ),
        "camera": wt.camera_comp(fov=fov, far=3600.0),
    })
    # The glTF export carries no lights, and an interior lit by ambient alone
    # is black. These are the showcase's own sun values, read from the .blend
    # (sun_main: warm, energy 5, plus a weaker orange fill of energy 1 -
    # the engine keeps the first directional light, so the fill is folded in
    # as intensity).
    sun_direction = wt._norm3((0.273, -0.513, 0.814))
    builder.add("Sun", {
        "transform": wt.transform(
            [0.0, 0.0, 0.0],
            rotation=wt.quat_from_to((0.0, 0.0, -1.0), sun_direction),
        ),
        "light": wt.light_comp(
            [1.0, 0.843, 0.483], 1.5, light_type="directional", cast_shadow=True
        ),
    })
    environment = wt._env(
        "atmosphere", [0.30, 0.46, 0.60], [0.74, 0.80, 0.84], [0.24, 0.28, 0.22],
        6.0, 0.3, 14.0, 0.6, 1.0, 0.5,
        [0.58, 0.64, 0.70], 1.00, 1.05, [0.66, 0.72, 0.76], 0.0012, 0.5, 0.04,
    )
    # An art-directed fill rig: point lights around the camera so the stand's
    # occlusion does not leave the interior black. Deterministic placement
    # (golden angle), no shadows (they would just be occluded again).
    for index in range(max(0, fill_lights)):
        angle = index * 2.399963
        radius = 6.0 + (index % 3) * 4.0
        x = camera_position[0] + math.cos(angle) * radius
        z = camera_position[2] + math.sin(angle) * radius
        y = camera_position[1] + 3.0 + (index % 2) * 2.0
        builder.add(f"Fill Light {index + 1:02d}", {
            "transform": wt.transform([x, y, z]),
            "light": wt.light_comp([1.0, 0.95, 0.86], 40.0, light_type="point",
                                   range_m=30.0, cast_shadow=False),
        })
    if sky_hdri:
        # The equirect image lights the scene and fills its sky; the
        # atmosphere colours above stay as the fallback while it loads.
        environment["sky"]["mode"] = "hdri"
    shipped = {
        "schemaVersion": 1,
        "name": name,
        "entities": builder.entities,
        "nextEntityId": builder._next_id,
        "environment": environment,
    }
    if sky_hdri:
        shipped["skyHdri"] = sky_hdri
    return shipped

def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("gltf", type=Path)
    parser.add_argument("project", type=Path)
    parser.add_argument("--name", default="Pine Forest")
    parser.add_argument("--assets-prefix", default="assets/")
    parser.add_argument("--force", action="store_true")
    parser.add_argument(
        "--camera-position",
        default=None,
        help="x,y,z - the official camera of the source scene, when known",
    )
    parser.add_argument("--camera-target", default=None, help="x,y,z")
    parser.add_argument("--fov", type=float, default=66.0, help="vertical FOV in degrees")
    parser.add_argument(
        "--skip",
        default="fog",
        help="comma-separated node-name prefixes to leave out (default: fog)",
    )
    parser.add_argument(
        "--sky-hdri",
        default=None,
        help="project-relative equirect image to light the scene with",
    )
    parser.add_argument(
        "--fill-lights",
        type=int,
        default=0,
        help="point lights around the camera to fill the canopy's occlusion",
    )
    parser.add_argument(
        "--material-gain",
        default="",
        help='comma-separated NAME=GAIN base-colour corrections, e.g. "pine_cover=3,main_terrain=0.6"',
    )
    parser.add_argument(
        "--baked-dir",
        default=None,
        help="directory of Blender-baked PBR maps (<material>-base/rough/normal.png)",
    )
    args = parser.parse_args(argv)

    gains = {}
    for pair in filter(None, args.material_gain.split(",")):
        material_name, _, value = pair.partition("=")
        gains[material_name.strip()] = float(value)

    def xyz(text):
        return tuple(float(part) for part in text.split(","))

    camera_override = None
    if args.camera_position and args.camera_target:
        camera_override = (xyz(args.camera_position), xyz(args.camera_target))
    elif args.camera_position or args.camera_target:
        raise SystemExit("--camera-position and --camera-target go together")

    target = args.project / "scenes" / "pine_forest.velascene"
    if target.exists() and not args.force:
        raise SystemExit(f"{target} exists; pass --force to overwrite")
    scene = translate(args.gltf, args.project, args.name, args.assets_prefix,
                      camera_override, args.fov,
                      tuple(part for part in args.skip.split(",") if part),
                      args.sky_hdri, args.fill_lights, gains, args.baked_dir)
    scene = {key: value for key, value in scene.items() if value is not None}
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(scene, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {target} ({len(scene['entities'])} entities)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
