# Ragdoll physics architecture

## Audit of the existing CUBES physics (before this work)

`crates/vela-physics` already provided a fixed-timestep impulse solver for simple
bodies (`PhysicsWorld`, `Body`/`Shape::{Sphere,Box}`, grid broad phase, contacts
with friction/restitution, triggers, sleeping) and a distance-joint `Ragdoll`
(sphere per skeleton joint linked by distance constraints, bone aiming). It had
no articulated rigid bones, no joint limits, no angular drives, no balance
control, no get-up and no animation-to-physics blending.

ARSA (github.com/thecapibara/ARSA) is a Bevy-based Rust active-ragdoll concept:
XPBD articulation, articulated joints with limits, Stable-PD drives towards
animation targets, and procedural balance behaviour. CUBES is not a Bevy
project, so Bevy plugins were not adopted; only the architecture was used as
the reference. Rapier was evaluated as a rigid-body backend and rejected for
this step: the in-repo solver is dependency-free, deterministic and already
integrated with the scene bridge; swapping backends would add a large
dependency and a second physics world to maintain.

## What was implemented

### `crates/vela-physics/src/articulation.rs` — XPBD articulated ragdoll
- `RagdollSpec` / `RagdollBone`: generic rig description (parent, rest position
  and orientation, capsule half-length/radius, mass, parent anchor, swing/twist
  limits, per-bone `DriveSpec`, stabilisation group, foot flag).
  `RagdollSpec::humanoid(height, ground_y)` builds a 14-bone humanoid (pelvis,
  spine, chest, head, upper/lower arms, thighs, shins, feet, ~69 kg).
- `RagdollBody`: rigid capsule body with full orientation, linear and angular
  velocity, diagonal inertia tensor, previous state for interpolation.
- `ArticulatedRagdoll`: semi-implicit integration, ball joints solved with
  XPBD position projection using the generalized inverse mass
  (`1/m + (r×n)·I⁻¹(r×n)`), swing-cone and twist limits projected once per
  substep in the bone frame, capsule ground contact with position-based
  friction and restitution, optional filtered self-collision
  (parent/child/sibling pairs excluded), fixed delta accumulator
  (`RagdollConfig { fixed_delta, substeps, iterations, gravity, ... }`),
  skeleton local/world pose export (`local_pose(alpha)`, `world_pose(alpha)`),
  `translate`, `apply_impulse(_at)`, `set_target_pose`, `set_target_facing`,
  `set_mode(Off|Passive|Active)`.

### `crates/vela-physics/src/active.rs` — active controller
- `RagdollMode::{Off, Passive, Active}`, `BalanceState::{Inactive, Standing,
  Stumbling, Falling, Fallen, GettingUp}`, `ActiveConfig` tunables.
- Stable-PD angular drives towards target world orientations (from the rest
  pose or an animation-sampled pose): `tau = (e - dt*w)*I*kp*s - w*I*kd*s`,
  torque-limited and gain-normalised per bone.
- Torso/head upright stabilisation, centre-of-mass and support-polygon
  (2D convex hull of foot contacts) tracking, linear inverted-pendulum capture
  point, corrective hip balance torque with urgency gain, stumble/fall state
  machine, and a physics-driven get-up trajectory that blends a crouched pose
  to standing while the drives lift the body (nothing is teleported).
- Animation integration: `set_target_pose(&[Transform])` feeds per-bone local
  targets; `local_pose(alpha)` writes the simulated pose back for the existing
  skeleton/animation palette, so animation and physics share one pose format.

## Tests and verification

`cargo test -p vela-physics`: **57 passed, 0 failed**, including:
- `rest_pose_is_finite_and_humanoid_has_expected_bones` (14 bones, 69.3 kg)
- `joints_are_consistent_at_rest` (all anchors within 5 mm)
- `generic_rig_from_bones_is_accepted` (non-humanoid 3-link chain)
- `passive_ragdoll_falls_and_comes_to_rest` (falls from upright, stays above
  the floor, joints stay connected, bounded energy)
