"""Build the "Tropical Jungle" showcase.

    python tools/make_tropical_jungle.py --check
    python tools/make_tropical_jungle.py

Writes projects/Tropical Jungle (project.vela.json + scenes/main.velascene).
Pure Python generation via world_template_common.py - no cargo/GPU. The
foliage card textures come from tools/make_jungle_foliage_texture.py.

The reference is the Jungle Demo's *look* (dense layered vegetation, humid
haze, dappled sun), never its assets: everything here is procedural
primitives and generated textures. Real CC0 models can be added later.

Composition
-----------
A low camera looks into the heart of a dense tropical stand: emergent
palms over a mid-story of broadleaf trees, a fern and monstera understory,
climbing and hanging vines, mossy rocks and fallen logs on uneven ground,
under a humid green haze with warm sun breaking through the canopy.
"""

from __future__ import annotations

import argparse
import math
import random
from pathlib import Path

import world_template_common as wt

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TARGET = ROOT / "projects" / "Tropical Jungle"
PROJECT_NAME = "Tropical Jungle"

TERRAIN_SEED = 20261222
TERRAIN_RESOLUTION = 192
TERRAIN_WIDTH_M = 560.0
TERRAIN_Y_SCALE = 45.0
TERRAIN_Y = -4.0
RNG_SEED = 20261222

PALM_COUNT = 24
BROADLEAF_TREE_COUNT = 56
FERN_COUNT = 520
BROADLEAF_PLANT_COUNT = 160
SHRUB_COUNT = 48
GROUND_COVER_COUNT = 420
VINE_COUNT = 90
ROCK_COUNT = 28
LOG_COUNT = 14
ROOT_COUNT = 40

# The camera's clearing: nothing tall inside, understory allowed.
CLEARING_X, CLEARING_Z, CLEARING_R = 0.0, 0.0, 7.0
CAM_X, CAM_Z, CAM_EYE = 0.0, 10.0, 1.7
CAM_TARGET = (0.0, 2.2, -18.0)

FOLIAGE = "assets/textures/foliage"


def jungle_environment():
    """Warm sun, humid green haze, bright sky in the gaps."""
    environment = wt._env(
        "atmosphere", [0.30, 0.48, 0.58], [0.78, 0.84, 0.78], [0.10, 0.16, 0.08],
        7.0, 0.35, 16.0, 0.6, 0.9, 1.0,
        [0.55, 0.62, 0.45], 0.30, 1.10, [0.30, 0.38, 0.26], 0.0050, 0.5, 0.08,
    )
    return environment


