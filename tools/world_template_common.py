"""Shared helpers for the CUBES world-template generators (TASKS 3.4).

Used by ``make_coastal_island.py``, ``make_canyon.py`` and
``make_alpine.py``.  Everything here mirrors the two existing showcase
generators:

* the terrain heightfield port (``lattice_value`` ... ``sample_heightfield``)
  is copied from ``tools/make_showcase_world.py``, itself a faithful port of
  ``crates/vela-scene/src/terrain.rs`` -- same u64 wrapping hash, cosine
  value noise, four-octave fractal, ridged term and island falloff, with
  ``f32`` rounding after each operation;
* component shapes (``transform``/``mesh``/``material``/``camera``/``light``)
  mirror the Emerald Horizons scene key for key, including the opt-in
  ``terrainPaint`` flag Emerald adds only to terrain-sheet materials and
  the ``sway`` flag the engine's foliage convention adds to canopy
  materials (``MaterialComponent.sway`` in ``components.rs``; the editor
  and MCP tree builders set it on every canopy and never on a trunk);
* sizes are authored in metres and halved by ``sized`` because the engine
  primitives span [-1, 1] (``crates/vela-renderer/src/mesh.rs``), the
  convention ``make_dark_fantasy.py`` uses;
* grouping follows the intent-layer village recipe
  (``crates/vela-scene/src/intent.rs`` ``build_house``): a semantic root
  entity, item roots parented under it, and parts parented under the item
  root with LOCAL transforms.  ``Scene::world_transform`` composes parent
  * local, and a parent's scale multiplies its children, so group roots
  always carry scale [1, 1, 1] here (asserted in ``validate_scene``);
* world environments are the engine's own artistic presets
  (``artistic_presets()`` in ``environment.rs``) copied number for number.

Placement in every template samples the ported heightfield through
``TerrainSpec.world_height_at`` and applies the entity transform exactly as
the engine renders it (sheet 2 m across locally, heights [0, 0.42], scale
[W/2, S, D/2]), so objects sit on the rendered surface.  Determinism: one
seeded ``random.Random`` per generator plus the deterministic heightfield;
each generator builds twice in memory and compares SHA-256 hashes before
writing anything.
"""

from __future__ import annotations

import hashlib
import json
import math
import struct
from dataclasses import dataclass
from pathlib import Path

MASK64 = (1 << 64) - 1
_PACK_F = struct.Struct("<f").pack
_UNPACK_F = struct.Struct("<f").unpack


def f32(value: float) -> float:
    """Round a Python float to the nearest single-precision value."""
    return _UNPACK_F(_PACK_F(float(value)))[0]


PI_F32 = f32(math.pi)
# Local terrain sheet parameters fixed by MeshComponent::terrain_params().
LOCAL_MOUNTAIN_HEIGHT_M = 0.42
LOCAL_SIZE_M = 2.0


@dataclass(frozen=True)
class TerrainParams:
    seed: int
    resolution: int
    size_m: float
    mountain_height_m: float
    island: bool

    def validated(self) -> "TerrainParams":
        resolution = min(512, max(2, int(self.resolution)))
        size_m = float(self.size_m) if math.isfinite(self.size_m) and self.size_m > 0 else 100.0
        mountain = float(self.mountain_height_m)
        mountain = min(10_000.0, max(0.0, mountain)) if math.isfinite(mountain) else 0.0
        return TerrainParams(
            seed=int(self.seed) & MASK64,
            resolution=resolution,
            size_m=size_m,
            mountain_height_m=mountain,
            island=bool(self.island),
        )


def clamp(value: float, low: float, high: float) -> float:
    return low if value < low else high if value > high else value


# ---------------------------------------------------------------------------
# Terrain heightfield port (crates/vela-scene/src/terrain.rs, via
# tools/make_showcase_world.py -- keep in step with that file).
# ---------------------------------------------------------------------------


