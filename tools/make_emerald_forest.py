"""Build the "Emerald Horizons" forest showcase.

    python tools/make_emerald_forest.py --check
    python tools/make_emerald_forest.py

Writes projects/Emerald Horizons (project.vela.json + scenes/main.velascene
+ generated assets). Pure Python generation via world_template_common.py --
no external assets, no Lua, no cargo/GPU. Visual iterations are captured
separately with the runtime screenshot mode.

The V7 composition this replaced is preserved in
tools/reference/emerald-horizons-v7.velascene; the old terrain showcase is
in tools/reference/emerald-terrain.velascene.

Composition
-----------
A temperate forest valley seen from a low south ridge: a mixed stand
(spruce / broadleaf / birch) with alpha-cutout foliage cards, framing a
sunlit clearing, a winding dirt footpath lined with ferns, grass, bushes,
mushrooms and fireflies, warm backlight through the canopy and the engine's
"Emerald Horizons" atmosphere preset. Every asset is procedural (engine
primitives, generated textures and authored materials).
"""

from __future__ import annotations

import argparse
import math
import random
from pathlib import Path

import world_template_common as wt

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TARGET = ROOT / "projects" / "Emerald Horizons"
PROJECT_NAME = "Emerald Horizons"

TERRAIN_SEED = 20261220
TERRAIN_RESOLUTION = 192
TERRAIN_WIDTH_M = 640.0
TERRAIN_Y_SCALE = 140.0
TERRAIN_Y = -10.0
RNG_SEED = 20261220
# Imported Poly Haven assets (CC0, see assets/CREDITS.md).
GROUND_DIR = "assets/imported/polyhaven/textures"
HDRI_PATH = "assets/imported/polyhaven/hdris/forest_slope_2k.hdr"

SPRUCE_COUNT = 0
BROADLEAF_COUNT = 0
BIRCH_COUNT = 0
FERN_COUNT = 640
GRASS_COUNT = 1000
BUSH_COUNT = 0
ROCK_COUNT = 30
LOG_COUNT = 30
MUSHROOM_COUNT = 60
FIREFLY_COUNT = 15

# The sunlit clearing: no trees inside, understory allowed.
CLEARING_X, CLEARING_Z, CLEARING_R = 0.0, -10.0, 6.0

# Camera stands on the south ridge, looking north into the stand.
CAM_X, CAM_Z, CAM_EYE = 0.0, 46.0, 3.4


def forest_environment():
    """The engine's own "Emerald Horizons" artistic preset, number for number."""
    environment = wt._env(
        "atmosphere", [0.22, 0.42, 0.68], [0.72, 0.80, 0.86], [0.22, 0.28, 0.24],
        8.0, 0.3, 24.0, 0.7, 1.05, 1.0,
        [0.62, 0.70, 0.74], 0.34, 1.0, [0.70, 0.78, 0.82], 0.00045, 0.5, 0.04,
    )
    # Haze tuned against the reference: soft depth without washing the stand out.
    environment["fogDensity"] = 0.0018
    # The real woodland sky: a Poly Haven HDRI, with the atmosphere colours
    # above as the fallback while it loads.
    environment["sky"]["mode"] = "hdri"
    return environment


