"""Builds the "Dark Fantasy Village" CUBES showcase project.

    python tools/make_dark_fantasy.py

The generator writes a complete CUBES project using ONLY the engine's own
systems: one generated ``terrain`` primitive, primitive meshes (cube /
sphere / cylinder) with authored materials, a dim directional moonlight,
particle emitters, a Lua script and an authored night world environment.
No external assets are used. The only binary assets are procedural
material textures (stone/timber/plaster/shingle albedo+normal+ORM+
occlusion, 512x512) generated deterministically by the Rust
`vela-cli gen-materials`
command into ``assets/textures/dark_fantasy/`` at the end of generation;
the recipes live in ``crates/vela-assets/src/procedural.rs`` (ART_DIRECTION
section 6.4) and multiply the authored base colours below.

Mood / composition (camera looks north, toward -Z)
---------------------------------------------------
* Entrance: the first-person ``Main Camera`` sits on the street at the
  south end of the village (~2 m above the nominal ground), aimed slightly
  up the winding street toward the tower. Two crooked standing stones
  flank the opening frame.
* Street: a Catmull-Rom curve from (0, 64) to (3, -60) snakes through the
  village. Ten crooked houses alternate along it, sunk into the moor,
  yawed to face the street with a few degrees of roll/pitch lean. Each
  has a pitched roof (two slanted slabs, or one cube turned 45 degrees as
  a prism), 1-3 framed emissive-amber windows proud of the street wall,
  and some a chimney. Six crooked lantern posts (emissive amber spheres)
  line the street.
* Tower: at (5, -80), a tapered stack of three cylinders (radii 5 / 4.3 /
  3.6 m, ~35 m of shaft) with a cube-battlement ring, a stepped-cylinder
  roof (~41 m overall) and seven amber windows spiralling up its face.
* The Presence: two enormous ellipsoid "head" silhouettes (roughly
  92x104 m and 68x76 m) loom behind the village on the skyline, sunk
  below the terrain plane so the moor cuts across their lower faces.
  Each carries two glowing violet sphere eyes and a flattened-cylinder
  halo disc. They deliberately dwarf the 41 m tower.
* Particles: violet energy motes rise from the tower top (the emitter
  entity carries ``scripts/ritual.lua``, which bobs it and logs), and
  amber dust drifts at street level near the entrance.

Terrain grounding (deliberately NOT a port of the Rust noise)
--------------------------------------------------------------
The engine terrain sheet is 2 m across locally with heights in
[0, 0.42] (``MeshComponent::terrain_params``), so a transform scale of
[300, 4.5, 300] renders a 600x600 m sheet with world heights in
[-0.8, 1.09] m under a -0.8 m Y translation. That is a flat-ish rolling
moor: the village area never rises or falls more than ~1 m, which is
what makes simple placement robust without sampling the real
heightfield. ``NOMINAL_GROUND_Y = 0.0`` approximates the typical height
(the height formula averages near its middle). Every village object is
sunk 1.0-1.8 m below nominal ground, so:

* nothing can float, even over a local trough (min height -0.8 m);
* walls and windows stay proud even over a local peak (max 1.09 m) --
  windows sit in the upper half of each wall for extra margin;
* the camera at y=2.3 is above the highest possible terrain everywhere
  and roughly 2 m above nominal ground at the entrance.

Scale convention: engine primitives span [-1, 1], so a mesh's world size
in metres is ``2 * scale`` on every axis (sphere/cylinder radius equals
the x/z scale). All sizes below are authored in metres and halved by the
``sized`` helper.

Lighting note: the renderer shades the first directional light plus up
to twelve point lights nearest the camera (``scene_adapter.rs``), with no
point shadows. The six lantern orbs and three key house-window clusters
carry real point lights on top of their emissive materials (nine points
plus the moonlight is the whole <=10-light showcase rig); every other
window stays emissive-only. Spot lights are still ignored: the scene
format has no cone-angle fields for them.

Determinism: one seeded ``random.Random`` drives every choice, the
scene is built twice in memory and the two canonical JSON strings are
compared (SHA-256 printed) before anything is written.

Limits: the visual result and the Lua script's in-engine behaviour are
NOT verified by this generator (the lead validates by loading through
Rust). The script can only affect its own entity (the tower emitter);
see ``scripts/ritual.lua``'s header. There is no water and no audio.
"""

from __future__ import annotations

import hashlib
import json
import math
import random
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = ROOT / "projects" / "Dark Fantasy Village"

SEED = 20261215
TERRAIN_SEED = 7717
NOMINAL_GROUND_Y = 0.0
TERRAIN_TRANSLATION_Y = -0.8
TERRAIN_SCALE_Y = 4.5  # world heights in [-0.8, -0.8 + 0.42 * 4.5] = [-0.8, 1.09]

# ---------------------------------------------------------------------------
# Small vector / quaternion helpers (Hamilton quaternions, [x, y, z, w]).
# ---------------------------------------------------------------------------


def v_add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def v_scale(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def q_mul(a, b):
    """Quaternion product a*b: applies b first, then a."""
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    )


def q_axis(axis, degrees):
    half = math.radians(degrees) * 0.5
    s = math.sin(half)
    return (axis[0] * s, axis[1] * s, axis[2] * s, math.cos(half))


def q_euler(yaw_deg=0.0, pitch_deg=0.0, roll_deg=0.0):
    """Yaw about Y, pitch about X, roll about Z (applied roll, pitch, yaw)."""
    q = q_mul(q_axis((0.0, 1.0, 0.0), yaw_deg), q_axis((1.0, 0.0, 0.0), pitch_deg))
    return q_mul(q, q_axis((0.0, 0.0, 1.0), roll_deg))


def q_rotate(q, v):
    """Rotate vector v by quaternion q (v' = q * v * q^-1)."""
    x, y, z, w = q
    # t = 2 * cross(q_xyz, v); v' = v + w * t + cross(q_xyz, t)
    tx = 2.0 * (y * v[2] - z * v[1])
    ty = 2.0 * (z * v[0] - x * v[2])
    tz = 2.0 * (x * v[1] - y * v[0])
    return (
        v[0] + w * tx + (y * tz - z * ty),
        v[1] + w * ty + (z * tx - x * tz),
        v[2] + w * tz + (x * ty - y * tx),
    )


def q_normalized(q):
    length = math.sqrt(sum(c * c for c in q))
    return tuple(c / length for c in q)