def scatter(rng, spec, count, placed, min_sep, accept, tries=200000, radius=120.0):
    """Seeded rejection scatter: accept(x, z, ground_y) -> bool."""
    out = []
    blockers = list(placed)
    attempts = 0
    while len(out) < count and attempts < tries:
        attempts += 1
        x = rng.uniform(-radius, radius)
        z = rng.uniform(-radius, radius)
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
        "Tropical Floor", TERRAIN_SEED, TERRAIN_RESOLUTION, False,
        [0.0, TERRAIN_Y, 0.0], [TERRAIN_WIDTH_M / 2.0, TERRAIN_Y_SCALE, TERRAIN_WIDTH_M / 2.0],
        [0.30, 0.42, 0.20, 1.0], 0.95,
    )
    b = wt.Builder()
    terrain = b.add("Tropical Floor", {
        "transform": wt.transform(spec.translation, scale=spec.scale),
        "mesh": wt.mesh_comp("terrain", terrain=spec, cast_shadow=True),
        "material": wt.material_comp(
            [1.0, 1.0, 1.0, 1.0], roughness=0.95, terrain_paint=True,
            base_color_texture="assets/imported/polyhaven/textures/forest_floor/forest_floor_Diffuse.jpg",
            normal_texture="assets/imported/polyhaven/textures/forest_floor/forest_floor_nor_gl.jpg",
            splat_texture="assets/textures/ground_splat.png",
            layer1_texture="assets/imported/polyhaven/textures/forest_ground_04/forest_ground_04_Diffuse.jpg",
            layer2_texture="assets/imported/polyhaven/textures/forest_leaves_02/forest_leaves_02_Diffuse.jpg",
            layer3_texture="assets/imported/polyhaven/textures/brown_mud_leaves_01/brown_mud_leaves_01_Diffuse.jpg"),
    })
    stats = {"palm": 0, "broadleaf_tree": 0, "fern": 0, "broadleaf": 0, "shrub": 0,
             "cover": 0, "vine": 0, "rock": 0, "log": 0, "root": 0, "imported": 0,
             "sway": 0}

    # -- Materials -----------------------------------------------------------
    trunk_mat = wt.material_comp([0.26, 0.20, 0.13, 1.0], roughness=0.95)
    palm_trunk_mat = wt.material_comp([0.38, 0.32, 0.22, 1.0], roughness=0.9)
    vine_mat = wt.material_comp([0.22, 0.28, 0.12, 1.0], roughness=0.9, sway=True)
    moss_mat = wt.material_comp([0.20, 0.30, 0.12, 1.0], roughness=0.96)
    rock_mat = wt.material_comp([0.32, 0.33, 0.28, 1.0], roughness=0.95)
    log_mat = wt.material_comp([0.24, 0.17, 0.11, 1.0], roughness=0.97)

    def card_material(texture, threshold=0.3):
        return wt.material_comp([1.0, 1.0, 1.0, 1.0], roughness=0.85, sway=True,
                                alpha_cutout=True, alpha_threshold=threshold,
                                base_color_texture=f"{FOLIAGE}/{texture}")

    palm_frond_mat = card_material("palm_frond.png")
    monstera_mat = card_material("monstera_leaf.png")
    banana_mat = card_material("banana_leaf.png")
    cluster_mat = card_material("tropical_leaf_cluster.png")

    ground_accept = lambda x, z, gy: spec.slope_at(x, z) < 1.0

    def near_clearing(x, z, radius):
        return math.hypot(x - CLEARING_X, z - CLEARING_Z) < radius

    canopy_root = b.add_group("Canopy", translation=(0.0, 0.0, 0.0))
    under_root = b.add_group("Understory", translation=(0.0, 0.0, 0.0))
    props_root = b.add_group("Jungle Floor", translation=(0.0, 0.0, 0.0))

    # -- Emergent palms: a segmented, leaning trunk and a radiating crown ----
    palm_spots = scatter(rng, spec, PALM_COUNT, [], 12.0,
                         lambda x, z, gy: not near_clearing(x, z, CLEARING_R)
                         and math.hypot(x - CAM_X, z - CAM_Z) > 14.0, radius=70.0)
    # Where lianas can hang from: the crown of every built tree.
    tree_tops = []
    for index, (x, z, ground) in enumerate(palm_spots):
        label = f"Palm {index + 1:02d}"
        height = rng.uniform(14.0, 22.0)
        lean = rng.uniform(0.06, 0.16)
        lean_dir = rng.uniform(0.0, math.tau)
        segments = 9
        tree = b.add_group(label, translation=(x, ground, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=canopy_root)
        for segment in range(segments):
            t = (segment + 0.5) / segments
            offset = lean * height * t * t
            radius = 0.28 * (1.0 - 0.55 * t) + 0.05
            b.add_solid(f"{label} Trunk {segment + 1:02d}", tree,
                        (math.cos(lean_dir) * offset, t * height, math.sin(lean_dir) * offset),
                        (radius, height / segments / 2.0, radius),
                        palm_trunk_mat, primitive="cylinder", cast_shadow=True)
        crown_x = math.cos(lean_dir) * lean * height
        crown_z = math.sin(lean_dir) * lean * height
        # Two tiers of fronds: a thin ring of cards reads as a single palm
        # leaf, not a crown.
        for tier in range(2):
            for frond in range(6):
                angle = frond * math.tau / 6.0 + tier * 0.5 + rng.uniform(-0.2, 0.2)
                length = rng.uniform(3.5, 5.2) * (1.0 - 0.18 * tier)
                b.add_solid(f"{label} Frond {tier + 1}-{frond + 1:02d}", tree,
                            (crown_x + math.cos(angle) * length * 0.45,
                             height - tier * 0.8 + rng.uniform(-0.2, 0.3),
                             crown_z + math.sin(angle) * length * 0.45),
                            (length, 1.0, rng.uniform(0.7, 1.0)),
                            palm_frond_mat, primitive="plane", cast_shadow=False,
                            rotation=wt.q_euler(yaw_deg=math.degrees(angle) + 90.0,
                                                pitch_deg=rng.uniform(-34.0, -12.0)))
                stats["sway"] += 1
        tree_tops.append((x + crown_x, ground + height, z + crown_z))
        stats["palm"] += 1

    # -- Mid-story broadleaf trees: shorter, thicker crowns ------------------
    tree_spots = scatter(rng, spec, BROADLEAF_TREE_COUNT, [], 7.0,
                         lambda x, z, gy: spec.slope_at(x, z) < 0.9
                         and math.hypot(x - CAM_X, z - CAM_Z) > 8.0, radius=95.0)
    for index, (x, z, ground) in enumerate(tree_spots):
        label = f"Broadleaf {index + 1:02d}"
        height = rng.uniform(4.5, 9.0)
        segments = 5
        tree = b.add_group(label, translation=(x, ground, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=canopy_root)
        for segment in range(segments):
            t = (segment + 0.5) / segments
            radius = 0.22 * (1.0 - 0.5 * t) + 0.04
            b.add_solid(f"{label} Trunk {segment + 1:02d}", tree,
                        (0.02 * segment, t * height, 0.0),
                        (radius, height / segments / 2.0, radius),
                        trunk_mat, primitive="cylinder", cast_shadow=True)
        crown = b.add_group(f"{label} Crown", translation=(0.0, height, 0.0), parent=tree)
        for leaf in range(10):
            angle = leaf * math.tau / 10.0 + rng.uniform(-0.3, 0.3)
            reach = rng.uniform(0.8, 2.0)
            material = cluster_mat if leaf % 2 else monstera_mat
            b.add_solid(f"{label} Leaf {leaf + 1:02d}", crown,
                        (math.cos(angle) * reach, rng.uniform(-0.4, 1.1),
                         math.sin(angle) * reach),
                        (rng.uniform(2.2, 3.4), 1.0, rng.uniform(2.2, 3.4)),
                        material, primitive="plane", cast_shadow=False,
                        rotation=wt.q_euler(yaw_deg=math.degrees(angle) + 90.0,
                                            pitch_deg=rng.uniform(-60.0, -20.0)))
            stats["sway"] += 1
        tree_tops.append((x, ground + height, z))
        stats["broadleaf_tree"] += 1

    # -- Canopy ceiling: broad leaf cards overhead, filtering the sky -----
    # The crowns of individual trees leave gaps everywhere; a jungle reads
    # as a closed ceiling of leaves with light breaking through.
    ceiling_spots = scatter(rng, spec, 500, [], 1.0, ground_accept, radius=22.0)
    for index, (x, z, ground) in enumerate(ceiling_spots):
        b.add_solid(f"Canopy Leaf {index + 1:03d}", canopy_root,
                    (x, ground + rng.uniform(9.0, 14.0), z),
                    (rng.uniform(8.0, 12.0), 1.0, rng.uniform(8.0, 12.0)),
                    cluster_mat if index % 2 else monstera_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                                        pitch_deg=rng.uniform(-100.0, -60.0)))
        stats["sway"] += 1

    # The far ceiling: bigger, higher cards out toward the horizon ring, so
    # the stand does not end in open sky.
    far_ceiling = scatter(rng, spec, 140, [], 3.0, ground_accept, radius=80.0)
    for index, (x, z, ground) in enumerate(far_ceiling):
        b.add_solid(f"Far Canopy {index + 1:03d}", canopy_root,
                    (x, ground + rng.uniform(10.0, 18.0), z),
                    (rng.uniform(6.0, 10.0), 1.0, rng.uniform(6.0, 10.0)),
                    cluster_mat if index % 3 else palm_frond_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                                        pitch_deg=rng.uniform(-95.0, -70.0)))
        stats["sway"] += 1

    # A green wall of foliage at the edge of the stand closes the horizon:
    # the jungle does not end in open sky.
    for index in range(64):
        angle = index / 64.0 * math.tau
        x = CAM_X + math.cos(angle) * 75.0
        z = CAM_Z + math.sin(angle) * 75.0
        # Anchored to the camera's eye height, not the local ground: the
        # terrain drops away, so a ground-anchored wall hangs below the
        # horizon line and covers nothing.
        eye = spec.world_height_at(CAM_X, CAM_Z) + CAM_EYE
        b.add_solid(f"Foliage Wall {index + 1:02d}", canopy_root,
                    (x, eye + rng.uniform(-2.0, 5.0), z),
                    (rng.uniform(9.0, 14.0), 1.0, rng.uniform(9.0, 14.0)),
                    cluster_mat if index % 2 else palm_frond_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=math.degrees(angle) + 90.0,
                                        pitch_deg=rng.uniform(-10.0, 10.0)))
        stats["sway"] += 1

    # An opaque belt behind the cutout wall: the leaves' gaps must show dark
    # green, not sky. It is a plain material, so it adds no sway part.
    eye = spec.world_height_at(CAM_X, CAM_Z) + CAM_EYE
    for index in range(96):
        angle = index / 96.0 * math.tau
        x = CAM_X + math.cos(angle) * 82.0
        z = CAM_Z + math.sin(angle) * 82.0
        # From below the local ground to well above the eye: a gap under
        # the belt is the pale line that survived every other attempt.
        b.add_solid(f"Understory Belt {index + 1:03d}", canopy_root,
                    (x, spec.world_height_at(x, z) + 8.0, z),
                    (rng.uniform(24.0, 32.0), 1.0, rng.uniform(24.0, 32.0)),
                    moss_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=270.0 - math.degrees(angle)))

    # Mid-height foliage through the near field: the sky between the high
    # canopy and the distance is what keeps the interior from reading as a
    # jungle, and only foliage at that height closes it.
    mid_spots = scatter(rng, spec, 700, [], 1.2, ground_accept, radius=90.0)
    for index, (x, z, ground) in enumerate(mid_spots):
        b.add_solid(f"Mid Foliage {index + 1:03d}", canopy_root,
                    (x, ground + rng.uniform(4.0, 12.0), z),
                    (rng.uniform(3.0, 7.0), 1.0, rng.uniform(3.0, 7.0)),
                    cluster_mat if index % 3 else palm_frond_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                                        pitch_deg=rng.uniform(-90.0, -30.0)))
        stats["sway"] += 1

    # A vertical mid field: the canopy and ceiling cards are nearly
    # horizontal, so at a distance they subtend almost nothing and the sky
    # shows between them. Upright cards at many radii and heights are what
    # closes the view sideways.
    upright_spots = scatter(rng, spec, 320, [], 1.4, ground_accept, radius=90.0)
    for index, (x, z, ground) in enumerate(upright_spots):
        b.add_solid(f"Upright Foliage {index + 1:03d}", canopy_root,
                    (x, ground + rng.uniform(4.0, 18.0), z),
                    (rng.uniform(4.0, 8.0), 1.0, rng.uniform(4.0, 8.0)),
                    cluster_mat if index % 2 else palm_frond_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                                        pitch_deg=rng.uniform(-12.0, 12.0)))
        stats["sway"] += 1

    # A lower upright pass right at the horizon line: the strip that
    # survives every other layer lives just above the belt.
    low_spots = scatter(rng, spec, 420, [], 1.2, ground_accept, radius=60.0)
    for index, (x, z, ground) in enumerate(low_spots):
        b.add_solid(f"Low Foliage {index + 1:03d}", canopy_root,
                    (x, ground + rng.uniform(3.0, 10.0), z),
                    (rng.uniform(8.0, 12.0), 1.0, rng.uniform(8.0, 12.0)),
                    cluster_mat if index % 2 else palm_frond_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                                        pitch_deg=rng.uniform(-12.0, 12.0)))
        stats["sway"] += 1

    # An opaque backdrop ring close in: cutout foliage is transparent by
    # nature, so the last sky specks only close behind something solid.
    for index in range(64):
        angle = index / 64.0 * math.tau
        x = CAM_X + math.cos(angle) * 45.0
        z = CAM_Z + math.sin(angle) * 45.0
        b.add_solid(f"Backdrop {index + 1:02d}", canopy_root,
                    (x, eye + rng.uniform(0.0, 4.0), z),
                    (rng.uniform(18.0, 26.0), 1.0, rng.uniform(18.0, 26.0)),
                    moss_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=270.0 - math.degrees(angle)))

    # A canopy dome: rings of large leaf cards at fixed elevations that
    # cover every upward angle, so no sky is left between scattered cards.
    for ring, elevation_deg in enumerate((0.5, 3.0, 8.0, 16.0, 28.0, 44.0, 62.0)):
        elevation = math.radians(elevation_deg)
        height = eye + math.sin(elevation) * 40.0
        ring_radius = math.cos(elevation) * 40.0
        count = 40 + ring * 12
        for index in range(count):
            angle = index / count * math.tau
            x = CAM_X + math.cos(angle) * ring_radius
            z = CAM_Z + math.sin(angle) * ring_radius
            b.add_solid(f"Canopy Dome {ring}-{index:02d}", canopy_root,
                        (x, height, z),
                        (rng.uniform(18.0, 26.0), 1.0, rng.uniform(18.0, 26.0)),
                        cluster_mat if index % 2 else palm_frond_mat, primitive="plane",
                        cast_shadow=False,
                        rotation=wt.q_euler(yaw_deg=270.0 - math.degrees(angle),
                                            pitch_deg=rng.uniform(-10.0, 10.0)))
            stats["sway"] += 1

    # An opaque shell behind the cutout dome: overlapping cutout cards still
    # leave pinholes wherever every layer is transparent, and only something
    # solid behind them closes the sky.
    for ring, elevation_deg in enumerate((-8.0, -3.0, 2.0, 10.0, 22.0, 38.0, 55.0)):
        elevation = math.radians(elevation_deg)
        height = eye + math.sin(elevation) * 48.0
        ring_radius = math.cos(elevation) * 48.0
        count = 48 + ring * 8
        for index in range(count):
            angle = index / count * math.tau
            x = CAM_X + math.cos(angle) * ring_radius
            z = CAM_Z + math.sin(angle) * ring_radius
            b.add_solid(f"Canopy Shell {ring}-{index:02d}", canopy_root,
                        (x, height, z),
                        (rng.uniform(24.0, 32.0), 1.0, rng.uniform(24.0, 32.0)),
                        moss_mat, primitive="plane",
                        cast_shadow=False,
                        rotation=wt.q_euler(yaw_deg=270.0 - math.degrees(angle)))

    # -- Understory fern banks ----------------------------------------------
    fern_spots = scatter(rng, spec, FERN_COUNT, [], 0.8, ground_accept, radius=30.0)
    for index, (x, z, ground) in enumerate(fern_spots):
        label = f"Fern {index + 1:03d}"
        bank = b.add_group(label, translation=(x, ground, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=under_root)
        for frond in range(4):
            angle = frond * math.tau / 4.0 + rng.uniform(-0.3, 0.3)
            b.add_solid(f"{label} Frond {frond + 1}", bank,
                        (math.cos(angle) * 0.2, 0.3, math.sin(angle) * 0.2),
                        (rng.uniform(1.2, 2.0), 1.0, rng.uniform(1.2, 2.0)),
                        palm_frond_mat, primitive="plane", cast_shadow=False,
                        rotation=wt.q_euler(yaw_deg=math.degrees(angle),
                                            pitch_deg=rng.uniform(-70.0, -40.0)))
            stats["sway"] += 1
        stats["fern"] += 1

    # -- Real CC0 models (Poly Haven; see assets/CREDITS.md) ----------------
    imported_root = b.add_group("Imported Plants", translation=(0.0, 0.0, 0.0))
    imported_species = [
        # label, gltf, primitive, diffuse map, count, scale range, reach, cutout
        ("Anthurium", "anthurium_botany_01/anthurium_botany_01_1k.gltf", 0,
         "anthurium_botany_01/textures/anthurium_botany_01_diff_1k.jpg",
         40, (0.8, 1.5), 30.0, True),
        ("Jungle Fern", "fern_02/fern_02_2k.gltf", 0,
         "fern_02/textures/fern_02_diff_2k.jpg", 160, (1.0, 1.8), 34.0, True),
        ("Jungle Grass", "grass_medium_01/grass_medium_01_1k.gltf", 0,
         "grass_medium_01/textures/grass_medium_01_diff_1k.jpg",
         80, (0.7, 1.2), 28.0, True),
        ("Mossy Boulder", "boulder_01/boulder_01_1k.gltf", 0,
         "boulder_01/textures/boulder_01_diff_1k.jpg", 18, (0.6, 1.6), 36.0, False),
        ("Fallen Trunk", "dead_tree_trunk/dead_tree_trunk_1k.gltf", 0,
         "dead_tree_trunk/textures/dead_tree_trunk_diff_1k.jpg",
         8, (0.8, 1.6), 40.0, False),
        ("Dry Branches", "dry_branches_medium_01/dry_branches_medium_01_1k.gltf", 0,
         "dry_branches_medium_01/textures/dry_branches_medium_01_diff_1k.jpg",
         14, (0.6, 1.2), 35.0, False),
    ]
    for label, gltf, primitive, map_file, count, scale_range, reach, cutout in imported_species:
        material = wt.material_comp(
            [1.0, 1.0, 1.0, 1.0], roughness=0.85, sway=cutout,
            alpha_cutout=cutout, alpha_threshold=0.35,
            base_color_texture=f"assets/imported/polyhaven/models/{map_file}")
        spots = scatter(rng, spec, count, [], 1.6, ground_accept, radius=reach)
        for index, (x, z, ground) in enumerate(spots):
            size = rng.uniform(*scale_range)
            b.add(f"{label} {index + 1:03d}", {
                "transform": wt.transform([x, ground, z],
                                          rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                                          scale=(size, size, size)),
                "mesh": wt.mesh_comp(
                    "cube", cast_shadow=False,
                    asset=f"assets/imported/polyhaven/models/{gltf}#{primitive}"),
                "material": material,
            }, parent=imported_root)
            stats["imported"] += 1
            stats["sway"] += int(cutout)

    # -- Broadleaf plants and shrubs ----------------------------------------
    plant_spots = scatter(rng, spec, BROADLEAF_PLANT_COUNT, [], 1.6, ground_accept, radius=32.0)
    for index, (x, z, ground) in enumerate(plant_spots):
        label = f"Monstera {index + 1:03d}"
        b.add_solid(label, under_root, (x, ground + 0.5, z),
                    (rng.uniform(1.3, 2.2), 1.0, rng.uniform(1.3, 2.2)),
                    monstera_mat, primitive="plane", cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                                        pitch_deg=rng.uniform(-55.0, -30.0)))
        stats["broadleaf"] += 1
        stats["sway"] += 1

    shrub_spots = scatter(rng, spec, SHRUB_COUNT, [], 4.0, ground_accept, radius=60.0)
    for index, (x, z, ground) in enumerate(shrub_spots):
        label = f"Shrub {index + 1:03d}"
        shrub = b.add_group(label, translation=(x, ground, z), parent=under_root)
        for leaf in range(6):
            angle = leaf * math.tau / 6.0 + rng.uniform(-0.4, 0.4)
            b.add_solid(f"{label} Leaf {leaf + 1}", shrub,
                        (math.cos(angle) * 0.4, rng.uniform(0.4, 1.0), math.sin(angle) * 0.4),
                        (rng.uniform(0.8, 1.3), 1.0, rng.uniform(0.8, 1.3)),
                        cluster_mat, primitive="plane", cast_shadow=False,
                        rotation=wt.q_euler(yaw_deg=math.degrees(angle) + 90.0,
                                            pitch_deg=rng.uniform(-50.0, -15.0)))
            stats["sway"] += 1
        stats["shrub"] += 1

    # -- Ground cover -------------------------------------------------------
    cover_spots = scatter(rng, spec, GROUND_COVER_COUNT, [], 0.5, ground_accept, radius=25.0)
    for index, (x, z, ground) in enumerate(cover_spots):
        b.add_solid(f"Ground Cover {index + 1:03d}", under_root,
                    (x, ground + 0.15, z),
                    (rng.uniform(0.5, 0.9), 1.0, rng.uniform(0.5, 0.9)),
                    cluster_mat, primitive="plane", cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0),
                                        pitch_deg=rng.uniform(-80.0, -60.0)))
        stats["cover"] += 1
        stats["sway"] += 1

    # -- Lianas: hanging from real crowns, not open air ----------------------
    for index, (top_x, top_y, top_z) in enumerate(tree_tops):
        if index % 2:
            continue
        label = f"Liana {index // 2 + 1:03d}"
        # Down to the floor, with a little extra so the end is buried.
        length = top_y - spec.world_height_at(top_x, top_z) + rng.uniform(0.5, 3.0)
        segments = max(3, int(length / 1.5))
        for segment in range(segments):
            t = (segment + 0.5) / segments
            sway = math.sin(t * 3.0 + index) * 0.4
            b.add_solid(f"{label} {segment + 1:02d}", props_root,
                        (top_x + sway * t, top_y + 0.5 - t * length, top_z + sway * t),
                        (0.04, length / segments / 2.0, 0.04),
                        vine_mat, primitive="cylinder", cast_shadow=False)
            stats["sway"] += 1
        stats["vine"] += 1

    # -- Rocks, logs, roots --------------------------------------------------
    rock_spots = scatter(rng, spec, ROCK_COUNT, [], 4.0,
                         lambda x, z, gy: spec.slope_at(x, z) < 1.0, radius=40.0)
    for index, (x, z, ground) in enumerate(rock_spots):
        diameter = rng.uniform(0.8, 2.6)
        b.add_solid(f"Rock {index + 1:02d}", props_root,
                    (x, ground + diameter * 0.15, z),
                    (diameter, diameter * rng.uniform(0.5, 0.8), diameter * rng.uniform(0.7, 1.1)),
                    rock_mat if index % 3 else moss_mat, primitive="sphere",
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)))
        stats["rock"] += 1

    log_spots = scatter(rng, spec, LOG_COUNT, [], 8.0, ground_accept, radius=45.0)
    for index, (x, z, ground) in enumerate(log_spots):
        label = f"Fallen Log {index + 1:02d}"
        log = b.add_group(label, translation=(x, ground + 0.3, z),
                          rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                          parent=props_root)
        length = rng.uniform(4.0, 8.0)
        b.add_solid(f"{label} Trunk", log, (0.0, 0.0, 0.0),
                    (0.3, length / 2.0, 0.3), log_mat, primitive="cylinder",
                    rotation=wt.q_euler(pitch_deg=90.0))
        for moss in range(3):
            b.add_solid(f"{label} Moss {moss + 1}", log,
                        (rng.uniform(-0.5, 0.5), 0.25, rng.uniform(-length * 0.3, length * 0.3)),
                        (rng.uniform(0.3, 0.7), 0.1, rng.uniform(0.3, 0.7)),
                        moss_mat, primitive="sphere")
        stats["log"] += 1

    root_spots = scatter(rng, spec, ROOT_COUNT, [], 1.5, ground_accept, radius=45.0)
    for index, (x, z, ground) in enumerate(root_spots):
        angle = rng.uniform(0.0, math.tau)
        length = rng.uniform(1.2, 3.0)
        b.add_solid(f"Root {index + 1:02d}", props_root,
                    (x + math.cos(angle) * length * 0.5, ground + 0.06,
                     z + math.sin(angle) * length * 0.5),
                    (0.06, length / 2.0, 0.06), trunk_mat, primitive="cylinder",
                    rotation=wt.q_euler(yaw_deg=math.degrees(angle), pitch_deg=90.0))
        stats["root"] += 1

    # -- Camera and sun -----------------------------------------------------
    camera_position = (CAM_X, spec.world_height_at(CAM_X, CAM_Z) + CAM_EYE, CAM_Z)
    # Slightly up into the canopy: the stand towers over the walker.
    camera_target = (CAM_TARGET[0], camera_position[1] + 1.6, CAM_TARGET[2])
    camera_rotation = wt.look_at_quat(camera_position, camera_target)
    b.add("Main Camera", {
        "transform": wt.transform(camera_position, rotation=camera_rotation),
        "camera": wt.camera_comp(fov=70.0, far=900.0),
    })
    # Warm sun from ahead-left and high: it backlights the canopy.
    sun_direction = wt._norm3((0.30, -0.52, 0.80))
    sun_rotation = wt.quat_from_to((0.0, 0.0, -1.0), sun_direction)
    b.add("Sun", {
        "transform": wt.transform([0.0, 0.0, 0.0], rotation=sun_rotation),
        "light": wt.light_comp([1.0, 0.92, 0.78], 1.4, light_type="directional", cast_shadow=True),
    })

    scene = {
        "schemaVersion": 1,
        "name": PROJECT_NAME,
        "entities": b.entities,
        "nextEntityId": b._next_id,
        "environment": jungle_environment(),
    }
    counts = wt.validate_scene(scene, PROJECT_NAME)
    assert counts["terrain"] == 1 and counts["terrain_paint"] == 1
    assert counts["sway_material"] == stats["sway"]
    forward = wt.q_rotate(camera_rotation, (0.0, 0.0, -1.0))
    wanted = wt._norm3(tuple(camera_target[i] - camera_position[i] for i in range(3)))
    assert wt._dot(forward, wanted) > 0.999
    lit = wt.q_rotate(sun_rotation, (0.0, 0.0, -1.0))
    assert wt._dot(lit, sun_direction) > 0.999 and lit[1] < 0

    summary = [
        f"terrain: seed {TERRAIN_SEED}, resolution {TERRAIN_RESOLUTION}, "
        f"{TERRAIN_WIDTH_M:.0f} m, peak {spec.peak_world_y:.2f} m, terrainPaint on",
        f"canopy: palms {stats['palm']}, broadleaf trees {stats['broadleaf_tree']}",
        f"understory: ferns {stats['fern']}, monstera {stats['broadleaf']}, imported plants {stats['imported']}, "
        f"shrubs {stats['shrub']}, ground cover {stats['cover']}, vines {stats['vine']}",
        f"floor: rocks {stats['rock']}, logs {stats['log']}, roots {stats['root']}; "
        f"sway parts {stats['sway']}",
        f"camera at {[round(v, 2) for v in camera_position]} looking into the stand",
    ]
    return scene, wt.build_manifest(PROJECT_NAME, exposure=1.1), summary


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
        wt.print_template_summary(PROJECT_NAME, "Tropical Jungle", scene, summary,
                                  scene_hash, None)
        print("  --check: second build identical (scene == scene, hashes equal)")
        return 0
    target = wt.write_project(args.output_root, scene, manifest)
    wt.print_template_summary(PROJECT_NAME, "Tropical Jungle", scene, summary,
                              scene_hash, target)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
