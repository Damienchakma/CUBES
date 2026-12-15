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
* Entrance: the first-person ``Main Camera`` sits elevated at the south
  end of the village (-6, 9, 66) at 42 deg FOV, aimed up the winding
  street toward the tower (target (6, 12, -55); GPU-pass hero framing
  v2, village-hero-5.png -- framed rings + tower, foreground roofs as
  frame edges). Two crooked standing stones flank the old entrance
  behind the spawn.
* Street: a Catmull-Rom curve from (0, 64) to (3, -60) snakes through the
  village. Ten crooked houses alternate along it, sunk into the moor,
  yawed to face the street with a few degrees of roll/pitch lean. Each
  has a stone foundation skirt sunk below the moor, timber framing strips
  (corner posts + top plate) proud of the street wall, a stone door step,
  a pitched roof (two slanted slabs, or one cube turned 45 degrees as a
  prism) and a stone chimney, plus 1-3 framed emissive-amber windows.
  Six crooked lantern posts (emissive amber spheres) line the street.
  Village dressing (all flat, name-prefixed like the houses): post-and-
  rail fences on three street stretches, a well (stone cylinder, dark
  water disc, posts, crossbar, rope bucket and slab roof) at the square,
  market crates and a barrel by three houses, extra scatter rocks behind
  houses and swaying grass tufts at house corners.
  Grouping note (TASKS 3.6): each house's parts are children of a
  scale-free ``House NN Group`` root at the house centre with the house
  yaw (children carry LOCAL transforms = group_inverse x authored world,
  so every composed world transform is unchanged). This is safe since
  TASKS 3.5 (commit 319961b): the physics bridge
  (``vela-physics/src/scene_bridge.rs``) now places bodies from the
  composed WORLD transform, so parented house/foundation colliders sit
  exactly where the flat versions did. HOUSES ONLY: tower, Presence,
  lanterns, fences, well, rocks, trees and grass tufts deliberately
  stay flat (their grouping is deferred; grass tufts / house-side rocks
  are scatter dressing, market props are parented because they are
  named ``House NN Market ...`` house parts).
* Tower: at (5, -80), a tapered stack of three cylinders (radii 5 / 4.3 /
  3.6 m, ~35 m of shaft) with a cube-battlement ring, a stepped-cylinder
  roof (~41 m overall) and seven amber windows spiralling up its face.
* The Presence: two enormous ellipsoid "head" silhouettes (roughly
  92x104 m and 68x76 m) loom behind the village on the skyline, sunk
  below the terrain plane so the moor cuts across their lower faces.
  Each carries two glowing violet sphere eyes seated symmetrically on
  the front (+Z, village-facing) surface at one height, and a segmented
  ring halo (16 tangent boxes on a circle behind/around the head,
  facing the entrance camera) -- the GPU pass showed the old offset
  dot eyes and slicing disc halo cap as the worst defect. They
  deliberately dwarf the 41 m tower.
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
what makes simple placement robust. House foundation skirts are the
one exception: since the GPU pass they are sized from a Python port
of the Rust heightfield sampler (``terrain_world_height`` below,
seed 7717 / resolution 96, mirrored from ``terrain.rs`` -- double vs
the engine's f32 arithmetic differs by <1e-3 m here, absorbed by the
1.2 m burial margin), sampled at each footprint corner.
``NOMINAL_GROUND_Y = 0.0`` approximates the typical height
(the height formula averages near its middle). Every village object is
sunk 1.0-1.8 m below nominal ground, so:

* nothing can float, even over a local trough (min height -0.8 m);
* walls and windows stay proud even over a local peak (max 1.09 m) --
  windows sit in the upper half of each wall for extra margin;
* the camera at y=3.0 is above the highest possible terrain everywhere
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

Limits: the visual result and the Lua scripts' in-engine behaviour are
NOT verified by this generator (the lead validates by loading through
Rust). ``scripts/ritual.lua`` still only affects its own entity (the
tower emitter). ``scripts/objective.lua`` (on the "Objective Director"
entity) drives the playable slice: it reads the player position and
other entities' positions, sets the runtime HUD objective/hint text,
lights three street lanterns with the interact action, brightens the
Presence eyes and ends at the tower door. There is no water.

Audio: ``assets/audio/wind_loop.wav`` and ``assets/audio/bell_chime.wav``
are ORIGINAL, procedurally generated by this script (seeded filtered
noise and decaying bell partials; no sampled material, no third-party
assets). The wind loops through an ``AudioSource`` entity (the mixer
loops synced voices); the bell is a one-shot played by the objective
script through ``vela.play_sound`` when a lantern lights and at the
ending. The manifest ships the engine's default input map
(move/look/mouse_look/jump/sprint/interact/cancel) — an empty map would
leave the runtime player unable to move. Static physics colliders are
authored on the tower shafts, house walls and foundations, entrance
stones, lantern posts, fence rails and the well base so the runtime
capsule push-out has bodies to resolve against; roofs, windows, rocks,
trees, framing strips, steps and props stay non-colliding.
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


def v_sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def q_conj(q):
    """Conjugate of a unit quaternion (its inverse rotation)."""
    return (-q[0], -q[1], -q[2], q[3])


def local_from_world(group_translation, group_rotation, world_translation,
                     world_rotation):
    """LOCAL (translation, rotation) of a child of a scale-free group.

    The group root carries only translation + rotation (scale [1, 1, 1],
    like the world-template groups), so the child's world transform is
    group * local and local = group_inverse * world: rotate the world
    offset into group space, and pre-multiply the world rotation by the
    conjugate (inverse) of the group rotation. Composing the result
    back through the group reproduces the authored world transform.
    """
    inverse = q_conj(q_normalized(group_rotation))
    local_t = q_rotate(inverse, v_sub(world_translation, group_translation))
    local_r = q_mul(inverse, q_normalized(world_rotation))
    return local_t, local_r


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
                  textures=None, terrain_paint=False, sway=False):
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
    if sway:
        # Vegetation wind flag (serde-default false): only the v2 grass
        # tufts carry it, so every pre-v2 material stays byte-identical.
        props["sway"] = True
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


def audio_source_comp(asset, volume=0.35, spatial=False, looping=False):
    return {
        "type": "audioSource",
        "properties": {
            "asset": asset,
            "volume": volume,
            "spatial": spatial,
            "looping": looping,
        },
    }


def physics_comp(half_extents):
    """A static box collider, in world metres.

    The physics bridge builds body shapes from the collider alone (the
    entity transform's scale does not travel into the shape), so the half
    extents are half the entity's world size, as authored here.
    """
    return {
        "type": "physics",
        "properties": {
            "bodyType": "static",
            "mass": 0.0,
            "collider": {
                "shape": "box",
                "parameters": {"halfExtents": r6(half_extents)},
            },
            "friction": 0.8,
            "restitution": 0.0,
            "isTrigger": False,
            "layer": 1,
            "mask": 255,
        },
    }


def solid(name, translation, size_m, material, rotation=(0.0, 0.0, 0.0, 1.0),
          primitive="cube", cast_shadow=True, physics=None):
    """One transform+mesh+material entity of the given world size in metres."""
    components = {
        "transform": transform(translation, scale=sized(*size_m), rotation=rotation),
        "mesh": mesh_comp(primitive, cast_shadow=cast_shadow),
        "material": material,
    }
    if physics is not None:
        components["physics"] = physics_comp(physics)
    return name, components


class Builder:
    """Collects entities in creation order with stable sequential ids."""

    def __init__(self):
        self.entities = {}
        self._next_id = 1

    def add(self, name, components, parent=None):
        identifier = self._next_id
        self._next_id += 1
        self.entities[str(identifier)] = {
            "id": identifier,
            "name": name,
            "parent": parent,
            "visible": True,
            "locked": False,
            "components": components,
        }
        return identifier

    def add_group(self, name, translation, rotation=(0.0, 0.0, 0.0, 1.0),
                  parent=None):
        """Transform-only semantic root (scale [1, 1, 1] by design).

        Mirrors ``world_template_common.Builder.add_group``: a scaled
        parent would multiply its children's world sizes, so group
        roots never carry scale. ``parent`` defaults to None: the
        house groups are scene roots (no village super-root), keeping
        the entity delta at exactly one group per house.
        """
        return self.add(
            name,
            {"transform": transform(translation, rotation=rotation)},
            parent=parent,
        )

    def add_solid(self, name, translation, size_m, material, parent=None,
                  **kwargs):
        _, components = solid(name, translation, size_m, material, **kwargs)
        return self.add(name, components, parent=parent)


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
# v2 grass tufts: dark moor-green squashed spheres with the engine sway
# flag (full wind strength on primitives; see vela-renderer scene_adapter).
# No texture maps -- tufts are <0.7 m at night and read as hue + motion.
GRASS_TUFT = material_comp([0.10, 0.17, 0.11, 1.0], roughness=0.95, sway=True)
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
# The three playable lanterns start dark: a cold, near-black orb whose
# emissive the objective script raises to AMBER_LANTERN's values when the
# player lights it (vela.set_emissive), together with its point light.
AMBER_LANTERN_DIM = material_comp([0.16, 0.13, 0.10, 1.0], roughness=0.6, emissive=(0.22, 0.12, 0.04))
# Violet emissives raised the same way so the Presence eyes/halos bloom in
# the runtime post pass (threshold 0.8, see above): EYE emissive x3 gives
# base*emissive luminance ~1.65 (~2.06x threshold; was ~0.55); HALO x4 gives
# ~1.09 (~1.37x; was ~0.27) -- the large faint ring keeps the lower margin.
VIOLET_EYE = material_comp([0.55, 0.25, 1.0, 1.0], roughness=0.3, emissive=(4.8, 1.95, 10.2))
# The Presence eyes start at a third of this; lighting the last lantern
# raises them to VIOLET_EYE's emissive (vela.set_emissive).
VIOLET_EYE_DIM = material_comp([0.55, 0.25, 1.0, 1.0], roughness=0.3, emissive=(1.6, 0.65, 3.4))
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