def r6(values):
    """Round to 6 decimals for stable, readable JSON (and kill -0.0)."""
    out = []
    for v in values:
        r = round(float(v), 6)
        out.append(0.0 if r == 0 else r)
    return out


# ---------------------------------------------------------------------------
# Component helpers. Shapes mirror projects/Emerald Horizons exactly:
# components are keyed by their lower-case kind with {type, properties}.
# ---------------------------------------------------------------------------


def transform(translation, scale=(1.0, 1.0, 1.0), rotation=(0.0, 0.0, 0.0, 1.0)):
    return {
        "type": "transform",
        "properties": {
            "translation": r6(translation),
            "rotation": r6(q_normalized(rotation)),
            "scale": r6(scale),
        },
    }


def sized(width_m, height_m, depth_m):
    """World size in metres -> transform scale (primitives span [-1, 1])."""
    return (width_m / 2.0, height_m / 2.0, depth_m / 2.0)


def mesh_comp(primitive, cast_shadow=True, terrain=None):
    props = {
        "asset": None,
        "primitive": primitive,
        "visible": True,
        "castShadow": cast_shadow,
    }
    if terrain is not None:
        props["terrainSeed"] = terrain["seed"]
        props["terrainResolution"] = terrain["resolution"]
        props["terrainIsland"] = terrain["island"]
    return {"type": "mesh", "properties": props}


def material_comp(base_color, roughness=0.85, metallic=0.0, emissive=(0.0, 0.0, 0.0),
                  textures=None, terrain_paint=False):
    props = {
        "baseColor": r6(base_color),
        "metallic": metallic,
        "roughness": roughness,
        "emissive": r6(emissive),
        # No emissive map exists, so the factor must stay zero; the
        # glow comes from baseColor * emissive in the shader.
        "emissiveFactor": [0.0, 0.0, 0.0],
        "water": False,
        "alphaCutout": False,
        "alphaThreshold": 0.35,
    }
    if terrain_paint:
        # Only the moor terrain sheet carries the flag; every other
        # material stays byte-identical to before (the field defaults
        # to false). The paint is a multiplier of this authored colour,
        # so the night grade is preserved.
        props["terrainPaint"] = True
    if textures:
        # Serialized field names of MaterialComponent's optional map slots
        # (vela-scene components.rs). Paths are project-relative; the
        # runtime/editor loaders resolve them against the project root and
        # require the target to stay inside it.
        props.update(textures)
    return {"type": "material", "properties": props}


def light_comp(color, intensity, light_type="directional", range_m=20.0, cast_shadow=True):
    return {
        "type": "light",
        "properties": {
            "lightType": light_type,
            "color": r6(color),
            "intensity": intensity,
            "range": range_m,
            "castShadow": cast_shadow,
        },
    }


def particles_comp(color, rate, lifetime, speed, spread, gravity_scale, size_m):
    return {
        "type": "particles",
        "properties": {
            "enabled": True,
            "color": r6(color),
            "ratePerSecond": rate,
            "lifetimeSeconds": lifetime,
            "speedMps": speed,
            "spread": spread,
            "gravityScale": gravity_scale,
            "sizeM": size_m,
        },
    }


def script_comp(path):
    return {"type": "script", "properties": {"path": path, "enabled": True}}


def solid(name, translation, size_m, material, rotation=(0.0, 0.0, 0.0, 1.0),
          primitive="cube", cast_shadow=True):
    """One transform+mesh+material entity of the given world size in metres."""
    return name, {
        "transform": transform(translation, scale=sized(*size_m), rotation=rotation),
        "mesh": mesh_comp(primitive, cast_shadow=cast_shadow),
        "material": material,
    }


class Builder:
    """Collects entities in creation order with stable sequential ids."""

    def __init__(self):
        self.entities = {}
        self._next_id = 1

    def add(self, name, components):
        identifier = self._next_id
        self._next_id += 1
        self.entities[str(identifier)] = {
            "id": identifier,
            "name": name,
            "parent": None,
            "visible": True,
            "locked": False,
            "components": components,
        }
        return identifier

    def add_solid(self, name, translation, size_m, material, **kwargs):
        _, components = solid(name, translation, size_m, material, **kwargs)
        return self.add(name, components)


# ---------------------------------------------------------------------------
# Materials (authored colours; procedural texture maps multiply them, so the
# night grade is unchanged -- see crates/vela-assets/src/procedural.rs).
# ---------------------------------------------------------------------------

TEXTURE_DIR = "assets/textures/dark_fantasy"


def material_textures(kind):
    return {
        "baseColorTexture": f"{TEXTURE_DIR}/{kind}_albedo.png",
        "normalTexture": f"{TEXTURE_DIR}/{kind}_normal.png",
        "metallicRoughnessTexture": f"{TEXTURE_DIR}/{kind}_orm.png",
        "occlusionTexture": f"{TEXTURE_DIR}/{kind}_occlusion.png",
    }


STONE_TEX = material_textures("stone")
TIMBER_TEX = material_textures("timber")
PLASTER_TEX = material_textures("plaster")
SHINGLE_TEX = material_textures("shingle")

