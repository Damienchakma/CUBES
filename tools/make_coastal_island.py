"""Build the "Coastal Island" CUBES world template (TASKS 3.4-1).

    python tools/make_coastal_island.py
    python tools/make_coastal_island.py --check

Writes projects/Coastal Island (project.vela.json + scenes/main.velascene,
empty assets/ and scripts/).  No external assets, no Lua, no cargo/GPU:
pure Python generation on the shared helpers in world_template_common.py
(terrain port, component shapes and preset copied from the Emerald
Horizons generator / engine presets).  Visual verification (loading and
rendering the template) is owed once GPU/editor time is permitted.

Layout (camera looks north, toward -Z, from over the south sea)
----------------------------------------------------------------
* Terrain: one island sheet, seed 20261217, resolution 96, 340 x 340 m,
  Y-scale 40 with a -1.5 m translation (at most ~15 m of relief above the
  sea).  Authored base colour is a sandy green; the material carries
  ``terrainPaint`` (the Emerald convention), so the shader darkens the
  low shore band toward its grass multiplier and tints steep/high ground
  toward rock over the authored colour.
* Sea: Emerald encodes its lake as a flattened cylinder mesh
  (``primitive: cylinder``, scale = radii, material ``water: true``).
  The sea mirrors that encoding at sea level: a flattened cylinder of
  radius 420 m whose top face is SEA_TOP = 0.2 m.  It additionally
  carries the engine's native ``waterVolume`` component
  (center [0, 0], radius 420, level = SEA_TOP) so gameplay swimming
  depth (``WaterVolumeComponent::depth_at``) sees the same surface the
  renderer draws.
* Sand shore ring: a flattened sand-coloured cylinder disc whose radius
  is found in-generator by walking 16 compass rays over the ported
  heightfield to the shoreline (first sample below sea level) and taking
  the maximum, plus 8 m.  Its top sits 0.25 m above the sea, so the disc
  emerges exactly where the terrain dips under it -- a beach ring whose
  width follows the irregular shoreline.
* Village: a "Coastal Village" root with 5 grouped houses (house root +
  body, two roof slabs, ridge, door, 2 windows, chimney on houses 1/3/5),
  placed by seeded scatter on ground above the sea with low slope,
  yawed roughly toward the island centre/sea.  Whitewash/pastel walls,
  terracotta and teal roofs, flat colours only.
* Pier: a "Pier" group on the south shore -- 8 deck plank boxes running
  from the beach out over the water at sea level + 0.9 m, on 6 post
  cylinders sunk into the sea bed.
* Palms: 9 palms (tilted trunk cylinder + 3 squashed canopy spheres each,
  canopy materials flagged ``sway: true`` per the foliage convention;
  trunks unflagged), scattered on dry low-slope ground near the shore.
* Rocks: 14 sphere rocks sunk 35% of their height into the sampled
  ground (Emerald's formula), three of them wading in the shallows.

Counts (asserted in the self-check; planned = actual by construction):
125 entities = camera 1 + directional light 1 + terrain 1 + sea 1 +
sand ring 1 + village subtree 44 (root + 5 houses x 8 parts + house
roots + 3 chimneys) + pier 15 (root + 8 planks + 6 posts) + palms 46
(root + 9 x (root + trunk + 3 canopies)) + rocks 15 (root + 14).
Water materials: 1 (the sea).  Sway materials: 27 (palm canopies).
"""

from __future__ import annotations

import argparse
import json
import math
import random
from pathlib import Path

import world_template_common as wt

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TARGET = ROOT / "projects" / "Coastal Island"
PROJECT_NAME = "Coastal Island"
PRESET = "Oceanic World"

TERRAIN_SEED = 20261217
TERRAIN_RESOLUTION = 96
TERRAIN_WIDTH_M = 340.0
TERRAIN_Y_SCALE = 40.0
TERRAIN_Y = -1.5
SEA_TOP_Y = 0.2            # top face of the sea cylinder (world metres)
SEA_RADIUS_M = 420.0
SEA_Y_SCALE = 0.3          # half-thickness of the flattened cylinder
SAND_LIFT_M = 0.25         # sand disc top above the sea top