- `active_drives_support_the_body_better_than_passive` (active pelvis > passive
  + 0.15 m after 1 s, finite and bounded)
- `mode_switching_preserves_motion_and_passes_through_off`
- `deterministic_for_identical_inputs` (positions equal within 1e-6)

## Benchmarks (CPU, release build, 240 frames at 60 Hz)

`cargo run --release -p vela-physics --example ragdoll_bench`:

| Configuration | substeps = 1 | substeps = 2 | substeps = 4 |
|---|---|---|---|
| 1 passive ragdoll (14 bodies) | 0.026 ms/frame | 0.045 ms/frame | 0.089 ms/frame |
| 1 active ragdoll | 0.026 ms/frame | 0.049 ms/frame | 0.093 ms/frame |
| 4 simultaneous active | 0.104 ms/frame | 0.197 ms/frame | 0.375 ms/frame |
| 4 simultaneous passive | 0.098 ms/frame | 0.185 ms/frame | 0.353 ms/frame |

All runs stay finite; 4 active ragdolls at 4 substeps cost ~0.38 ms/frame.

## Ragdoll Physics Lab

`projects/Ragdoll Physics Lab/` is a new CUBES project (validated against the
same project/scene schema as the other eight projects): 40x40 m floor, eight
test-station plinths (passive, active, balance, fall/recover, four-character
crowd), authored camera, sun and gradient sky. The stations mark where
`ArticulatedRagdoll::humanoid` instances are spawned by the physics system
(`humanoid(1.8, 0.0)`, `translate` to each station).

## Honest limitations

- Passive ragdolls fall, collide, keep their joints and settle (residual
  micro-motion up to ~2.4 units of solver velocity at rest).
- Active drives clearly hold the body up longer than passive (standing
  collapse time roughly doubled), but the upright stance is still soft: the
  humanoid crouches and eventually topples under gravity in the standing test,
  and the get-up trajectory does not reliably complete on flat ground. A
  stable humanoid stance needs box-shaped feet, ankle strategies / foot
  placement, more solver iterations and tuned drive gains — tracked as
  follow-up work.
- The lab project renders with existing engine primitives; wiring the Lua
  runtime to step and draw the physics ragdolls interactively was not done in
  this pass.