MOOR = material_comp([0.09, 0.19, 0.14, 1.0], roughness=0.95, terrain_paint=True)
TOWER_STONE = [
    material_comp([0.30, 0.29, 0.37, 1.0], roughness=0.92, textures=STONE_TEX),
    material_comp([0.26, 0.25, 0.33, 1.0], roughness=0.95, textures=STONE_TEX),
    material_comp([0.33, 0.31, 0.40, 1.0], roughness=0.90, textures=STONE_TEX),
]
ROOF_SLATE = material_comp([0.16, 0.15, 0.25, 1.0], roughness=0.85, textures=SHINGLE_TEX)
ROOF_DARK = material_comp([0.12, 0.10, 0.09, 1.0], roughness=0.9, textures=SHINGLE_TEX)
ROOF_MOSS = material_comp([0.13, 0.18, 0.14, 1.0], roughness=0.95, textures=SHINGLE_TEX)
ROOFS = [ROOF_SLATE, ROOF_DARK, ROOF_MOSS, ROOF_SLATE]
WALLS = [
    material_comp([0.23, 0.16, 0.11, 1.0], roughness=0.92, textures=TIMBER_TEX),   # dark timber
    material_comp([0.28, 0.24, 0.20, 1.0], roughness=0.95, textures=PLASTER_TEX),  # weathered grey-brown plaster
    material_comp([0.30, 0.28, 0.34, 1.0], roughness=0.92, textures=STONE_TEX),    # stone grey-violet
    material_comp([0.14, 0.20, 0.19, 1.0], roughness=0.9, textures=TIMBER_TEX),    # deep teal-black timber
    material_comp([0.19, 0.13, 0.10, 1.0], roughness=0.95, textures=PLASTER_TEX),  # sooty plaster
]
FRAME_DARK = material_comp([0.08, 0.06, 0.05, 1.0], roughness=0.9, textures=TIMBER_TEX)
POST_TIMBER = material_comp([0.16, 0.11, 0.08, 1.0], roughness=0.95, textures=TIMBER_TEX)
ROCK_STONE = material_comp([0.22, 0.22, 0.28, 1.0], roughness=0.95, textures=STONE_TEX)
ROCK_DARK = material_comp([0.16, 0.16, 0.21, 1.0], roughness=0.97, textures=STONE_TEX)
TRUNK = material_comp([0.10, 0.08, 0.07, 1.0], roughness=0.97, textures=TIMBER_TEX)
# Shader emissive term is baseColor * emissive (scene.wgsl:898-899), and the
# runtime post pass blooms on HDR luminance above bloomThreshold 0.8
# (post.wgsl:24-28; threshold in build_manifest below). The emissive tuples
# are therefore doubled from the values that sat at/below threshold: each
# product below is baseColor * emissive, with luminance
# 0.2126*R + 0.7152*G + 0.0722*B. Dimmest amber (WINDOW_DIM) is now ~1.43
# luminance (~1.8x threshold; was ~0.72, i.e. no bloom), WINDOW ~2.14 and
# LANTERN ~2.90. Albedo/hue are unchanged, so the night grade is untouched;
# only the emissive HDR output rises.
AMBER_WINDOW = material_comp([1.0, 0.60, 0.16, 1.0], roughness=0.4, emissive=(4.8, 2.6, 0.76))
AMBER_WINDOW_DIM = material_comp([1.0, 0.58, 0.18, 1.0], roughness=0.45, emissive=(3.2, 1.8, 0.6))
AMBER_LANTERN = material_comp([1.0, 0.66, 0.22, 1.0], roughness=0.35, emissive=(6.0, 3.4, 1.0))
# Violet emissives raised the same way so the Presence eyes/halos bloom in
# the runtime post pass (threshold 0.8, see above): EYE emissive x3 gives
# base*emissive luminance ~1.65 (~2.06x threshold; was ~0.55); HALO x4 gives
# ~1.09 (~1.37x; was ~0.27) -- the large faint ring keeps the lower margin.
VIOLET_EYE = material_comp([0.55, 0.25, 1.0, 1.0], roughness=0.3, emissive=(4.8, 1.95, 10.2))
VIOLET_HALO = material_comp([0.45, 0.20, 0.95, 1.0], roughness=0.4, emissive=(3.6, 1.6, 7.6))
PRESENCE_A = material_comp([0.05, 0.04, 0.11, 1.0], roughness=0.9)
PRESENCE_B = material_comp([0.06, 0.05, 0.13, 1.0], roughness=0.9)

# ---------------------------------------------------------------------------
# Street curve.
# ---------------------------------------------------------------------------

STREET_POINTS = [
    (0.0, 64.0),
    (9.0, 46.0),
    (-8.0, 28.0),
    (11.0, 10.0),
    (-10.0, -8.0),
    (7.0, -26.0),
    (-5.0, -44.0),
    (3.0, -60.0),
]


def _catmull(p0, p1, p2, p3, t):
    t2 = t * t
    t3 = t2 * t
    return (
        0.5 * ((2 * p1[0]) + (-p0[0] + p2[0]) * t + (2 * p0[0] - 5 * p1[0] + 4 * p2[0] - p3[0]) * t2
               + (-p0[0] + 3 * p1[0] - 3 * p2[0] + p3[0]) * t3),
        0.5 * ((2 * p1[1]) + (-p0[1] + p2[1]) * t + (2 * p0[1] - 5 * p1[1] + 4 * p2[1] - p3[1]) * t2
               + (-p0[1] + 3 * p1[1] - 3 * p2[1] + p3[1]) * t3),
    )


def street_point(t):
    """Point on the street centreline at curve parameter t in [0, 1]."""
    points = [STREET_POINTS[0]] + STREET_POINTS + [STREET_POINTS[-1]]
    span = len(points) - 3
    scaled = min(max(t, 0.0), 1.0) * span
    index = min(int(scaled), span - 1)
    return _catmull(points[index], points[index + 1], points[index + 2],
                    points[index + 3], scaled - index)


def street_frame(t):
    """(point, tangent2d, normal2d) on the centreline; normal = (tz, -tx)."""
    here = street_point(t)
    ahead = street_point(min(t + 0.01, 1.0))
    behind = street_point(max(t - 0.01, 0.0))
    tx, tz = ahead[0] - behind[0], ahead[1] - behind[1]
    length = math.hypot(tx, tz) or 1.0
    tangent = (tx / length, tz / length)
    normal = (tangent[1], -tangent[0])
    return here, tangent, normal


TOWER_XZ = (5.0, -80.0)


# ---------------------------------------------------------------------------
# Scene construction.
# ---------------------------------------------------------------------------


