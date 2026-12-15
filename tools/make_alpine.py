"""Build the "Alpine" CUBES world template (TASKS 3.4-3).

    python tools/make_alpine.py
    python tools/make_alpine.py --check

Writes projects/Alpine (project.vela.json + scenes/main.velascene, empty
assets/ and scripts/).  Pure Python generation via world_template_common.py;
no external assets, no Lua, no cargo/GPU.  Visual verification is owed once
GPU/editor time is permitted.

Layout (camera looks north-west from just south of the tarn)
----------------------------------------------------------------
* Terrain: one non-island sheet, seed 20261219, resolution 96,
  640 x 640 m, Y-scale 175 with a -4 m translation (at most ~69 m of
  relief).  The material carries ``terrainPaint`` (Emerald convention):
  the shader-side paint brightens flat ground near the top of the
  sheet's height band toward snow (a fixed multiplier of the authored
  colour, terrain_paint.rs) and tints steeps toward rock -- so snow
  arrives from the flag, not from any texture.
  Diagnosis (2026-12-16, measured in-generator): the shader's
  sheet-normalised height is ``(worldY - baseY) / (scaleY * 0.42)``,
  i.e. the generated height / 0.42, independent of the Y scale.  On
  this sheet that value spans 0.21-0.81 (median 0.56, peak world
  55.65 m over the 73.5 m canonical range) -- it never reaches the
  0.90-1.0 snow band, so the snow multiplier NEVER fires here; the
  all-white capture was the old bright authored base
  [0.40, 0.46, 0.34] (chosen "so snow lands near white", which made
  ordinary ground pale) plus the rock-tint multiplier's blue lift on
  slopes plus Misty Mountains fog.  The authored base is therefore
  now a darker blue-grey-green [0.18, 0.27, 0.24]: valleys read dark,
  steeps/high ground take the blue-grey rock tint, and nothing reads
  snow-white.  (A true snowline on this sheet would need generated
  heights >= 0.90 of canonical -- a terrain/renderer change, out of
  scope for this calibration slice.)
* Tarn: a flattened cylinder in a low basin found by scanning the
  ported heightfield (Emerald's ``find_lake`` scoring: low centre, rim
  not much higher), water material, Emerald's lake encoding.
* Cabin cluster: a "Cabin Cluster" root under three grouped cabins
  (house recipe from world_template_common.add_house) on the tarn
  shore side, timber walls, dark and snow-pale roofs mixed, framed
  doors, and emissive amber windows (emissive-only: exactly one
  directional light in the whole template, per the template rules --
  no point lights).
* Pines: 12 pines -- trunk cylinder plus 3 stacked squashed canopy
  spheres (cone-ish tiers) each, canopy materials flagged
  ``sway: true`` (the foliage convention), trunks unflagged.
* Rocks: 14 sphere rocks sunk Emerald-style into the sampled ground.

Preset: "Misty Mountains" (cool atmosphere sky, high cloud cover,
the densest fog of the daylight presets) -- the alpine read, numbers
copied from artistic_presets().

Counts (asserted; planned = actual by construction):
108 entities = camera 1 + directional light 1 + terrain 1 + tarn 1 +
pines 61 (root + 12 x (root + trunk + 3 canopies)) + cabin cluster 28
(root + 3 x (root + body + 2 roof slabs + ridge + door + 2 windows +
chimney)) + rocks 15 (root + 14).  Water materials: 1 (tarn).
Sway materials: 36 (pine canopies).  Terrain-paint materials: 1.
"""

from __future__ import annotations

import argparse
import math
import random
from pathlib import Path

import world_template_common as wt

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TARGET = ROOT / "projects" / "Alpine"
PROJECT_NAME = "Alpine"
PRESET = "Misty Mountains"

TERRAIN_SEED = 20261219
TERRAIN_RESOLUTION = 96
TERRAIN_WIDTH_M = 640.0
TERRAIN_Y_SCALE = 175.0
TERRAIN_Y = -4.0
RNG_SEED = 20770119

TARN_RADIUS_X_M = 30.0
TARN_RADIUS_Z_M = 24.0
TARN_Y_SCALE = 0.2
TARN_DROP_M = 0.12

PINE_COUNT = 12
CABIN_COUNT = 3
ROCK_COUNT = 14