# ---------------------------------------------------------------------------
# Terrain height sampler (Python port of crates/vela-scene/src/terrain.rs).
#
# The engine sheet is the canonical 2 m local sheet (terrain_params:
# size_m=2.0, mountain_height_m=0.42) with this project's seed/resolution/
# island=False, scaled by (300, TERRAIN_SCALE_Y, 300) and translated
# -0.8 in Y (see section 3). ``terrain_world_height(x, z)`` reproduces
# the world height at a village XZ so foundation skirts can be sized
# from the real surface instead of NOMINAL_GROUND_Y. The Rust code
# mixes f32 (value_noise) with u64 wrapping integer hashing
# (lattice_value); the port keeps the integer hash bit-exact (masking
# to 64 bits) and evaluates the noise in double -- the difference is
# <1e-3 m at village scale, far inside the skirts' 1.2 m burial margin.
# ---------------------------------------------------------------------------

_TERRAIN_RESOLUTION = 96
_TERRAIN_HEIGHTFIELD = None  # lazy cache: (resolution+1)^2 local heights


def _lattice_value(seed, x, z, octave):
    """One seeded noise lattice value in [0, 1) -- integer hash as in Rust."""
    mask = (1 << 64) - 1
    value = (
        (seed & mask)
        ^ (((x & mask) * 0x9E3779B97F4A7C15) & mask)
        ^ (((z & mask) * 0xC2B2AE3D27D4EB4F) & mask)
        ^ (((octave & mask) * 0x165667B19E3779F9) & mask)
    )
    value ^= value >> 30
    value = (value * 0xBF58476D1CE4E5B9) & mask
    value ^= value >> 27
    value = (value * 0x94D049BB133111EB) & mask
    value ^= value >> 31
    return (value >> 11) / float(1 << 53)


def _value_noise(seed, x, z, octave):
    """Cosine-interpolated value noise at a fractional lattice position."""
    ix = math.floor(x)
    iz = math.floor(z)
    sx = 0.5 - 0.5 * math.cos(math.pi * (x - ix))
    sz = 0.5 - 0.5 * math.cos(math.pi * (z - iz))
    a = _lattice_value(seed, ix, iz, octave)
    b = _lattice_value(seed, ix + 1, iz, octave)
    c = _lattice_value(seed, ix, iz + 1, octave)
    d = _lattice_value(seed, ix + 1, iz + 1, octave)
    return a + (b - a) * sx + (c - a) * sz + (a - b - c + d) * sx * sz


def _fractal_noise(seed, u, v):
    """Four octaves of value noise in [0, 1], as in terrain.rs."""
    total = 0.0
    amplitude = 1.0
    acc = 0.0
    for octave in range(4):
        frequency = 3.0 * (1 << octave)
        acc += _value_noise(seed, u * frequency, v * frequency, octave) * amplitude
        total += amplitude
        amplitude *= 0.5
    return max(0.0, min(1.0, acc / total))


def _terrain_heightfield():
    """The (resolution+1)^2 local heights for this project's sheet.

    Row-major from -size/2 to +size/2 on both axes (rows are v/z,
    columns u/x), island=False so no edge falloff applies. Cached --
    generation is pure and deterministic.
    """
    global _TERRAIN_HEIGHTFIELD
    if _TERRAIN_HEIGHTFIELD is None:
        side = _TERRAIN_RESOLUTION + 1
        heights = []
        for row in range(side):
            v = row / _TERRAIN_RESOLUTION
            for column in range(side):
                u = column / _TERRAIN_RESOLUTION
                rolling = _fractal_noise(TERRAIN_SEED, u, v)
                ridge_source = _fractal_noise(TERRAIN_SEED ^ 0x5EED, u, v)
                ridge = 1.0 - abs(2.0 * ridge_source - 1.0)
                height = rolling * 0.62 + ridge * ridge * 0.38
                heights.append(max(0.0, min(1.0, height)) * 0.42)
        _TERRAIN_HEIGHTFIELD = heights
    return _TERRAIN_HEIGHTFIELD


def terrain_world_height(x, z):
    """World Y of the terrain sheet at world XZ (bilinear, clamped edges).

    Mirrors ``sample_heightfield``: the local sheet coordinate is
    world/300 (entity scale in section 3) against the canonical 2 m
    params size, then local height * TERRAIN_SCALE_Y + translation.
    """
    heights = _terrain_heightfield()
    res = _TERRAIN_RESOLUTION
    side = res + 1
    u = max(0.0, min(float(res), (x / 300.0 / 2.0 + 0.5) * res))
    v = max(0.0, min(float(res), (z / 300.0 / 2.0 + 0.5) * res))
    ix = math.floor(u)
    iz = math.floor(v)
    fx = u - ix
    fz = v - iz

    def at(column, row):
        return heights[min(row, res) * side + min(column, res)]

    x0, x1 = at(ix, iz), at(ix + 1, iz)
    z0, z1 = at(ix, iz + 1), at(ix + 1, iz + 1)
    local = x0 + (x1 - x0) * fx + (z0 - x0) * fz + (x0 - x1 - z0 + z1) * fx * fz
    return local * TERRAIN_SCALE_Y + TERRAIN_TRANSLATION_Y


TOWER_XZ = (5.0, -80.0)


# ---------------------------------------------------------------------------
# Scene construction.
# ---------------------------------------------------------------------------