def build_scene():
    rng = random.Random(SEED)
    b = Builder()
    stats = {
        "houses": 0,
        "tower_windows": 0,
        "presence_heads": 0,
        "presence_eyes": 0,
        "presence_halos": 0,
        "lanterns": 0,
        "point_lights": 0,
        "rocks": 0,
        "trees": 0,
        "particles": 0,
        "scripts": 0,
    }
    street_samples = [street_point(i / 80.0) for i in range(81)]

    # -- 1. Main Camera (the player spawn: first-person controller). -------
    camera_pos = (0.0, NOMINAL_GROUND_Y + 2.3, 56.0)
    camera_rot = q_euler(yaw_deg=-3.0, pitch_deg=7.0)  # into the street, slightly up to the tower
    b.add("Main Camera", {
        "transform": transform(camera_pos, rotation=camera_rot),
        "camera": {
            "type": "camera",
            "properties": {
                "projection": "perspective",
                "verticalFovDegrees": 66.0,
                "near": 0.1,
                "far": 1500.0,
                "clearColor": [0.03, 0.04, 0.13, 1.0],
                "controller": "firstPerson",
            },
        },
    })

    # -- 2. Directional moonlight (dim, cool; from high behind the camera,
    #       travelling north-west and down so street-facing walls catch it).
    moon_rot = q_euler(yaw_deg=28.0, pitch_deg=-48.0)
    forward = q_rotate(moon_rot, (0.0, 0.0, -1.0))
    assert forward[1] < -0.5, "moonlight must travel downward"
    b.add("Moonlight", {
        "transform": transform((0.0, 0.0, 0.0), rotation=moon_rot),
        "light": light_comp([0.42, 0.55, 0.95], intensity=0.7),
    })

    # -- 3. Terrain: one large flat-ish moorland sheet. --------------------
    b.add("Main Terrain", {
        "transform": transform(
            (0.0, TERRAIN_TRANSLATION_Y, 0.0),
            scale=(300.0, TERRAIN_SCALE_Y, 300.0),
        ),
        "mesh": mesh_comp("terrain", terrain={
            "seed": TERRAIN_SEED, "resolution": 96, "island": False,
        }),
        "material": MOOR,
    })

    # -- 4. The tower: tapered cylinder stack + battlements + stepped roof.
    tower_base_y = NOMINAL_GROUND_Y - 1.2  # shaft sunk below nominal ground
    y = tower_base_y
    shaft = [(5.0, 13.0), (4.3, 12.0), (3.6, 12.0)]  # (radius, height)
    shaft_names = ["Tower Shaft Base", "Tower Shaft Middle", "Tower Shaft Top"]
    for index, ((radius, height), name) in enumerate(zip(shaft, shaft_names)):
        centre_y = y + height / 2.0
        b.add_solid(name, (TOWER_XZ[0], centre_y, TOWER_XZ[1]),
                    (radius * 2.0, height, radius * 2.0),
                    TOWER_STONE[index],
                    primitive="cylinder")
        y += height * 0.92  # slight overlap so segments never show a seam gap
    shaft_top_y = y  # nominal-space top of the shaft (overlaps included)
    # Battlements: ring of small cubes around the shaft top.
    for i in range(8):
        angle = math.radians(i * 45.0 + 22.5)
        r = 3.6 + 0.1
        pos = (TOWER_XZ[0] + math.sin(angle) * r, shaft_top_y + 0.35,
               TOWER_XZ[1] + math.cos(angle) * r)
        b.add_solid(f"Tower Battlement {i + 1}", pos, (1.0, 1.15, 0.55),
                    TOWER_STONE[1], rotation=q_euler(yaw_deg=math.degrees(angle)))
    # Stepped cone-ish roof from three shrinking cylinders + violet finial.
    roof_y = shaft_top_y - 0.4
    for radius, height in [(3.3, 2.6), (2.4, 2.4), (1.5, 2.2)]:
        centre_y = roof_y + height / 2.0
        b.add_solid("Tower Roof Step", (TOWER_XZ[0], centre_y, TOWER_XZ[1]),
                    (radius * 2.0, height, radius * 2.0), ROOF_SLATE,
                    primitive="cylinder")
        roof_y += height * 0.85
    tower_top_y = roof_y
    b.add_solid("Tower Finial", (TOWER_XZ[0], tower_top_y + 0.7, TOWER_XZ[1]),
                (1.6, 1.6, 1.6), VIOLET_EYE, primitive="sphere", cast_shadow=False)
    # Amber windows spiralling up the shaft, facing outward.
    window_levels = [  # (height above nominal ground, azimuth deg from +Z, radius there)
        (8.0, 0.0, 5.0), (13.0, 42.0, 4.7), (18.0, -32.0, 4.3),
        (23.0, 68.0, 4.3), (28.0, -58.0, 3.9), (32.0, 18.0, 3.6), (35.5, 96.0, 3.6),
    ]
    for height, azimuth, radius in window_levels:
        angle = math.radians(azimuth)
        pos = (TOWER_XZ[0] + math.sin(angle) * (radius + 0.02),
               NOMINAL_GROUND_Y + height,
               TOWER_XZ[1] + math.cos(angle) * (radius + 0.02))
        b.add_solid("Tower Window", pos, (0.75, 1.15, 0.18), AMBER_WINDOW,
                    rotation=q_euler(yaw_deg=azimuth), cast_shadow=False)
        stats["tower_windows"] += 1
    # Dark timber door on the street-facing (+Z) side of the base.
    b.add_solid("Tower Door", (TOWER_XZ[0], NOMINAL_GROUND_Y + 1.15, TOWER_XZ[1] + 5.05),
                (1.6, 2.9, 0.25), POST_TIMBER, rotation=q_euler(yaw_deg=-6.0))

    # -- 5. Crooked houses along the street. --------------------------------
    house_t = [0.06, 0.16, 0.26, 0.36, 0.46, 0.55, 0.64, 0.74, 0.84, 0.93]
    house_side = [1, -1, 1, -1, -1, 1, -1, 1, 1, -1]
    window_counts = [2, 3, 1, 2, 3, 2, 1, 3, 2, 3]
    for index, t in enumerate(house_t):
        number = index + 1
        width = rng.uniform(4.6, 6.8)
        depth = rng.uniform(4.6, 6.4)
        height = rng.uniform(3.6, 5.4)
        roof_h = rng.uniform(1.5, 2.2)
        side = house_side[index]
        point, _tangent, normal = street_frame(t)
        # House centre: front wall ~2.9 m from the centreline (narrow street).
        offset = depth / 2.0 + 2.9
        cx = point[0] + normal[0] * side * offset
        cz = point[1] + normal[1] * side * offset
        centre = (cx, NOMINAL_GROUND_Y + height / 2.0 - 1.2, cz)
        front = (-normal[0] * side, -normal[1] * side)  # toward the street
        yaw = math.degrees(math.atan2(front[0], front[1]))
        lean_roll = rng.uniform(2.0, 5.0) * rng.choice([-1.0, 1.0])
        lean_pitch = rng.uniform(0.5, 2.0) * rng.choice([-1.0, 1.0])
        house_q = q_euler(yaw_deg=yaw, pitch_deg=lean_pitch, roll_deg=lean_roll)
        wall_mat = WALLS[rng.randrange(len(WALLS))]
        roof_mat = ROOFS[rng.randrange(len(ROOFS))]
        top_local_y = height / 2.0

        def at(local):
            return v_add(centre, q_rotate(house_q, local))

        b.add_solid(f"House {number:02d}", centre, (width, height, depth),
                    wall_mat, rotation=house_q)
        stats["houses"] += 1

        if index % 2 == 0:
            # Gable: two slanted slab cubes meeting at a ridge beam.
            eave_half = depth / 2.0 + 0.55
            slope_len = math.hypot(eave_half, roof_h) + 0.15
            slope_deg = math.degrees(math.atan2(roof_h, eave_half))
            slab_y = top_local_y + roof_h / 2.0 - 0.05
            for label, sign in (("Front", 1.0), ("Back", -1.0)):
                local_rot = q_euler(pitch_deg=sign * slope_deg)
                b.add_solid(
                    f"House {number:02d} Roof {label}",
                    at((0.0, slab_y, sign * eave_half / 2.0)),
                    (width + 0.9, 0.18, slope_len), roof_mat,
                    rotation=q_mul(house_q, local_rot),
                )
            b.add_solid(f"House {number:02d} Roof Ridge",
                        at((0.0, top_local_y + roof_h + 0.02, 0.0)),
                        (width + 0.95, 0.22, 0.32), roof_mat, rotation=house_q)
        else:
            # Prism: one cube turned 45 degrees about the ridge axis; its
            # lower half is buried in the house top, the peak stands proud.
            diag = depth + 0.9
            side_len = diag / math.sqrt(2.0)
            b.add_solid(
                f"House {number:02d} Roof Prism",
                at((0.0, top_local_y + 0.1, 0.0)),
                (width + 0.8, side_len, side_len), roof_mat,
                rotation=q_mul(house_q, q_euler(pitch_deg=45.0 + rng.uniform(-3.0, 3.0))),
            )

        if index % 2 == 0:
            b.add_solid(
                f"House {number:02d} Chimney",
                at((width * 0.27, top_local_y + roof_h * 0.62, -depth * 0.16)),
                (0.55, 1.6, 0.55), TOWER_STONE[0], rotation=house_q,
            )

        # Framed amber windows on the street-facing (+Z local) wall.
        count = window_counts[index]
        fractions = {1: [0.0], 2: [-0.26, 0.26], 3: [-0.30, 0.0, 0.30]}[count]
        window_positions = []
        for w_index, frac in enumerate(fractions):
            local = (width * frac, height * 0.15, depth / 2.0 + 0.01)
            b.add_solid(f"House {number:02d} Window Frame {w_index + 1}",
                        at(local), (0.82, 1.08, 0.10), FRAME_DARK,
                        rotation=house_q, cast_shadow=False)
            win_local = (width * frac, height * 0.15, depth / 2.0 + 0.05)
            win_mat = AMBER_WINDOW if (index + w_index) % 3 else AMBER_WINDOW_DIM
            win_pos = at(win_local)
            window_positions.append(win_pos)
            b.add_solid(f"House {number:02d} Window {w_index + 1}",
                        win_pos, (0.62, 0.9, 0.14), win_mat,
                        rotation=house_q, cast_shadow=False)

        # Three key window clusters (near entrance, mid-street, far) carry a
        # real point light just street-side of the windows, so the spill
        # reads on the wall and street. Every other window stays emissive.
        if index in (0, 4, 8):
            glow_cx = sum(p[0] for p in window_positions) / len(window_positions)
            glow_cy = sum(p[1] for p in window_positions) / len(window_positions)
            glow_cz = sum(p[2] for p in window_positions) / len(window_positions)
            b.add(f"House {number:02d} Window Light", {
                "transform": transform(
                    (glow_cx + front[0] * 0.8, glow_cy, glow_cz + front[1] * 0.8)),
                "light": light_comp(
                    [1.0, 0.58, 0.22], intensity=8.0, light_type="point",
                    range_m=10.0, cast_shadow=False),
            })
            stats["point_lights"] += 1

    # -- 6. Lanterns along the street. --------------------------------------
    lantern_t = [0.12, 0.30, 0.48, 0.66, 0.82, 0.95]
    lantern_side = [1, -1, 1, -1, 1, -1]
    for index, t in enumerate(lantern_t):
        side = lantern_side[index]
        point, _tangent, normal = street_frame(t)
        lx = point[0] + normal[0] * side * 3.1
        lz = point[1] + normal[1] * side * 3.1
        post_h = 3.6
        post_q = q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                         roll_deg=rng.uniform(2.0, 5.0) * rng.choice([-1.0, 1.0]))
        base = (lx, NOMINAL_GROUND_Y - 1.1, lz)
        post_centre = v_add(base, q_rotate(post_q, (0.0, post_h / 2.0, 0.0)))
        b.add_solid(f"Lantern {index + 1} Post", post_centre,
                    (0.18, post_h, 0.18), POST_TIMBER, rotation=post_q,
                    primitive="cylinder")
        orb_centre = v_add(base, q_rotate(post_q, (0.0, post_h + 0.12, 0.0)))
        b.add_solid(f"Lantern {index + 1} Orb", orb_centre, (0.5, 0.5, 0.5),
                    AMBER_LANTERN, primitive="sphere", cast_shadow=False)
        # The orb's real light: a warm point with no shadow (v1), so the
        # street and the near walls take a pool of light under each lantern.
        # Intensity 14 with the renderer's 1/(1+d^2) falloff is ~1.8
        # radiance at the ground 2.6 m below, against the moon's ~0.3-0.7.
        b.add(f"Lantern {index + 1} Light", {
            "transform": transform(orb_centre),
            "light": light_comp(
                [1.0, 0.62, 0.24], intensity=14.0, light_type="point",
                range_m=12.0, cast_shadow=False),
        })
        stats["point_lights"] += 1
        b.add_solid(f"Lantern {index + 1} Cap",
                    (orb_centre[0], orb_centre[1] + 0.34, orb_centre[2]),
                    (0.68, 0.12, 0.68), POST_TIMBER,
                    rotation=q_euler(yaw_deg=rng.uniform(0.0, 360.0)))
        stats["lanterns"] += 1

    # -- 7. The Presence: two enormous looming head silhouettes. ------------
    heads = [
        # name, centre, radii (x, y, z), material, halo yaw, eye height asymmetry
        ("Presence Head West", (-52.0, 38.0, -205.0), (46.0, 52.0, 42.0), PRESENCE_A, -8.0, (0.10, 0.16)),
        ("Presence Head East", (66.0, 30.0, -178.0), (34.0, 38.0, 32.0), PRESENCE_B, 6.0, (0.16, 0.02)),
    ]
    for name, centre, radii, mat, halo_yaw, eye_dy in heads:
        rx, ry, rz = radii
        b.add_solid(name, centre, (rx * 2.0, ry * 2.0, rz * 2.0), mat,
                    primitive="sphere", cast_shadow=False)
        stats["presence_heads"] += 1
        for eye_index, side_sign in enumerate((-1.0, 1.0)):
            dx = side_sign * rx * 0.36
            dy = ry * eye_dy[eye_index]
            under = max(1.0 - (dx / rx) ** 2 - (dy / ry) ** 2, 0.05)
            dz = rz * math.sqrt(under) * 0.94
            eye_r = rx * 0.11
            eye_pos = (centre[0] + dx, centre[1] + dy, centre[2] + dz)
            b.add_solid(f"{name} Eye {'West' if side_sign < 0 else 'East'}",
                        eye_pos, (eye_r * 2.0, eye_r * 2.0, eye_r * 2.0),
                        VIOLET_EYE, primitive="sphere", cast_shadow=False)
            stats["presence_eyes"] += 1
        halo_pos = (centre[0], centre[1] + ry * 0.82, centre[2] - rz * 0.10)
        halo_q = q_mul(q_axis((0.0, 1.0, 0.0), halo_yaw), q_axis((1.0, 0.0, 0.0), 72.0))
        b.add_solid(f"{name} Halo", halo_pos, (rx * 1.04, 1.1, rx * 1.04),
                    VIOLET_HALO, rotation=halo_q, primitive="cylinder",
                    cast_shadow=False)
        stats["presence_halos"] += 1

    # -- 8. Particle emitters. ----------------------------------------------
    b.add("Tower Violet Motes", {
        "transform": transform((TOWER_XZ[0], tower_top_y + 2.2, TOWER_XZ[1])),
        "particles": particles_comp(
            [0.62, 0.35, 1.0], rate=26.0, lifetime=4.5, speed=1.1,
            spread=0.7, gravity_scale=-0.22, size_m=0.22),
        "script": script_comp("scripts/ritual.lua"),
    })
    stats["particles"] += 1
    stats["scripts"] += 1

    amber_point, _t, _n = street_frame(0.18)
    b.add("Street Amber Dust", {
        "transform": transform((amber_point[0], NOMINAL_GROUND_Y + 1.6, amber_point[1])),
        "particles": particles_comp(
            [1.0, 0.72, 0.35], rate=14.0, lifetime=3.5, speed=0.5,
            spread=0.9, gravity_scale=-0.10, size_m=0.09),
    })
    stats["particles"] += 1

    # -- 9. Entrance standing stones framing the first-person view. ---------
    stone_point, _t, stone_normal = street_frame(0.04)
    for label, sign in (("West", -1.0), ("East", 1.0)):
        sx = stone_point[0] + stone_normal[0] * sign * 3.6
        sz = stone_point[1] + stone_normal[1] * sign * 3.6
        b.add_solid(
            f"Entrance Stone {label}",
            (sx, NOMINAL_GROUND_Y + 1.5, sz), (1.0, 3.8, 0.55), ROCK_STONE,
            rotation=q_euler(yaw_deg=rng.uniform(-15.0, 15.0),
                             roll_deg=sign * rng.uniform(3.0, 6.0)),
        )

    # -- 10. Moor rocks, kept off the street and out of the tower. ----------
    placed = 0
    attempts = 0
    while placed < 26 and attempts < 400:
        attempts += 1
        rx = rng.uniform(-95.0, 95.0)
        rz = rng.uniform(-130.0, 85.0)
        if math.hypot(rx - TOWER_XZ[0], rz - TOWER_XZ[1]) < 10.0:
            continue
        if math.hypot(rx - camera_pos[0], rz - camera_pos[2]) < 5.0:
            continue
        if any(math.hypot(rx - px, rz - pz) < 5.5 for px, pz in street_samples):
            continue
        diameter_x = rng.uniform(0.7, 2.8)
        diameter_y = diameter_x * rng.uniform(0.5, 0.75)
        diameter_z = diameter_x * rng.uniform(0.7, 1.1)
        centre_y = NOMINAL_GROUND_Y + diameter_y / 2.0 - diameter_y * 0.45
        placed += 1
        b.add_solid(
            f"Rock {placed:02d}", (rx, centre_y, rz),
            (diameter_x, diameter_y, diameter_z),
            ROCK_STONE if placed % 2 else ROCK_DARK,
            rotation=q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                             pitch_deg=rng.uniform(-12.0, 12.0),
                             roll_deg=rng.uniform(-12.0, 12.0)),
            primitive="sphere",
        )
        stats["rocks"] += 1

    # -- 11. Dead crooked trees silhouetted against the sky. ----------------
    tree_spots = [  # (street t, side, offset m from centreline)
        (0.20, 1, 11.0), (0.42, -1, 12.0), (0.60, 1, 11.0),
        (0.78, -1, 12.0), (0.90, 1, 10.0),
    ]
    for index, (t, side, offset) in enumerate(tree_spots):
        point, _tangent, normal = street_frame(t)
        tx_ = point[0] + normal[0] * side * offset
        tz_ = point[1] + normal[1] * side * offset
        trunk_h = rng.uniform(4.2, 5.4)
        trunk_q = q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                          roll_deg=rng.uniform(5.0, 10.0) * rng.choice([-1.0, 1.0]))
        base = (tx_, NOMINAL_GROUND_Y - 1.3, tz_)
        trunk_centre = v_add(base, q_rotate(trunk_q, (0.0, trunk_h / 2.0, 0.0)))
        b.add_solid(f"Dead Tree {index + 1} Trunk", trunk_centre,
                    (0.34, trunk_h, 0.34), TRUNK, rotation=trunk_q,
                    primitive="cylinder")
        for branch_index, branch_roll in enumerate((52.0, -48.0)):
            attach = v_add(base, q_rotate(trunk_q, (0.0, trunk_h * 0.72, 0.0)))
            branch_q = q_mul(
                q_axis((0.0, 1.0, 0.0), rng.uniform(0.0, 360.0)),
                q_axis((0.0, 0.0, 1.0), branch_roll + rng.uniform(-8.0, 8.0)),
            )
            branch_len = rng.uniform(1.6, 2.3)
            branch_centre = v_add(attach, q_rotate(branch_q, (0.0, branch_len / 2.0, 0.0)))
            b.add_solid(f"Dead Tree {index + 1} Branch {branch_index + 1}",
                        branch_centre, (0.15, branch_len, 0.15), TRUNK,
                        rotation=branch_q, primitive="cylinder")
        stats["trees"] += 1

    scene = {
        "schemaVersion": 1,
        "name": "Dark Fantasy Village",
        "entities": b.entities,
        "nextEntityId": b._next_id,
        "environment": {
            "sky": {
                # Gradient mode: the authored night colours below are what
                # renders. (Atmosphere mode ignores them and scatters a
                # bright day sky — measured on the first captures.)
                "mode": "gradient",
                "solidColor": [0.015, 0.02, 0.07],
                "topColor": [0.015, 0.02, 0.07],
                "horizonColor": [0.16, 0.10, 0.28],
                "bottomColor": [0.02, 0.015, 0.04],
                "cloudCoverage": 0.65,
                "atmosphereStrength": 8.0,
                "mieAsymmetry": 0.85,
                "cloudBrightness": 0.35,
                "sunDiscIntensity": 2.5,
                "iblIntensity": 0.25,
            },
            "ambientColor": [0.18, 0.16, 0.32],
            "ambientIntensity": 0.35,
            "exposure": 0.9,
            "toneMapping": "aces",
            "fogColor": [0.13, 0.10, 0.24],
            "fogDensity": 0.005,
            "fogSkyBlend": 0.55,
            "fogHeightFalloff": 0.08,
            "fogBaseHeight": 2.0,
        },
    }
    return scene, stats


