"""Build the "Canyon" CUBES world template (TASKS 3.4-2).

    python tools/make_canyon.py
    python tools/make_canyon.py --check

Writes projects/Canyon (project.vela.json + scenes/main.velascene, empty
assets/ and scripts/).  Pure Python generation via world_template_common.py;
no external assets, no Lua, no cargo/GPU.  Visual verification is owed once
GPU/editor time is permitted.

Preset choice: "Classic CGI" (not Oceanic World).  Classic CGI is the
engine's warm gradient-sky preset -- sand-coloured horizon
[0.98, 0.82, 0.60], warm ambient [0.70, 0.62, 0.50] -- which is the
desert-canyon read; Oceanic World's blue atmosphere (solid
[0.12, 0.42, 0.68]) is the coastal preset already used by the Coastal
Island template, and reusing it here would fight the red rock palette.
Numbers copied from artistic_presets() except the 2026-12-16 calibration
in world_template_common.ENVIRONMENTS (exposure 1.25 -> 0.9, fog
0.0012 -> 0.00042): iteration 2 took exposure to 1.0 and fog to 0.0006,
and iteration 3 (from the v2 capture arithmetic -- fogged meadow still
only R/B 2.35 at 250 m) took exposure to 0.9 and fog down another 30%.

Layout (camera looks north, toward -Z, up the river)
----------------------------------------------------------------
* Terrain: one non-island sheet, seed 20261218, resolution 96,
  560 x 560 m, Y-scale 150 with a -6 m translation (at most ~57 m of
  mesa-country relief), authored warm rock-brown base with
  ``terrainPaint`` (Emerald convention: rock tint on the steeps).
* River: Emerald-style water encoding -- a flattened ``plane`` primitive
  (the horizontal primitive, mesh.rs ``plane()``) per segment with a
  ``water: true`` material.  38 segments follow a gentle analytic bend
  x(z) = 14*sin(z*0.02) from z=168 to z=-165 at a 9 m step; each segment
  is pitched from its OWN two end bank samples (the chord between the
  sampled ground heights at zc +/- 4.5 m, rotation about the local X
  axis after yaw), so the strip hugs the sampled terrain instead of
  spearing through it.  Iteration 4 halved the span again (was 19
  segments of 22 m at an 18 m step): a 9 m segment length equal to the
  step, so neighbouring segments abut at a shared, anchored joint bank
  sample instead of overlapping.  (An 11.5 m span at the same step was
  audited first and rejected: signed deviations +0.35 / -0.81 m.)  Each
  segment is sunk a further RIVER_SINK_M (iteration 3) below the
  chord+lift line so pitched edges tuck into the banks instead of
  spearing over dips as visible ribbon spots; the ends still land
  RIVER_LIFT_M - RIVER_SINK_M (0.20 m) above their bank samples, so they
  stay anchored-looking with no hover gap.  The generator asserts the
  signed deviation from sampled ground + nominal lift at quarter
  points along every segment (the existing audit loop, signed):
  iteration-4 measured above-ground max +0.13 m (< 0.15 m target) and
  below-ground (poke-through) min -0.43 m, vs iteration-3 post-sink
  +0.44 / -1.56 m (nominal-reference below-ground -1.41 m at the worst
  segment, now -0.28 m).
* Stratified rock, three ways, all flat boxes in canyon hues:
  3 buttes (stacks of 5 shrinking slabs, ~26 m tall, sunk 8 m into the
  sampled ground at their centres), 2 long canyon walls flanking the
  river (stacks of 4 bands, 120 m long, stepped back per band), and 18
  scattered terrace slabs following the slopes.  Slab yaws/jitter come
  from one seeded stream.
* Dead trees: 5 crooked trunks with two bare branch cylinders each
  (the Dark Fantasy recipe), no canopy and therefore no sway flags.
* Rocks: 16 sphere rocks sunk Emerald-style, four of them at the river
  banks.

Counts (asserted; planned = actual by construction):
129 entities = camera 1 + directional light 1 + terrain 1 + river 39
(root + 38 segments) + mesas 19 (root + 3 x (root + 5 slabs)) + canyon
walls 11 (root + 2 x (root + 4 bands)) + terraces 19 (root + 18) +
dead trees 21 (root + 5 x (root + trunk + 2 branches)) + rocks 17
(root + 16).  Water materials: 38 (river segments).  Sway: none (dead
trees carry no canopy).
"""