def find_tarn(spec: wt.TerrainSpec):
    """Lowest calm basin in the north-midground band (Emerald's scoring)."""
    best = None  # (score, x, z, centre_y)
    half = spec.width_m / 2.0
    step = 8.0
    x = -170.0
    while x <= 170.0:
        z = -190.0
        while z <= -30.0:
            if abs(x) <= half and abs(z) <= half:
                centre_y = spec.world_height_at(x, z)
                rim = []
                for k in range(8):
                    angle = k * math.tau / 8.0
                    rim.append(spec.world_height_at(
                        x + math.cos(angle) * TARN_RADIUS_X_M,
                        z + math.sin(angle) * TARN_RADIUS_Z_M))
                rim_max, rim_mean = max(rim), sum(rim) / len(rim)
                score = centre_y + 0.65 * max(0.0, rim_max - centre_y) + 0.25 * abs(rim_mean - centre_y)
                if best is None or score < best[0]:
                    best = (score, x, z, centre_y)
            z += step
        x += step
    if best is None:
        raise RuntimeError("no tarn basin found")
    _, tx, tz, _ = best
    return tx, tz, spec.world_height_at(tx, tz)


def scatter(rng, spec, count, placed, min_sep, accept):
    """Seeded rejection scatter: accept(x, z, ground_y) -> bool."""
    out = []
    blockers = list(placed)
    attempts = 0
    while len(out) < count and attempts < 6000:
        attempts += 1
        x = rng.uniform(-250.0, 250.0)
        z = rng.uniform(-250.0, 200.0)
        ground_y = spec.world_height_at(x, z)
        if not accept(x, z, ground_y):
            continue
        if any(math.hypot(x - bx, z - bz) < min_sep for bx, bz in blockers):
            continue
        out.append((x, z, ground_y))
        blockers.append((x, z))
    if len(out) != count:
        raise RuntimeError(f"only scattered {len(out)} of {count} spots")
    return out