def build_manifest():
    return {
        "schemaVersion": 1,
        "name": "Dark Fantasy Village",
        "version": "0.1.0",
        "mainScene": "scenes/main.velascene",
        "target": "windows-x86_64",
        "render": {
            "backend": "auto",
            "preset": "custom",
            "width": 1280,
            "height": 720,
            "windowWidth": 1280,
            "windowHeight": 720,
            "internalRenderScale": 1.0,
            "uiScale": 1.0,
            "targetFps": 60,
            "vsync": False,
            "msaaSamples": 4,
            "shadowsEnabled": True,
            # Per-project RenderSettings.shadowResolution (clamped 256..4096);
            # 2048 halves the texel size vs 1024 at village scale.
            "shadowResolution": 2048,
            # Per-project RenderSettings.shadowDistance (clamped 30..1000 m).
            # 200 m rather than the 300 m default: the authored subjects span
            # the street from the entrance camera (z=64) to the tower
            # (z=-80), ~145 m end to end, so 200 m keeps every house and the
            # tower inside the shadow reach from any in-village viewpoint
            # while making the far-cascade texels ~1.5x denser than at 300 m.
            # The Presence heads sit ~245-275 m from the entrance (centres
            # z=-178/-205) and cast no shadows (castShadow=False); as
            # receivers beyond the reach they simply miss theirs -- the
            # renderer fades shadows out over the last fifth of the reach
            # and draws beyond it lit, which suits skyline silhouettes.
            "shadowDistance": 200.0,
            "dynamicResolutionScale": 1.0,
            "exposure": 1.0,
            "bloom": True,
            "bloomThreshold": 0.8,
            "bloomIntensity": 0.6,
            "ambientOcclusion": True,
            "ambientOcclusionRadius": 2.0,
        },
        "inputMap": {"version": 1, "actions": []},
    }