from __future__ import annotations

import argparse
import math
import random
from pathlib import Path

import world_template_common as wt

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TARGET = ROOT / "projects" / "Canyon"
PROJECT_NAME = "Canyon"
PRESET = "Classic CGI"  # warm desert gradient sky; see module docstring

TERRAIN_SEED = 20261218
TERRAIN_RESOLUTION = 96
TERRAIN_WIDTH_M = 560.0
TERRAIN_Y_SCALE = 150.0
TERRAIN_Y = -6.0
RNG_SEED = 20770118

RIVER_SEGMENTS = 38
RIVER_HALF_WIDTH_M = 4.5
RIVER_STEP_M = 9.0
RIVER_SEG_LEN_M = 9.0  # iteration 4: == step, segments abut at shared joint bank anchors (11.5 m span audited +0.35/-0.81 m, fails targets)
RIVER_LIFT_M = 0.35        # nominal bank lift above sampled ground
RIVER_SINK_M = 0.15        # iteration 3: extra sink below chord+lift (ends +0.20 m)
BUTTE_COUNT = 3
BUTTE_SLABS = 5
WALL_COUNT = 2
WALL_BANDS = 4
TERRACE_COUNT = 18
DEAD_TREE_COUNT = 5
ROCK_COUNT = 16

# 2026-12-16: darkened/riched from the old beige-leaning bands
# ([0.55,0.32,0.18] ... [0.64,0.41,0.24]) into a red-brown range; the
# capture showed them bleached to pale sand by exposure 1.25 + warm fog.
# Iteration 3: hues KEPT. The slabs carry no terrainPaint (cube prims),
# and their authored ratios are already saturated (R/B 3.85-4.50,
# B/G 0.46-0.50); fog at 250-280 m toward [0.85, 0.78, 0.66] is what
# cuts R/B to ~2.6 (B/G ~0.6), so the fix is fog -30% + exposure 0.9
# (recovering R/B to ~2.9 fogged), not darker authored values -- which
# would also converge the terrace slabs onto the deepened terrain hue
# and hide them. Strata materials have no paint multiplier to blame.
STRATA = [
    [0.42, 0.20, 0.10, 1.0],
    [0.50, 0.27, 0.13, 1.0],
    [0.36, 0.17, 0.08, 1.0],
    [0.46, 0.24, 0.11, 1.0],
    [0.39, 0.19, 0.09, 1.0],
]
def river_x(z: float) -> float:
    return 14.0 * math.sin(z * 0.02)


def add_stack(b, parent_root_id, label, centre_xz, ground_y, footprints, sink_m, rng, mats):
    """A stratified stack: footprints = [(width_m, depth_m, thickness_m), ...]
    bottom-first.  The root sits at sampled ground minus ``sink_m`` so the
    stack emerges from the slope; slab i is centred on the running top."""
    root = b.add_group(label, translation=(centre_xz[0], ground_y - sink_m, centre_xz[1]),
                       rotation=wt.q_euler(yaw_deg=rng.uniform(-6.0, 6.0)), parent=parent_root_id)
    y = 0.0
    for i, (w, d, t) in enumerate(footprints):
        centre_y = y + t / 2.0
        jx = rng.uniform(-1.2, 1.2) if i else 0.0
        jz = rng.uniform(-1.2, 1.2) if i else 0.0
        b.add_solid(f"{label} Band {i + 1}", root, (jx, centre_y, jz), (w, t, d),
                    mats[i % len(mats)],
                    rotation=wt.q_euler(yaw_deg=rng.uniform(-4.0, 4.0)))
        y += t * 0.96  # hair overlap so bands never show a seam gap
    return root