def build_scene():
    rng = random.Random(SEED)
    b = Builder()
    stats = {
        "houses": 0,
        "house_groups": 0,
        "tower_windows": 0,
        "presence_heads": 0,
        "presence_eyes": 0,
        "presence_halos": 0,
        "presence_halo_segments": 0,
        "lanterns": 0,
        "point_lights": 0,
        "rocks": 0,
        "trees": 0,
        "particles": 0,
        "scripts": 0,
        # Kit v2 (TASKS 3.1) counts; see section 5/13 comments.
        "foundations": 0,
        "framing_strips": 0,
        "door_steps": 0,
        "chimneys": 0,
        "fence_entities": 0,
        "well_parts": 0,
        "market_props": 0,
        "grass_tufts": 0,
    }
    street_samples = [street_point(i / 80.0) for i in range(81)]

    # -- 1. Main Camera (the player spawn: first-person controller). -------
    # GPU-pass hero framing v2 (verified in village-hero-5.png):
    # elevated (-6, 9, 66) looking at (6, 12, -55) at 42 deg vertical FOV
    # frames both Presence rings around the tower with textured houses
    # grounded in the foreground. The runtime derives the player feet XZ
    # directly from this eye position (vela-runtime main.rs), so spawn
    # XZ = (-6, 66) -- 63.4 m from the square anchor (4.813, 3.52), well
    # outside its 6 m radius; the ~7 m spawn settle is harmless (no fall
    # damage; the eye follows the grounded feet after load).
    camera_pos = (-6.0, 9.0, 66.0)
    camera_target = (6.0, 12.0, -55.0)
    _fwd = v_sub(camera_target, camera_pos)
    _flen = math.sqrt(sum(c * c for c in _fwd))
    _fwd = tuple(c / _flen for c in _fwd)
    # q_euler(yaw, pitch) forward is (-sin(yaw)cos(pitch), sin(pitch),
    # -cos(yaw)cos(pitch)), hence pitch = asin(fy), yaw = atan2(-fx, -fz).
    camera_rot = q_euler(
        yaw_deg=math.degrees(math.atan2(-_fwd[0], -_fwd[2])),
        pitch_deg=math.degrees(math.asin(_fwd[1])),
    )
    # Rock scatter (section 10) rejects candidates within 5 m of the
    # OLD entrance eye (0, 56). The anchor stays there (not camera_pos)
    # so the rejection sequence -- and every downstream RNG placement --
    # is byte-identical to the 298-entity baseline.
    rock_exclusion_xz = (0.0, 56.0)
    b.add("Main Camera", {
        "transform": transform(camera_pos, rotation=camera_rot),
        "camera": {
            "type": "camera",
            "properties": {
                "projection": "perspective",
                "verticalFovDegrees": 42.0,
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
        # GPU pass: +25% on the authored 0.7 (lantern pools read faint
        # against it; night hues unchanged).
        "light": light_comp([0.42, 0.55, 0.95], intensity=0.875),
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
        # The shaft cylinders get box colliders (half extents = radius,
        # height/2): the runtime capsule stops a radius outside the
        # circumscribed box, which reads fine against a round tower.
        b.add_solid(name, (TOWER_XZ[0], centre_y, TOWER_XZ[1]),
                    (radius * 2.0, height, radius * 2.0),
                    TOWER_STONE[index],
                    primitive="cylinder",
                    physics=(radius, height / 2.0, radius))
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
    # Kit v2 adds, per house and with NO new RNG draws (every size derives
    # from the width/depth/height already drawn above, so the shared RNG
    # stream -- and therefore lanterns, rocks, trees and every later
    # position -- is byte-identical to v1): a stone foundation skirt with
    # its own collider, 3 timber framing strips on the street face, and a
    # stone door step. Prism-roof houses additionally gain the chimney
    # the gable houses already had. Placements are kept for section 13.
    house_placements = []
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

        # TASKS 3.6: scale-free house group root at the house centre with
        # the house YAW (the lean stays on the children: their local
        # rotations are group_inverse x authored world rotation, and
        # local translations are group_inverse x authored world offset).
        # Created BEFORE every house part, so parent id < child id
        # (creation order, as the template checker / loader convention
        # requires) and ids stay dense. The authored world transforms
        # below are untouched -- house_solid only re-expresses them
        # locally, so composed worlds (and, via the world-composing
        # physics bridge, colliders) are identical to the flat scene.
        group_q = q_euler(yaw_deg=yaw)
        group_id = b.add_group(f"House {number:02d} Group",
                               translation=centre, rotation=group_q)
        stats["house_groups"] += 1

        def house_solid(name, world_translation, size_m, material,
                        rotation=(0.0, 0.0, 0.0, 1.0), **kwargs):
            local_t, local_r = local_from_world(
                centre, group_q, world_translation, rotation)
            return b.add_solid(name, local_t, size_m, material,
                               rotation=local_r, parent=group_id, **kwargs)

        house_placements.append({
            "number": number, "centre": centre, "house_q": house_q,
            "group_id": group_id, "group_q": group_q,
            "front": front, "width": width, "depth": depth, "height": height,
        })

        # Stone foundation skirt: proud 0.275 m all round, sized from the
        # SAMPLED terrain at the four footprint corners (GPU pass defect
        # 2: the old fixed skirt's top sat at wall-base+0.6 = -0.6 m
        # nominal, i.e. BELOW the sampled terrain at every house
        # (corners +0.09..+0.64 m), so it was buried invisible and the
        # houses read floaty). Now: bottom = min corner height - 1.2 m
        # (buried at the lowest corner even after the lean tilt moves
        # the bottom face by <~0.4 m), top = max corner height + 0.6 m
        # (a stone band standing proud of the ground all round, ~the
        # old 1.9 m height: 1.8 m + corner spread). No flat contact
        # disc under the house: corner heights spread 0.04-0.11 m
        # across a footprint, so a level disc at centre+0.03 would
        # still bury uphill and float downhill at its edges -- the
        # proud skirt band grounds the house instead. Its own collider
        # keeps the capsule off the proud skirt face (the wall collider
        # alone would let it clip 0.275 m into the stone).
        fw = (width + 0.55) / 2.0
        fd = (depth + 0.55) / 2.0
        corner_heights = []
        for corner_x in (-fw, fw):
            for corner_z in (-fd, fd):
                off = q_rotate(house_q, (corner_x, 0.0, corner_z))
                corner_heights.append(
                    terrain_world_height(centre[0] + off[0],
                                         centre[2] + off[2]))
        # World Y of a house-local Y offset is centre_y + Ryy * local_y
        # (Ryy = rotated unit-Y's y component; yaw does not change it),
        # so solve the local top/bottom that land on the targets.
        ryy = q_rotate(house_q, (0.0, 1.0, 0.0))[1]
        # NB: named foundation_* -- ``top_local_y`` above (height/2) is
        # reused by the roof code below and must not be clobbered here.
        foundation_top_local_y = (max(corner_heights) + 0.6 - centre[1]) / ryy
        foundation_bottom_local_y = (min(corner_heights) - 1.2 - centre[1]) / ryy
        foundation_h = foundation_top_local_y - foundation_bottom_local_y
        house_solid(f"House {number:02d} Foundation",
                    at((0.0, (foundation_top_local_y
                              + foundation_bottom_local_y) / 2.0, 0.0)),
                    (width + 0.55, foundation_h, depth + 0.55),
                    ROCK_STONE, rotation=house_q,
                    physics=((width + 0.55) / 2.0, foundation_h / 2.0,
                             (depth + 0.55) / 2.0))
        stats["foundations"] += 1

        house_solid(f"House {number:02d}", centre, (width, height, depth),
                    wall_mat, rotation=house_q,
                    physics=(width / 2.0, height / 2.0, depth / 2.0))
        stats["houses"] += 1

        if index % 2 == 0:
            # Gable: two slanted slab cubes meeting at a ridge beam.
            eave_half = depth / 2.0 + 0.55
            slope_len = math.hypot(eave_half, roof_h) + 0.15
            slope_deg = math.degrees(math.atan2(roof_h, eave_half))
            slab_y = top_local_y + roof_h / 2.0 - 0.05
            for label, sign in (("Front", 1.0), ("Back", -1.0)):
                local_rot = q_euler(pitch_deg=sign * slope_deg)
                house_solid(
                    f"House {number:02d} Roof {label}",
                    at((0.0, slab_y, sign * eave_half / 2.0)),
                    (width + 0.9, 0.18, slope_len), roof_mat,
                    rotation=q_mul(house_q, local_rot),
                )
            house_solid(f"House {number:02d} Roof Ridge",
                        at((0.0, top_local_y + roof_h + 0.02, 0.0)),
                        (width + 0.95, 0.22, 0.32), roof_mat, rotation=house_q)
        else:
            # Prism: one cube turned 45 degrees about the ridge axis; its
            # lower half is buried in the house top, the peak stands proud.
            diag = depth + 0.9
            side_len = diag / math.sqrt(2.0)
            house_solid(
                f"House {number:02d} Roof Prism",
                at((0.0, top_local_y + 0.1, 0.0)),
                (width + 0.8, side_len, side_len), roof_mat,
                rotation=q_mul(house_q, q_euler(pitch_deg=45.0 + rng.uniform(-3.0, 3.0))),
            )
            # Kit v2: prism houses gain a chimney too. The turned cube's
            # cross-section is a diamond (half-diagonal diag/2 in Y and Z),
            # so at this z the slope surface sits diag/2-|z| above the
            # prism centre; embed the box 0.25 m into it and let ~0.6 m
            # stand proud (the +-3 deg pitch jitter above is absorbed by
            # the embed depth).
            chimney_z = -depth * 0.16
            prism_surface_y = (top_local_y + 0.1) + (diag / 2.0 - abs(chimney_z))
            house_solid(
                f"House {number:02d} Chimney",
                at((width * 0.27, prism_surface_y - 0.25, chimney_z)),
                (0.55, 1.7, 0.55), TOWER_STONE[0], rotation=house_q,
            )
            stats["chimneys"] += 1

        if index % 2 == 0:
            house_solid(
                f"House {number:02d} Chimney",
                at((width * 0.27, top_local_y + roof_h * 0.62, -depth * 0.16)),
                (0.55, 1.6, 0.55), TOWER_STONE[0], rotation=house_q,
            )
            stats["chimneys"] += 1

        # Framed amber windows on the street-facing (+Z local) wall.
        count = window_counts[index]
        fractions = {1: [0.0], 2: [-0.26, 0.26], 3: [-0.30, 0.0, 0.30]}[count]
        window_positions = []
        for w_index, frac in enumerate(fractions):
            local = (width * frac, height * 0.15, depth / 2.0 + 0.01)
            house_solid(f"House {number:02d} Window Frame {w_index + 1}",
                        at(local), (0.82, 1.08, 0.10), FRAME_DARK,
                        rotation=house_q, cast_shadow=False)
            win_local = (width * frac, height * 0.15, depth / 2.0 + 0.05)
            win_mat = AMBER_WINDOW if (index + w_index) % 3 else AMBER_WINDOW_DIM
            win_pos = at(win_local)
            window_positions.append(win_pos)
            house_solid(f"House {number:02d} Window {w_index + 1}",
                        win_pos, (0.62, 0.9, 0.14), win_mat,
                        rotation=house_q, cast_shadow=False)

        # Kit v2 timber framing on the street face: two corner posts and
        # the top plate, thin FRAME_DARK boxes proud 0.10 m of the wall
        # (embedded 0.02 m, so no z-fighting). Corner inner edges clear
        # the outermost window frames (frac 0.30 + 0.41 m half-width).
        # No colliders: the wall/foundation colliders already stop the
        # capsule 0.10 m before these strips.
        for label, corner_sign in (("Left", -1.0), ("Right", 1.0)):
            house_solid(f"House {number:02d} Timber Corner {label}",
                        at((corner_sign * (width / 2.0 - 0.18), 0.0,
                            depth / 2.0 + 0.04)),
                        (0.22, height * 0.9, 0.12), FRAME_DARK,
                        rotation=house_q)
            stats["framing_strips"] += 1
        house_solid(f"House {number:02d} Timber Top Plate",
                    at((0.0, height / 2.0 - 0.32, depth / 2.0 + 0.04)),
                    (width * 0.96, 0.24, 0.12), FRAME_DARK,
                    rotation=house_q)
        stats["framing_strips"] += 1

        # Kit v2 stone door step at the street face, centred under the
        # middle window bay: top at ~+0.05 m nominal (centre local
        # -height/2+0.9 against the body centre's height/2-1.2), sunk
        # 0.65 m so terrain peaks bury it rather than float it. The
        # houses carry no door slab in v1/v2 -- step only, as tasked.
        house_solid(f"House {number:02d} Door Step",
                    at((0.0, -height / 2.0 + 0.9, depth / 2.0 + 0.45)),
                    (1.3, 0.7, 0.95), ROCK_STONE, rotation=house_q)
        stats["door_steps"] += 1

        # Three key window clusters (near entrance, mid-street, far) carry a
        # real point light just street-side of the windows, so the spill
        # reads on the wall and street. Every other window stays emissive.
        # TASKS 3.6: parented like every House-named part; its authored
        # world position (identity rotation) is re-expressed locally.
        if index in (0, 4, 8):
            glow_cx = sum(p[0] for p in window_positions) / len(window_positions)
            glow_cy = sum(p[1] for p in window_positions) / len(window_positions)
            glow_cz = sum(p[2] for p in window_positions) / len(window_positions)
            light_t, light_r = local_from_world(
                centre, group_q,
                (glow_cx + front[0] * 0.8, glow_cy, glow_cz + front[1] * 0.8),
                (0.0, 0.0, 0.0, 1.0))
            b.add(f"House {number:02d} Window Light", {
                "transform": transform(light_t, rotation=light_r),
                "light": light_comp(
                    [1.0, 0.58, 0.22], intensity=11.0, light_type="point",
                    range_m=10.0, cast_shadow=False),
            }, parent=group_id)
            stats["point_lights"] += 1

    # -- 6. Lanterns along the street. --------------------------------------
    # Lanterns 3, 4 and 5 (curve t 0.48 / 0.66 / 0.82) are the playable trio:
    # they start dark (point intensity 0, dim orb material) and the
    # objective script lights them in order along the walk south. The
    # other three lanterns keep burning from the start.
    PLAYABLE_LANTERNS = (2, 3, 4)  # zero-based indices into lantern_t
    lantern_records = []  # (orb entity id, light entity id) per lantern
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
                    primitive="cylinder",
                    physics=(0.09, post_h / 2.0, 0.09))
        orb_centre = v_add(base, q_rotate(post_q, (0.0, post_h + 0.12, 0.0)))
        playable = index in PLAYABLE_LANTERNS
        orb_id = b.add_solid(
            f"Lantern {index + 1} Orb", orb_centre, (0.5, 0.5, 0.5),
            AMBER_LANTERN_DIM if playable else AMBER_LANTERN,
            primitive="sphere", cast_shadow=False)
        # The orb's real light: a warm point with no shadow (v1), so the
        # street and the near walls take a pool of light under each lantern.
        # GPU pass: intensity 14 -> 20 (pools read as faint pinpricks at
        # the authored exposure); with the renderer's 1/(1+d^2) falloff
        # 20 is ~2.6 radiance at the ground 2.6 m below, against the
        # moon's ~0.4-0.9. Playable lanterns start at 0; the objective
        # script raises them (to the same 20, see OBJECTIVE_LUA_TEMPLATE).
        light_id = b.add(f"Lantern {index + 1} Light", {
            "transform": transform(orb_centre),
            "light": light_comp(
                [1.0, 0.62, 0.24], intensity=0.0 if playable else 20.0,
                light_type="point", range_m=12.0, cast_shadow=False),
        })
        lantern_records.append((orb_id, light_id))
        stats["point_lights"] += 1
        b.add_solid(f"Lantern {index + 1} Cap",
                    (orb_centre[0], orb_centre[1] + 0.34, orb_centre[2]),
                    (0.68, 0.12, 0.68), POST_TIMBER,
                    rotation=q_euler(yaw_deg=rng.uniform(0.0, 360.0)))
        stats["lanterns"] += 1

    # -- 7. The Presence: two enormous looming head silhouettes. ------------
    # GPU pass defect 1 (worst): the old eyes were asymmetric-height
    # spheres sunk 0.94x into the surface (only a small cap chord showed
    # -- offset pink dots) and the halo was a solid cylinder disc tilted
    # to slice through the sphere like a cap. Redesign, all derived from
    # the head centre/radii (no RNG draws, so downstream placements and
    # the objective eye records keep their derivation):
    #   * Eyes: two spheres at symmetric offsets (+-0.36*rx, +0.12*ry)
    #     -- SAME height and mirror X about the head centreline -- with
    #     centres just proud (+0.10*eye_r) of the front (+Z, village-
    #     facing) ellipsoid surface, so the full eye disc reads. Eye
    #     radius 0.15*rx: diameters 13.8 m (West, ~256 m from the hero
    #     camera, ~3.1 deg) and 10.2 m (East, ~229 m, ~2.5 deg) -- legible
    #     eyes at 150-250 m without becoming discs on the face.
    #   * Halo: a RING, not a disc. No torus primitive exists (kinds are
    #     cube/sphere/plane/cylinder/terrain), so the ring is 16 tangent
    #     boxes (like the tower's 8-cube battlement ring, doubled for
    #     roundness) on a circle of radius 1.14*max(rx, ry) centred on
    #     the eye line, in a plane yawed to face the entrance camera and
    #     set rz*0.20 behind the head centre. Radius > max(rx, ry) puts
    #     every ring point outside the head ellipse in projection, so
    #     nothing slices the sphere; tube width 0.06*R (3.6 m / 2.6 m).
    #     Segment length is the chord * 1.18 so neighbours overlap with
    #     no gaps. VIOLET_HALO emissive is kept: per-pixel HDR luminance
    #     (~1.09, 1.37x the 0.8 bloom threshold) is unchanged, and the
    #     ring's far smaller area than the old solid disc bounds the
    #     bloom -- no retune needed. Eye emissives likewise kept.
    eye_records = []  # entity ids of the four eyes, for the objective script
    heads = [
        # name, centre, radii (x, y, z), material
        ("Presence Head West", (-52.0, 38.0, -205.0), (46.0, 52.0, 42.0), PRESENCE_A),
        ("Presence Head East", (66.0, 30.0, -178.0), (34.0, 38.0, 32.0), PRESENCE_B),
    ]
    halo_segments = 16
    for name, centre, radii, mat in heads:
        rx, ry, rz = radii
        b.add_solid(name, centre, (rx * 2.0, ry * 2.0, rz * 2.0), mat,
                    primitive="sphere", cast_shadow=False)
        stats["presence_heads"] += 1
        eye_dx = rx * 0.36
        eye_dy = ry * 0.12
        under = max(1.0 - (eye_dx / rx) ** 2 - (eye_dy / ry) ** 2, 0.05)
        surface_dz = rz * math.sqrt(under)
        eye_r = rx * 0.15
        for side_sign in (-1.0, 1.0):
            eye_pos = (centre[0] + side_sign * eye_dx,
                       centre[1] + eye_dy,
                       centre[2] + surface_dz + eye_r * 0.10)
            eye_id = b.add_solid(f"{name} Eye {'West' if side_sign < 0 else 'East'}",
                                 eye_pos, (eye_r * 2.0, eye_r * 2.0, eye_r * 2.0),
                                 VIOLET_EYE_DIM, primitive="sphere", cast_shadow=False)
            eye_records.append(eye_id)
            stats["presence_eyes"] += 1
        halo_radius = max(rx, ry) * 1.14
        halo_centre = (centre[0], centre[1] + eye_dy, centre[2] - rz * 0.20)
        halo_yaw_q = q_euler(yaw_deg=math.degrees(math.atan2(
            camera_pos[0] - centre[0], camera_pos[2] - centre[2])))
        tube = halo_radius * 0.06
        segment_len = 2.0 * halo_radius * math.sin(
            math.pi / halo_segments) * 1.18
        for segment in range(halo_segments):
            theta = 2.0 * math.pi * segment / halo_segments
            offset = q_rotate(halo_yaw_q, (halo_radius * math.cos(theta),
                                           halo_radius * math.sin(theta), 0.0))
            segment_rot = q_mul(
                halo_yaw_q,
                q_axis((0.0, 0.0, 1.0), math.degrees(theta) + 90.0))
            b.add_solid(f"{name} Halo Segment {segment + 1:02d}",
                        v_add(halo_centre, offset),
                        (segment_len, tube, tube),
                        VIOLET_HALO, rotation=segment_rot,
                        primitive="cube", cast_shadow=False)
            stats["presence_halo_segments"] += 1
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
            physics=(0.5, 1.9, 0.275),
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
        if math.hypot(rx - rock_exclusion_xz[0], rz - rock_exclusion_xz[1]) < 5.0:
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

    # -- 12. The playable objective director. ---------------------------------
    # One extra entity (the only count delta of the slice): it carries the
    # objective script and the looping wind AudioSource. The village square
    # is the street centreline at curve t=0.48, beside lantern 3.
    square_point, _t, _n = street_frame(0.48)
    square_xz = (square_point[0], square_point[1])
    door_xz = (TOWER_XZ[0], TOWER_XZ[1] + 5.05)
    playable_records = [lantern_records[i] for i in PLAYABLE_LANTERNS]
    stats["objective_lua"] = build_objective_lua(
        playable_records, eye_records, square_xz, door_xz)
    stats["square_xz"] = [round(v, 6) for v in square_xz]
    b.add("Objective Director", {
        "transform": transform((square_xz[0], NOMINAL_GROUND_Y + 2.0, square_xz[1])),
        "script": script_comp("scripts/objective.lua"),
        "audioSource": audio_source_comp(
            "assets/audio/wind_loop.wav", volume=0.35, spatial=False, looping=True),
    })
    stats["scripts"] += 1

    # -- 13. Kit v2 village dressing (TASKS 3.1). -----------------------------
    # Everything here is appended AFTER the last v1 RNG consumer (trees,
    # section 11), so fences/well/props may draw from the shared stream
    # freely: no v1 position, lantern anchor or objective coordinate can
    # shift. House-local dressing reuses the placements recorded in
    # section 5; world Y is set from NOMINAL_GROUND_Y with a sink, the
    # same grounding rule as the v1 rocks/trees. TASKS 3.6 grouping
    # scope in this section: ONLY the House-named market props are
    # parented (under their house group); fences, the well, the
    # house-side scatter rocks and the grass tufts stay flat dressing.
    def house_at(placement, local):
        return v_add(placement["centre"],
                     q_rotate(placement["house_q"], local))

    # Fences: post-and-rail along three inter-house street stretches
    # (3 posts + 2 rails each, offset 3.6 m from the centreline -- just
    # behind the lantern line, clear of the house fronts at 2.9 m).
    # Segments sit at house-gap midpoints and span only 4.8 m, so they
    # end ~0.7 m short of the nearest house edges. Rails carry the
    # colliders; posts are inside the rail line.
    fence_specs = [(0.11, 1), (0.31, -1), (0.595, 1)]
    for seg_index, (fence_t, fence_side) in enumerate(fence_specs, start=1):
        fpoint, ftangent, fnormal = street_frame(fence_t)
        fence_yaw = math.degrees(math.atan2(ftangent[0], ftangent[1]))
        base_x = fpoint[0] + fnormal[0] * fence_side * 3.6
        base_z = fpoint[1] + fnormal[1] * fence_side * 3.6
        for post_index, along in enumerate((-2.4, 0.0, 2.4)):
            b.add_solid(
                f"Fence {seg_index} Post {post_index + 1}",
                (base_x + ftangent[0] * along, NOMINAL_GROUND_Y - 0.02,
                 base_z + ftangent[1] * along),
                (0.16, 1.05, 0.16), POST_TIMBER,
                rotation=q_euler(yaw_deg=fence_yaw + rng.uniform(-3.0, 3.0)))
            stats["fence_entities"] += 1
        for bay_index, along in enumerate((-1.2, 1.2)):
            b.add_solid(
                f"Fence {seg_index} Rail {bay_index + 1}",
                (base_x + ftangent[0] * along, NOMINAL_GROUND_Y + 0.34,
                 base_z + ftangent[1] * along),
                (0.09, 0.13, 2.55), FRAME_DARK,
                rotation=q_euler(yaw_deg=fence_yaw),
                physics=(0.045, 0.065, 1.275))
            stats["fence_entities"] += 1

    # The well at the square (street centreline, t=0.48 -- the objective
    # anchor itself; its 0.85 m base collider leaves the 6 m trigger
    # radius and the lantern-3 stand-off untouched). Primitive cylinders
    # are capped solids, so the dark water disc sits ON the base cap,
    # ringed by the stone top face -- no rim slab needed.
    well_centre = (square_xz[0], NOMINAL_GROUND_Y, square_xz[1])
    _wp, well_tangent, _wn = street_frame(0.48)
    well_q = q_euler(yaw_deg=math.degrees(
        math.atan2(well_tangent[0], well_tangent[1])))

    def well_at(local):
        return v_add(well_centre, q_rotate(well_q, local))

    b.add_solid("Village Well Base", well_at((0.0, 0.05, 0.0)),
                (1.7, 0.95, 1.7), ROCK_STONE, rotation=well_q,
                primitive="cylinder", physics=(0.85, 0.475, 0.85))
    stats["well_parts"] += 1
    b.add_solid("Village Well Water", well_at((0.0, 0.55, 0.0)),
                (1.35, 0.06, 1.35), PRESENCE_B, rotation=well_q,
                primitive="cylinder", cast_shadow=False)
    stats["well_parts"] += 1
    for label, post_sign in (("Left", -1.0), ("Right", 1.0)):
        b.add_solid(f"Village Well Post {label}",
                    well_at((post_sign * 0.95, 0.8, 0.0)),
                    (0.15, 1.8, 0.15), FRAME_DARK, rotation=well_q)
        stats["well_parts"] += 1
    b.add_solid("Village Well Crossbar", well_at((0.0, 1.62, 0.0)),
                (2.05, 0.13, 0.13), POST_TIMBER, rotation=well_q)
    stats["well_parts"] += 1
    b.add_solid("Village Well Rope", well_at((0.0, 1.42, 0.0)),
                (0.04, 0.5, 0.04), FRAME_DARK, rotation=well_q,
                primitive="cylinder", cast_shadow=False)
    stats["well_parts"] += 1
    b.add_solid("Village Well Bucket", well_at((0.0, 1.05, 0.0)),
                (0.36, 0.42, 0.36), POST_TIMBER, rotation=well_q,
                primitive="cylinder")
    stats["well_parts"] += 1
    for label, roof_sign in (("Front", 1.0), ("Back", -1.0)):
        b.add_solid(f"Village Well Roof {label}",
                    well_at((0.0, 1.95, roof_sign * 0.42)),
                    (2.3, 0.1, 1.15), ROOF_DARK,
                    rotation=q_mul(well_q,
                                   q_euler(pitch_deg=roof_sign * 38.0)))
        stats["well_parts"] += 1

    # Market props by houses 02/05/08 (front-left corner, clear of the
    # door step at centre and the corner framing at the wall face).
    # TASKS 3.6: parented under their house group like every House-named
    # part. Their world Y is authored from NOMINAL_GROUND_Y (not from
    # the house-local frame), so the world->local conversion here is
    # the general group_inverse x world rather than the authored local.
    for house_index in (1, 4, 7):
        placement = house_placements[house_index]
        number = placement["number"]
        pwidth, pdepth = placement["width"], placement["depth"]
        p_q = placement["house_q"]
        crate_specs = [
            ("Crate 1", (-pwidth / 2.0 + 0.75, pdepth / 2.0 + 0.95), 0.7),
            ("Crate 2", (-pwidth / 2.0 + 1.6, pdepth / 2.0 + 0.8), 0.62),
        ]
        for label, (crate_x, crate_z), crate_size in crate_specs:
            pos = house_at(placement, (crate_x, 0.0, crate_z))
            world_rot = q_mul(p_q, q_euler(
                yaw_deg=rng.uniform(-18.0, 18.0)))
            local_t, local_r = local_from_world(
                placement["centre"], placement["group_q"],
                (pos[0], NOMINAL_GROUND_Y + crate_size / 2.0 - 0.08, pos[2]),
                world_rot)
            b.add_solid(
                f"House {number:02d} Market {label}",
                local_t,
                (crate_size, crate_size, crate_size), POST_TIMBER,
                rotation=local_r, parent=placement["group_id"])
            stats["market_props"] += 1
        barrel_pos = house_at(placement,
                              (-pwidth / 2.0 + 0.15, 0.0, pdepth / 2.0 + 0.85))
        local_t, local_r = local_from_world(
            placement["centre"], placement["group_q"],
            (barrel_pos[0], NOMINAL_GROUND_Y + 0.33, barrel_pos[2]), p_q)
        b.add_solid(f"House {number:02d} Market Barrel",
                    local_t,
                    (0.68, 0.9, 0.68), FRAME_DARK, rotation=local_r,
                    primitive="cylinder", parent=placement["group_id"])
        stats["market_props"] += 1

    # Extra scatter rocks behind houses (side garden side, well clear of
    # the walkable street), continuing the v1 Rock NN numbering.
    for house_index in (0, 2, 5, 6, 8, 9):
        placement = house_placements[house_index]
        rock_side = 1.0 if house_index % 2 == 0 else -1.0
        pos = house_at(placement, (rock_side * (placement["width"] / 2.0 + 1.1),
                                   0.0,
                                   -placement["depth"] * 0.15
                                   + rng.uniform(-0.5, 0.5)))
        diameter_x = rng.uniform(0.6, 1.3)
        diameter_y = diameter_x * rng.uniform(0.5, 0.75)
        diameter_z = diameter_x * rng.uniform(0.7, 1.1)
        stats["rocks"] += 1
        b.add_solid(
            f"Rock {stats['rocks']:02d}",
            (pos[0], NOMINAL_GROUND_Y + diameter_y / 2.0 - diameter_y * 0.35,
             pos[2]),
            (diameter_x, diameter_y, diameter_z),
            ROCK_STONE if stats["rocks"] % 2 else ROCK_DARK,
            rotation=q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                             pitch_deg=rng.uniform(-12.0, 12.0),
                             roll_deg=rng.uniform(-12.0, 12.0)),
            primitive="sphere",
        )

    # Grass tufts: squashed spheres half-buried at front house corners,
    # the only sway-flagged material in the scene (no canopy spheres
    # exist in v1; these are the v2 canopy-like spheres the flag is for).
    tuft_specs = [(0, -1), (2, 1), (3, -1), (5, 1),
                  (6, -1), (8, 1), (9, -1), (4, 1)]
    for tuft_index, (house_index, tuft_side) in enumerate(tuft_specs, start=1):
        placement = house_placements[house_index]
        pos = house_at(placement,
                       (tuft_side * (placement["width"] / 2.0 + 0.65),
                        0.0,
                        placement["depth"] / 2.0 - 0.4
                        + rng.uniform(-0.3, 0.3)))
        b.add_solid(f"Grass Tuft {tuft_index:02d}",
                    (pos[0], NOMINAL_GROUND_Y + 0.10, pos[2]),
                    (0.6, 0.42, 0.6), GRASS_TUFT,
                    rotation=q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                    primitive="sphere", cast_shadow=False)
        stats["grass_tufts"] += 1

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
            # GPU pass: +20% relative on the authored 0.35 (hues/exposure
            # unchanged; lifts the near-black ground the houses sat in).
            "ambientIntensity": 0.42,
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


def _kb_axis(key, direction):
    return {"axis": {"type": "keyboard", "key": key, "direction": direction}}


def _gp_axis(axis, target):
    return {"axis": {"type": "gamepad", "axis": axis, "target": target,
                     "invert": False, "scale": 1.0}}


def _kb_button(key):
    return {"button": {"keyboard": key}}


def _gp_button(button):
    return {"button": {"gamepad": button}}


def default_input_map():
    """The engine's `InputMap::default()` (crates/vela-input), serialized.

    The manifest previously shipped an empty action list, which left the
    runtime player with no move/look/jump reads at all. Field and enum
    spellings mirror the serde shapes in vela-input exactly (camelCase);
    the runtime test `the_village_manifest_carries_the_playable_input_actions`
    opens this project and pins the move/interact actions.
    """
    return {
        "version": 1,
        "actions": [
            {
                "name": "move",
                "kind": "axis2D",
                "bindings": [
                    _kb_axis("KeyW", "positiveY"),
                    _kb_axis("KeyS", "negativeY"),
                    _kb_axis("KeyD", "positiveX"),
                    _kb_axis("KeyA", "negativeX"),
                    _gp_axis("leftX", "x"),
                    _gp_axis("leftY", "y"),
                ],
                "deadzone": 0.2,
                "sensitivity": 1.0,
            },
            {
                "name": "look",
                "kind": "axis2D",
                "bindings": [
                    _kb_axis("ArrowLeft", "negativeX"),
                    _kb_axis("ArrowRight", "positiveX"),
                    _kb_axis("ArrowUp", "positiveY"),
                    _kb_axis("ArrowDown", "negativeY"),
                    _gp_axis("rightX", "x"),
                    _gp_axis("rightY", "y"),
                ],
                "deadzone": 0.15,
                "sensitivity": 1.0,
            },
            {
                "name": "mouse_look",
                "kind": "delta2D",
                "bindings": [
                    {"delta": {"type": "mouse", "axis": "horizontal",
                               "target": "x", "invert": False, "scale": 0.002}},
                    {"delta": {"type": "mouse", "axis": "vertical",
                               "target": "y", "invert": True, "scale": 0.002}},
                ],
                "deadzone": 0.0,
                "sensitivity": 1.0,
            },
            {
                "name": "jump",
                "kind": "button",
                "bindings": [_kb_button("Space"), _gp_button("south")],
                "deadzone": 0.0,
                "sensitivity": 1.0,
            },
            {
                "name": "sprint",
                "kind": "button",
                "bindings": [_kb_button("ShiftLeft"), _gp_button("east")],
                "deadzone": 0.0,
                "sensitivity": 1.0,
            },
            {
                "name": "interact",
                "kind": "button",
                "bindings": [_kb_button("KeyE"), _gp_button("west")],
                "deadzone": 0.0,
                "sensitivity": 1.0,
            },
            {
                "name": "cancel",
                "kind": "button",
                "bindings": [_kb_button("Escape"), _gp_button("start")],
                "deadzone": 0.0,
                "sensitivity": 1.0,
            },
        ],
    }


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
        "inputMap": default_input_map(),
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


OBJECTIVE_LUA_TEMPLATE = """-- objective.lua -- attached to the "Objective Director" entity.
--
-- The playable slice, generated by tools/make_dark_fantasy.py with the
-- entity ids and anchor points of this layout baked in. The chain:
--   a) walk to the village square (street centreline, curve t=0.48),
--   b) light the three dark lanterns: stand close, press E (the
--      `interact` action; the runtime feeds button actions to scripts
--      edge-triggered, so vela.key_pressed("interact") is the press),
--   c) the Presence eyes brighten,
--   d) return to the tower door for the ending line.
-- Objective/hint text goes to the runtime HUD overlay. The wind loop is
-- an AudioSource on this entity (the mixer loops synced voices); the
-- bell is a one-shot vela.play_sound at each lighting and at the ending.
-- Distances are on the XZ plane: the player position is the character's
-- feet, lantern orbs sit ~2.6 m up their posts.

local SQUARE_X = __SQUARE_X__
local SQUARE_Z = __SQUARE_Z__
local SQUARE_RADIUS = 6.0
local DOOR_X = __DOOR_X__
local DOOR_Z = __DOOR_Z__
local DOOR_RADIUS = 4.0
local LANTERN_RADIUS = 3.0
local LANTERN_LIGHT_INTENSITY = 20.0
local LANTERN_EMISSIVE = { 6.0, 3.4, 1.0 }
local EYE_EMISSIVE = { 4.8, 1.95, 10.2 }
local BELL_CLIP = "assets/audio/bell_chime.wav"

-- { orb = <entity>, light = <entity> } per playable lantern, southbound.
local LANTERNS = {
__LANTERN_TABLE__
}

local EYES = { __EYE_IDS__ }

local stage = "square"
local lit_count = 0
local lit_flags = { false, false, false }
local last_objective = nil
local last_hint = nil

local function set_hud(objective, hint)
    if objective ~= last_objective then
        last_objective = objective
        vela.set_objective_text(objective)
    end
    if hint ~= last_hint then
        last_hint = hint
        vela.set_hint_text(hint)
    end
end

local function dist_xz(px, pz, tx, tz)
    local dx = px - tx
    local dz = pz - tz
    return math.sqrt(dx * dx + dz * dz)
end

local function light_lantern(index)
    local lantern = LANTERNS[index]
    lit_flags[index] = true
    lit_count = lit_count + 1
    vela.set_light_intensity(lantern.light, LANTERN_LIGHT_INTENSITY)
    vela.set_emissive(lantern.orb, LANTERN_EMISSIVE[1], LANTERN_EMISSIVE[2], LANTERN_EMISSIVE[3])
    vela.play_sound(BELL_CLIP, 0.8, false)
    vela.log("Lantern lit (" .. tostring(lit_count) .. "/3).")
end

function on_start()
    set_hud("Walk to the village square", "")
    vela.log("The village is dark. Walk to the square.")
end

function on_update(entity, delta)
    local player = vela.player_position() or vela.camera_position()
    if player == nil then
        return
    end

    if stage == "square" then
        set_hud("Walk to the village square", "")
        if dist_xz(player.x, player.z, SQUARE_X, SQUARE_Z) < SQUARE_RADIUS then
            stage = "lanterns"
            vela.log("The square. Three lanterns are dark.")
        end
    elseif stage == "lanterns" then
        local near_index = nil
        for index, lantern in ipairs(LANTERNS) do
            if not lit_flags[index] then
                local orb = vela.entity_position(lantern.orb)
                if orb ~= nil and dist_xz(player.x, player.z, orb.x, orb.z) < LANTERN_RADIUS then
                    near_index = index
                    break
                end
            end
        end
        if near_index ~= nil and vela.key_pressed("interact") then
            light_lantern(near_index)
            near_index = nil
        end
        if lit_count >= 3 then
            -- The Presence answers the third light.
            for _, eye in ipairs(EYES) do
                vela.set_emissive(eye, EYE_EMISSIVE[1], EYE_EMISSIVE[2], EYE_EMISSIVE[3])
            end
            stage = "return"
            vela.log("The Presence opens its eyes. Return to the tower door.")
        else
            local hint = ""
            if near_index ~= nil then
                hint = "Press E to light the lantern"
            end
            set_hud(
                string.format("Light the lanterns %d/3 — stand close and press E", lit_count),
                hint)
        end
    elseif stage == "return" then
        set_hud("Return to the tower door", "")
        if dist_xz(player.x, player.z, DOOR_X, DOOR_Z) < DOOR_RADIUS then
            stage = "done"
            set_hud("The village wakes. (Demo complete)", "")
            vela.play_sound(BELL_CLIP, 0.9, false)
            vela.log("The village wakes. (Demo complete)")
        end
    end
end
"""


def build_objective_lua(playable_records, eye_records, square_xz, door_xz):
    """Fills OBJECTIVE_LUA_TEMPLATE with this layout's ids and anchors."""
    lantern_rows = ",\n".join(
        "    { orb = %d, light = %d }" % (orb_id, light_id)
        for orb_id, light_id in playable_records
    )
    text = OBJECTIVE_LUA_TEMPLATE
    text = text.replace("__SQUARE_X__", repr(round(square_xz[0], 6)))
    text = text.replace("__SQUARE_Z__", repr(round(square_xz[1], 6)))
    text = text.replace("__DOOR_X__", repr(round(door_xz[0], 6)))
    text = text.replace("__DOOR_Z__", repr(round(door_xz[1], 6)))
    text = text.replace("__LANTERN_TABLE__", lantern_rows)
    text = text.replace("__EYE_IDS__", ", ".join(str(i) for i in eye_records))
    assert "__LANTERN_TABLE__" not in text and "__SQUARE_X__" not in text
    return text


def _wav_bytes_mono(samples, sample_rate):
    """16-bit PCM mono WAV bytes (header + data), little-endian."""
    import struct

    frames = b"".join(struct.pack("<h", max(-32767, min(32767, int(round(s))))) for s in samples)
    header = (
        b"RIFF" + struct.pack("<I", 36 + len(frames)) + b"WAVE"
        + b"fmt " + struct.pack("<IHHIIHH", 16, 1, 1, sample_rate, sample_rate * 2, 2, 16)
        + b"data" + struct.pack("<I", len(frames))
    )
    return header + frames


def wind_wav_bytes(sample_rate=22050, seconds=40):
    """Looping wind: seeded brown-ish noise through a one-pole lowpass,
    gust-modulated by slow sines, with the tail crossfaded into the head
    so the loop point does not click. Original generated audio — no
    sampled material. Deterministic for a fixed seed."""
    rng = random.Random(20261216)
    count = sample_rate * seconds
    fade = sample_rate * 2  # 2 s loop crossfade
    pink = 0.0
    samples = []
    for i in range(count):
        white = rng.uniform(-1.0, 1.0)
        pink += 0.02 * (white - pink)  # one-pole lowpass ~ keeps the rumble
        gust = 0.55 + 0.30 * math.sin(2.0 * math.pi * 0.07 * i / sample_rate) \
            + 0.15 * math.sin(2.0 * math.pi * 0.13 * i / sample_rate + 1.7)
        samples.append(pink * gust * 3.2)
    # Crossfade the last `fade` frames into the first ones.
    for i in range(fade):
        blend = i / fade
        samples[i] = samples[i] * blend + samples[count - fade + i] * (1.0 - blend)
    samples = samples[: count - fade]
    peak = max(1e-6, max(abs(s) for s in samples))
    scale = 0.55 / peak
    return _wav_bytes_mono([s * scale * 32767.0 for s in samples], sample_rate)


def bell_wav_bytes(sample_rate=22050, seconds=2.5):
    """Soft bell chime: decaying sine partials over a struck fundamental,
    with a short filtered noise strike. Original generated audio.
    Deterministic (no RNG): pure sums of sines."""
    count = int(sample_rate * seconds)
    fundamental = 659.25  # E5
    partials = [  # (ratio, amplitude, decay seconds)
        (1.0, 1.0, 1.6),
        (2.76, 0.55, 0.9),
        (5.40, 0.28, 0.45),
        (8.93, 0.12, 0.22),
    ]
    rng = random.Random(99)
    strike_state = 0.0
    samples = []
    for i in range(count):
        t = i / sample_rate
        value = 0.0
        for ratio, amplitude, decay in partials:
            value += amplitude * math.sin(2.0 * math.pi * fundamental * ratio * t) \
                * math.exp(-t / decay)
        if i < sample_rate // 20:  # 50 ms strike noise, lowpassed
            strike_state += 0.3 * (rng.uniform(-1.0, 1.0) - strike_state)
            value += strike_state * 0.25 * (1.0 - i / (sample_rate // 20))
        samples.append(value)
    peak = max(1e-6, max(abs(s) for s in samples))
    scale = 0.6 / peak
    return _wav_bytes_mono([s * scale * 32767.0 for s in samples], sample_rate)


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
        for comp_key, comp in entity["components"].items():
            assert comp["type"] == comp_key, (entity["name"], comp_key)
            if comp["type"] == "transform":
                rot = comp["properties"]["rotation"]
                norm = math.sqrt(sum(c * c for c in rot))
                assert abs(norm - 1.0) < 1e-4, (entity["name"], norm)
                assert all(s > 0 for s in comp["properties"]["scale"])

    # TASKS 3.6 hierarchy -- HOUSES ONLY (see module docstring). A parent
    # must exist and precede its child: ids are dense creation order, the
    # template checker enforces parent < child, and the Rust loader's
    # set_parent rejects missing/cyclic parents. Parent < child already
    # forbids cycles, but ancestor walks are checked explicitly anyway.
    # Every parent must be scale-free ([1, 1, 1]): a scaled parent would
    # multiply its children's world sizes under world composition.
    parent_of = {e["id"]: e["parent"] for e in entities.values()}
    for eid, parent in parent_of.items():
        if parent is not None:
            assert parent in parent_of, (entities[str(eid)]["name"], parent)
            assert parent < eid, (entities[str(eid)]["name"], parent, eid)
        seen, cur = set(), eid
        while parent_of[cur] is not None:
            cur = parent_of[cur]
            assert cur not in seen, (entities[str(eid)]["name"], "parent cycle")
            seen.add(cur)
    for pid in {p for p in parent_of.values() if p is not None}:
        scale = entities[str(pid)]["components"]["transform"]["properties"]["scale"]
        assert scale == [1.0, 1.0, 1.0], (entities[str(pid)]["name"], scale)
    group_by_name = {}
    for e in entities.values():
        if e["name"].startswith("House ") and e["name"].endswith(" Group"):
            group_by_name[e["name"]] = e["id"]
            assert e["parent"] is None, e["name"]
            assert set(e["components"]) == {"transform"}, e["name"]
    assert sorted(group_by_name) == [
        f"House {i:02d} Group" for i in range(1, 11)], sorted(group_by_name)
    assert stats["house_groups"] == len(group_by_name) == 10
    # Every House-named non-group part (body, foundation, roof, chimney,
    # window frames/windows/lights, framing, door step, market props)
    # is parented to ITS house group; everything else -- tower,
    # Presence, lanterns, fences, well, rocks, trees, grass tufts --
    # stays flat. 146 = 10 bodies + 10 foundations + 20 roof parts
    # (5 gable x 3 + 5 prism) + 10 chimneys + 44 window frames/windows
    # (22 windows) + 3 window lights + 30 framing strips + 10 door
    # steps + 9 market props. The 20 parented colliders are the 10
    # walls + 10 foundations (the bridge world-composes them, 3.5).
    parented = 0
    parented_physics = 0
    for e in entities.values():
        name = e["name"]
        if name.startswith("House ") and not name.endswith(" Group"):
            number = int(name.split()[1])
            assert e["parent"] == group_by_name[f"House {number:02d} Group"], name
            parented += 1
            if "physics" in e["components"]:
                parented_physics += 1
        else:
            assert e["parent"] is None, name
    assert parented == 146, parented
    assert parented_physics == 20, parented_physics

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
        "physics": count_components("physics"),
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
    assert counts["script"] == stats["scripts"] == 2
    # Static colliders (kit v2 = 38, was 21): 3 tower shafts + 10 house
    # walls + 10 foundation skirts + 6 lantern posts + 2 entrance stones
    # + 6 fence rails (3 segments x 2 bays) + 1 well base. The 20 house
    # colliders now ride under the house groups (TASKS 3.6, asserted
    # above); the bridge world-composes their transforms.
    assert counts["physics"] == 38, counts["physics"]
    assert stats["houses"] == 10
    assert 8 <= stats["houses"] <= 12
    assert stats["tower_windows"] == 7
    assert stats["presence_heads"] == 2
    assert stats["presence_eyes"] == 4
    assert stats["presence_halos"] == 2
    # GPU-pass ring halos: 16 tangent segments per head (no torus
    # primitive exists), replacing the 2 slicing disc entities.
    assert stats["presence_halo_segments"] == 32
    # Eyes are symmetric about each head centreline at one height:
    # same Y/Z, X offsets mirror within rounding (scene values are
    # r6-rounded, so compare with a small tolerance).
    by_name = {e["name"]: e for e in entities.values()}
    assert sum(1 for n in by_name if " Halo Segment " in n) == 32
    assert not any(n.endswith(" Halo") for n in by_name), "old halo disc remains"
    for head_name in ("Presence Head West", "Presence Head East"):
        head_t = by_name[head_name]["components"]["transform"]["properties"]["translation"]
        eye_ts = [
            by_name[f"{head_name} Eye {side}"]["components"]["transform"]["properties"]["translation"]
            for side in ("West", "East")
        ]
        assert eye_ts[0][1] == eye_ts[1][1] and eye_ts[0][2] == eye_ts[1][2], head_name
        assert abs((eye_ts[0][0] - head_t[0]) + (eye_ts[1][0] - head_t[0])) < 1e-5, head_name
    assert stats["lanterns"] == 6
    # v2 scatter: 26 v1 moor rocks + 6 house-side rocks (section 13).
    assert stats["rocks"] == 32
    assert stats["trees"] == 5
    # Kit v2 exact counts (TASKS 3.1): 10 foundations + 30 framing strips
    # (2 corners + top plate per house) + 10 door steps + 10 chimneys
    # (5 v1 gable + 5 v2 prism) in the house loop; 15 fence entities
    # (3 segments x (3 posts + 2 rails)), 9 well parts, 9 market props
    # (3 houses x 2 crates + barrel) and 8 grass tufts in section 13.
    # Total growth: 55 house-kit + 47 dressing = +102 over the 186 v1
    # baseline (target was <= +120).
    assert stats["foundations"] == 10
    assert stats["framing_strips"] == 30
    assert stats["door_steps"] == 10
    assert stats["chimneys"] == 10
    assert stats["fence_entities"] == 15
    assert stats["well_parts"] == 9
    assert stats["market_props"] == 9
    assert stats["grass_tufts"] == 8
    # 288 pre-grouping entities + 10 house groups (TASKS 3.6) + 30
    # net GPU-pass halo segments (32 ring segments replace 2 discs).
    assert len(entities) == 328, len(entities)
    # Structural cross-check from the scene itself (not just stats):
    # every kit part exists by name, and the sway flag is confined to
    # the 8 grass tufts.
    names = [e["name"] for e in entities.values()]
    for head, expected in (
        (" Foundation", 10), (" Timber Corner ", 20),
        (" Timber Top Plate", 10), (" Door Step", 10),
        (" Chimney", 10), (" Market ", 9),
    ):
        found = sum(1 for n in names if head in n)
        assert found == expected, (head, found, expected)
    assert sum(1 for n in names if n.startswith("Fence ")) == 15
    assert sum(1 for n in names if n.startswith("Village Well ")) == 9
    assert sum(1 for n in names if n.startswith("Grass Tuft ")) == 8
    sway_entities = [
        e["name"] for e in entities.values()
        if e["components"].get("material", {}).get("properties", {}).get("sway")
    ]
    assert len(sway_entities) == 8, sway_entities
    assert all(n.startswith("Grass Tuft ") for n in sway_entities)
    # Objective anchors unchanged analytically (ids shift with the kit
    # inserts, positions do not): the square is street t=0.48, the door
    # is the tower door entity, lanterns 3/4/5 orbs exist as entities.
    square_recomputed = [round(v, 6) for v in street_point(0.48)]
    assert stats["square_xz"] == square_recomputed, (
        stats["square_xz"], square_recomputed)
    assert "Tower Door" in names
    for lantern_no in (3, 4, 5):
        assert f"Lantern {lantern_no} Orb" in names
        assert f"Lantern {lantern_no} Light" in names
    # TASKS 3.6 id remap: every id baked into objective.lua must point
    # at its intended NAMED entity (house groups shift all later ids).
    lua_lanterns = []
    lua_eyes = []
    for line in stats["objective_lua"].splitlines():
        if line.strip().startswith("{ orb ="):
            lua_lanterns.append((
                int(line.split("orb =")[1].split(",")[0]),
                int(line.split("light =")[1].split("}")[0]),
            ))
        if line.startswith("local EYES"):
            segment = line.split("{", 1)[1].split("}", 1)[0]
            lua_eyes = [int(t) for t in segment.split(",") if t.strip()]
    assert len(lua_lanterns) == 3, lua_lanterns
    for row, lantern_no in zip(lua_lanterns, (3, 4, 5)):
        orb_id, light_id = row
        assert entities[str(orb_id)]["name"] == f"Lantern {lantern_no} Orb", row
        assert entities[str(light_id)]["name"] == f"Lantern {lantern_no} Light", row
    assert [entities[str(i)]["name"] for i in lua_eyes] == [
        "Presence Head West Eye West", "Presence Head West Eye East",
        "Presence Head East Eye West", "Presence Head East Eye East",
    ], lua_eyes
    script_paths = sorted(
        e["components"]["script"]["properties"]["path"]
        for e in entities.values() if "script" in e["components"]
    )
    assert script_paths == ["scripts/objective.lua", "scripts/ritual.lua"], script_paths
    assert "The village wakes." in RITUAL_LUA and "vela.time" in RITUAL_LUA
    # The objective chain: stages, bindings and the ending line.
    objective_lua = stats["objective_lua"]
    for needle in (
        "Walk to the village square",
        "Light the lanterns %d/3",
        "Return to the tower door",
        "The village wakes. (Demo complete)",
        "vela.player_position()",
        "vela.entity_position(",
        "vela.key_pressed(\"interact\")",
        "vela.set_light_intensity(",
        "vela.set_emissive(",
        "vela.set_objective_text(",
        "assets/audio/bell_chime.wav",
    ):
        assert needle in objective_lua, needle
    assert "__SQUARE_X__" not in objective_lua and "__LANTERN_TABLE__" not in objective_lua
    # The three playable lanterns start dark; the other three burn.
    lantern_lights = {}
    for e in entities.values():
        if e["name"].startswith("Lantern ") and e["name"].endswith(" Light"):
            lantern_lights[e["name"]] = e["components"]["light"]["properties"]["intensity"]
    assert lantern_lights == {
        "Lantern 1 Light": 20.0, "Lantern 2 Light": 20.0, "Lantern 3 Light": 0.0,
        "Lantern 4 Light": 0.0, "Lantern 5 Light": 0.0, "Lantern 6 Light": 20.0,
    }, lantern_lights
    # GPU-pass light lifts: moon +25% (0.7 -> 0.875), window clusters
    # 8 -> 11, ambient +20% relative (0.35 -> 0.42); hues unchanged.
    assert by_name["Moonlight"]["components"]["light"]["properties"]["intensity"] == 0.875
    window_light_intensities = sorted(
        e["components"]["light"]["properties"]["intensity"]
        for e in entities.values() if e["name"].endswith(" Window Light"))
    assert window_light_intensities == [11.0, 11.0, 11.0], window_light_intensities
    assert scene["environment"]["ambientIntensity"] == 0.42
    # Hero camera pose (and the objective script's lit value moving
    # with the lantern rig: 14 -> 20 in LANTERN_LIGHT_INTENSITY).
    cam_t = by_name["Main Camera"]["components"]["transform"]["properties"]["translation"]
    assert cam_t == [-6.0, 9.0, 66.0], cam_t
    assert by_name["Main Camera"]["components"]["camera"]["properties"]["verticalFovDegrees"] == 42.0
    assert "local LANTERN_LIGHT_INTENSITY = 20.0" in objective_lua
    # The wind loop rides on the objective director as a looping source.
    director = next(e for e in entities.values() if e["name"] == "Objective Director")
    wind = director["components"]["audioSource"]["properties"]
    assert wind["asset"] == "assets/audio/wind_loop.wav" and wind["looping"] is True
    # The manifest ships the playable actions (move/interact pinned here;
    # the runtime test opens the project and checks the same).
    manifest_actions = {a["name"] for a in build_manifest()["inputMap"]["actions"]}
    assert {"move", "look", "mouse_look", "jump", "sprint", "interact", "cancel"} <= manifest_actions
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
    write_text(TARGET / "scripts" / "objective.lua", stats["objective_lua"])

    # Original generated audio (see the module docstring): identical bytes
    # on every run, asserted by regenerating in memory here.
    wind_bytes = wind_wav_bytes()
    bell_bytes = bell_wav_bytes()
    assert wind_bytes == wind_wav_bytes() and bell_bytes == bell_wav_bytes()
    audio_dir = TARGET / "assets" / "audio"
    audio_dir.mkdir(parents=True, exist_ok=True)
    (audio_dir / "wind_loop.wav").write_bytes(wind_bytes)
    (audio_dir / "bell_chime.wav").write_bytes(bell_bytes)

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
    shown_stats = {k: v for k, v in stats.items() if k != "objective_lua"}
    print(f"  tracked counts: {shown_stats}")
    print(f"  checked counts: {counts}")
    print(f"  scene sha256 (built twice, identical): {digest}")
    print(f"  wrote: {TARGET / 'project.vela.json'}")
    print(f"  wrote: {TARGET / 'scenes' / 'main.velascene'}")
    print(f"  wrote: {TARGET / 'scripts' / 'ritual.lua'}")
    print(f"  wrote: {TARGET / 'scripts' / 'objective.lua'}")
    print(f"  wrote: {audio_dir / 'wind_loop.wav'} ({len(wind_bytes)} bytes, "
          f"sha256 {hashlib.sha256(wind_bytes).hexdigest()[:16]}...)")
    print(f"  wrote: {audio_dir / 'bell_chime.wav'} ({len(bell_bytes)} bytes, "
          f"sha256 {hashlib.sha256(bell_bytes).hexdigest()[:16]}...)")
    print(f"  wrote: {texture_dir} (16 procedural PNGs, "
          f"{len(referenced)} distinct paths referenced by the scene)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