HOUSE_COUNT = 5
PALM_COUNT = 9
ROCK_COUNT = 14
PLANK_COUNT = 8
POST_COUNT = 6
RNG_SEED = 20770117


def shoreline_radius(spec: wt.TerrainSpec, top_y: float) -> float:
    """Largest shoreline distance over 16 compass rays (sampled port)."""
    half = spec.width_m / 2.0
    best = 0.0
    for step in range(16):
        angle = step * math.tau / 16.0
        dx, dz = math.cos(angle), math.sin(angle)
        last_dry = 0.0
        r = 4.0
        while r < half * 1.35:
            if spec.world_height_at(dx * r, dz * r) < top_y:
                break
            last_dry = r
            r += 4.0
        best = max(best, last_dry)
    return best


def scatter_on_land(rng, spec, count, min_ground_y, max_slope, radius, placed, min_sep):
    """Seeded rejection scatter over the island; returns [(x, z, ground_y)]."""
    out = []
    blockers = list(placed)
    attempts = 0
    while len(out) < count and attempts < 4000:
        attempts += 1
        angle = rng.uniform(0.0, math.tau)
        r = radius[0] + rng.uniform(0.0, 1.0) ** 0.7 * (radius[1] - radius[0])
        x, z = math.cos(angle) * r, math.sin(angle) * r
        ground_y = spec.world_height_at(x, z)
        if ground_y < min_ground_y:
            continue
        if spec.slope_at(x, z) > max_slope:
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
        "Main Terrain", TERRAIN_SEED, TERRAIN_RESOLUTION, True,
        [0.0, TERRAIN_Y, 0.0],
        [TERRAIN_WIDTH_M / 2.0, TERRAIN_Y_SCALE, TERRAIN_WIDTH_M / 2.0],
        [0.42, 0.36, 0.10, 1.0],  # warm sand-green authored base for
        # terrainPaint. Iteration 3 (2026-12-16): was [0.48, 0.40, 0.18] --
        # authored x rock multiplier [1.2, 0.79, 1.5] gave steep flanks
        # [0.576, 0.316, 0.270] (B/G 0.85, pink-salmon), and Oceanic fog
        # [0.60, 0.78, 0.85] at ~180 m pushed B/G to 0.91. The new blue
        # channel (0.18 -> 0.10) gives rock [0.504, 0.284, 0.150]
        # (B/G 0.53, fogged 0.67) and valley grass x [0.53, 0.81, 0.75]
        # [0.223, 0.292, 0.075]; R/G also deepens slightly so the grass
        # area reads less pale.
        0.95,
    )
    shore_r = shoreline_radius(spec, SEA_TOP_Y)
    sand_radius = shore_r + 8.0

    b = wt.Builder()
    stats = {"houses": 0, "palms": 0, "rocks": 0, "sway": 0, "water": 0}

    # -- Camera: closer/lower over the south sea (2026-12-16), looking
    # north across the island with the pier deck as a foreground leading
    # line (pier end ~(14, sea+0.9, 159) is ~18 m ahead-below frame
    # centre; houses/palms sit mid-frame, island fills the width). --
    cam_x, cam_z = 16.0, 176.0
    cam_ground = spec.world_height_at(cam_x, cam_z)  # under the sea sheet edge; floor at sea
    cam_y = max(cam_ground, SEA_TOP_Y) + 7.5
    camera_position = [cam_x, cam_y, cam_z]
    camera_target = [-4.0, SEA_TOP_Y + 3.2, -50.0]
    camera_rotation = wt.look_at_quat(camera_position, camera_target)

    # Warm afternoon sun from behind-left of the camera (Emerald geometry).
    sun_direction = wt._norm3((0.45, -0.60, -0.45))
    sun_rotation = wt.quat_from_to((0.0, 0.0, -1.0), sun_direction)

    b.add("Main Camera", {
        "transform": wt.transform(camera_position, rotation=camera_rotation),
        "camera": wt.camera_comp(fov=60.0, far=1500.0),
    })
    b.add("Directional Light", {
        "transform": wt.transform([0.0, 0.0, 0.0], rotation=sun_rotation),
        "light": wt.light_comp([1.0, 0.85, 0.65], intensity=3.4),
    })

    # -- Terrain sheet. -----------------------------------------------------
    b.add(spec.name, {
        "transform": wt.transform(spec.translation, scale=spec.scale),
        "mesh": wt.mesh_comp("terrain", terrain=spec),
        "material": wt.material_comp(spec.base_color, roughness=spec.roughness,
                                     terrain_paint=True),
    })

    # -- Sea (Emerald-style flattened cylinder + native water volume). ------
    sea = b.add("Sea", {
        "transform": wt.transform([0.0, SEA_TOP_Y - SEA_Y_SCALE, 0.0],
                                  scale=(SEA_RADIUS_M, SEA_Y_SCALE, SEA_RADIUS_M)),
        "mesh": wt.mesh_comp("cylinder"),
        "material": wt.material_comp([0.08, 0.38, 0.48, 1.0], roughness=0.06, water=True),
        "waterVolume": wt.water_volume_comp([0.0, 0.0], SEA_RADIUS_M, SEA_TOP_Y),
    })
    stats["water"] += 1
    # castShadow above mirrors Emerald's lake (mesh default true).

    # -- Sand shore ring disc. ----------------------------------------------
    sand_top = SEA_TOP_Y + SAND_LIFT_M
    b.add("Sand Shore Ring", {
        "transform": wt.transform([0.0, sand_top - 0.3, 0.0],
                                  scale=(sand_radius, 0.3, sand_radius)),
        "mesh": wt.mesh_comp("cylinder"),
        # Deep warm sand. terrain_paint=False explicit: this is a cylinder
        # disc, not terrain (validate/checker require terrainPaint on
        # terrain sheets only, so the rock multiplier never touches it).
        # Iteration 3 (2026-12-16): was [0.64, 0.50, 0.27] (B/G 0.54,
        # R/B 2.37); blue down to 0.20 gives B/G 0.43, R/B 3.10 -- the
        # peachy read under the warm sun [1.0, 0.85, 0.65] + Oceanic
        # ambient/fog shifts golden-tan instead of pink.
        "material": wt.material_comp([0.62, 0.47, 0.20, 1.0], roughness=0.98,
                                     terrain_paint=False),
    })

    # -- Village houses. ------------------------------------------------------
    wall_mats = [
        wt.material_comp([0.82, 0.78, 0.68, 1.0], roughness=0.9),   # whitewash
        wt.material_comp([0.76, 0.64, 0.48, 1.0], roughness=0.92),  # sand plaster
        wt.material_comp([0.62, 0.70, 0.66, 1.0], roughness=0.9),   # pale harbour green
        wt.material_comp([0.85, 0.72, 0.58, 1.0], roughness=0.92),
        wt.material_comp([0.70, 0.66, 0.60, 1.0], roughness=0.9),
    ]
    roof_mats = [
        wt.material_comp([0.62, 0.30, 0.16, 1.0], roughness=0.88),  # terracotta
        wt.material_comp([0.16, 0.38, 0.40, 1.0], roughness=0.85),  # teal
        wt.material_comp([0.55, 0.34, 0.18, 1.0], roughness=0.88),
    ]
    door_mat = wt.material_comp([0.30, 0.19, 0.10, 1.0], roughness=0.9)
    window_mat = wt.material_comp([1.0, 0.78, 0.42, 1.0], roughness=0.4,
                                  emissive=(0.9, 0.55, 0.18))
    house_spots = scatter_on_land(
        rng, spec, HOUSE_COUNT, min_ground_y=SEA_TOP_Y + 1.4, max_slope=0.38,
        radius=(18.0, 88.0), placed=[], min_sep=17.0)
    village = b.add_group("Coastal Village", translation=(0.0, 0.0, 0.0))
    for i, (x, z, ground_y) in enumerate(house_spots):
        label = f"House {i + 1:02d}"
        # Face roughly toward the island centre (inland street side).
        yaw = wt.yaw_degrees_toward(-x, -z) + rng.uniform(-14.0, 14.0)
        wt.add_house(
            b, village, label, (x, ground_y - 0.25, z), yaw,
            width=rng.uniform(5.0, 6.6), height=rng.uniform(3.4, 4.6),
            depth=rng.uniform(4.8, 6.2),
            wall_mat=wall_mats[i % len(wall_mats)],
            roof_mat=roof_mats[i % len(roof_mats)],
            door_mat=door_mat, window_mat=window_mat, window_count=2,
            chimney=(i % 2 == 0), door_mat_dark=door_mat)
        stats["houses"] += 1

    # -- Pier on the south shore, running out to sea (+Z). ------------------
    pier_root_x = 14.0
    # Walk south from inside the island until the sampled ground dips under
    # the sea: that is the pier root; the deck starts 12 m inland of it.
    shore_z = None
    z = 30.0
    while z < 165.0:
        if spec.world_height_at(pier_root_x, z) < SEA_TOP_Y:
            shore_z = z
            break
        z += 2.0
    if shore_z is None:
        raise RuntimeError("no south shoreline found for the pier")
    pier_y = SEA_TOP_Y + 0.9
    pier = b.add_group("Pier", translation=(pier_root_x, pier_y, shore_z - 12.0))
    deck_mat = wt.material_comp([0.42, 0.30, 0.17, 1.0], roughness=0.95)
    post_mat = wt.material_comp([0.30, 0.20, 0.12, 1.0], roughness=0.97)
    for i in range(PLANK_COUNT):
        local_z = 2.0 + i * 3.4
        b.add_solid(f"Pier Deck Plank {i + 1}", pier, (0.0, 0.0, local_z),
                    (4.2, 0.18, 3.1), deck_mat)
    for i in range(POST_COUNT):
        local_z = 3.0 + (i // 2) * 7.0
        local_x = -1.7 if i % 2 == 0 else 1.7
        # Posts hang from the deck down into the sea bed (local -Y).
        b.add_solid(f"Pier Post {i + 1}", pier, (local_x, -1.6, local_z),
                    (0.28, 3.4, 0.28), post_mat, primitive="cylinder")

    # -- Palms. ---------------------------------------------------------------
    trunk_mat = wt.material_comp([0.45, 0.34, 0.20, 1.0], roughness=0.97)
    canopy_mat = wt.material_comp([0.18, 0.42, 0.16, 1.0], roughness=0.9, sway=True)
    canopy_mat_2 = wt.material_comp([0.24, 0.48, 0.18, 1.0], roughness=0.9, sway=True)
    palm_spots = scatter_on_land(
        rng, spec, PALM_COUNT, min_ground_y=SEA_TOP_Y + 0.8, max_slope=0.5,
        radius=(26.0, shore_r - 12.0),
        placed=[(x, z) for x, z, _ in house_spots], min_sep=13.0)
    palms_root = b.add_group("Palms", translation=(0.0, 0.0, 0.0))
    for i, (x, z, ground_y) in enumerate(palm_spots):
        label = f"Palm {i + 1:02d}"
        yaw = rng.uniform(0.0, 360.0)
        palm = b.add_group(label, translation=(x, ground_y - 0.3, z),
                           rotation=wt.q_euler(yaw_deg=yaw), parent=palms_root)
        trunk_h = rng.uniform(5.2, 7.4)
        lean = rng.uniform(5.0, 12.0) * rng.choice([-1.0, 1.0])
        trunk_q = wt.q_euler(roll_deg=lean)
        trunk_centre = wt.q_rotate(trunk_q, (0.0, trunk_h / 2.0, 0.0))
        b.add_solid(f"{label} Trunk", palm, trunk_centre, (0.42, trunk_h, 0.42),
                    trunk_mat, primitive="cylinder", rotation=trunk_q)
        top = wt.q_rotate(trunk_q, (0.0, trunk_h + 0.5, 0.0))
        canopy_offsets = [(0.0, 0.35, 0.0), (-1.5, -0.15, 0.4), (1.4, -0.05, -0.5)]
        canopy_sizes = [(3.6, 1.5, 3.6), (2.6, 1.1, 2.6), (2.3, 1.0, 2.3)]
        for j, (off, size) in enumerate(zip(canopy_offsets, canopy_sizes), start=1):
            pos = (top[0] + off[0], top[1] + off[1], top[2] + off[2])
            b.add_solid(f"{label} Canopy {j}", palm, pos, size,
                        canopy_mat if j % 2 else canopy_mat_2, primitive="sphere")
            stats["sway"] += 1
        stats["palms"] += 1

    # -- Rocks (Emerald sink formula; first three wade in the shallows). ----
    rock_mat = wt.material_comp([0.42, 0.40, 0.36, 1.0], roughness=0.95)
    rock_mat_2 = wt.material_comp([0.34, 0.33, 0.31, 1.0], roughness=0.97)
    rocks_root = b.add_group("Rocks", translation=(0.0, 0.0, 0.0))
    rock_spots = scatter_on_land(
        rng, spec, ROCK_COUNT - 3, min_ground_y=SEA_TOP_Y + 0.1, max_slope=0.9,
        radius=(20.0, shore_r - 6.0), placed=[], min_sep=7.0)
    for (x, z, ground_y) in rock_spots:
        diameter = rng.uniform(0.8, 3.0)
        size_y = diameter * rng.uniform(0.5, 0.8)
        size_z = diameter * rng.uniform(0.7, 1.1)
        # Centre so 35% of the vertical diameter is below the surface.
        centre_y = ground_y + (size_y / 2.0) * 0.30
        idx = stats["rocks"] + 1
        b.add_solid(f"Rock {idx:02d}", rocks_root, (x, centre_y, z),
                    (diameter, size_y, size_z),
                    rock_mat if idx % 2 else rock_mat_2, primitive="sphere",
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)))
        stats["rocks"] += 1
    # Shallow-water rocks just outside the sand ring on the south-east.
    for k in range(3):
        angle = math.radians(35.0 + 18.0 * k)
        r = sand_radius + rng.uniform(3.0, 10.0)
        x, z = math.cos(angle) * r, math.sin(angle) * r
        ground_y = spec.world_height_at(x, z)
        diameter = rng.uniform(1.2, 2.4)
        size_y = diameter * 0.7
        centre_y = ground_y + (size_y / 2.0) * 0.30
        idx = stats["rocks"] + 1
        b.add_solid(f"Rock {idx:02d}", rocks_root, (x, centre_y, z),
                    (diameter, size_y, diameter * 0.9),
                    rock_mat_2, primitive="sphere",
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
    assert stats["houses"] == HOUSE_COUNT and stats["palms"] == PALM_COUNT
    assert stats["rocks"] == ROCK_COUNT
    assert counts["sway_material"] == PALM_COUNT * 3 == stats["sway"]
    assert counts["water_material"] == 1 == stats["water"]
    assert counts["terrain"] == 1 and counts["terrain_paint"] == 1
    expected = 5 + 44 + 15 + 46 + 15
    assert len(scene["entities"]) == expected, (len(scene["entities"]), expected)
    # Camera faces its target; sun travels downward (Emerald's asserts).
    forward = wt.q_rotate(camera_rotation, (0.0, 0.0, -1.0))
    wanted = wt._norm3(tuple(camera_target[i] - camera_position[i] for i in range(3)))
    assert wt._dot(forward, wanted) > 0.999
    lit = wt.q_rotate(sun_rotation, (0.0, 0.0, -1.0))
    assert wt._dot(lit, sun_direction) > 0.999 and lit[1] < 0

    summary = [
        f"terrain: seed {TERRAIN_SEED}, resolution {TERRAIN_RESOLUTION}, "
        f"{TERRAIN_WIDTH_M:.0f} m island, Y-scale {TERRAIN_Y_SCALE}, "
        f"peak {spec.peak_world_y:.2f} m, translation y {TERRAIN_Y}",
        f"sea: flattened cylinder radius {SEA_RADIUS_M:.0f} m, top y {SEA_TOP_Y}, "
        f"waterVolume level {SEA_TOP_Y}; sand ring radius {sand_radius:.1f} m "
        f"(shoreline {shore_r:.1f} m + 8 m), top y {sand_top}",
        f"content: houses {stats['houses']}, palms {stats['palms']} "
        f"(canopy spheres {stats['sway']} sway), pier planks {PLANK_COUNT} + "
        f"posts {POST_COUNT} at south shore z {shore_z:.0f}, rocks {stats['rocks']}",
        f"camera at {[round(v, 2) for v in camera_position]} aimed at {camera_target}",
    ]
    return scene, wt.build_manifest(PROJECT_NAME), summary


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