RITUAL_LUA = """-- ritual.lua -- attached to the "Tower Violet Motes" emitter entity.
--
-- A playable-slice seed written by tools/make_dark_fantasy.py. Scripts in
-- CUBES can only affect their own entity, so this script bobs the violet
-- emitter above the tower, logs every few seconds, and — once, when the
-- camera comes within 6 m — notes that the Presence has noticed the
-- player. It plays no sound (the project ships no audio assets).
--
-- Limits: the bob is absolute (set_transform from the captured base Y),
-- so it cannot drift away over a long session. Behaviour is untested in
-- the engine as of generation; log output goes to the engine log.

local base_y = nil
local base_x = nil
local base_z = nil
local last_log_at = -10.0
local noticed = false

function on_start()
    local position = vela.transform()
    base_y = position.y
    base_x = position.x
    base_z = position.z
    vela.log("The village wakes.")
end

function on_update(entity, delta)
    local t = vela.time or 0.0
    local position = vela.transform()
    if base_y == nil then
        base_y = position.y
        base_x = position.x
        base_z = position.z
    end
    local target_y = base_y + math.sin(t * 0.7) * 0.8
    vela.set_transform(position.x, target_y, position.z)
    if t - last_log_at >= 4.0 then
        last_log_at = t
        vela.log("The motes stir above the tower.")
    end
    -- The playable beat: walk the street to the tower and the Presence
    -- notices you, once.
    if not noticed then
        local cam = vela.camera_position()
        if cam ~= nil and base_x ~= nil then
            local dx = cam.x - base_x
            local dz = cam.z - base_z
            if dx * dx + dz * dz < 36.0 then
                noticed = true
                vela.log("The Presence notices you. Turn back, or climb.")
            end
        end
    end
end
"""