def scatter(rng, spec, count, placed, min_sep, accept, tries=150000, radius=160.0):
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
        "Forest Floor", TERRAIN_SEED, TERRAIN_RESOLUTION, False,
        [0.0, TERRAIN_Y, 0.0],
        [TERRAIN_WIDTH_M / 2.0, TERRAIN_Y_SCALE, TERRAIN_WIDTH_M / 2.0],
        [0.15, 0.18, 0.10, 1.0],
        0.96,
    )

    # -- Stream channel ------------------------------------------------------
    # A shallow winding trench from the clearing pond toward the camera is
    # carved into the normalised heightfield (heights are 0..1, so the world
    # depth is divided by the Y scale), then water discs are laid along it.
    # Without the carve a water disc would simply be buried in smooth ground.
    stream_points = []
    for step in range(24):
        t = step / 23.0
        stream_points.append((CLEARING_X - 6.0 - 10.0 * t + math.sin(t * 5.0) * 2.5,
                              CLEARING_Z + 2.0 + 26.0 * t))
    carve_depth_world = 1.1
    carve_width_m = 3.5
    stride = spec.params.resolution + 1
    deltas = [0.0] * len(spec.heights)
    for index in range(len(spec.heights)):
        column = index % stride
        row = index // stride
        wx = spec.translation[0] + (column / spec.params.resolution - 0.5) * spec.width_m
        wz = spec.translation[2] + (row / spec.params.resolution - 0.5) * spec.width_m
        distance = min(math.hypot(wx - px, wz - pz) for px, pz in stream_points)
        if distance < carve_width_m * 2.0:
            falloff = math.exp(-((distance / carve_width_m) ** 2))
            deltas[index] = -carve_depth_world * falloff
            # Placement samples the sculpted surface: the engine adds the
            # deltas (in metres) to the generated heights, so mirror that
            # here in normalised space.
            spec.heights[index] += deltas[index] / spec.scale[1]

    b = wt.Builder()
    stats = {"imported": 0, "spruce": 0, "broadleaf": 0, "birch": 0, "sway": 0,
             "fern": 0, "grass": 0, "bush": 0, "rock": 0, "log": 0,
             "mushroom": 0, "firefly": 0, "path": 0, "cabin": 0, "water": 0}

    cam_y = spec.world_height_at(CAM_X, CAM_Z) + CAM_EYE
    camera_position = [CAM_X, cam_y, CAM_Z]
    camera_target = [CLEARING_X, spec.world_height_at(CLEARING_X, CLEARING_Z) + 14.0, CLEARING_Z]
    camera_rotation = wt.look_at_quat(camera_position, camera_target)

    # -- Footpath: flat dirt patches along a winding curve from the camera in.
    path_root = b.add_group("Footpath", translation=(0.0, 0.0, 0.0))
    path_mat = wt.material_comp([0.72, 0.66, 0.58, 1.0], roughness=0.98,
                                base_color_texture=f"{GROUND_DIR}/dirt_floor/dirt_floor_Diffuse.jpg",
                                normal_texture=f"{GROUND_DIR}/dirt_floor/dirt_floor_nor_gl.jpg")
    path_points = []
    for step in range(84):
        t = step / 83.0
        x = 7.0 * math.sin(t * 3.2) * (1.0 - 0.6 * t)
        z = CAM_Z - 5.0 - t * (CAM_Z - CLEARING_Z - 6.0)
        path_points.append((x, z))
    for i, (x, z) in enumerate(path_points):
        ahead = path_points[min(i + 1, len(path_points) - 1)]
        behind = path_points[max(i - 1, 0)]
        heading = math.atan2(ahead[0] - behind[0], ahead[1] - behind[1])
        # A smoothly varying width and a small yaw jitter: random per-patch
        # width and a wide jitter saw the band's edges into planks.
        t = i / (len(path_points) - 1.0)
        size_x, size_z = 1.5 + 0.35 * math.sin(t * 5.0), 1.4
        # A flat quad over a 3.3 m terrain cell is buried wherever the mesh
        # rises between vertices, leaving crescent slivers. The patch sits
        # above the highest ground under its footprint.
        cos_h, sin_h = math.cos(heading), math.sin(heading)
        y = max(
            spec.world_height_at(x + dx * cos_h - dz * sin_h, z + dx * sin_h + dz * cos_h)
            for dx, dz in ((0.0, 0.0), (-size_x, -size_z), (size_x, -size_z),
                           (-size_x, size_z), (size_x, size_z))
        )
        b.add_solid(f"Path {i + 1:02d}", path_root, (x, y + 0.03, z),
                    (size_x, 1.0, size_z), path_mat, primitive="plane",
                    cast_shadow=False,
                    rotation=wt.q_euler(yaw_deg=math.degrees(heading) + rng.uniform(-4.0, 4.0)))
    # Warm late sun from ahead-right of the camera: it backlights the stand.
    sun_direction = wt._norm3((0.38, -0.46, 0.72))
    sun_rotation = wt.quat_from_to((0.0, 0.0, -1.0), sun_direction)

    b.add("Main Camera", {
        "transform": wt.transform(camera_position, rotation=camera_rotation),
        "camera": wt.camera_comp(fov=55.0, far=1500.0),
    })
    b.add("Sun", {
        "transform": wt.transform([0.0, 0.0, 0.0], rotation=sun_rotation),
        "light": wt.light_comp([1.0, 0.95, 0.88], intensity=3.8),
    })
    # The showcase's HUD: a title card, anchored so it survives any window.
    b.add("HUD Title", {
        "transform": wt.transform([0.0, 0.0, 0.0]),
        "uiElement": {
            "type": "uiElement",
            "properties": {
                "kind": "text",
                "text": "Emerald Horizons",
                "anchor": "topLeft",
                "offset": [24.0, 18.0],
                "color": [0.92, 0.96, 0.90, 1.0],
                "layer": 2,
            },
        },
    })
    terrain_mesh = wt.mesh_comp("terrain", terrain=spec)
    terrain_mesh["properties"]["terrainDeltas"] = [round(delta, 4) for delta in deltas]
    b.add(spec.name, {
        "transform": wt.transform(spec.translation, scale=spec.scale),
        "mesh": terrain_mesh,
        "material": wt.material_comp([0.82, 0.92, 0.76, 1.0], roughness=spec.roughness,
                                     terrain_paint=True,
                                     base_color_texture=f"{GROUND_DIR}/forest_leaves_02/forest_leaves_02_Diffuse.jpg",
                                     normal_texture=f"{GROUND_DIR}/forest_leaves_02/forest_leaves_02_nor_gl.jpg",
                                     metallic_roughness_texture=f"{GROUND_DIR}/forest_leaves_02/forest_leaves_02_arm.jpg",
                                     occlusion_texture=f"{GROUND_DIR}/forest_leaves_02/forest_leaves_02_AO.jpg",
                                     splat_texture="assets/textures/ground/floor_splat.png",
                                     layer1_texture=f"{GROUND_DIR}/dirt_floor/dirt_floor_Diffuse.jpg",
                                     layer2_texture=f"{GROUND_DIR}/forest_leaves_02/forest_leaves_02_Diffuse.jpg",
                                     layer3_texture=f"{GROUND_DIR}/forest_floor/forest_floor_Diffuse.jpg"),
    })

    # -- Shared materials -----------------------------------------------------
    bark_dark = wt.material_comp([0.20, 0.14, 0.10, 1.0], roughness=0.97)
    bark_grey = wt.material_comp([0.34, 0.30, 0.25, 1.0], roughness=0.95)
    birch_bark = wt.material_comp([0.78, 0.76, 0.70, 1.0], roughness=0.9)
    spruce_mats = [
        wt.material_comp([0.055, 0.16, 0.075, 1.0], roughness=0.93, sway=True),
        wt.material_comp([0.070, 0.20, 0.090, 1.0], roughness=0.93, sway=True),
        wt.material_comp([0.090, 0.24, 0.110, 1.0], roughness=0.93, sway=True),
    ]
    broad_mats = [
        wt.material_comp([0.10, 0.26, 0.10, 1.0], roughness=0.92, sway=True),
        wt.material_comp([0.13, 0.31, 0.12, 1.0], roughness=0.92, sway=True),
        wt.material_comp([0.16, 0.36, 0.13, 1.0], roughness=0.92, sway=True),
    ]
    birch_mats = [
        wt.material_comp([0.22, 0.40, 0.14, 1.0], roughness=0.9, sway=True),
        wt.material_comp([0.28, 0.46, 0.16, 1.0], roughness=0.9, sway=True),
    ]
    fern_mat = wt.material_comp([1.0, 1.0, 1.0, 1.0], roughness=0.9, sway=True,
                                alpha_cutout=True, alpha_threshold=0.25,
                                base_color_texture="assets/textures/foliage/fern_frond.png")
    # Cutout leaf cards: the canopy silhouette is the texture's ragged
    # leaves, not the sphere it covers.
    canopy_mat = wt.material_comp([1.0, 1.0, 1.0, 1.0], roughness=0.9, sway=True,
                                  alpha_cutout=True, alpha_threshold=0.4,
                                  base_color_texture="assets/textures/foliage/leaf_cluster.png")
    grass_mat = wt.material_comp([1.0, 1.0, 1.0, 1.0], roughness=0.9, sway=True,
                                 alpha_cutout=True, alpha_threshold=0.25,
                                 base_color_texture="assets/textures/foliage/grass_tuft.png")
    bush_mat = wt.material_comp([0.09, 0.24, 0.09, 1.0], roughness=0.93, sway=True)
    rock_mat = wt.material_comp([0.30, 0.32, 0.30, 1.0], roughness=0.96)
    moss_mat = wt.material_comp([0.16, 0.24, 0.12, 1.0], roughness=0.95)
    log_mat = wt.material_comp([0.24, 0.16, 0.10, 1.0], roughness=0.97)
    cap_mat = wt.material_comp([0.55, 0.14, 0.10, 1.0], roughness=0.6,
                               emissive=(0.35, 0.08, 0.05))
    stem_mat = wt.material_comp([0.82, 0.78, 0.66, 1.0], roughness=0.8)
    firefly_mat = wt.material_comp([0.9, 0.9, 0.4, 1.0], roughness=0.4,
                                   emissive=(3.0, 2.6, 0.8))

    tree_spots_placed: list[tuple[float, float]] = []

    def tree_accept(x, z, ground_y):
        if math.hypot(x - CAM_X, z - CAM_Z) < 16.0:
            return False
        # Nothing large stands on the walk: the path must stay readable.
        if any(math.hypot(x - px, z - pz) < 3.5 for px, pz in path_points):
            return False
        if math.hypot(x - CLEARING_X, z - CLEARING_Z) < CLEARING_R:
            return False
        if spec.slope_at(x, z) > 0.55:
            return False
        return True

    # -- Spruces: trunk + five stacked canopy tiers. ---------------------------
    spruce_root = b.add_group("Spruces", translation=(0.0, 0.0, 0.0))
    spruce_spots = scatter(rng, spec, SPRUCE_COUNT, tree_spots_placed, 7.5, tree_accept)
    tree_spots_placed += [(x, z) for x, z, _ in spruce_spots]
    for i, (x, z, ground_y) in enumerate(spruce_spots):
        label = f"Spruce {i + 1:02d}"
        tree = b.add_group(label, translation=(x, ground_y - 0.3, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=spruce_root)
        height = rng.uniform(18.0, 34.0)
        b.add_solid(f"{label} Trunk", tree, (0.0, height * 0.5, 0.0),
                    (rng.uniform(0.22, 0.38), height, rng.uniform(0.22, 0.38)),
                    bark_dark, primitive="cylinder")
        tiers = 8
        for tier in range(tiers):
            fraction = tier / (tiers - 1)
            cy = height * (0.22 + 0.66 * fraction)
            diam = (6.4 - 5.4 * fraction) * rng.uniform(0.85, 1.15)
            ox, oz = rng.uniform(-0.45, 0.45), rng.uniform(-0.45, 0.45)
            tier_height = (2.4 - 1.1 * fraction) * rng.uniform(0.75, 1.1)
            # The tier is a cutout leaf card (no sphere): the plane lies in
            # XZ, so pitching it 90 degrees stands it up with Z as height.
            # The yaw steps by the golden angle, so neighbouring tiers face
            # different directions and the crown reads full from any side.
            b.add_solid(f"{label} Canopy {tier + 1}", tree,
                        (ox, cy, oz),
                        (diam * rng.uniform(1.0, 1.3), 1.0,
                         tier_height * rng.uniform(1.5, 1.9)),
                        canopy_mat, primitive="plane", cast_shadow=False,
                        rotation=wt.q_euler(
                            yaw_deg=tier * 137.5 + rng.uniform(-15.0, 15.0),
                            pitch_deg=90.0))
            stats["sway"] += 1
            # A side bough on the lower tiers breaks the sphere silhouette.
            if tier < 5 and rng.random() < 0.55:
                angle = rng.uniform(0.0, math.tau)
                lobe = diam * rng.uniform(0.45, 0.65)
                b.add_solid(f"{label} Bough {tier + 1}", tree,
                            (math.cos(angle) * diam * 0.4,
                             cy + rng.uniform(-0.4, 0.4),
                             math.sin(angle) * diam * 0.4),
                            (lobe, lobe * rng.uniform(0.4, 0.6), lobe),
                            spruce_mats[(i + tier + 1) % 3], primitive="sphere")
                stats["sway"] += 1
        stats["spruce"] += 1

    # -- Broadleaves: thick trunk, three offset crown spheres. ------------------
    broad_root = b.add_group("Broadleaves", translation=(0.0, 0.0, 0.0))
    broad_spots = scatter(rng, spec, BROADLEAF_COUNT, tree_spots_placed, 8.0, tree_accept)
    tree_spots_placed += [(x, z) for x, z, _ in broad_spots]
    for i, (x, z, ground_y) in enumerate(broad_spots):
        label = f"Broadleaf {i + 1:02d}"
        tree = b.add_group(label, translation=(x, ground_y - 0.3, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=broad_root)
        height = rng.uniform(7.0, 12.0)
        b.add_solid(f"{label} Trunk", tree, (0.0, height * 0.5, 0.0),
                    (rng.uniform(0.45, 0.7), height, rng.uniform(0.45, 0.7)),
                    bark_grey, primitive="cylinder")
        crown_y = height * 0.82
        for crown in range(5):
            angle = crown * math.tau / 5.0 + rng.uniform(-0.4, 0.4)
            offset = rng.uniform(0.5, 1.8)
            diam = rng.uniform(2.2, 3.8)
            lobe_pos = (math.cos(angle) * offset,
                        crown_y + rng.uniform(-0.5, 0.7),
                        math.sin(angle) * offset)
            b.add_solid(f"{label} Crown {crown + 1}", tree,
                        lobe_pos,
                        (diam * 0.7, diam * rng.uniform(0.4, 0.55), diam * 0.7),
                        broad_mats[(i + crown) % 3], primitive="sphere")
            # A cutout card over each lobe: the broadleaf silhouette is
            # leaves too, not only the conifers.
            b.add_solid(f"{label} Leaves {crown + 1}", tree,
                        lobe_pos,
                        (diam * rng.uniform(0.8, 1.0), 1.0, diam * rng.uniform(0.7, 0.9)),
                        canopy_mat, primitive="plane", cast_shadow=False,
                        rotation=wt.q_euler(
                            yaw_deg=crown * 137.5 + rng.uniform(-15.0, 15.0),
                            pitch_deg=90.0))
            stats["sway"] += 1
            stats["sway"] += 1
        stats["broadleaf"] += 1

    # -- Birches: slim pale trunk + two small crowns. ---------------------------
    birch_root = b.add_group("Birches", translation=(0.0, 0.0, 0.0))
    birch_spots = scatter(rng, spec, BIRCH_COUNT, tree_spots_placed, 6.0, tree_accept)
    tree_spots_placed += [(x, z) for x, z, _ in birch_spots]
    for i, (x, z, ground_y) in enumerate(birch_spots):
        label = f"Birch {i + 1:02d}"
        tree = b.add_group(label, translation=(x, ground_y - 0.3, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=birch_root)
        height = rng.uniform(6.0, 10.0)
        b.add_solid(f"{label} Trunk", tree, (0.0, height * 0.5, 0.0),
                    (rng.uniform(0.22, 0.34), height, rng.uniform(0.22, 0.34)),
                    birch_bark, primitive="cylinder")
        for crown in range(2):
            diam = rng.uniform(2.0, 3.2)
            b.add_solid(f"{label} Crown {crown + 1}", tree,
                        (rng.uniform(-0.6, 0.6), height * (0.80 + 0.1 * crown),
                         rng.uniform(-0.6, 0.6)),
                        (diam, diam * 0.8, diam),
                        birch_mats[(i + crown) % 2], primitive="sphere")
            stats["sway"] += 1
        stats["birch"] += 1

    def ground_accept(x, z, ground_y):
        return (math.hypot(x - CAM_X, z - CAM_Z) > 8.0
                and spec.slope_at(x, z) < 0.7)

    # -- Understory: ferns (three leaning fronds), grass tufts, bushes. --------
    under_root = b.add_group("Understory", translation=(0.0, 0.0, 0.0))
    fern_spots = scatter(rng, spec, FERN_COUNT, [], 1.6, ground_accept, radius=26.0)
    for i, (x, z, ground_y) in enumerate(fern_spots):
        label = f"Fern {i + 1:03d}"
        fern = b.add_group(label, translation=(x, ground_y, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=under_root)
        for frond in range(7):
            angle = frond * math.tau / 7.0 + rng.uniform(-0.2, 0.2)
            b.add_solid(f"{label} Frond {frond + 1}", fern,
                        (math.cos(angle) * 0.35, rng.uniform(0.35, 0.6),
                         math.sin(angle) * 0.35),
                        (rng.uniform(0.42, 0.6), 1.0, rng.uniform(1.3, 1.9)),
                        fern_mat, primitive="plane",
                        rotation=wt.q_euler(yaw_deg=math.degrees(angle),
                                            pitch_deg=-78.0))
            stats["sway"] += 1
        stats["fern"] += 1

    # Fern banks along the footpath: the walk is framed by understory.
    path_ferns = 0
    for (px, pz) in path_points:
        if path_ferns >= 140:
            break
        for _ in range(3):
            if path_ferns >= 140:
                break
            ox = px + rng.uniform(-2.8, 2.8)
            oz = pz + rng.uniform(-1.8, 1.8)
            gy = spec.world_height_at(ox, oz)
            label = f"Path Fern {path_ferns + 1:03d}"
            fern = b.add_group(label, translation=(ox, gy, oz),
                               rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                               parent=under_root)
            for frond in range(5):
                angle = frond * math.tau / 5.0 + rng.uniform(-0.2, 0.2)
                b.add_solid(f"{label} Frond {frond + 1}", fern,
                            (math.cos(angle) * 0.3, rng.uniform(0.3, 0.55),
                             math.sin(angle) * 0.3),
                            (rng.uniform(0.36, 0.5), 1.0, rng.uniform(1.1, 1.6)),
                            fern_mat, primitive="plane",
                            rotation=wt.q_euler(yaw_deg=math.degrees(angle),
                                                pitch_deg=-76.0))
                stats["sway"] += 1
            stats["fern"] += 1
            path_ferns += 1
    grass_spots = scatter(rng, spec, GRASS_COUNT, [], 0.7, ground_accept, radius=26.0)
    for i, (x, z, ground_y) in enumerate(grass_spots):
        yaw = rng.uniform(0.0, 360.0)
        # Two crossed planes: a single upright card read as a flat scribble
        # from every angle but straight-on.
        for cross in range(2):
            b.add_solid(f"Grass {i + 1:03d} {cross + 1}", under_root,
                        (x, ground_y + 0.35, z),
                        (rng.uniform(0.4, 0.8), rng.uniform(0.5, 0.9), 0.03),
                        grass_mat, primitive="plane", cast_shadow=False,
                        rotation=wt.q_euler(yaw_deg=yaw + cross * 90.0, pitch_deg=90.0))
            stats["sway"] += 1
        stats["grass"] += 1

    bush_spots = scatter(rng, spec, BUSH_COUNT, [], 3.5, ground_accept, radius=90.0)
    for i, (x, z, ground_y) in enumerate(bush_spots):
        label = f"Bush {i + 1:02d}"
        bush = b.add_group(label, translation=(x, ground_y, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=under_root)
        # The sphere lobes read as plastic blobs next to the real models;
        # the bush is kept as a small dark core that the ferns around it hide.
        b.add_solid(f"{label} Core", bush, (0.0, 0.25, 0.0),
                    (0.9, 0.5, 0.9), bush_mat, primitive="sphere")
        stats["sway"] += 1
        stats["bush"] += 1

    # -- Rocks, fallen logs, mushrooms, fireflies. -----------------------------
    props_root = b.add_group("Forest Props", translation=(0.0, 0.0, 0.0))
    rock_spots = scatter(rng, spec, ROCK_COUNT, [], 4.5,
                         lambda x, z, gy: spec.slope_at(x, z) < 0.8, radius=38.0)
    for i, (x, z, ground_y) in enumerate(rock_spots):
        diameter = rng.uniform(0.8, 3.0)
        size_y = diameter * rng.uniform(0.5, 0.8)
        b.add_solid(f"Rock {i + 1:02d}", props_root,
                    (x, ground_y + size_y * 0.15, z),
                    (diameter, size_y, diameter * rng.uniform(0.7, 1.1)),
                    rock_mat if i % 3 else moss_mat, primitive="sphere",
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)))
        stats["rock"] += 1

    log_spots = scatter(rng, spec, LOG_COUNT, [], 7.0, ground_accept, radius=38.0)
    for i, (x, z, ground_y) in enumerate(log_spots):
        label = f"Fallen Log {i + 1:02d}"
        log = b.add_group(label, translation=(x, ground_y + 0.35, z),
                          rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                          parent=props_root)
        length = rng.uniform(4.0, 7.0)
        b.add_solid(f"{label} Trunk", log, (0.0, 0.0, 0.0),
                    (length, 0.5, 0.5), log_mat, primitive="cylinder",
                    rotation=wt.q_euler(roll_deg=90.0))
        b.add_solid(f"{label} Moss", log, (0.0, 0.28, 0.0),
                    (length * 0.7, 0.18, 0.4), moss_mat, primitive="sphere")
        stats["log"] += 1

    mushroom_spots = scatter(rng, spec, MUSHROOM_COUNT, [], 3.0, ground_accept, radius=32.0)
    for i, (x, z, ground_y) in enumerate(mushroom_spots):
        label = f"Mushroom {i + 1:02d}"
        shroom = b.add_group(label, translation=(x, ground_y, z), parent=props_root)
        height = rng.uniform(0.18, 0.4)
        b.add_solid(f"{label} Stem", shroom, (0.0, height * 0.5, 0.0),
                    (0.09, height, 0.09), stem_mat, primitive="cylinder",
                    cast_shadow=False)
        b.add_solid(f"{label} Cap", shroom, (0.0, height, 0.0),
                    (0.28, 0.10, 0.28), cap_mat, primitive="sphere",
                    cast_shadow=False)
        stats["mushroom"] += 1

    # -- Imported Poly Haven assets (CC0; credits in assets/CREDITS.md). The
    # trees are Blender-decimated copies of the photoscanned originals
    # (tools/decimate_gltf.py). An asset key's #N fragment addresses one of
    # the glTF's primitives, so a trunk and its twig canopy can carry their
    # own textures while sharing the tree's place in the world.
    imported_root = b.add_group("Imported Assets", translation=(0.0, 0.0, 0.0))
    imported = [
        # label, gltf, spots, separation, reach, [(primitive, map, cutout)]
        ("Fir Hero", "fir_tree_01/fir_tree_01_lod.gltf", 38, 6.0, 38.0, [
            (0, "fir_tree_01/textures/fir_tree_01_bark_diff_2k.jpg", False),
            (2, "fir_tree_01/textures/fir_tree_01_twig_diff_2k.jpg", True),
        ]),
        ("Fir Sapling", "fir_sapling/fir_sapling_lod.gltf", 44, 3.5, 30.0, [
            (0, "fir_sapling/textures/fir_sapling_branches_diff_1k.jpg", True),
        ]),
        ("Fir Sapling Medium", "fir_sapling_medium/fir_sapling_medium_lod.gltf", 30, 4.5, 32.0, [
            (0, "fir_sapling_medium/textures/fir_sapling_medium_branches_diff_1k.jpg", True),
        ]),
        ("Fern", "fern_02/fern_02_2k.gltf", 200, 1.1, 26.0, [
            (0, "fern_02/textures/fern_02_diff_2k.jpg", True),
        ]),
        ("Grass Tuft", "grass_medium_01/grass_medium_01_1k.gltf", 16, 1.5, 18.0, [
            (0, "grass_medium_01/textures/grass_medium_01_diff_1k.jpg", True),
        ]),
        ("Boulder", "boulder_01/boulder_01_1k.gltf", 15, 5.0, 34.0, [
            (0, "boulder_01/textures/boulder_01_diff_1k.jpg", False),
        ]),
        ("Dead Trunk", "dead_tree_trunk/dead_tree_trunk_1k.gltf", 3, 12.0, 26.0, [
            (0, "dead_tree_trunk/textures/dead_tree_trunk_diff_1k.jpg", False),
        ]),
        ("Dry Branches", "dry_branches_medium_01/dry_branches_medium_01_1k.gltf", 8, 3.0, 18.0, [
            (0, "dry_branches_medium_01/textures/dry_branches_medium_01_diff_1k.jpg", False),
        ]),
        # The broadleaf species: a deciduous crown between the conifers.
        ("Jacaranda", "jacaranda_tree/jacaranda_tree_lod.gltf", 12, 10.0, 32.0, [
            (1, "jacaranda_tree/textures/jacaranda_tree_trunk_diff_1k.jpg", False),
            (2, "jacaranda_tree/textures/jacaranda_tree_leaves_diff_1k.jpg", True),
        ]),
        # A third species, rounded and broad: trunk plus cutout leaves.
        ("Island Tree", "island_tree_02/island_tree_02_lod.gltf", 8, 10.0, 30.0, [
            (0, "island_tree_02/textures/island_tree_02_diff_1k.jpg", False),
            (1, "island_tree_02/textures/island_tree_02_leaves_diff_1k.jpg", True),
        ]),
    ]
    # A stream of its own: tuning tree counts must not reshuffle the
    # imported placements (and vice versa).
    import_rng = random.Random(RNG_SEED + 7)
    for label, relative, count, min_sep, reach, parts in imported:
        spots = scatter(import_rng, spec, count, [], min_sep, ground_accept, radius=reach)
        for n, (x, z, ground_y) in enumerate(spots):
            yaw = import_rng.uniform(0.0, 360.0)
            # Natural variety: no two plants of a kind are the same size.
            # Ferns carry the near ground, so they grow larger than the
            # generic plant; boulders are hero rocks, not pebbles (the model
            # is 66k triangles, so few and big beats many and small); the
            # trees keep a modest range.
            size = (import_rng.uniform(1.1, 1.6) if label == "Fern"
                    else import_rng.uniform(1.2, 2.4) if label == "Boulder"
                    else import_rng.uniform(0.8, 1.25))
            # Every imported model's origin sits at its base (measured from
            # the glTF POSITION bounds: minY is ~0 for all of them), so the
            # ground height is the right placement; a small sink hides the
            # flat base edge on slopes.
            lift = -0.05 * size if label == "Boulder" else 0.0
            for primitive, map_file, cutout in parts:
                b.add(f"{label} {n + 1:02d} P{primitive}", {
                    "transform": wt.transform(
                        [x, ground_y + lift, z], rotation=wt.q_euler(yaw_deg=yaw),
                        scale=(size, size, size)),
                    "mesh": wt.mesh_comp(
                        "cube",
                        # Vegetation does not cast: a million-plus triangles
                        # of needles rasterized into four cascades cost more
                        # than the shadows read. Rocks and logs still cast.
                        cast_shadow=label in {"Fir Hero", "Boulder", "Dead Trunk", "Dry Branches"},
                        asset=f"assets/imported/polyhaven/models/{relative}#{primitive}",
                    ),
                    "material": wt.material_comp(
                        [1.0, 1.0, 1.0, 1.0], roughness=0.9,
                        alpha_cutout=cutout, alpha_threshold=0.35,
                        base_color_texture=f"assets/imported/polyhaven/models/{map_file}",
                    ),
                }, parent=imported_root)
                stats["imported"] += 1
    firefly_spots = scatter(rng, spec, FIREFLY_COUNT, [], 3.0,
                           lambda x, z, gy: math.hypot(x - CLEARING_X, z - CLEARING_Z) < 45.0)
    for i, (x, z, ground_y) in enumerate(firefly_spots):
        b.add_solid(f"Firefly {i + 1:02d}", props_root,
                    (x, ground_y + rng.uniform(0.8, 2.4), z),
                    (0.07, 0.07, 0.07), firefly_mat, primitive="sphere",
                    cast_shadow=False)
        stats["firefly"] += 1

    # -- Landmark: pond, worn path, timber cabin in the clearing. -------------
    # The clearing is the composition's focal point: a stone path leads the
    # eye from the camera through the stand to a small cabin on the pond
    # shore (v3 §7/§12: a focal structure with scale cues).
    landmark_root = b.add_group("Homestead", translation=(0.0, 0.0, 0.0))
    stone_mat = wt.material_comp([0.38, 0.38, 0.35, 1.0], roughness=0.95)
    timber_mat = wt.material_comp([0.30, 0.19, 0.11, 1.0], roughness=0.95)
    roof_mat = wt.material_comp([0.16, 0.18, 0.20, 1.0], roughness=0.9)
    door_mat = wt.material_comp([0.22, 0.13, 0.07, 1.0], roughness=0.9)
    cabin_window = wt.material_comp([1.0, 0.62, 0.20, 1.0], roughness=0.4,
                                    emissive=(2.4, 1.3, 0.45))

    cabin_x, cabin_z = CLEARING_X + 3.0, CLEARING_Z - 5.0
    cabin_y = spec.world_height_at(cabin_x, cabin_z)

    # Pond at the lowest sampled ground of the clearing so its rim cuts
    # into the terrain instead of floating above it.
    pond_x, pond_z = CLEARING_X - 6.0, CLEARING_Z + 2.0
    pond_level = min(
        spec.world_height_at(pond_x + dx, pond_z + dz)
        for dx in (-8.0, -4.0, 0.0, 4.0, 8.0)
        for dz in (-6.0, -3.0, 0.0, 3.0, 6.0)
    )
    b.add("Clearing Pond", {
        "transform": wt.transform([pond_x, pond_level + 0.18, pond_z],
                                  scale=(9.0, 0.12, 7.0)),
        "mesh": wt.mesh_comp("cylinder"),
        "material": wt.material_comp([0.18, 0.34, 0.36, 1.0], roughness=0.06,
                                     water=True),
    }, parent=landmark_root)
    stats["water"] += 1

    # The stream discs were removed: 4.8 m water cylinders half-buried in
    # the terrain read as white reflective slivers (user feedback).

    # The flat stepping-stone discs were removed: half-buried in the terrain
    # they read as white slivers along the path (user feedback).

    yaw = wt.yaw_degrees_toward(CAM_X - cabin_x, CAM_Z - cabin_z)
    wt.add_house(
        b, landmark_root, "Cabin", (cabin_x, cabin_y - 0.2, cabin_z), yaw,
        width=8.0, height=4.2, depth=6.5,
        wall_mat=timber_mat, roof_mat=roof_mat, door_mat=door_mat,
        window_mat=cabin_window, window_count=2, chimney=True,
        door_mat_dark=door_mat)
    stats["cabin"] += 1

    scene = {
        "schemaVersion": 1,
        "name": PROJECT_NAME,
        "entities": b.entities,
        "nextEntityId": b._next_id,
        "environment": forest_environment(),
        "skyHdri": HDRI_PATH,
    }
    counts = wt.validate_scene(scene, PROJECT_NAME)
    assert counts["terrain"] == 1 and counts["terrain_paint"] == 1
    assert counts["sway_material"] == stats["sway"]
    assert stats["spruce"] == SPRUCE_COUNT and stats["broadleaf"] == BROADLEAF_COUNT
    assert stats["birch"] == BIRCH_COUNT
    assert stats["fern"] == FERN_COUNT + path_ferns and stats["grass"] == GRASS_COUNT
    assert stats["bush"] == BUSH_COUNT and stats["rock"] == ROCK_COUNT
    assert stats["log"] == LOG_COUNT and stats["mushroom"] == MUSHROOM_COUNT
    assert stats["firefly"] == FIREFLY_COUNT
    assert stats["cabin"] == 1 and stats["water"] == 1
    forward = wt.q_rotate(camera_rotation, (0.0, 0.0, -1.0))
    wanted = wt._norm3(tuple(camera_target[i] - camera_position[i] for i in range(3)))
    assert wt._dot(forward, wanted) > 0.999
    lit = wt.q_rotate(sun_rotation, (0.0, 0.0, -1.0))
    assert wt._dot(lit, sun_direction) > 0.999 and lit[1] < 0

    summary = [
        f"terrain: seed {TERRAIN_SEED}, resolution {TERRAIN_RESOLUTION}, "
        f"{TERRAIN_WIDTH_M:.0f} m non-island, Y-scale {TERRAIN_Y_SCALE}, "
        f"peak {spec.peak_world_y:.2f} m, terrainPaint on",
        f"stand: spruces {stats['spruce']}, broadleaves {stats['broadleaf']}, "
        f"birches {stats['birch']} (canopy/frond sway parts {stats['sway']})",
        f"understory: ferns {stats['fern']}, grass {stats['grass']}, "
        f"bushes {stats['bush']}; props: rocks {stats['rock']}, logs {stats['log']}, "
        f"mushrooms {stats['mushroom']}, fireflies {stats['firefly']}",
        f"landmark: cabin {stats['cabin']}, "
        f"pond {stats['water']}",
        f"clearing ({CLEARING_X:.0f}, {CLEARING_Z:.0f}) r {CLEARING_R:.0f}; camera at "
        f"{[round(v, 2) for v in camera_position]}",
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
        wt.print_template_summary(PROJECT_NAME, "Emerald Horizons", scene, summary,
                                  scene_hash, None)
        print("  --check: second build identical (scene == scene, hashes equal)")
        return 0
    target = wt.write_project(args.output_root, scene, manifest)
    wt.print_template_summary(PROJECT_NAME, "Emerald Horizons", scene, summary,
                              scene_hash, target)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