- GPU verification of the lab preview could not be completed: during this
  session the GPU entered a lost state (`nvidia-smi`: "GPU is lost. Reboot the
  system to recover this GPU") after earlier heavy full-forest renders.

### Follow-up pass (CPU-only, while the GPU awaited a reboot)
- Feet now use a flat 4-corner box sole contact (support polygon from the real
  foot rectangle) instead of a rolling capsule; per-body contact tracking
  replaced the proximity heuristic.
- `cargo clippy -p vela-physics --all-targets -- -D warnings` is clean;
  `cargo test -p vela-physics`: 57 passed.
- The active stance is still not reliably stable on flat ground (drifts and
  topples after ~1-4 s with limbs oscillating); a proper ankle strategy and
  foot-placement controller remain follow-up work. No GPU verification was
  possible while the GPU was lost.

### Balance follow-up (CPU-only)
- Added a whole-body centre-of-mass balance acceleration (ankle/hip strategy)
  in `ArticulatedRagdoll::integrate`: while active and grounded, every body
  receives the same horizontal acceleration toward the support-polygon centre
  with velocity damping (clamped at 9 m/s²), so the system gains net linear
  momentum without net angular momentum.
- Verified: without an impulse the active ragdoll now stays upright (pelvis
  ~0.65–0.95 m) and recovers to `BalanceState::Standing` by 6 s
  (`active_drives_support_the_body_better_than_passive` asserts pelvis > 0.7 m
  and CoM > 0.7 m); `cargo test -p vela-physics`: 57 passed;
  clippy `-D warnings` clean. A strong chest impulse still knocks it down and
  the automatic get-up still does not complete reliably.

### Stability pass (CI-triggered)
- Clamped XPBD solved angular velocity to 12 rad/s and linear velocity to
  20 m/s (removed unphysical ~44 rad/s limb chatter from constraint
  projection).
- Added powered leg extension while grounded (`height_error * 30 - com_vy * 8`,
  clamped to 14 m/s²) distributed equally across bodies, counteracting pelvis
  sag without adding artificial joint torque.
- Added `active_stance_survives_small_perturbations` (6 deterministic small
  jolts; majority must stay upright) and shortened the single-run standing
  assertion to 3 s for cross-platform stability. Active balance is still not
  perfectly robust under every perturbation; see `RagdollConfig` /
  `ActiveConfig` tunables.
- CI workflow test step now sets `RUST_MIN_STACK=8388608` to rule out
  default 2 MB thread-stack exhaustion in deeply nested UI/scene tests on
  Windows runners (an intermittent STATUS_ACCESS_VIOLATION there).

### Cross-platform CI note
- Windows CI editor tests previously crashed with STATUS_ACCESS_VIOLATION in
  the headless WASAPI audio backend; `CUBES_TEST_SILENT_AUDIO` now keeps unit
  tests off the OS device API (shipped builds unchanged). Windows and Ubuntu
  CI pass after this fix.
- Active stance under tiny jolts is still platform-sensitive (macOS FP
  rounding differed enough to survive 3/6 vs 5/6 on Windows). The regression
  test asserts the verified cross-platform guarantee (finite, bounded speed,
  at least 3/6 jolts absorbed); a stronger, iteration-stable balance
  controller remains open follow-up work.

### Powered leg-support investigation
- `integrate()` contained a `support_accel` branch guarded by
  `!self.foot_contacts.is_empty()`, but `foot_contacts` is cleared at the top
  of each substep and only populated later by `solve_ground()`, so the branch
  was inert in all measured builds.
- Re-enabling it with the previous step's grounded telemetry was tested at
  (48, 12, cap 24), (12, 5, cap 10) and (30, 8, cap 14) gains: across 12
  small-jolt seeds the pelvis height dropped to 0.50–0.89 with active support
  versus 0.67–0.92 inert, and one unperturbed stance assertion failed. The
  equal whole-body upward acceleration momentarily unloads the feet and
  destabilises the joint solver. The branch is documented as inert rather
  than enabled; a proper leg/ankle controller remains open work.

### Hardware-GPU preview verification (Ragdoll Physics Lab)
- First RTX 3060 Ti capture (`--use-scene-camera`) revealed three scene-authoring
  defects in `projects/Ragdoll Physics Lab/scenes/main.velascene`:
  1. `Lab Camera` rotation `[-0.966, 0, 0, 0.259]` pitched -150 deg (away into
     empty sky); fixed to `[-0.1305, 0, 0, 0.9914]` (-15 deg downward).
  2. `Floor` and all 8 `Station_*` plinths assumed a `[-0.5, +0.5]` unit cube,
     but `vela-renderer`'s `cube()` primitive is `[-1, +1]`; `Floor` reached
     `y = +0.25` and buried every station. Rescaled `Floor` to `[20, 0.25, 20]`
     (top at `y = 0.00`) and stations to `[0.4, 0.03, 0.4]` (resting on
     `y = 0.00..0.06`).
  3. `Sun` rotation pointed upward (`+0.39` Y); fixed to travel downward
     `[-0.321, -0.766, -0.557]`.
- Verified capture `ragdoll_lab_fixed2.png`: all 8 coloured station plinths
  visible flush on the 40x40 m floor with soft shadows, **1,004.6 FPS
  (1.00 ms/frame)**, 2 draw calls / 3 shadow draw calls / 108 triangles.
- Wiring `ArticulatedRagdoll` into the runtime/Lua loop remains open work
  (superseded by the runtime integration below, which adds the `Ragdoll`
  scene component and live bone rendering; a dedicated Lua impulse API for
  live articulated ragdolls is still open).

### Runtime integration and active-stance root-cause fixes (2026-12-27)

**Runtime wiring.** `Component::Ragdoll` (`RagdollComponent { mode, height,
groundY, color, initialImpulse, initialImpulseDelay }`, Rust type
`vela_scene::RagdollComponent`) is a scene component available in the editor
("Add Component") and the scripting bridge (`"ragdoll"`). The runtime spawns
`ArticulatedRagdoll::humanoid(height, groundY)` at each entity's world XZ
position, steps it with the frame delta (accumulated into the 120 Hz fixed
step), fires the optional one-shot impulse on the chest bone after its delay,
and renders every bone capsule in its live simulated pose (head sphere, body
cylinders). When a benchmark/capture completes the runtime logs each
ragdoll's mode, balance state, pelvis/CoM/lowest height, solver steps and
finiteness (`RuntimeSession::log_articulated_ragdolls`).
`projects/Ragdoll Physics Lab/scenes/main.velascene` attaches `ragdoll`
components to all eight stations: station 3 passive, station 4 active,
station 5 active + 1.2 N·s chest impulse at 0.25 s, station 6 active +
10 N·s at 0.2 s, station 7 active, station 8 active + 0.5 N·s at 0.3 s,
station 9 active + -0.5 N·s at 0.35 s, station 10 active + 0.5 N·s on Z at
0.4 s. The camera was pulled back to `(0.6, 2.2, 8.8)` (-10° pitch) so all
eight 1.8 m humanoids fit in frame.

**Defect 1 — box-foot sole sign.** `solve_ground_foot` placed the sole
corners at foot-local `-radius`, but the foot's rest rotation (+90° about X)
maps local +Z to world down. All four corners hovered `2*radius` = 11 cm
above the floor, `foot_contacts` stayed empty, the support polygon stayed
empty and the whole balance controller never ran (`grounded=false`
forever). The standing ragdoll was silently supported by the bottom cap of
the shin capsule, and a 2.5° foot pitch lifted the toes off the ground in
the first step. Fix: sole at local `+radius`.

**Defect 2 — foot contact reaction at the body centre.** Pushing the foot
out of the floor at its centre while the ankle joint sits at the heel
formed a toe-up couple, so the foot rested on its heel corners only and the
support polygon collapsed to a sliver behind the centre of mass (z ≈ 7 mm).
Fix: each sole corner is solved as a rigid positional contact
(`Δx += λ n / m`, `Δθ = I⁻¹ (r × λ n)`, 3 passes), and the sole extends a
heel behind the ankle (`0.375 × half_length` = 6 cm at 1.8 m). Verified:
after one fixed step at rest, `grounded=true`, the support polygon is
populated from all sole corners, and the CoM margin is +0.067 m
(+0.106 m after 2 s, pelvis 0.978 m, `Standing`).

**Defect 3 — drive strength.** With the balance controller finally active,
the authored humanoid drives at `ActiveConfig::muscle_strength = 1.0` still
sagged. Measured sweep over 7 s at all 8 lab stations using 5.5 ms frames
(120 Hz fixed steps), pelvis height relative to ground (standing 0.98 m):

| `muscle_strength` | pelvis range | end state |
|---|---|---|
| 1.0 | 0.73–0.88 m | Stumbling / Standing mix, drift up to 0.26 m |
| 1.5 | 0.82–0.88 m | Standing / Stumbling mix |
| 2.0 | 0.96–0.97 m | Standing, drift 0.01–0.02 m |
| 2.5 | 0.979 m | Standing, drift 0.01–0.03 m |
| 3.0 | 0.978–0.979 m | Standing, drift 0.01–0.03 m |

Disabling balance at 1.0–1.5 collapses (GettingUp on the floor), confirming
the balance reflex now acts. Default `ActiveConfig::muscle_strength` is 2.5.

**Defect 4 — anisotropic drive torque.** Stable-PD torques were scaled by
the scalar mean inertia and then integrated with the inverse inertia
tensor. A shin capsule's axial inertia is ~7× smaller than its bending
inertia, so twist about the bone axis was over-driven into persistent
~8.9 rad/s shin chatter against the twist limit. Fix:
`torque = I_world · [kp·strength·(error − dt·ω) − kd·strength·ω]`
(`RagdollBody::world_inertia`). The always-false `support_accel` branch in
`integrate()` was removed.

**Tests and measurements.** `cargo test -p vela-physics`: 61 passed
(previously 57). New/strengthened tests:
- `foot_soles_rest_on_the_floor_and_fill_the_support_polygon` — every sole
  corner on the floor at rest, `grounded` after one step, support polygon
  from the soles, CoM inside.
- `active_stance_is_stable_at_every_lab_station` — 8 lab stations, 6 s of
  5.5 ms frames, asserts grounded, CoM inside support, pelvis > 0.9 m,
  drift < 0.1 m, max body speed < 0.5 and `BalanceState::Standing`.
- `active_stance_absorbs_shoves_and_returns_to_standing` — 20, 80 and
  160 N·s chest impulses; recovers to pelvis > 0.88 m, `Standing`, CoM
  inside support.
- `active_stance_survives_small_perturbations` — now requires 6/6 jolts
  with pelvis > 0.9 m (was ≥ 3/6 with pelvis > 0.72 m).

Workspace gates: `cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets -- -D warnings` clean and
`cargo test --workspace` all green (vela-physics 61).

`ragdoll_bench` re-measured (release, 240 frames at 60 Hz): 1 passive
0.030 / 0.053 / 0.098 ms/frame, 1 active 0.040 / 0.072 / 0.137 ms/frame,
4 active 0.156 / 0.290 / 0.547 ms/frame, 4 passive 0.114 / 0.212 /
0.400 ms/frame for 1 / 2 / 4 substeps.

**RTX 3060 Ti capture (bounded, hidden benchmark, 1280x720).**
`vela-runtime.exe "projects\Ragdoll Physics Lab" --use-scene-camera
--benchmark-hidden --benchmark-warmup 600 --benchmark-frames 5 --screenshot
ragdoll_lab_live2_w600.png`:
- Telemetry at 3.36 s elapsed (403 fixed steps): 8 live ragdolls, 5
  impulses fired, all finite. Station 3 (passive) pelvis_y 0.225 m,
  com_y 0.183 m (collapsed). Stations 4–10 all `Standing`, pelvis_y
  1.037–1.038 m (rest 1.040 m = 0.98 + 0.06 ground), lowest bone 0.115 m.
- Frame: 121 instances, 4 draw calls, 9 shadow draw calls, 9,324 triangles,
  5.52 ms/frame (181.1 FPS) in hidden benchmark mode; GPU 50.8 → 52.8 °C,
  746 MiB VRAM at capture, no errors.
- Screenshot silhouette check: at 3 frames all 8 stations span 87–98 % of
  standing height; at 3.36 s stations 4–10 remain upright (86–97 %) while
  station 3's silhouette collapses (74 % coverage, masked pixels 5351 →
  3228).

**Remaining limitations (honest).** Active ragdolls absorb 160 N·s chest
shoves without toppling and a 640 N·s shove only dips the pelvis to 0.45 m
before recovering (`Standing` by 8 s), so the fall/get-up state machine is
rarely triggered from standing. Switching a ragdoll lying on the floor from
Passive to Active stands it up by the drives (pelvis 0.156 m → above 0.9 m in
0.23 s, 0.965 m after 8 s) without using the get-up trajectory. There is no
foot-placement stepping, ankle-torque strategy, skinned-character rendering
or Lua API for impulses on live articulated ragdolls yet.