def canonical(scene):
    return json.dumps(scene, indent=2, ensure_ascii=False, sort_keys=False) + "\n"


def self_check(scene, stats):
    """Structural asserts; raises AssertionError on any mismatch."""
    entities = scene["entities"]
    ids = sorted(int(k) for k in entities)
    assert ids == list(range(1, len(ids) + 1)), "entity ids must be sequential from 1"
    assert scene["nextEntityId"] == len(ids) + 1
    for key, entity in entities.items():
        assert entity["id"] == int(key)
        assert entity["parent"] is None
        for comp_key, comp in entity["components"].items():
            assert comp["type"] == comp_key, (entity["name"], comp_key)
            if comp["type"] == "transform":
                rot = comp["properties"]["rotation"]
                norm = math.sqrt(sum(c * c for c in rot))
                assert abs(norm - 1.0) < 1e-4, (entity["name"], norm)
                assert all(s > 0 for s in comp["properties"]["scale"])

    def count_components(kind):
        return sum(
            1 for e in entities.values() for c in e["components"].values()
            if c["type"] == kind
        )

    def count_primitive(name):
        return sum(
            1 for e in entities.values() for c in e["components"].values()
            if c["type"] == "mesh" and c["properties"]["primitive"] == name
        )

    counts = {
        "camera": count_components("camera"),
        "light": count_components("light"),
        "particles": count_components("particles"),
        "script": count_components("script"),
        "terrain": count_primitive("terrain"),
    }
    assert counts["camera"] == 1
    # One directional moonlight plus the point lights (6 lanterns + 3 key
    # window clusters); the showcase rig stays within ten lights in total.
    assert counts["light"] == 1 + stats["point_lights"]
    assert stats["point_lights"] == 9
    assert counts["light"] <= 10
    assert counts["terrain"] == 1
    assert counts["particles"] == stats["particles"] == 2
    assert counts["script"] == stats["scripts"] == 1
    assert stats["houses"] == 10
    assert 8 <= stats["houses"] <= 12
    assert stats["tower_windows"] == 7
    assert stats["presence_heads"] == 2
    assert stats["presence_eyes"] == 4
    assert stats["presence_halos"] == 2
    assert stats["lanterns"] == 6
    assert stats["rocks"] == 26
    assert stats["trees"] == 5
    script_entity = next(
        e for e in entities.values() if "script" in e["components"]
    )
    assert script_entity["components"]["script"]["properties"]["path"] == "scripts/ritual.lua"
    assert "The village wakes." in RITUAL_LUA and "vela.time" in RITUAL_LUA
    assert scene["environment"]["fogDensity"] == 0.005
    assert scene["environment"]["sky"]["mode"] == "gradient"
    assert scene["environment"]["toneMapping"] == "aces"
    # Every referenced texture path must live under the generated-texture
    # directory (existence on disk is asserted in main, after generation).
    for path in referenced_texture_paths(scene):
        assert path.startswith(TEXTURE_DIR + "/"), path
    # Round-trip: the authored JSON must parse back to the same value.
    assert json.loads(canonical(scene)) == scene
    return counts