def lattice_value(seed: int, x: int, z: int, octave: int) -> float:
    value = (
        (seed & MASK64)
        ^ (((x & MASK64) * 0x9E3779B97F4A7C15) & MASK64)
        ^ (((z & MASK64) * 0xC2B2AE3D27D4EB4F) & MASK64)
        ^ (((octave & MASK64) * 0x165667B19E3779F9) & MASK64)
    )
    value = ((value ^ (value >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
    value = ((value ^ (value >> 27)) * 0x94D049BB133111EB) & MASK64
    value ^= value >> 31
    return f32(f32(value >> 11) * f32(1.0 / float(1 << 53)))


def smoothstep(edge0: float, edge1: float, value: float) -> float:
    t = clamp(f32(f32(value - edge0) / f32(edge1 - edge0)), 0.0, 1.0)
    return f32(f32(t * t) * f32(3.0 - f32(2.0 * t)))


def value_noise(seed: int, x: float, z: float, octave: int) -> float:
    ix = math.floor(x)
    iz = math.floor(z)
    fx = f32(x - ix)
    fz = f32(z - iz)
    sx = f32(0.5 - f32(0.5 * f32(f32(math.cos(f32(fx * PI_F32))))))
    sz = f32(0.5 - f32(0.5 * f32(f32(math.cos(f32(fz * PI_F32))))))
    a = lattice_value(seed, ix, iz, octave)
    b = lattice_value(seed, ix + 1, iz, octave)
    c = lattice_value(seed, ix, iz + 1, octave)
    d = lattice_value(seed, ix + 1, iz + 1, octave)
    term_x = f32(f32(b - a) * sx)
    term_z = f32(f32(c - a) * sz)
    coef = f32(f32(f32(a - b) - c) + d)
    term_xz = f32(f32(coef * sx) * sz)
    return f32(f32(f32(a + term_x) + term_z) + term_xz)


def fractal_noise(seed: int, u: float, v: float) -> float:
    total = 0.0
    amplitude = 1.0
    running = 0.0
    for octave in range(4):
        frequency = f32(3.0 * float(1 << octave))
        running = f32(running + f32(value_noise(seed, f32(u * frequency), f32(v * frequency), octave) * amplitude))
        total = f32(total + amplitude)
        amplitude = f32(amplitude * 0.5)
    return clamp(f32(running / total), 0.0, 1.0)


def generate_heightfield(params: TerrainParams) -> list[float]:
    params = params.validated()
    resolution = params.resolution
    side = resolution + 1
    heights: list[float] = []
    for row in range(side):
        v = f32(row / resolution)
        for column in range(side):
            u = f32(column / resolution)
            rolling = fractal_noise(params.seed, u, v)
            ridge_source = fractal_noise(params.seed ^ 0x5EED, u, v)
            ridge = f32(1.0 - abs(f32(f32(2.0 * ridge_source) - 1.0)))
            height = f32(f32(rolling * 0.62) + f32(f32(ridge * ridge) * 0.38))
            if params.island:
                dx = f32(u - 0.5)
                dz = f32(v - 0.5)
                radius = f32(math.sqrt(f32(f32(dx * dx) + f32(dz * dz))) * 2.0)
                height = f32(height * clamp(smoothstep(0.98, 0.42, radius), 0.0, 1.0))
            heights.append(f32(clamp(height, 0.0, 1.0) * f32(params.mountain_height_m)))
    return heights


def sample_heightfield(params: TerrainParams, heights: list[float], x_m: float, z_m: float) -> float:
    params = params.validated()
    resolution = params.resolution
    side = resolution + 1
    if len(heights) != side * side or not (math.isfinite(x_m) and math.isfinite(z_m)):
        return 0.0
    u = f32(clamp(f32(f32(x_m / params.size_m) + 0.5), 0.0, 1.0) * resolution)
    v = f32(clamp(f32(f32(z_m / params.size_m) + 0.5), 0.0, 1.0) * resolution)
    ix = math.floor(u)
    iz = math.floor(v)
    fx = f32(u - ix)
    fz = f32(v - iz)

    def at(column: int, row: int) -> float:
        return heights[min(row, resolution) * side + min(column, resolution)]

    x0 = at(ix, iz)
    x1 = at(ix + 1, iz)
    z0 = at(ix, iz + 1)
    z1 = at(ix + 1, iz + 1)
    term_x = f32(f32(x1 - x0) * fx)
    term_z = f32(f32(z0 - x0) * fz)
    coef = f32(f32(f32(x0 - x1) - z0) + z1)
    term_xz = f32(f32(coef * fx) * fz)
    return f32(f32(f32(x0 + term_x) + term_z) + term_xz)


@dataclass
class TerrainSpec:
    name: str
    params: TerrainParams
    translation: list[float]
    scale: list[float]
    base_color: list[float]
    roughness: float
    heights: list[float]

    @property
    def peak_world_y(self) -> float:
        return self.translation[1] + max(self.heights) * self.scale[1]

    @property
    def width_m(self) -> float:
        return LOCAL_SIZE_M * self.scale[0]

    def world_height_at(self, world_x: float, world_z: float) -> float:
        """Rendered surface height at a world point (bilinear sample)."""
        sample_params = TerrainParams(
            seed=self.params.seed,
            resolution=self.params.resolution,
            size_m=LOCAL_SIZE_M * self.scale[0],
            mountain_height_m=LOCAL_MOUNTAIN_HEIGHT_M,
            island=self.params.island,
        )
        local = sample_heightfield(
            sample_params,
            self.heights,
            world_x - self.translation[0],
            world_z - self.translation[2],
        )
        return self.translation[1] + local * self.scale[1]

    def slope_at(self, world_x: float, world_z: float, eps_m: float = 2.0) -> float:
        """Steepest height change per metre around a world point."""
        gx = (self.world_height_at(world_x + eps_m, world_z)
              - self.world_height_at(world_x - eps_m, world_z)) / (2.0 * eps_m)
        gz = (self.world_height_at(world_x, world_z + eps_m)
              - self.world_height_at(world_x, world_z - eps_m)) / (2.0 * eps_m)
        return math.hypot(gx, gz)


def make_spec(name, seed, resolution, island, translation, scale, base_color, roughness) -> TerrainSpec:
    params = TerrainParams(seed, resolution, LOCAL_SIZE_M, LOCAL_MOUNTAIN_HEIGHT_M, island)
    return TerrainSpec(
        name=name,
        params=params,
        translation=[float(v) for v in translation],
        scale=[float(v) for v in scale],
        base_color=list(base_color),
        roughness=roughness,
        heights=generate_heightfield(params),
    )


# ---------------------------------------------------------------------------
# Vector / quaternion helpers (Hamilton quaternions, [x, y, z, w]).
# q_euler/q_mul/q_rotate follow make_dark_fantasy.py; look_at_quat and
# quat_from_to follow make_showcase_world.py.
# ---------------------------------------------------------------------------


def v_add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def _norm3(v) -> tuple[float, float, float]:
    length = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) or 1.0
    return (v[0] / length, v[1] / length, v[2] / length)


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _dot(a, b) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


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


def quat_from_to(a, b) -> list[float]:
    """Quaternion rotating unit vector a onto unit vector b."""
    axis = _cross(a, b)
    w = 1.0 + _dot(a, b)
    if w < 1e-8:
        axis = _cross(a, (1.0, 0.0, 0.0)) if abs(a[0]) < 0.9 else _cross(a, (0.0, 1.0, 0.0))
        w = 0.0
    quat = [axis[0], axis[1], axis[2], w]
    length = math.sqrt(sum(c * c for c in quat)) or 1.0
    return [c / length for c in quat]


def look_at_quat(position, target) -> list[float]:
    """Quaternion for a camera at ``position`` looking at ``target`` (the
    camera looks along -Z of its own frame, +Y as close to world up)."""
    forward = _norm3((target[0] - position[0], target[1] - position[1], target[2] - position[2]))
    z_axis = (-forward[0], -forward[1], -forward[2])
    x_axis = _norm3(_cross((0.0, 1.0, 0.0), z_axis))
    y_axis = _cross(z_axis, x_axis)
    m00, m01, m02 = x_axis[0], y_axis[0], z_axis[0]
    m10, m11, m12 = x_axis[1], y_axis[1], z_axis[1]
    m20, m21, m22 = x_axis[2], y_axis[2], z_axis[2]
    trace = m00 + m11 + m22
    if trace > 0.0:
        s = math.sqrt(trace + 1.0) * 2.0
        quat = [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    elif m00 > m11 and m00 > m22:
        s = math.sqrt(1.0 + m00 - m11 - m22) * 2.0
        quat = [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    elif m11 > m22:
        s = math.sqrt(1.0 + m11 - m00 - m22) * 2.0
        quat = [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    else:
        s = math.sqrt(1.0 + m22 - m00 - m11) * 2.0
        quat = [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    length = math.sqrt(sum(c * c for c in quat)) or 1.0
    return [c / length for c in quat]


def yaw_degrees_toward(front_x: float, front_z: float) -> float:
    """Yaw (degrees, q_euler convention) turning local +Z onto (front_x, front_z)."""
    return math.degrees(math.atan2(front_x, front_z))


# ---------------------------------------------------------------------------
# Component helpers.  Shapes mirror projects/Emerald Horizons exactly:
# components are keyed by their lower-case kind with {type, properties};
# ``terrainPaint`` is added only where a generator asks for it and
# ``sway`` only on canopy materials (both default false in the engine).
# ---------------------------------------------------------------------------


def r6(values):
    """Round to 6 decimals for stable, readable JSON (and kill -0.0)."""
    out = []
    for v in values:
        r = round(float(v), 6)
        out.append(0.0 if r == 0 else r)
    return out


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


def mesh_comp(primitive, cast_shadow=True, terrain=None, visible=True, asset=None):
    props = {
        "asset": asset,
        "primitive": primitive,
        "visible": visible,
        "castShadow": cast_shadow,
    }
    if terrain is not None:
        props["terrainSeed"] = terrain.params.seed
        props["terrainResolution"] = terrain.params.resolution
        props["terrainIsland"] = terrain.params.island
    return {"type": "mesh", "properties": props}


def material_comp(base_color, roughness=0.85, metallic=0.0, emissive=(0.0, 0.0, 0.0),
                  water=False, terrain_paint=False, sway=False,
                  alpha_cutout=False, alpha_threshold=0.35,
                  base_color_texture=None, normal_texture=None,
                  metallic_roughness_texture=None, occlusion_texture=None,
                  emissive_texture=None, splat_texture=None,
                  layer1_texture=None, layer2_texture=None, layer3_texture=None):
    props = {
        "baseColor": r6(base_color),
        "metallic": metallic,
        "roughness": roughness,
        "emissive": r6(emissive),
        # No emissive map exists, so the factor must stay zero; the
        # glow comes from baseColor * emissive in the shader.
        "emissiveFactor": [0.0, 0.0, 0.0],
        "water": water,
        "alphaCutout": alpha_cutout,
        "alphaThreshold": alpha_threshold,
    }
    for name, value in (
        ("baseColorTexture", base_color_texture),
        ("normalTexture", normal_texture),
        ("metallicRoughnessTexture", metallic_roughness_texture),
        ("occlusionTexture", occlusion_texture),
        ("emissiveTexture", emissive_texture),
        ("splatTexture", splat_texture),
        ("layer1Texture", layer1_texture),
        ("layer2Texture", layer2_texture),
        ("layer3Texture", layer3_texture),
    ):
        if value is not None:
            props[name] = value
    if terrain_paint:
        props["terrainPaint"] = True
    if sway:
        props["sway"] = True
    return {"type": "material", "properties": props}


def camera_comp(fov=66.0, far=1500.0, controller="fixed", clear_color=(0.035, 0.047, 0.065, 1.0)):
    return {
        "type": "camera",
        "properties": {
            "projection": "perspective",
            "verticalFovDegrees": fov,
            "near": 0.1,
            "far": far,
            "clearColor": r6(clear_color),
            "controller": controller,
        },
    }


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


def spline_comp(points, width=4.0, kind="path", depth=1.0, visible=True):
    """Native SplineComponent (spline.rs): the curve, what it is for, width.

    The ribbon is tessellated from it by the realtime hosts and flattened
    into the snapshot for the offline renderer and the path tracer.
    """
    return {
        "type": "spline",
        "properties": {
            "spline": {
                "points": [r6(point) for point in points],
                "closed": False,
                "interpolation": "catmullRom",
            },
            "kind": kind,
            "width": round(float(width), 6),
            "depth": round(float(depth), 6),
            "visible": visible,
        },
    }


def water_volume_comp(center_xz, radius, level):
    """Native WaterVolumeComponent (components.rs): centre [x, z], radius, level."""
    return {
        "type": "waterVolume",
        "properties": {
            "center": r6(center_xz),
            "radius": round(float(radius), 6),
            "level": round(float(level), 6),
        },
    }


class Builder:
    """Collects entities in creation order with stable sequential ids and
    optional parents (parent ids are always smaller than their children)."""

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

    def add_group(self, name, translation=(0.0, 0.0, 0.0), rotation=(0.0, 0.0, 0.0, 1.0), parent=None):
        """Transform-only semantic/item root (scale [1,1,1] by design)."""
        return self.add(name, {"transform": transform(translation, rotation=rotation)}, parent=parent)

    def add_solid(self, name, parent, translation, size_m, material, primitive="cube",
                  rotation=(0.0, 0.0, 0.0, 1.0), cast_shadow=True):
        """One transform+mesh+material child of size ``size_m`` metres."""
        return self.add(name, {
            "transform": transform(translation, scale=sized(*size_m), rotation=rotation),
            "mesh": mesh_comp(primitive, cast_shadow=cast_shadow),
            "material": material,
        }, parent=parent)


def add_house(builder: Builder, parent_id, label, ground_offset, yaw_deg, width, height, depth,
              wall_mat, roof_mat, door_mat, window_mat, window_count=2, chimney=False,
              door_mat_dark=None):
    """A primitive house/cabin grouped intent-style: the caller creates the
    house root via this helper's return; parts are children with LOCAL
    transforms (body centre at h/2, roof slabs, ridge, door, windows --
    the ``build_house`` recipe in intent.rs, with sizes halved per the
    [-1, 1] primitive span instead of intent.rs's raw metres scale).

    ``ground_offset`` is the house root's translation relative to its
    parent (typically (x, ground_y - 0.25, z) under an origin root, so the
    base sinks 0.25 m into the sampled ground).  +Z local faces ``yaw_deg``.
    Returns the house root id.
    """
    house_q = q_euler(yaw_deg=yaw_deg)
    house = builder.add_group(label, translation=ground_offset, rotation=house_q, parent=parent_id)

    def part(name, local, size_m, mat, rotation=(0.0, 0.0, 0.0, 1.0), cast_shadow=True):
        return builder.add_solid(f"{label} {name}", house, local, size_m, mat,
                                 rotation=rotation, cast_shadow=cast_shadow)

    part("Body", (0.0, height / 2.0, 0.0), (width, height, depth), wall_mat)
    roof_h = height * 0.55
    half_run = depth * 0.62
    slope_len = math.hypot(half_run, roof_h)
    tilt = math.degrees(math.atan2(roof_h, half_run))
    for suffix, sign in (("Roof Front", 1.0), ("Roof Back", -1.0)):
        slab_q = q_euler(pitch_deg=sign * tilt)
        part(suffix, (0.0, height + roof_h * 0.5, sign * depth * 0.31),
             (width * 1.25, 0.18, slope_len), roof_mat, rotation=slab_q)
    part("Roof Ridge", (0.0, height + roof_h, 0.0), (width * 1.25, 0.18, 0.35), roof_mat)
    part("Door", (0.0, 0.85, depth / 2.0 + 0.07), (0.95, 1.7, 0.14),
         door_mat_dark if door_mat_dark is not None else door_mat)
    fractions = {0: [], 1: [0.0], 2: [-0.28, 0.28], 3: [-0.30, 0.0, 0.30]}[window_count]
    for i, frac in enumerate(fractions, start=1):
        part(f"Window {i}", (width * frac, height * 0.58, depth / 2.0 + 0.05),
             (0.75, 0.75, 0.1), window_mat, cast_shadow=False)
    if chimney:
        part("Chimney", (width * 0.27, height + roof_h * 0.62, -depth * 0.16),
             (0.55, 1.6, 0.55), door_mat_dark if door_mat_dark is not None else door_mat)
    return house


# ---------------------------------------------------------------------------
# Artistic presets (artistic_presets() in crates/vela-scene/src/
# environment.rs), copied number for number, then calibrated per template
# from the 2026-12-16 GPU captures (docs/evidence/gpu-pass-2026-12-16/):
# each preset below is used by exactly one template, so the tuning lives
# here rather than in the Rust preset table --
#   * Oceanic World (Coastal Island): fogDensity 0.0009 -> 0.00063 (-30%);
#     the island read distant and pink-washed through the haze.
#   * Classic CGI (Canyon): fogDensity 0.0012 -> 0.00042 (-65% total;
#     iteration 3 took another -30% off the iteration-2 0.0006) and
#     exposure 1.25 -> 0.9 (iteration 2: 1.0); the captures were beige
#     blow-out / washout. Canyon's manifest exposure matches (0.9).
#   * Misty Mountains (Alpine): fogDensity 0.0022 -> 0.00132 (-40%);
#     exposure was already 1.0 and stays.
# Everything else remains the Rust preset value.
# ---------------------------------------------------------------------------


def _env(sky_mode, solid, horizon, bottom, sun, clouds, strength, mie, cloud_b, ibl,
         ambient, ambient_i, exposure, fog, fog_d, fog_blend, fog_falloff):
    return {
        "sky": {
            "mode": sky_mode,
            "solidColor": list(solid),
            "topColor": list(solid),
            "horizonColor": list(horizon),
            "bottomColor": list(bottom),
            "cloudCoverage": clouds,
            "atmosphereStrength": strength,
            "mieAsymmetry": mie,
            "cloudBrightness": cloud_b,
            "sunDiscIntensity": sun,
            "iblIntensity": ibl,
        },
        "ambientColor": list(ambient),
        "ambientIntensity": ambient_i,
        "exposure": exposure,
        "toneMapping": "aces",
        "fogColor": list(fog),
        "fogDensity": fog_d,
        "fogSkyBlend": fog_blend,
        "fogHeightFalloff": fog_falloff,
        "fogBaseHeight": 0.0,
    }


ENVIRONMENTS = {
    "Misty Mountains": _env(
        "atmosphere", [0.45, 0.55, 0.68], [0.72, 0.78, 0.84], [0.30, 0.36, 0.40],
        6.0, 0.75, 16.0, 0.85, 0.8, 0.85,
        [0.60, 0.66, 0.72], 0.5, 1.0, [0.66, 0.72, 0.78], 0.00132, 0.6, 0.03),
    "Oceanic World": _env(
        "atmosphere", [0.12, 0.42, 0.68], [0.70, 0.90, 0.95], [0.05, 0.20, 0.30],
        9.0, 0.25, 22.0, 0.65, 1.1, 1.0,
        [0.50, 0.68, 0.80], 0.45, 1.15, [0.60, 0.78, 0.85], 0.00063, 0.5, 0.04),
    "Classic CGI": _env(
        "gradient", [0.18, 0.38, 0.72], [0.98, 0.82, 0.60], [0.35, 0.28, 0.20],
        10.0, 0.0, 20.0, 0.76, 1.0, 0.7,
        [0.70, 0.62, 0.50], 0.4, 0.9, [0.85, 0.78, 0.66], 0.00042, 0.4, 0.02),
}


def build_manifest(name, exposure=1.15):
    """Project manifest mirroring projects/Emerald Horizons exactly.

    ``exposure`` is the manifest render exposure: the runtime/CLI use it
    as the post-pass exposure override (snapshot.rs), so it must match
    the scene environment exposure for a template (Emerald Horizons
    itself carries 1.15 in both).  Canyon passes its calibrated scene
    exposure (0.9, iteration 3), Alpine its own (1.0); Coastal keeps
    the default 1.15 (= Oceanic).
    """
    return {
        "schemaVersion": 1,
        "name": name,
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
            "shadowResolution": 1024,
            "dynamicResolutionScale": 1.0,
            "exposure": exposure,
            "bloom": False,
            "bloomThreshold": 0.8,
            "bloomIntensity": 0.6,
            "ambientOcclusion": True,
            "ambientOcclusionRadius": 2.0,
        },
        "inputMap": {"version": 1, "actions": []},
    }


def canonical_hash(scene: dict) -> str:
    payload = json.dumps(scene, sort_keys=True, ensure_ascii=False).encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def group_stats(scene) -> dict:
    """{groups: entities-with-children, roots, max_depth, parented}."""
    entities = scene["entities"]
    parents = {int(k): e["parent"] for k, e in entities.items()}
    children = {}
    for eid, parent in parents.items():
        if parent is not None:
            children.setdefault(parent, []).append(eid)

    def depth(eid):
        d = 0
        cur = eid
        while parents.get(cur) is not None:
            cur = parents[cur]
            d += 1
        return d

    return {
        "groups": len(children),
        "roots": sum(1 for p in parents.values() if p is None),
        "parented": sum(1 for p in parents.values() if p is not None),
        "max_depth": max((depth(eid) for eid in parents), default=0),
    }


def validate_scene(scene, expected_name) -> dict:
    """Structural self-check shared by the template generators.

    Raises AssertionError on any mismatch; returns component counts.
    (tools/check_world_templates.py re-validates the written files against
    the Emerald Horizons scene patterns independently.)
    """
    assert scene["name"] == expected_name
    assert scene["schemaVersion"] == 1
    entities = scene["entities"]
    ids = sorted(int(k) for k in entities)
    assert ids == list(range(1, len(ids) + 1)), "entity ids must be dense from 1"
    assert scene["nextEntityId"] == len(ids) + 1
    parents_of = {}
    for key, entity in entities.items():
        assert entity["id"] == int(key)
        assert set(entity.keys()) == {"id", "name", "parent", "visible", "locked", "components"}
        parent = entity["parent"]
        if parent is not None:
            assert parent in ids and parent < entity["id"], (entity["name"], parent)
        parents_of[entity["id"]] = parent
        comps = entity["components"]
        for comp_key, comp in comps.items():
            assert comp["type"] == comp_key, (entity["name"], comp_key)
        assert "transform" in comps, entity["name"]
        t = comps["transform"]["properties"]
        assert set(t.keys()) == {"translation", "rotation", "scale"}
        norm = math.sqrt(sum(c * c for c in t["rotation"]))
        assert abs(norm - 1.0) < 1e-3, (entity["name"], norm)
        assert all(s > 0 for s in t["scale"]), entity["name"]
    # No parent cycles (parent < child already forbids them, but check the
    # walk terminates inside the entity set anyway).
    for eid in ids:
        seen = set()
        cur = eid
        while parents_of[cur] is not None:
            cur = parents_of[cur]
            assert cur not in seen
            seen.add(cur)
    # Any entity used as a parent must be scale-free, or its scale would
    # silently multiply every child's world size.
    parent_ids = {p for p in parents_of.values() if p is not None}
    for pid in parent_ids:
        scale = entities[str(pid)]["components"]["transform"]["properties"]["scale"]
        assert scale == [1.0, 1.0, 1.0], (entities[str(pid)]["name"], scale)

    def count_components(kind):
        return sum(1 for e in entities.values() for c in e["components"].values()
                   if c["type"] == kind)

    def count_primitive(name):
        return sum(1 for e in entities.values() for c in e["components"].values()
                   if c["type"] == "mesh" and c["properties"]["primitive"] == name)

    counts = {
        "camera": count_components("camera"),
        "light": count_components("light"),
        "directional": sum(
            1 for e in entities.values() for c in e["components"].values()
            if c["type"] == "light" and c["properties"]["lightType"] == "directional"),
        "terrain": count_primitive("terrain"),
        "mesh": count_components("mesh"),
        "water_material": sum(
            1 for e in entities.values()
            if e["components"].get("material", {}).get("properties", {}).get("water") is True),
        "sway_material": sum(
            1 for e in entities.values()
            if e["components"].get("material", {}).get("properties", {}).get("sway") is True),
        "terrain_paint": sum(
            1 for e in entities.values()
            if e["components"].get("material", {}).get("properties", {}).get("terrainPaint") is True),
    }
    assert counts["camera"] == 1, counts
    assert counts["light"] == 1 and counts["directional"] == 1, counts
    assert counts["terrain"] >= 1, counts
    assert counts["terrain_paint"] == counts["terrain"], counts
    # terrainPaint only on terrain meshes; sway never on a terrain sheet.
    for e in entities.values():
        mat = e["components"].get("material", {}).get("properties", {})
        prim = e["components"].get("mesh", {}).get("properties", {}).get("primitive")
        if mat.get("terrainPaint") is True:
            assert prim == "terrain", e["name"]
        if mat.get("sway") is True:
            assert prim in ("sphere", "cylinder", "cube", "plane"), e["name"]
            assert prim != "terrain", e["name"]
    assert json.loads(json.dumps(scene)) == scene
    return counts


def write_project(root: Path, scene: dict, manifest: dict) -> Path:
    scenes_dir = root / "scenes"
    scenes_dir.mkdir(parents=True, exist_ok=True)
    (root / "assets").mkdir(parents=True, exist_ok=True)
    (root / "scripts").mkdir(parents=True, exist_ok=True)
    with (scenes_dir / "main.velascene").open("w", encoding="utf-8", newline="\n") as handle:
        json.dump(scene, handle, indent=2, ensure_ascii=False)
        handle.write("\n")
    with (root / "project.vela.json").open("w", encoding="utf-8", newline="\n") as handle:
        json.dump(manifest, handle, indent=2, ensure_ascii=False)
        handle.write("\n")
    return root


def print_template_summary(title, preset_name, scene, summary_lines, scene_hash, target):
    gs = group_stats(scene)
    print(f"{title} template: {len(scene['entities'])} entities")
    print(f"  preset: {preset_name}")
    print(f"  hierarchy: {gs['roots']} roots, {gs['groups']} group entities, "
          f"{gs['parented']} parented, max depth {gs['max_depth']}")
    for line in summary_lines:
        print(f"  {line}")
    print(f"  scene sha256 (canonical): {scene_hash}")
    print("  determinism check: PASS (built twice in memory, hashes equal)")
    if target is not None:
        print(f"  written to {target}")