def build_world():
    rng = random.Random(RNG_SEED)
    spec = wt.make_spec(
        "Main Terrain", TERRAIN_SEED, TERRAIN_RESOLUTION, False,
        [0.0, TERRAIN_Y, 0.0],
        [TERRAIN_WIDTH_M / 2.0, TERRAIN_Y_SCALE, TERRAIN_WIDTH_M / 2.0],
        [0.18, 0.27, 0.24, 1.0],  # darker blue-grey-green rock/grass
        # (2026-12-16: was bright meadow [0.40, 0.46, 0.34]; see docstring)
        0.95,
    )
    tarn_x, tarn_z, tarn_ground_y = find_tarn(spec)
    tarn_y = tarn_ground_y - TARN_DROP_M

    b = wt.Builder()
    stats = {"pines": 0, "cabins": 0, "rocks": 0, "sway": 0, "water": 0}

    # -- Camera: closer/lower south of the tarn (2026-12-16), looking
    # north-west at the cabin cluster: Cabins 01/02 ~58-79 m ahead-left,
    # tarn ~95 m centre-right, Cabin 03 beyond it.  (Was the high
    # south-east shoulder at (96, +138) with cabins 125-250 m away,
    # reading as tiny dollhouses.) --
    cam_x, cam_z = 95.0, 65.0
    cam_y = spec.world_height_at(cam_x, cam_z) + 12.0
    camera_position = [cam_x, cam_y, cam_z]
    camera_target = [tarn_x - 24.0, tarn_y + 11.0, tarn_z + 10.0]
    camera_rotation = wt.look_at_quat(camera_position, camera_target)

    # High, slightly cool sun from behind the camera's left (south-west).
    sun_direction = wt._norm3((0.35, -0.72, -0.40))
    sun_rotation = wt.quat_from_to((0.0, 0.0, -1.0), sun_direction)

    b.add("Main Camera", {
        "transform": wt.transform(camera_position, rotation=camera_rotation),
        "camera": wt.camera_comp(fov=58.0, far=1800.0),
    })
    b.add("Directional Light", {
        "transform": wt.transform([0.0, 0.0, 0.0], rotation=sun_rotation),
        "light": wt.light_comp([1.0, 0.90, 0.78], intensity=3.0),
    })
    b.add(spec.name, {
        "transform": wt.transform(spec.translation, scale=spec.scale),
        "mesh": wt.mesh_comp("terrain", terrain=spec),
        "material": wt.material_comp(spec.base_color, roughness=spec.roughness,
                                     terrain_paint=True),
    })

    # -- Tarn (Emerald lake encoding). -----------------------------------------
    b.add("Alpine Tarn", {
        "transform": wt.transform([tarn_x, tarn_y, tarn_z],
                                  scale=(TARN_RADIUS_X_M, TARN_Y_SCALE, TARN_RADIUS_Z_M)),
        "mesh": wt.mesh_comp("cylinder"),
        "material": wt.material_comp([0.22, 0.42, 0.52, 1.0], roughness=0.08, water=True),
    })
    stats["water"] += 1

    # -- Cabin cluster on the south-east shore side of the tarn. --------------
    timber = wt.material_comp([0.34, 0.22, 0.13, 1.0], roughness=0.95)
    timber_dark = wt.material_comp([0.22, 0.14, 0.09, 1.0], roughness=0.97)
    roof_dark = wt.material_comp([0.20, 0.20, 0.24, 1.0], roughness=0.9)
    roof_snow = wt.material_comp([0.72, 0.75, 0.80, 1.0], roughness=0.85)
    cabin_window = wt.material_comp([1.0, 0.60, 0.18, 1.0], roughness=0.4,
                                    emissive=(3.0, 1.7, 0.6))
    cluster_root = b.add_group("Cabin Cluster", translation=(0.0, 0.0, 0.0))
    cabin_spots = scatter(
        rng, spec, CABIN_COUNT, placed=[(tarn_x, tarn_z)], min_sep=15.0,
        accept=lambda x, z, gy: (
            math.hypot(x - tarn_x, z - tarn_z) < 105.0
            and math.hypot(x - tarn_x, z - tarn_z) > 42.0
            and gy > tarn_y + 1.5
            and spec.slope_at(x, z) < 0.35))
    for i, (x, z, ground_y) in enumerate(cabin_spots):
        label = f"Cabin {i + 1:02d}"
        yaw = wt.yaw_degrees_toward(tarn_x - x, tarn_z - z) + rng.uniform(-16.0, 16.0)
        wt.add_house(
            b, cluster_root, label, (x, ground_y - 0.25, z), yaw,
            width=rng.uniform(5.2, 6.8), height=rng.uniform(3.4, 4.4),
            depth=rng.uniform(4.8, 6.0),
            wall_mat=timber, roof_mat=roof_snow if i == 1 else roof_dark,
            door_mat=timber_dark, window_mat=cabin_window, window_count=2,
            chimney=True, door_mat_dark=timber_dark)
        stats["cabins"] += 1

    # -- Pines: trunk + three stacked squashed canopy spheres. ------------------
    trunk_mat = wt.material_comp([0.30, 0.20, 0.12, 1.0], roughness=0.97)
    pine_mats = [
        wt.material_comp([0.13, 0.30, 0.14, 1.0], roughness=0.95, sway=True),
        wt.material_comp([0.17, 0.36, 0.16, 1.0], roughness=0.95, sway=True),
    ]
    pine_spots = scatter(
        rng, spec, PINE_COUNT,
        placed=[(x, z) for x, z, _ in cabin_spots] + [(tarn_x, tarn_z)],
        min_sep=13.0,
        accept=lambda x, z, gy: (
            gy > tarn_y + 1.0
            and math.hypot(x - tarn_x, z - tarn_z) > 40.0
            and spec.slope_at(x, z) < 0.6))
    pines_root = b.add_group("Pines", translation=(0.0, 0.0, 0.0))
    for i, (x, z, ground_y) in enumerate(pine_spots):
        label = f"Pine {i + 1:02d}"
        pine = b.add_group(label, translation=(x, ground_y - 0.3, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=pines_root)
        trunk_h = rng.uniform(3.2, 4.4)
        b.add_solid(f"{label} Trunk", pine, (0.0, trunk_h / 2.0, 0.0),
                    (0.44, trunk_h, 0.44), trunk_mat, primitive="cylinder")
        tiers = [(4.8, 2.3, 3.1), (3.7, 2.0, 4.5), (2.6, 1.8, 5.8)]
        for j, (diam, thick, cy) in enumerate(tiers, start=1):
            b.add_solid(f"{label} Canopy {j}", pine,
                        (rng.uniform(-0.15, 0.15), cy, rng.uniform(-0.15, 0.15)),
                        (diam, thick, diam), pine_mats[(i + j) % 2],
                        primitive="sphere")
            stats["sway"] += 1
        stats["pines"] += 1

    # -- Rocks. -------------------------------------------------------------------
    rock_mat = wt.material_comp([0.40, 0.41, 0.44, 1.0], roughness=0.96)
    rock_mat_2 = wt.material_comp([0.32, 0.33, 0.37, 1.0], roughness=0.97)
    rocks_root = b.add_group("Rocks", translation=(0.0, 0.0, 0.0))
    rock_spots = scatter(
        rng, spec, ROCK_COUNT, placed=[], min_sep=9.0,
        accept=lambda x, z, gy: (
            gy > tarn_y + 0.5
            and math.hypot(x - tarn_x, z - tarn_z) > 38.0))
    for (x, z, ground_y) in rock_spots:
        diameter = rng.uniform(0.9, 3.4)
        size_y = diameter * rng.uniform(0.5, 0.8)
        centre_y = ground_y + (size_y / 2.0) * 0.30  # Emerald sink formula
        idx = stats["rocks"] + 1
        b.add_solid(f"Rock {idx:02d}", rocks_root, (x, centre_y, z),
                    (diameter, size_y, diameter * rng.uniform(0.7, 1.1)),
                    rock_mat if idx % 2 else rock_mat_2, primitive="sphere",
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)))
        stats["rocks"] += 1

    scene = {
        "schemaVersion": 1,
        "name": PROJECT_NAME,
        "entities": b.entities,
        "nextEntityId": b._next_id,
        "environment": wt.ENVIRONMENTS[PRESET],
    }
    counts = wt.validate_scene(scene, PROJECT_NAME)
    assert counts["terrain"] == 1 and counts["terrain_paint"] == 1
    assert counts["water_material"] == 1 == stats["water"]
    assert counts["sway_material"] == PINE_COUNT * 3 == stats["sway"]
    assert stats["cabins"] == CABIN_COUNT and stats["pines"] == PINE_COUNT
    assert stats["rocks"] == ROCK_COUNT
    expected = 4 + 61 + 28 + 15
    assert len(scene["entities"]) == expected, (len(scene["entities"]), expected)
    forward = wt.q_rotate(camera_rotation, (0.0, 0.0, -1.0))
    wanted = wt._norm3(tuple(camera_target[i] - camera_position[i] for i in range(3)))
    assert wt._dot(forward, wanted) > 0.999
    lit = wt.q_rotate(sun_rotation, (0.0, 0.0, -1.0))
    assert wt._dot(lit, sun_direction) > 0.999 and lit[1] < 0

    summary = [
        f"terrain: seed {TERRAIN_SEED}, resolution {TERRAIN_RESOLUTION}, "
        f"{TERRAIN_WIDTH_M:.0f} m non-island, Y-scale {TERRAIN_Y_SCALE}, "
        f"peak {spec.peak_world_y:.2f} m, translation y {TERRAIN_Y}, terrainPaint on",
        f"tarn: centre ({tarn_x:.1f}, {tarn_z:.1f}), top y {tarn_y + TARN_Y_SCALE:.2f} m "
        f"(sampled ground {tarn_ground_y:.2f} m minus {TARN_DROP_M} m offset)",
        f"content: cabins {stats['cabins']} (emissive windows), pines "
        f"{stats['pines']} (canopy spheres {stats['sway']} sway), rocks {stats['rocks']}",
        f"camera at {[round(v, 2) for v in camera_position]} aimed at "
        f"{[round(v, 2) for v in camera_target]}",
    ]
    # Manifest render exposure aligned to the scene exposure (1.0;
    # the runtime post pass reads the manifest value, previously 1.15).
    return scene, wt.build_manifest(PROJECT_NAME, exposure=1.0), summary


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true",
                        help="build twice in memory, compare hashes, write nothing")
    parser.add_argument("--output-root", type=Path, default=DEFAULT_TARGET)
    args = parser.parse_args(argv)

    scene, manifest, summary = build_world()
    scene_hash = wt.canonical_hash(scene)
    if args.check:
        scene2, manifest2, _ = build_world()
        assert scene == scene2 and manifest == manifest2
        assert scene_hash == wt.canonical_hash(scene2)
        wt.print_template_summary(PROJECT_NAME, PRESET, scene, summary, scene_hash, None)
        print("  --check: second build identical (scene == scene, hashes equal)")
        return 0
    target = wt.write_project(args.output_root, scene, manifest)
    wt.print_template_summary(PROJECT_NAME, PRESET, scene, summary, scene_hash, target)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