def count_by_kind(scene):
    by_type = {}
    by_primitive = {}
    for entity in scene["entities"].values():
        for comp in entity["components"].values():
            by_type[comp["type"]] = by_type.get(comp["type"], 0) + 1
            if comp["type"] == "mesh":
                prim = comp["properties"]["primitive"]
                by_primitive[prim] = by_primitive.get(prim, 0) + 1
    return by_type, by_primitive


TEXTURE_KINDS = ("stone", "timber", "plaster", "shingle")
TEXTURE_SLOTS = ("albedo", "normal", "orm", "occlusion")
TEXTURE_KEYS = (
    "baseColorTexture", "normalTexture", "metallicRoughnessTexture",
    "occlusionTexture",
)


def generate_material_textures():
    """Emits the 16 procedural PNGs via the Rust generator (CPU only).

    The recipes live in crates/vela-assets/src/procedural.rs; the
    `vela-cli gen-materials` subcommand only encodes them as PNGs.
    Generation is byte-deterministic per seed, so re-runs overwrite the
    same files with identical bytes.
    """
    out_dir = TARGET / "assets" / "textures" / "dark_fantasy"
    command = [
        "cargo", "run", "--quiet", "-p", "vela-cli", "--bin", "vela", "--",
        "gen-materials", str(out_dir),
    ]
    print("  generating procedural material textures (vela-cli gen-materials) ...")
    subprocess.run(command, cwd=ROOT, check=True)
    expected = [
        f"{kind}_{slot}.png" for kind in TEXTURE_KINDS for slot in TEXTURE_SLOTS
    ]
    missing = [name for name in expected if not (out_dir / name).is_file()]
    assert not missing, f"procedural texture generation missed files: {missing}"
    return out_dir


def referenced_texture_paths(scene):
    paths = set()
    for entity in scene["entities"].values():
        material = entity["components"].get("material")
        if material:
            for key in TEXTURE_KEYS:
                value = material["properties"].get(key)
                if value:
                    paths.add(value)
    return paths


def write_text(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)


def main():
    scene, stats = build_scene()
    counts = self_check(scene, stats)

    # Determinism: a second, independent build must serialize identically.
    scene2, stats2 = build_scene()
    assert stats == stats2
    text1 = canonical(scene)
    text2 = canonical(scene2)
    assert text1 == text2, "scene build is not deterministic"
    digest = hashlib.sha256(text1.encode("utf-8")).hexdigest()

    (TARGET / "assets").mkdir(parents=True, exist_ok=True)
    write_text(TARGET / "scenes" / "main.velascene", text1)
    write_text(TARGET / "project.vela.json", canonical(build_manifest()))
    write_text(TARGET / "scripts" / "ritual.lua", RITUAL_LUA)

    # Re-read what landed on disk and verify it parses to the same scene.
    on_disk = json.loads((TARGET / "scenes" / "main.velascene").read_text(encoding="utf-8"))
    assert on_disk == scene
    json.loads((TARGET / "project.vela.json").read_text(encoding="utf-8"))

    texture_dir = generate_material_textures()
    referenced = referenced_texture_paths(scene)
    missing = sorted(p for p in referenced if not (TARGET / p).is_file())
    assert not missing, f"scene references missing texture files: {missing}"

    by_type, by_primitive = count_by_kind(scene)
    print("Dark Fantasy Village generator")
    print(f"  entities: {len(scene['entities'])} (ids 1..{len(scene['entities'])}, "
          f"nextEntityId {scene['nextEntityId']})")
    print(f"  components by type: {dict(sorted(by_type.items()))}")
    print(f"  meshes by primitive: {dict(sorted(by_primitive.items()))}")
    print(f"  tracked counts: {stats}")
    print(f"  checked counts: {counts}")
    print(f"  scene sha256 (built twice, identical): {digest}")
    print(f"  wrote: {TARGET / 'project.vela.json'}")
    print(f"  wrote: {TARGET / 'scenes' / 'main.velascene'}")
    print(f"  wrote: {TARGET / 'scripts' / 'ritual.lua'}")
    print(f"  wrote: {texture_dir} (16 procedural PNGs, "
          f"{len(referenced)} distinct paths referenced by the scene)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
