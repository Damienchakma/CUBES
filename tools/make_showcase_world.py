"""Build the "Emerald Horizons" CUBES showcase world.

    python tools/make_showcase_world.py
    python tools/make_showcase_world.py --check
    python tools/make_showcase_world.py --output-root <dir>

Overview
--------
This generator writes a complete CUBES project using only the engine's own
systems: generated ``terrain`` primitives, primitive meshes with authored
materials, a directional light, a fixed vista camera, particle emitters and
an authored world environment.  No third-party or binary assets are used;
``assets/`` and ``scripts/`` are created empty.

Terrain port
------------
``lattice_value``, ``value_noise``, ``fractal_noise``,
``generate_heightfield`` and ``sample_heightfield`` below are a faithful
Python port of ``crates/vela-scene/src/terrain.rs``: the same u64 wrapping
hash constants, cosine-interpolated value noise, four-octave fractal, the
ridged term ``1 - |2*n - 1|``, and the island smoothstep falloff
(0.98, 0.42) applied to ``radius * 2``.  Arithmetic is rounded through
``f32`` (single precision) after each operation to track the Rust ``f32``
computation as closely as Python's ``float`` allows; the hash itself is
exact integer arithmetic.

Scale math (important): the engine's terrain sheet is 2 m across in local
space with local heights in ``[0, 0.42]`` metres (see
``MeshComponent::terrain_params`` in ``components.rs``: ``size_m = 2.0``,
``mountain_height_m = 0.42``).  An entity ``Transform`` scale of
``[W/2, S, D/2]`` therefore renders a ``W`` x ``D`` metre terrain whose
world heights are ``local_height * S`` plus the entity's Y translation.
Every placement below (lake, rocks, camera) samples the ported heightfield
and applies exactly that transform, so objects sit on the rendered surface.

Composition (camera looks toward -Z, north)
--------------------------------------------
* Main terrain: 400 x 400 m island centred on the origin (seed 20260614,
  resolution 96, Y-scale 55 -> at most ~23 m of relief).
* Lake: a flattened cylinder (Y-scale 0.2) in a low basin found by searching
  the ported main-terrain heights in the midground band
  ``x in [-70, 70], z in [-95, -15]``; its Y is the sampled centre height
  minus 0.12 m, so its top face sits just above the basin centre.
* Camera: an establishing pose on the south-east shoulder at
  ``(62, ground + 22, 118)`` looking north-west across the island to
  ``(-35, 12, -190)``.  Foreground terrain and rocks fill the lower frame,
  the lake sits right of centre in the midground, and the mountain ring
  (below) reads as the background.  FOV 50 degrees, near 0.1, far 1200.
  (Calibration 2026-12-16: the capture camera at (-90, 55, 130) stood
  ~51 m above its ground and looked down on the mountain sheets from
  above, exposing their floating southern edges over a dark sky-bottom
  band; this pose is lower and closer, and the sheets are sunk deeper
  -- see below -- so the main island occludes the sheet edges.)
* Distant mountains: four large ``terrain`` primitives north of the lake
  (centres z = -500 .. -880, widths 680-1000 m, Y-scales 230-320) with
  island falloff *disabled* so their ridged sheets run edge to edge behind
  the lake.  Their southern edges start at z <= -160, behind the lake and
  tucked at the main terrain's far rim; bases are now sunk 45-66 m
  (translations below) so the southern sheet edges (median ~29-68 m at
  the old 10-16 m sink, measured in-generator) drop to or below the main
  island rim and meet it instead of floating over the gap behind it.
* Rocks: 90 sphere primitives (0.4-3 m across), denser in the foreground
  and on the lake shore, sunk 35% of their vertical diameter into the
  sampled ground.
* Particles: pollen/fireflies over the lake shore and motes in the
  foreground, both with negative gravity scale so they drift slowly up.

Determinism
-----------
Same seed -> same heights and same placements, on every run.  The script
regenerates the main heightfield twice and compares it before writing, and
``--check`` builds the whole scene twice in memory and compares SHA-256
hashes of the canonical JSON.  Rock placement uses a SplitMix64 stream
mirroring ``splitmix_unit`` in ``terrain.rs`` (state seeded with
``seed ^ 0x5ca77e11``, as in ``scatter_placements``).

The world environment is the engine's own "Emerald Horizons" artistic
preset (``artistic_presets()`` in ``crates/vela-scene/src/environment.rs``),
copied number for number except the 2026-12-16 calibration in
``EMERALD_ENVIRONMENT`` below (fog -40%, exposure 1.1 -> 1.0, sky bottom
colour lightened toward the fog colour so any remaining gap behind the
main rim reads as haze rather than a dark band).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import struct
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TARGET = ROOT / "projects" / "Emerald Horizons"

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
# Terrain heightfield port (crates/vela-scene/src/terrain.rs)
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


class SplitMix64:
    """Mirrors splitmix_unit() in terrain.rs (one stream, wrapping u64)."""

    def __init__(self, seed: int):
        self.state = seed & MASK64

    def unit(self) -> float:
        self.state = (self.state + 0x9E3779B97F4A7C15) & MASK64
        value = self.state
        value = ((value ^ (value >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
        value = ((value ^ (value >> 27)) * 0x94D049BB133111EB) & MASK64
        value ^= value >> 31
        return f32(f32(value >> 11) * f32(1.0 / float(1 << 53)))


# ---------------------------------------------------------------------------
# Small vector / quaternion helpers (camera and sun orientation)
# ---------------------------------------------------------------------------


def _norm3(v) -> tuple[float, float, float]:
    length = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) or 1.0
    return (v[0] / length, v[1] / length, v[2] / length)


def _cross(a, b) -> tuple[float, float, float]:
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _dot(a, b) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def quat_rotate(quat, v) -> tuple[float, float, float]:
    """Rotate vector ``v`` by quaternion ``[x, y, z, w]``."""
    x, y, z, w = quat
    uv = _cross((x, y, z), v)
    inner = _cross((x, y, z), uv)
    return (
        v[0] + 2.0 * (w * uv[0] + inner[0]),
        v[1] + 2.0 * (w * uv[1] + inner[1]),
        v[2] + 2.0 * (w * uv[2] + inner[2]),
    )


def quat_from_to(a, b) -> list[float]:
    """Quaternion rotating unit vector ``a`` onto unit vector ``b``."""
    axis = _cross(a, b)
    w = 1.0 + _dot(a, b)
    if w < 1e-8:  # opposite vectors: any perpendicular axis does
        axis = _cross(a, (1.0, 0.0, 0.0)) if abs(a[0]) < 0.9 else _cross(a, (0.0, 1.0, 0.0))
        w = 0.0
    quat = [axis[0], axis[1], axis[2], w]
    length = math.sqrt(sum(c * c for c in quat)) or 1.0
    return [c / length for c in quat]


def look_at_quat(position, target) -> list[float]:
    """Quaternion for a camera at ``position`` looking at ``target``.

    The camera looks along -Z of its own frame, so -Z maps to the view
    direction and +Y stays as close to world up as possible.
    """
    forward = _norm3((target[0] - position[0], target[1] - position[1], target[2] - position[2]))
    z_axis = (-forward[0], -forward[1], -forward[2])
    x_axis = _norm3(_cross((0.0, 1.0, 0.0), z_axis))
    y_axis = _cross(z_axis, x_axis)
    # Rotation matrix columns are the camera axes; convert matrix -> quat.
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


# ---------------------------------------------------------------------------
# World layout
# ---------------------------------------------------------------------------

MAIN_SEED = 20_260_614
MAIN_RESOLUTION = 96
MAIN_WIDTH_M = 400.0
MAIN_SCALE_Y = 55.0

# (name, seed, resolution, translation, scale, baseColor, roughness)
MOUNTAINS = [
    ("Mountain North-West", 7101, 64, [-250.0, -45.0, -500.0], [340.0, 230.0, 340.0], [0.28, 0.34, 0.27, 1.0], 0.95),
    ("Mountain North", 7102, 64, [-10.0, -54.0, -620.0], [400.0, 280.0, 400.0], [0.33, 0.37, 0.34, 1.0], 0.95),
    ("Mountain North-East", 7103, 64, [260.0, -58.0, -520.0], [360.0, 240.0, 360.0], [0.30, 0.35, 0.29, 1.0], 0.95),
    ("Mountain Far North", 7104, 64, [30.0, -66.0, -880.0], [500.0, 320.0, 500.0], [0.38, 0.44, 0.39, 1.0], 1.0),
]

LAKE_RADIUS_X_M = 34.0
LAKE_RADIUS_Z_M = 28.0
LAKE_Y_SCALE = 0.2
LAKE_DROP_M = 0.12  # translation sits this far below the sampled centre height

CAMERA_X = -18.0
CAMERA_Z = 128.0
CAMERA_HEIGHT_ABOVE_GROUND_M = 17.0
# Establishing camera (2026-12-16 calibration): SE shoulder looking NW.
# CAMERA_X/Z above stay as the rock/mote scatter anchor so placements do
# not move; only the camera pose and FOV change.
ESTABLISHING_CAMERA_X = 62.0
ESTABLISHING_CAMERA_Z = 118.0
ESTABLISHING_CAMERA_HEIGHT_ABOVE_GROUND_M = 22.0
ESTABLISHING_CAMERA_TARGET = [-35.0, 12.0, -190.0]
ESTABLISHING_CAMERA_FOV_DEGREES = 50.0

ROCK_COUNT = 90
ROCK_SEED = 9917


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


def find_lake(main: TerrainSpec) -> tuple[float, float, float]:
    """Lowest calm basin in the midground band, from the ported heights.

    Score favours a low centre with a rim that does not rise much above it,
    so the flat lake disc reads as water in a hollow rather than a disc
    speared by a hillside.  Ties keep the first cell in row-major scan.
    """
    resolution = main.params.resolution
    side = resolution + 1
    width_m = LOCAL_SIZE_M * main.scale[0]
    best = None  # (score, world_x, world_z, centre_world_y)
    for row in range(side):
        world_z = main.translation[2] + (row / resolution - 0.5) * width_m
        if not (-95.0 <= world_z <= -15.0):
            continue
        for column in range(side):
            world_x = main.translation[0] + (column / resolution - 0.5) * width_m
            if not (-70.0 <= world_x <= 70.0):
                continue
            centre_y = main.translation[1] + main.heights[row * side + column] * main.scale[1]
            rim = []
            for step in range(8):
                angle = step * math.tau / 8.0
                rim.append(
                    main.world_height_at(
                        world_x + math.cos(angle) * LAKE_RADIUS_X_M,
                        world_z + math.sin(angle) * LAKE_RADIUS_Z_M,
                    )
                )
            rim_max = max(rim)
            rim_mean = sum(rim) / len(rim)
            score = centre_y + 0.65 * max(0.0, rim_max - centre_y) + 0.25 * abs(rim_mean - centre_y)
            if best is None or score < best[0]:
                best = (score, world_x, world_z, centre_y)
    if best is None:  # pragma: no cover - the band always contains cells
        raise RuntimeError("no lake candidate found")
    _, lake_x, lake_z, _ = best
    centre_y = main.world_height_at(lake_x, lake_z)
    return lake_x, lake_z, centre_y


def place_rocks(main: TerrainSpec, lake_x: float, lake_z: float):
    """Deterministic rock placements (SplitMix stream, seeded once).

    Zones: 40% foreground slope between camera and lake, 38% an elliptical
    shore ring just outside the lake, 22% general main-terrain scatter.
    Each rock is a sphere primitive of 0.4-3.0 m diameter, sunk 35% of its
    vertical diameter into the sampled ground.
    """
    rng = SplitMix64(ROCK_SEED ^ 0x5CA77E11)
    placements = []
    attempts = 0
    while len(placements) < ROCK_COUNT and attempts < 20_000:
        attempts += 1
        roll = rng.unit()
        if roll < 0.40:
            world_x = CAMERA_X + (rng.unit() * 2.0 - 1.0) * 95.0
            low = lake_z + LAKE_RADIUS_Z_M + 14.0
            high = CAMERA_Z - 14.0
            world_z = low + rng.unit() * (high - low)
        elif roll < 0.78:
            angle = rng.unit() * math.tau
            factor = 1.08 + rng.unit() * 0.42
            world_x = lake_x + math.cos(angle) * LAKE_RADIUS_X_M * factor
            world_z = lake_z + math.sin(angle) * LAKE_RADIUS_Z_M * factor
        else:
            angle = rng.unit() * math.tau
            radius = math.sqrt(rng.unit()) * 175.0
            world_x = math.cos(angle) * radius
            world_z = math.sin(angle) * radius
        if abs(world_x) > 185.0 or abs(world_z) > 185.0 or world_z < -150.0:
            continue
        ellipse = ((world_x - lake_x) / (LAKE_RADIUS_X_M * 1.03)) ** 2 + (
            (world_z - lake_z) / (LAKE_RADIUS_Z_M * 1.03)
        ) ** 2
        if ellipse < 1.0:
            continue  # keep rocks out of the open water
        diameter = 0.4 + (rng.unit() ** 1.35) * 2.6
        scale_x = diameter / 2.0
        scale_y = scale_x * (0.62 + rng.unit() * 0.38)
        scale_z = scale_x * (0.78 + rng.unit() * 0.44)
        ground_y = main.world_height_at(world_x, world_z)
        # Centre so 35% of the vertical diameter is below ground.
        centre_y = ground_y + scale_y * 0.30
        yaw = rng.unit() * math.tau
        shade = 0.36 + rng.unit() * 0.28
        placements.append(
            {
                "position": [world_x, centre_y, world_z],
                "scale": [scale_x, scale_y, scale_z],
                "rotation": [0.0, math.sin(yaw / 2.0), 0.0, math.cos(yaw / 2.0)],
                "color": [shade, shade * 0.985, shade * 0.94, 1.0],
                "roughness": 0.82 + rng.unit() * 0.16,
            }
        )
    if len(placements) != ROCK_COUNT:  # pragma: no cover - zones always succeed
        raise RuntimeError(f"only placed {len(placements)} of {ROCK_COUNT} rocks")
    return placements


# ---------------------------------------------------------------------------
# Scene JSON builders (shapes copied from projects/AO Test)
# ---------------------------------------------------------------------------


def rounded(values, digits=4):
    return [round(float(v), digits) for v in values]


def entity(identifier: int, name: str, components: dict) -> dict:
    return {
        "id": identifier,
        "name": name,
        "parent": None,
        "visible": True,
        "locked": False,
        "components": components,
    }


def transform(translation, scale=None, rotation=None) -> dict:
    return {
        "type": "transform",
        "properties": {
            "translation": rounded(translation),
            "rotation": rounded(rotation if rotation is not None else [0.0, 0.0, 0.0, 1.0], 6),
            "scale": rounded(scale if scale is not None else [1.0, 1.0, 1.0]),
        },
    }


def material(base_color, metallic=0.0, roughness=0.6, water=False, emissive=None,
             terrain_paint=False) -> dict:
    properties = {
        "baseColor": rounded(base_color),
        "metallic": metallic,
        "roughness": roughness,
        "emissive": list(emissive if emissive is not None else [0.0, 0.0, 0.0]),
        "emissiveFactor": [0.0, 0.0, 0.0],
        "water": water,
        "alphaCutout": False,
        "alphaThreshold": 0.35,
    }
    if terrain_paint:
        # Only the terrain sheets carry the flag; every other material
        # stays byte-identical to before (the field defaults to false).
        properties["terrainPaint"] = True
    return {"type": "material", "properties": properties}


def mesh(primitive: str, terrain: TerrainSpec | None = None) -> dict:
    properties = {
        "asset": None,
        "primitive": primitive,
        "visible": True,
        "castShadow": True,
    }
    if terrain is not None:
        properties["terrainSeed"] = terrain.params.seed
        properties["terrainResolution"] = terrain.params.resolution
        properties["terrainIsland"] = terrain.params.island
    return {"type": "mesh", "properties": properties}


def particles(color, rate, lifetime, speed, spread, gravity_scale, size_m) -> dict:
    return {
        "type": "particles",
        "properties": {
            "enabled": True,
            "color": list(color),
            "ratePerSecond": rate,
            "lifetimeSeconds": lifetime,
            "speedMps": speed,
            "spread": spread,
            "gravityScale": gravity_scale,
            "sizeM": size_m,
        },
    }


# "Emerald Horizons" artistic preset, copied from artistic_presets(),
# with the 2026-12-16 daytime calibration applied to this scene's copy
# only (Rust preset unchanged): fogDensity 0.0006 -> 0.00036 (-40%),
# exposure 1.1 -> 1.0, and sky bottomColor [0.16, 0.26, 0.18] ->
# [0.42, 0.55, 0.48] (toward the fog colour [0.62, 0.74, 0.70], so the
# band seen through any remaining gap behind the main rim reads as haze
# instead of a dark "sea" stripe; this scene has no sea disc entity --
# the band in the capture is the sky-bottom colour in that gap).  The
# manifest render exposure below is likewise 1.0 (was 1.15), matching
# the scene value, because the runtime post pass reads the manifest.
EMERALD_ENVIRONMENT = {
    "sky": {
        "mode": "atmosphere",
        "solidColor": [0.25, 0.55, 0.65],
        "topColor": [0.25, 0.55, 0.65],
        "horizonColor": [0.75, 0.88, 0.72],
        "bottomColor": [0.42, 0.55, 0.48],
        "cloudCoverage": 0.3,
        "atmosphereStrength": 24.0,
        "mieAsymmetry": 0.7,
        "cloudBrightness": 1.05,
        "sunDiscIntensity": 8.0,
        "iblIntensity": 1.0,
    },
    "ambientColor": [0.55, 0.68, 0.55],
    "ambientIntensity": 0.42,
    "exposure": 1.0,
    "toneMapping": "aces",
    "fogColor": [0.62, 0.74, 0.70],
    "fogDensity": 0.00036,
    "fogSkyBlend": 0.35,
    "fogHeightFalloff": 0.05,
    "fogBaseHeight": 0.0,
}


def build_world():
    """Build (scene, manifest, summary) fully in memory.  Pure/deterministic."""
    main = make_spec(
        "Main Terrain",
        MAIN_SEED,
        MAIN_RESOLUTION,
        True,
        [0.0, 0.0, 0.0],
        [MAIN_WIDTH_M / 2.0, MAIN_SCALE_Y, MAIN_WIDTH_M / 2.0],
        [0.20, 0.32, 0.14, 1.0],  # deep green (2026-12-16: darker so the
        # terrainPaint multipliers do not bleach the island pale)
        0.92,
    )
    mountains = [
        make_spec(name, seed, res, False, pos, scale, color, rough)
        for (name, seed, res, pos, scale, color, rough) in MOUNTAINS
    ]

    lake_x, lake_z, lake_ground_y = find_lake(main)
    lake_y = lake_ground_y - LAKE_DROP_M

    camera_ground_y = main.world_height_at(ESTABLISHING_CAMERA_X, ESTABLISHING_CAMERA_Z)
    camera_position = [
        ESTABLISHING_CAMERA_X,
        camera_ground_y + ESTABLISHING_CAMERA_HEIGHT_ABOVE_GROUND_M,
        ESTABLISHING_CAMERA_Z,
    ]
    # Aim NW across the island: lake right of centre, NW peaks above the
    # main rim, foreground terrain filling the lower frame.  From this
    # lower pose (~22 m above local ground, vs ~51 m for the capture
    # camera) the main sheet occludes the sunk mountain sheet edges.
    camera_target = list(ESTABLISHING_CAMERA_TARGET)
    camera_rotation = look_at_quat(camera_position, camera_target)

    # Warm afternoon sun from behind-left of the camera (south-west, high):
    # light travels east, down and north, so the faces the camera sees are lit.
    sun_direction = _norm3((0.45, -0.60, -0.45))
    sun_rotation = quat_from_to((0.0, 0.0, -1.0), sun_direction)

    rocks = place_rocks(main, lake_x, lake_z)

    entities: dict[str, dict] = {}
    next_id = 1

    def add(name, components) -> int:
        nonlocal next_id
        entities[str(next_id)] = entity(next_id, name, components)
        identifier = next_id
        next_id += 1
        return identifier

    add(
        "Main Camera",
        {
            "transform": transform(camera_position, rotation=camera_rotation),
            "camera": {
                "type": "camera",
                "properties": {
                    "projection": "perspective",
                    "verticalFovDegrees": ESTABLISHING_CAMERA_FOV_DEGREES,
                    "near": 0.1,
                    "far": 1200.0,
                    "clearColor": [0.035, 0.047, 0.065, 1.0],
                    "controller": "fixed",
                },
            },
        },
    )
    add(
        "Directional Light",
        {
            "transform": transform([0.0, 0.0, 0.0], rotation=sun_rotation),
            "light": {
                "type": "light",
                "properties": {
                    "lightType": "directional",
                    "color": [1.0, 0.83, 0.60],
                    "intensity": 3.4,
                    "range": 20.0,
                    "castShadow": True,
                },
            },
        },
    )
    add(
        main.name,
        {
            "transform": transform(main.translation, scale=main.scale),
            "mesh": mesh("terrain", main),
            "material": material(main.base_color, roughness=main.roughness, terrain_paint=True),
        },
    )
    for spec in mountains:
        add(
            spec.name,
            {
                "transform": transform(spec.translation, scale=spec.scale),
                "mesh": mesh("terrain", spec),
                "material": material(spec.base_color, roughness=spec.roughness, terrain_paint=True),
            },
        )
    add(
        "Lake",
        {
            "transform": transform(
                [lake_x, lake_y, lake_z],
                scale=[LAKE_RADIUS_X_M, LAKE_Y_SCALE, LAKE_RADIUS_Z_M],
            ),
            "mesh": mesh("cylinder"),
            "material": material([0.10, 0.42, 0.46, 1.0], metallic=0.0, roughness=0.06, water=True),
        },
    )
    for index, rock in enumerate(rocks, start=1):
        add(
            f"Rock {index:02d}",
            {
                "transform": transform(rock["position"], scale=rock["scale"], rotation=rock["rotation"]),
                "mesh": mesh("sphere"),
                "material": material(rock["color"], roughness=round(rock["roughness"], 4)),
            },
        )

    shore_y = main.world_height_at(lake_x - 10.0, lake_z + LAKE_RADIUS_Z_M - 4.0)
    add(
        "Lake Shore Pollen",
        {
            "transform": transform([lake_x - 10.0, shore_y + 2.5, lake_z + LAKE_RADIUS_Z_M - 4.0]),
            "particles": particles([1.0, 0.85, 0.45], 18.0, 3.5, 0.6, 0.85, -0.12, 0.07),
        },
    )
    foreground_y = main.world_height_at(CAMERA_X - 6.0, CAMERA_Z - 18.0)
    add(
        "Foreground Motes",
        {
            "transform": transform([CAMERA_X - 6.0, foreground_y + 1.8, CAMERA_Z - 18.0]),
            "particles": particles([1.0, 0.90, 0.65], 12.0, 3.0, 0.45, 0.9, -0.08, 0.06),
        },
    )

    scene = {
        "schemaVersion": 1,
        "name": "Emerald Horizons",
        "entities": entities,
        "nextEntityId": next_id,
        "environment": EMERALD_ENVIRONMENT,
    }
    manifest = {
        "schemaVersion": 1,
        "name": "Emerald Horizons",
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
            # Aligned to the calibrated scene exposure (1.0): the
            # runtime post pass reads this manifest value.
            "exposure": 1.0,
            "bloom": False,
            "bloomThreshold": 0.8,
            "bloomIntensity": 0.6,
            "ambientOcclusion": True,
            "ambientOcclusionRadius": 2.0,
        },
        "inputMap": {"version": 1, "actions": []},
    }

    # Internal consistency checks (cheap; orientations and ids).
    forward = quat_rotate(camera_rotation, (0.0, 0.0, -1.0))
    wanted = _norm3(tuple(camera_target[i] - camera_position[i] for i in range(3)))
    assert _dot(forward, wanted) > 0.999, "camera quaternion does not face the lake"
    lit = quat_rotate(sun_rotation, (0.0, 0.0, -1.0))
    assert _dot(lit, sun_direction) > 0.999, "sun quaternion does not match its direction"
    assert [int(key) for key in entities] == list(range(1, next_id))
    assert scene["nextEntityId"] == next_id

    summary = {
        "entity_count": len(entities),
        "camera_position": camera_position,
        "camera_target": camera_target,
        "lake_center": [lake_x, lake_y, lake_z],
        "lake_ground_y": lake_ground_y,
        "main_peak_world_y": main.peak_world_y,
        "mountain_peaks": [(spec.name, spec.peak_world_y) for spec in mountains],
        "rock_count": len(rocks),
    }
    return scene, manifest, summary


def assert_main_heightfield_deterministic() -> None:
    params = TerrainParams(MAIN_SEED, MAIN_RESOLUTION, LOCAL_SIZE_M, LOCAL_MOUNTAIN_HEIGHT_M, True)
    first = generate_heightfield(params)
    second = generate_heightfield(params)
    assert first == second, "main heightfield is not deterministic for a fixed seed"


def canonical_hash(scene: dict) -> str:
    payload = json.dumps(scene, sort_keys=True, ensure_ascii=False).encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def print_summary(summary: dict, scene_hash: str, target: Path | None) -> None:
    print(f"Emerald Horizons showcase world: {summary['entity_count']} entities")
    print("  by kind: camera 1, directional light 1, terrain 5 (1 main + 4 mountains),")
    print(
        f"           lake cylinder 1, rocks (sphere) {summary['rock_count']}, particles 2"
    )
    cam = summary["camera_position"]
    tgt = summary["camera_target"]
    print(f"  camera at [{cam[0]:.2f}, {cam[1]:.2f}, {cam[2]:.2f}] aimed at [{tgt[0]:.2f}, {tgt[1]:.2f}, {tgt[2]:.2f}]")
    lake = summary["lake_center"]
    print(
        f"  lake centre [{lake[0]:.2f}, {lake[1]:.2f}, {lake[2]:.2f}] "
        f"(sampled ground {summary['lake_ground_y']:.2f} m, minus {LAKE_DROP_M} m offset)"
    )
    print(f"  main terrain peak (world): {summary['main_peak_world_y']:.2f} m")
    for name, peak in summary["mountain_peaks"]:
        print(f"  {name} peak (world): {peak:.2f} m")
    print(f"  scene sha256 (canonical): {scene_hash}")
    print("  determinism check: PASS (heightfield regenerated identically; placements from one seeded stream)")
    if target is not None:
        print(f"  written to {target}")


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


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="build twice in memory, compare hashes, write nothing")
    parser.add_argument("--output-root", type=Path, default=DEFAULT_TARGET, help="project directory to write (default: projects/Emerald Horizons)")
    args = parser.parse_args(argv)

    assert_main_heightfield_deterministic()
    scene, manifest, summary = build_world()
    scene_hash = canonical_hash(scene)

    if args.check:
        scene2, manifest2, summary2 = build_world()
        hash2 = canonical_hash(scene2)
        assert scene == scene2 and manifest == manifest2 and summary == summary2, "rebuild differs from first build"
        assert scene_hash == hash2, f"canonical hash mismatch: {scene_hash} != {hash2}"
        # Round-trip the JSON text too, so a serialisation surprise fails here.
        assert json.loads(json.dumps(scene)) == scene
        assert json.loads(json.dumps(manifest)) == manifest
        print_summary(summary, scene_hash, None)
        print("  --check: second build identical (scene == scene, manifest == manifest, hashes equal)")
        return 0

    target = write_project(args.output_root, scene, manifest)
    print_summary(summary, scene_hash, target)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