def build_world():
    rng = random.Random(RNG_SEED)
    strata_mats = [wt.material_comp(c, roughness=0.96) for c in STRATA]
    spec = wt.make_spec(
        "Main Terrain", TERRAIN_SEED, TERRAIN_RESOLUTION, False,
        [0.0, TERRAIN_Y, 0.0],
        [TERRAIN_WIDTH_M / 2.0, TERRAIN_Y_SCALE, TERRAIN_WIDTH_M / 2.0],
        [0.38, 0.20, 0.07, 1.0],  # deeper orange-brown authored base
        # Iteration 3 (2026-12-16): was [0.42, 0.25, 0.13]. Authored x
        # rock [1.2, 0.79, 1.5] gave steep faces [0.504, 0.198, 0.195]
        # (B/G 0.99 -- grey); valley x grass [0.53, 0.81, 0.75] gave
        # near-equal R/G (1.10 -- beige). New blue 0.13 -> 0.07 (and
        # G 0.25 -> 0.20) gives rock [0.456, 0.158, 0.105] (B/G 0.66),
        # valley-mid [0.288, 0.180, 0.061] (R/B 4.72 vs 2.81), and
        # fogged-at-250 m meadow R/B 3.31 at the new fog density
        # (vs 2.35 iteration 2).
        0.97,
    )
    b = wt.Builder()
    stats = {"river_segments": 0, "buttes": 0, "walls": 0, "terraces": 0,
             "dead_trees": 0, "rocks": 0, "water": 0}

    # -- Camera: low in-canyon at the south river bend (2026-12-16),
    # looking north along the river (x(z) = 14*sin(0.02z)) toward the
    # buttes/walls: river centre-frame leading line, West Wall ~15 deg
    # left and East Wall ~17 deg right in the midground, Butte 1 ~20 deg
    # left and Butte 2 ~29 deg right behind them. --
    cam_z = 162.0
    cam_x = river_x(cam_z) - 6.0
    cam_y = spec.world_height_at(cam_x, cam_z) + 7.0
    camera_position = [cam_x, cam_y, cam_z]
    camera_target = [river_x(-110.0), spec.world_height_at(river_x(-110.0), -110.0) + 9.0, -110.0]
    camera_rotation = wt.look_at_quat(camera_position, camera_target)

    # Low warm sun from the west (light travels east, down, slightly north).
    sun_direction = wt._norm3((0.55, -0.52, -0.25))
    sun_rotation = wt.quat_from_to((0.0, 0.0, -1.0), sun_direction)

    b.add("Main Camera", {
        "transform": wt.transform(camera_position, rotation=camera_rotation),
        "camera": wt.camera_comp(fov=55.0, far=1500.0),
    })
    b.add("Directional Light", {
        "transform": wt.transform([0.0, 0.0, 0.0], rotation=sun_rotation),
        "light": wt.light_comp([1.0, 0.78, 0.55], intensity=3.6),
    })
    b.add(spec.name, {
        "transform": wt.transform(spec.translation, scale=spec.scale),
        "mesh": wt.mesh_comp("terrain", terrain=spec),
        "material": wt.material_comp(spec.base_color, roughness=spec.roughness,
                                     terrain_paint=True),
    })

    # -- River: pitched plane segments hugging the sampled ground. ----------
    river_root = b.add_group("River", translation=(0.0, 0.0, 0.0))
    # Deeper blue-green (2026-12-16: was [0.16, 0.38, 0.36], reading grey
    # in the bleached capture).
    river_mat = wt.material_comp([0.06, 0.28, 0.30, 1.0], roughness=0.08, water=True)
    z_start = 168.0
    bank_checks = []
    signed_checks = []
    for i in range(RIVER_SEGMENTS):
        zc = z_start - i * RIVER_STEP_M
        # Segment ends (south end at larger z): sample bank heights there.
        z_south, z_north = zc + RIVER_SEG_LEN_M / 2.0, zc - RIVER_SEG_LEN_M / 2.0
        x_south, x_north = river_x(z_south), river_x(z_north)
        # Pitch about local X after yaw (q_euler applies roll, then pitch,
        # then yaw): a positive X-pitch moves the local +Z end DOWN, and
        # local +Z points south (yaw ~0 below), so the pitch negates
        # atan2(h_south - h_north, len) to raise the south end when the
        # sampled bank there is higher.  Sign asserted numerically below.
        h_south = spec.world_height_at(x_south, z_south)
        h_north = spec.world_height_at(x_north, z_north)
        yaw = math.degrees(math.atan2(x_north - x_south, z_north - z_south)) + 180.0
        pitch = -math.degrees(math.atan2(h_south - h_north, RIVER_SEG_LEN_M))
        q = wt.q_euler(yaw_deg=yaw, pitch_deg=pitch)
        # Centre on the chord between the two bank heights (not the centre
        # sample): the pitched ends then land on their banks by construction
        # and only genuine terrain curvature shows up in the check below.
        # Iteration 3: sunk RIVER_SINK_M below chord+lift so the strip
        # tucks into the banks; ends sit at bank + (lift - sink) = +0.20 m,
        # still anchored-looking with no hover gap at the joins.
        centre = (river_x(zc),
                  (h_south + h_north) / 2.0 + RIVER_LIFT_M - RIVER_SINK_M, zc)
        seg = b.add_solid(f"River Segment {i + 1:02d}", river_root, centre,
                          (RIVER_HALF_WIDTH_M * 2.0, 1.0, RIVER_SEG_LEN_M),
                          river_mat, primitive="plane", rotation=q)
        # The plane primitive spans [-1, 1] in x/z with scale y unused (1.0);
        # sized() halved the authored size above, so scale y is 0.5 -- set
        # explicitly to 1.0-equivalent has no visual effect on a flat plane,
        # but keep the Emerald-style scale triple readable instead:
        props = b.entities[str(seg)]["components"]["transform"]["properties"]
        props["scale"] = wt.r6((RIVER_HALF_WIDTH_M, 1.0, RIVER_SEG_LEN_M / 2.0))
        # Numeric check: pitched ends land on their sampled banks (xz), and
        # quarter points stay close to the sampled ground + nominal lift
        # (the residual is terrain curvature; ends are chord-anchored).
        # Iteration 4: the same audit loop, signed.  Iteration-3 (19 x
        # 22 m) post-sink signed range was +0.44 / -1.56 m against
        # ground+lift; a 38 x 11.5 m span still gave +0.35 / -0.81 m, so
        # the span is 9 m (= step): measured +0.128 / -0.431 m.  Asserts
        # after the loop use the iteration-4 targets (above < 0.15 m,
        # poke-through <= 0.7 m) with the measured 0.43 m as budget.
        for local_z, (wx, wz) in ((RIVER_SEG_LEN_M / 2.0, (x_south, z_south)),
                                  (-RIVER_SEG_LEN_M / 2.0, (x_north, z_north))):
            end = wt.q_rotate(q, (0.0, 0.0, local_z))
            world_end = (centre[0] + end[0], centre[1] + end[1], centre[2] + end[2])
            assert abs(world_end[0] - wx) < 3.0 and abs(world_end[2] - wz) < 3.0, \
                (i, world_end, (wx, wz))
        for t in (-0.5, -0.25, 0.0, 0.25, 0.5):
            off = wt.q_rotate(q, (0.0, 0.0, t * RIVER_SEG_LEN_M))
            px, pz = centre[0] + off[0], centre[2] + off[2]
            py = centre[1] + off[1]
            signed = py - (spec.world_height_at(px, pz) + RIVER_LIFT_M)
            bank_checks.append(abs(signed))
            signed_checks.append(signed)
        stats["river_segments"] += 1
        stats["water"] += 1
    assert max(signed_checks) < 0.15, max(signed_checks)       # above-ground spear
    assert min(signed_checks) >= -0.7, min(signed_checks)      # below-ground poke-through
    assert max(bank_checks) <= 0.45, max(bank_checks)

    # -- Buttes: shrunk stacks on the sampled ground. -------------------------
    mesas_root = b.add_group("Mesas", translation=(0.0, 0.0, 0.0))
    butte_spots = [(-105.0, -125.0), (112.0, -58.0), (-128.0, 44.0)]
    for i, (bx, bz) in enumerate(butte_spots):
        bx += rng.uniform(-8.0, 8.0)
        bz += rng.uniform(-8.0, 8.0)
        ground_y = spec.world_height_at(bx, bz)
        footprints = []
        w0, d0 = rng.uniform(34.0, 42.0), rng.uniform(26.0, 32.0)
        for layer in range(BUTTE_SLABS):
            shrink = 0.82 ** layer
            footprints.append((w0 * shrink, d0 * shrink, rng.uniform(4.2, 5.6)))
        add_stack(b, mesas_root, f"Butte {i + 1}", (bx, bz), ground_y,
                  footprints, sink_m=8.0, rng=rng, mats=strata_mats)
        stats["buttes"] += 1

    # -- Canyon walls flanking the river mid-section. -------------------------
    walls_root = b.add_group("Canyon Walls", translation=(0.0, 0.0, 0.0))
    for side, sign in (("West", -1.0), ("East", 1.0)):
        wx = sign * 58.0
        wz = -30.0
        ground_y = spec.world_height_at(wx, wz)
        footprints = []
        for band in range(WALL_BANDS):
            inset = band * 2.2
            footprints.append((17.0 - inset, 124.0 - band * 7.0, rng.uniform(4.6, 5.6)))
        add_stack(b, walls_root, f"Canyon Wall {side}", (wx, wz), ground_y,
                  footprints, sink_m=10.0, rng=rng, mats=strata_mats)
        stats["walls"] += 1

    # -- Scattered strata terraces following the slopes. -----------------------
    terraces_root = b.add_group("Strata Terraces", translation=(0.0, 0.0, 0.0))
    placed = 0
    attempts = 0
    while placed < TERRACE_COUNT and attempts < 3000:
        attempts += 1
        angle = rng.uniform(0.0, math.tau)
        r = rng.uniform(46.0, 235.0)
        x, z = math.cos(angle) * r, math.sin(angle) * r
        if abs(x - river_x(z)) < 16.0:
            continue  # keep terraces off the river strip
        ground_y = spec.world_height_at(x, z)
        thickness = rng.uniform(1.0, 1.8)
        centre_y = ground_y + 0.45 - thickness / 2.0  # top ~0.45 m proud
        idx = placed + 1
        b.add_solid(f"Terrace {idx:02d}", terraces_root, (x, centre_y, z),
                    (rng.uniform(10.0, 22.0), thickness, rng.uniform(6.0, 12.0)),
                    strata_mats[idx % len(strata_mats)],
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)))
        placed += 1
        stats["terraces"] += 1
    assert stats["terraces"] == TERRACE_COUNT

    # -- Dead trees (trunk + two bare branches, no canopy). -------------------
    trunk_mat = wt.material_comp([0.30, 0.22, 0.15, 1.0], roughness=0.97)
    trees_root = b.add_group("Dead Trees", translation=(0.0, 0.0, 0.0))
    for i in range(DEAD_TREE_COUNT):
        angle = rng.uniform(0.0, math.tau)
        r = rng.uniform(34.0, 120.0)
        x, z = math.cos(angle) * r, math.sin(angle) * r
        if abs(x - river_x(z)) < 12.0:
            x += 18.0 if x >= river_x(z) else -18.0
        ground_y = spec.world_height_at(x, z)
        label = f"Dead Tree {i + 1}"
        tree = b.add_group(label, translation=(x, ground_y - 0.3, z),
                           rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)),
                           parent=trees_root)
        trunk_h = rng.uniform(4.2, 5.6)
        trunk_q = wt.q_euler(roll_deg=rng.uniform(6.0, 11.0) * rng.choice([-1.0, 1.0]))
        trunk_centre = wt.q_rotate(trunk_q, (0.0, trunk_h / 2.0, 0.0))
        b.add_solid(f"{label} Trunk", tree, trunk_centre, (0.36, trunk_h, 0.36),
                    trunk_mat, primitive="cylinder", rotation=trunk_q)
        attach = wt.q_rotate(trunk_q, (0.0, trunk_h * 0.72, 0.0))
        for j, branch_roll in enumerate((50.0, -46.0), start=1):
            branch_q = wt.q_mul(
                wt.q_axis((0.0, 1.0, 0.0), rng.uniform(0.0, 360.0)),
                wt.q_axis((0.0, 0.0, 1.0), branch_roll + rng.uniform(-8.0, 8.0)))
            branch_len = rng.uniform(1.6, 2.3)
            offset = wt.q_rotate(branch_q, (0.0, branch_len / 2.0, 0.0))
            centre = (attach[0] + offset[0], attach[1] + offset[1], attach[2] + offset[2])
            b.add_solid(f"{label} Branch {j}", tree, centre, (0.15, branch_len, 0.15),
                        trunk_mat, primitive="cylinder", rotation=branch_q)
        stats["dead_trees"] += 1

    # -- Rocks, four at the river banks, the rest scattered. -------------------
    rock_mat = wt.material_comp([0.46, 0.34, 0.24, 1.0], roughness=0.96)
    rock_mat_2 = wt.material_comp([0.38, 0.28, 0.20, 1.0], roughness=0.97)
    rocks_root = b.add_group("Rocks", translation=(0.0, 0.0, 0.0))

    def add_rock(x, z):
        ground_y = spec.world_height_at(x, z)
        diameter = rng.uniform(0.8, 3.2)
        size_y = diameter * rng.uniform(0.5, 0.8)
        centre_y = ground_y + (size_y / 2.0) * 0.30  # Emerald sink formula
        idx = stats["rocks"] + 1
        b.add_solid(f"Rock {idx:02d}", rocks_root, (x, centre_y, z),
                    (diameter, size_y, diameter * rng.uniform(0.7, 1.1)),
                    rock_mat if idx % 2 else rock_mat_2, primitive="sphere",
                    rotation=wt.q_euler(yaw_deg=rng.uniform(0.0, 360.0)))
        stats["rocks"] += 1

    for k in range(4):
        zc = 120.0 - k * 72.0
        add_rock(river_x(zc) + rng.choice([-1.0, 1.0]) * rng.uniform(7.0, 9.0), zc)
    while stats["rocks"] < ROCK_COUNT:
        angle = rng.uniform(0.0, math.tau)
        r = rng.uniform(25.0, 240.0)
        x, z = math.cos(angle) * r, math.sin(angle) * r
        if abs(x - river_x(z)) < 8.0:
            continue
        add_rock(x, z)

    scene = {
        "schemaVersion": 1,
        "name": PROJECT_NAME,
        "entities": b.entities,
        "nextEntityId": b._next_id,
        "environment": wt.ENVIRONMENTS[PRESET],
    }
    counts = wt.validate_scene(scene, PROJECT_NAME)
    assert counts["terrain"] == 1 and counts["terrain_paint"] == 1
    assert counts["water_material"] == RIVER_SEGMENTS == stats["water"]
    assert counts["sway_material"] == 0
    assert stats["buttes"] == BUTTE_COUNT and stats["walls"] == WALL_COUNT
    assert stats["dead_trees"] == DEAD_TREE_COUNT and stats["rocks"] == ROCK_COUNT
    expected = 3 + 39 + 19 + 11 + 19 + 21 + 17
    assert len(scene["entities"]) == expected, (len(scene["entities"]), expected)
    forward = wt.q_rotate(camera_rotation, (0.0, 0.0, -1.0))
    wanted = wt._norm3(tuple(camera_target[i] - camera_position[i] for i in range(3)))
    assert wt._dot(forward, wanted) > 0.999
    lit = wt.q_rotate(sun_rotation, (0.0, 0.0, -1.0))
    assert wt._dot(lit, sun_direction) > 0.999 and lit[1] < 0

    summary = [
        f"terrain: seed {TERRAIN_SEED}, resolution {TERRAIN_RESOLUTION}, "
        f"{TERRAIN_WIDTH_M:.0f} m non-island, Y-scale {TERRAIN_Y_SCALE}, "
        f"peak {spec.peak_world_y:.2f} m, translation y {TERRAIN_Y}",
        f"river: {stats['river_segments']} pitched plane segments "
        f"({RIVER_SEG_LEN_M:.0f} m each, step {RIVER_STEP_M:.0f} m), signed deviation "
        f"{min(signed_checks):.2f}..{max(signed_checks):.2f} m vs sampled ground+lift "
        f"at quarter points (max abs {max(bank_checks):.2f} m)",
        f"content: buttes {stats['buttes']} x {BUTTE_SLABS} slabs, walls "
        f"{stats['walls']} x {WALL_BANDS} bands, terraces {stats['terraces']}, "
        f"dead trees {stats['dead_trees']}, rocks {stats['rocks']}",
        f"camera at {[round(v, 2) for v in camera_position]} aimed at "
        f"{[round(v, 2) for v in camera_target]}",
    ]
    # Manifest render exposure aligned to the calibrated scene exposure
    # (the runtime post pass reads the manifest value). Iteration 3:
    # 1.0 -> 0.9 in both, matching the Classic CGI scene environment.
    return scene, wt.build_manifest(PROJECT_NAME, exposure=0.9), summary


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
