//! Deterministic procedural terrain heightfields for the World Lab.
//!
//! A terrain is a recipe, not a baked blob: [`TerrainParams`] plus the
//! generator below produce the same heights on every machine, so a scene
//! that references the generated primitive replays identically in the
//! editor, the runtime and on a collaborator's machine. The generator is
//! deliberately small — seeded value noise with a ridged mountain term and
//! an optional island falloff — because a beginner-facing tool must be
//! predictable before it is fancy.

/// Parameters of one generated heightfield.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainParams {
    /// Seed of the noise. Same seed, same mountains, everywhere.
    pub seed: u64,
    /// Cells along each edge; the field holds `(resolution + 1)^2` heights.
    pub resolution: u32,
    /// Edge length of the terrain in metres.
    pub size_m: f32,
    /// Highest possible point in metres.
    pub mountain_height_m: f32,
    /// When true the land falls away to zero at the edges (an island);
    /// when false the noise runs edge to edge (a continent slice).
    pub island: bool,
}

impl Default for TerrainParams {
    fn default() -> Self {
        Self {
            seed: 1337,
            resolution: 64,
            size_m: 100.0,
            mountain_height_m: 18.0,
            island: true,
        }
    }
}

impl TerrainParams {
    /// Number of heights the generator produces.
    pub fn sample_count(&self) -> usize {
        let side = (self.resolution.max(1) + 1) as usize;
        side * side
    }

    /// Sanitises user-facing values so a bad field cannot produce NaNs.
    pub fn validated(&self) -> Self {
        Self {
            seed: self.seed,
            resolution: self.resolution.clamp(2, 512),
            size_m: if self.size_m.is_finite() && self.size_m > 0.0 {
                self.size_m
            } else {
                100.0
            },
            mountain_height_m: if self.mountain_height_m.is_finite() {
                self.mountain_height_m.clamp(0.0, 10_000.0)
            } else {
                0.0
            },
            island: self.island,
        }
    }
}

/// One lattice value of the seeded noise, in `[0, 1)`.
///
/// Integer hashing only — the same inputs give the same float on every
/// platform, which is what makes generated terrains reproducible.
fn lattice_value(seed: u64, x: i64, z: i64, octave: u32) -> f32 {
    let mut value = seed
        ^ (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (z as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ u64::from(octave).wrapping_mul(0x1656_67b1_9e37_79f9);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    ((value >> 11) as f32) * (1.0 / (1_u64 << 53) as f32)
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Cosine-interpolated value noise at a fractional lattice position.
fn value_noise(seed: u64, x: f32, z: f32, octave: u32) -> f32 {
    let ix = x.floor() as i64;
    let iz = z.floor() as i64;
    let fx = x - ix as f32;
    let fz = z - iz as f32;
    let sx = 0.5 - 0.5 * (fx * std::f32::consts::PI).cos();
    let sz = 0.5 - 0.5 * (fz * std::f32::consts::PI).cos();
    let a = lattice_value(seed, ix, iz, octave);
    let b = lattice_value(seed, ix + 1, iz, octave);
    let c = lattice_value(seed, ix, iz + 1, octave);
    let d = lattice_value(seed, ix + 1, iz + 1, octave);
    a + (b - a) * sx + (c - a) * sz + (a - b - c + d) * sx * sz
}

/// Fractal noise in `[0, 1]`: four octaves of value noise.
fn fractal_noise(seed: u64, u: f32, v: f32) -> f32 {
    let mut sum = 0.0;
    let mut amplitude = 1.0;
    let mut total = 0.0;
    for octave in 0..4_u32 {
        let frequency = 3.0 * (1 << octave) as f32;
        sum += value_noise(seed, u * frequency, v * frequency, octave) * amplitude;
        total += amplitude;
        amplitude *= 0.5;
    }
    (sum / total).clamp(0.0, 1.0)
}

/// Generates the heightfield for `params`, row-major from `-size/2` to
/// `+size/2` on both axes. Heights lie in `[0, mountain_height_m]`.
pub fn generate_heightfield(params: &TerrainParams) -> Vec<f32> {
    let params = params.validated();
    let resolution = params.resolution as usize;
    let side = resolution + 1;
    let mut heights = Vec::with_capacity(side * side);
    for row in 0..side {
        let v = row as f32 / resolution as f32;
        for column in 0..side {
            let u = column as f32 / resolution as f32;
            let rolling = fractal_noise(params.seed, u, v);
            let ridge_source = fractal_noise(params.seed ^ 0x5eed_u64, u, v);
            let ridge = 1.0 - (2.0 * ridge_source - 1.0).abs();
            let mut height = rolling * 0.62 + ridge * ridge * 0.38;
            if params.island {
                let dx = u - 0.5;
                let dz = v - 0.5;
                let radius = (dx * dx + dz * dz).sqrt() * 2.0;
                height *= smoothstep(0.98, 0.42, radius).clamp(0.0, 1.0);
            }
            heights.push(height.clamp(0.0, 1.0) * params.mountain_height_m);
        }
    }
    heights
}

/// The height at a point of the terrain, bilinearly interpolated.
///
/// `x_m`/`z_m` are measured from the terrain centre in metres; points
/// outside the field clamp to the edge instead of extrapolating.
pub fn sample_heightfield(params: &TerrainParams, heights: &[f32], x_m: f32, z_m: f32) -> f32 {
    let params = params.validated();
    let resolution = params.resolution as usize;
    let side = resolution + 1;
    if heights.len() != side * side || !x_m.is_finite() || !z_m.is_finite() {
        return 0.0;
    }
    let u = (x_m / params.size_m + 0.5).clamp(0.0, 1.0) * resolution as f32;
    let v = (z_m / params.size_m + 0.5).clamp(0.0, 1.0) * resolution as f32;
    let ix = u.floor() as usize;
    let iz = v.floor() as usize;
    let fx = u - ix as f32;
    let fz = v - iz as f32;
    let at =
        |column: usize, row: usize| heights[row.min(resolution) * side + column.min(resolution)];
    let (x0, x1) = (at(ix, iz), at(ix + 1, iz));
    let (z0, z1) = (at(ix, iz + 1), at(ix + 1, iz + 1));
    x0 + (x1 - x0) * fx + (z0 - x0) * fz + (x0 - x1 - z0 + z1) * fx * fz
}

/// One deterministic scatter placement on a terrain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScatterPlacement {
    /// World position of the placed object (centre + heightfield height).
    pub position: [f32; 3],
    /// Overall scale of the placed object in metres.
    pub scale: f32,
    /// Yaw in radians.
    pub yaw: f32,
    /// Greyscale shade variation in `[0.42, 0.67]`.
    pub shade: f32,
}

fn splitmix_unit(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    ((value >> 11) as f32) * (1.0 / (1_u64 << 53) as f32)
}

/// Deterministic placements scattered over a terrain.
///
/// The same seed on the same terrain puts every object in the same place,
/// on the generated surface (heights sampled from the same generator the
/// mesh uses, plus the sculpt `overrides` so scatter sits on what is
/// drawn). `center`/`scale_x`/`scale_y` describe the terrain entity's
/// world transform; uniformly scaled x/z is assumed, as the mesh sheet is
/// square. At most 2,000 placements are returned.
pub fn scatter_placements(
    params: &TerrainParams,
    center: [f32; 3],
    scale_x: f32,
    scale_y: f32,
    count: u32,
    seed: u64,
    overrides: &[f32],
) -> Vec<ScatterPlacement> {
    let params = params.validated();
    let heights = effective_heightfield(&params, overrides);
    let scale_x = if scale_x.is_finite() && scale_x > 0.0 {
        scale_x
    } else {
        1.0
    };
    let scale_y = if scale_y.is_finite() { scale_y } else { 1.0 };
    let sample_params = TerrainParams {
        size_m: 2.0 * scale_x,
        ..params
    };
    let mut rng_state = seed ^ 0x5ca7_7e11_u64;
    let mut placements = Vec::with_capacity(count.min(2000) as usize);
    for _ in 0..count.min(2000) {
        let angle = splitmix_unit(&mut rng_state) * std::f32::consts::TAU;
        let radius = splitmix_unit(&mut rng_state).sqrt() * 0.42;
        let world_x = center[0] + angle.cos() * radius * 2.0 * scale_x;
        let world_z = center[2] + angle.sin() * radius * 2.0 * scale_x;
        let height = sample_heightfield(
            &sample_params,
            &heights,
            world_x - center[0],
            world_z - center[2],
        );
        let scale = 0.25 + splitmix_unit(&mut rng_state) * 1.0;
        let yaw = splitmix_unit(&mut rng_state) * std::f32::consts::TAU;
        let shade = 0.42 + splitmix_unit(&mut rng_state) * 0.25;
        placements.push(ScatterPlacement {
            position: [
                world_x,
                center[1] + height * scale_y + scale * 0.35,
                world_z,
            ],
            scale,
            yaw,
            shade,
        });
    }
    placements
}

/// The heights a terrain actually renders with: generated heights plus the
/// sculpted deltas, clamped at zero. A delta grid of the wrong size is
/// ignored rather than misaligned, so a resolution change cannot shear the
/// sculpting across the mesh.
pub fn effective_heightfield(params: &TerrainParams, deltas: &[f32]) -> Vec<f32> {
    let params = params.validated();
    let mut heights = generate_heightfield(&params);
    if deltas.len() == heights.len() {
        for (height, delta) in heights.iter_mut().zip(deltas) {
            let delta = if delta.is_finite() { *delta } else { 0.0 };
            *height = (*height + delta).max(0.0);
        }
    }
    heights
}

/// Applies one sculpt brush to a delta grid and returns how many vertices
/// moved. `center_u`/`center_v` are sheet coordinates in `[0, 1]`,
/// `radius` is in the same units, and the falloff is a raised cosine so
/// the brush edge blends into the untouched surface.
pub fn apply_brush(
    deltas: &mut [f32],
    resolution: u32,
    center_u: f32,
    center_v: f32,
    radius: f32,
    amount: f32,
) -> usize {
    let resolution = resolution.clamp(2, 512) as usize;
    let side = resolution + 1;
    if deltas.len() != side * side
        || !center_u.is_finite()
        || !center_v.is_finite()
        || !amount.is_finite()
    {
        return 0;
    }
    let radius = radius.max(0.001);
    let mut changed = 0_usize;
    for row in 0..side {
        let v = row as f32 / resolution as f32;
        for column in 0..side {
            let u = column as f32 / resolution as f32;
            let distance =
                ((u - center_u) * (u - center_u) + (v - center_v) * (v - center_v)).sqrt();
            if distance >= radius {
                continue;
            }
            let falloff = 0.5 + 0.5 * (std::f32::consts::PI * distance / radius).cos();
            let index = row * side + column;
            deltas[index] += amount * falloff;
            changed += 1;
        }
    }
    changed
}

/// Smooths a delta grid inside one brush dab: each vertex moves toward the
/// average of its four neighbours by `strength` (0..1) times a raised-cosine
/// falloff, which is how a flatten/smooth sculpt pass behaves without a
/// separate flatten mode. Returns how many vertices moved.
pub fn apply_smooth(
    deltas: &mut [f32],
    resolution: u32,
    center_u: f32,
    center_v: f32,
    radius: f32,
    strength: f32,
) -> usize {
    let resolution = resolution.clamp(2, 512) as usize;
    let side = resolution + 1;
    if deltas.len() != side * side
        || !center_u.is_finite()
        || !center_v.is_finite()
        || !strength.is_finite()
    {
        return 0;
    }
    let radius = radius.max(0.001);
    let strength = strength.clamp(0.0, 1.0);
    let snapshot = deltas.to_vec();
    let mut changed = 0_usize;
    for row in 0..side {
        let v = row as f32 / resolution as f32;
        for column in 0..side {
            let u = column as f32 / resolution as f32;
            let distance =
                ((u - center_u) * (u - center_u) + (v - center_v) * (v - center_v)).sqrt();
            if distance >= radius {
                continue;
            }
            let at = |c: usize, r: usize| snapshot[r.min(resolution) * side + c.min(resolution)];
            let neighbours = (at(column + 1, row)
                + at(column.saturating_sub(1), row)
                + at(column, row + 1)
                + at(column, row.saturating_sub(1)))
                / 4.0;
            let index = row * side + column;
            let falloff = 0.5 + 0.5 * (std::f32::consts::PI * distance / radius).cos();
            let blended = snapshot[index] + (neighbours - snapshot[index]) * strength * falloff;
            if (blended - deltas[index]).abs() > 1e-9 {
                deltas[index] = blended;
                changed += 1;
            }
        }
    }
    changed
}

/// Thermal erosion over the effective heightfield, returned as new deltas.
///
/// Each iteration moves material downhill wherever a neighbour drops more
/// than `talus` (in heightfield metres), which softens cliffs into scree
/// slopes and fills hollows — the cheap erosion that reads correctly at
/// landscape scale. Zero iterations return the input deltas unchanged.
pub fn erode_deltas(
    params: &TerrainParams,
    deltas: &[f32],
    iterations: u32,
    talus: f32,
) -> Vec<f32> {
    let params = params.validated();
    let generated = generate_heightfield(&params);
    let mut current = effective_heightfield(&params, deltas);
    let resolution = params.resolution as usize;
    let side = resolution + 1;
    let talus = if talus.is_finite() {
        talus.max(0.0)
    } else {
        0.0
    };
    for _ in 0..iterations.min(64) {
        let mut next = current.clone();
        for row in 0..side {
            for column in 0..side {
                let index = row * side + column;
                let here = current[index];
                let (mut lowest, mut lowest_at) = (here, index);
                for (dc, dr) in [(1_i64, 0_i64), (-1, 0), (0, 1), (0, -1)] {
                    let nc = column as i64 + dc;
                    let nr = row as i64 + dr;
                    if nc < 0 || nr < 0 || nc > resolution as i64 || nr > resolution as i64 {
                        continue;
                    }
                    let n_index = nr as usize * side + nc as usize;
                    if current[n_index] < lowest {
                        lowest = current[n_index];
                        lowest_at = n_index;
                    }
                }
                let drop = here - lowest;
                if lowest_at != index && drop > talus {
                    let moved = (drop - talus) * 0.25;
                    next[index] -= moved;
                    next[lowest_at] += moved;
                }
            }
        }
        current = next;
    }
    current
        .iter()
        .zip(&generated)
        .map(|(height, base)| height - base)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic_and_seed_sensitive() {
        let params = TerrainParams::default();
        let first = generate_heightfield(&params);
        let second = generate_heightfield(&params);
        assert_eq!(first, second, "same seed must give the same terrain");

        let other = TerrainParams {
            seed: params.seed + 1,
            ..params
        };
        let different = generate_heightfield(&other);
        assert_ne!(first, different, "a new seed must move the mountains");
        let moved = first
            .iter()
            .zip(&different)
            .filter(|(a, b)| (*a - *b).abs() > 0.01)
            .count();
        assert!(
            moved > first.len() / 4,
            "seed change should reshape much of the field, moved {moved} of {}",
            first.len()
        );
    }

    #[test]
    fn heights_stay_inside_the_declared_range() {
        let params = TerrainParams {
            resolution: 16,
            mountain_height_m: 12.5,
            ..TerrainParams::default()
        };
        let heights = generate_heightfield(&params);
        assert_eq!(heights.len(), params.sample_count());
        for height in &heights {
            assert!(height.is_finite() && *height >= 0.0 && *height <= 12.5);
        }
        // The generator must actually produce relief, not a flat sheet.
        let peak = heights.iter().copied().fold(f32::MIN, f32::max);
        assert!(peak > 6.0, "peak was only {peak}");
    }

    #[test]
    fn an_island_falls_to_zero_at_its_edges() {
        let params = TerrainParams {
            resolution: 32,
            ..TerrainParams::default()
        };
        let heights = generate_heightfield(&params);
        let side = 33;
        let corner = heights[0];
        let edge_middle = heights[16];
        let centre = heights[16 * side + 16];
        assert!(corner.abs() < 0.01, "corner height was {corner}");
        assert!(edge_middle.abs() < 0.01, "edge height was {edge_middle}");
        assert!(
            centre > corner,
            "the island interior must rise above its rim"
        );
    }

    #[test]
    fn the_terrain_primitive_round_trips_through_the_scene_format() {
        let encoded = serde_json::to_string(&crate::PrimitiveKind::Terrain).unwrap();
        assert_eq!(encoded, "\"terrain\"");
        let decoded: crate::PrimitiveKind = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, crate::PrimitiveKind::Terrain);
        // Older scenes name the four original primitives; those must not move.
        for (name, kind) in [
            ("cube", crate::PrimitiveKind::Cube),
            ("sphere", crate::PrimitiveKind::Sphere),
            ("plane", crate::PrimitiveKind::Plane),
            ("cylinder", crate::PrimitiveKind::Cylinder),
        ] {
            let decoded: crate::PrimitiveKind =
                serde_json::from_str(&format!("\"{name}\"")).unwrap();
            assert_eq!(decoded, kind);
        }
    }

    #[test]
    fn scatter_placements_are_deterministic_bounded_and_on_the_surface() {
        let params = TerrainParams::default();
        let first = scatter_placements(&params, [10.0, 2.0, -5.0], 40.0, 90.0, 16, 42, &[]);
        let second = scatter_placements(&params, [10.0, 2.0, -5.0], 40.0, 90.0, 16, 42, &[]);
        assert_eq!(first, second);
        assert_eq!(first.len(), 16);
        let heights = generate_heightfield(&params);
        let sample_params = TerrainParams {
            size_m: 80.0,
            ..params
        };
        for placement in &first {
            assert!((placement.position[0] - 10.0).abs() <= 33.6 + 1e-3);
            assert!((placement.position[2] + 5.0).abs() <= 33.6 + 1e-3);
            let surface = sample_heightfield(
                &sample_params,
                &heights,
                placement.position[0] - 10.0,
                placement.position[2] + 5.0,
            );
            let expected_y = 2.0 + surface * 90.0 + placement.scale * 0.35;
            assert!(
                (placement.position[1] - expected_y).abs() < 1e-3,
                "placement y {} != surface {expected_y}",
                placement.position[1]
            );
            assert!((0.42..=0.67).contains(&placement.shade));
        }
        let different = scatter_placements(&params, [10.0, 2.0, -5.0], 40.0, 90.0, 16, 43, &[]);
        assert_ne!(first, different);

        // Sculpted terrain: the placements follow the deltas, so scattered
        // props sit on the drawn surface instead of floating or burying.
        let raised_deltas = vec![0.05; params.sample_count()];
        let raised = scatter_placements(
            &params,
            [10.0, 2.0, -5.0],
            40.0,
            90.0,
            16,
            42,
            &raised_deltas,
        );
        for (flat, up) in first.iter().zip(&raised) {
            assert!(
                up.position[1] > flat.position[1],
                "{} is not above {}",
                up.position[1],
                flat.position[1]
            );
        }
    }

    #[test]
    fn brush_raises_the_centre_and_leaves_the_outside_alone() {
        let resolution = 16;
        let mut deltas = vec![0.0; 17 * 17];
        let changed = apply_brush(&mut deltas, resolution, 0.5, 0.5, 0.2, 3.0);
        assert!(changed > 0 && changed < deltas.len());
        let centre = deltas[8 * 17 + 8];
        assert!((centre - 3.0).abs() < 1e-4, "centre delta was {centre}");
        assert_eq!(deltas[0], 0.0, "corner must stay untouched");
        // Falloff decreases monotonically away from the centre.
        assert!(deltas[8 * 17 + 9] < centre && deltas[8 * 17 + 9] > 0.0);
        // A mismatched grid is refused outright.
        let mut wrong = vec![0.0; 10];
        assert_eq!(apply_brush(&mut wrong, resolution, 0.5, 0.5, 0.2, 1.0), 0);
    }

    #[test]
    fn effective_heights_apply_deltas_and_clamp_at_zero() {
        let params = TerrainParams {
            resolution: 8,
            mountain_height_m: 10.0,
            ..TerrainParams::default()
        };
        let generated = generate_heightfield(&params);
        // Wrong-size deltas are ignored.
        assert_eq!(effective_heightfield(&params, &[99.0; 3]), generated);
        let mut deltas = vec![0.0; generated.len()];
        deltas[40] = 2.5;
        deltas[41] = -1000.0;
        let effective = effective_heightfield(&params, &deltas);
        assert!((effective[40] - (generated[40] + 2.5)).abs() < 1e-4);
        assert_eq!(effective[41], 0.0, "heights never go below the base plane");
    }

    #[test]
    fn smoothing_a_spike_lowers_its_peak() {
        let mut deltas = vec![0.0; 17 * 17];
        deltas[8 * 17 + 8] = 10.0;
        let changed = apply_smooth(&mut deltas, 16, 0.5, 0.5, 0.25, 1.0);
        assert!(changed > 1);
        let peak = deltas[8 * 17 + 8];
        assert!(
            peak < 10.0,
            "peak should fall toward its neighbours, was {peak}"
        );
        assert!(deltas[8 * 17 + 9] > 0.0, "energy spreads to neighbours");
        // Zero strength changes nothing.
        let before = deltas.clone();
        assert_eq!(apply_smooth(&mut deltas, 16, 0.5, 0.5, 0.25, 0.0), 0);
        assert_eq!(deltas, before);
    }

    #[test]
    fn erosion_softens_a_spike_without_touching_flat_ground() {
        let params = TerrainParams {
            resolution: 16,
            mountain_height_m: 0.0,
            island: false,
            ..TerrainParams::default()
        };
        let mut deltas = vec![0.0; 17 * 17];
        deltas[8 * 17 + 8] = 10.0;
        let eroded = erode_deltas(&params, &deltas, 4, 0.5);
        let peak = eroded[8 * 17 + 8];
        assert!(
            peak < 10.0,
            "the spike must shed material, peak delta {peak}"
        );
        assert!(eroded[8 * 17 + 9] > 0.0, "material must land downhill");
        // Zero iterations are the identity.
        assert_eq!(erode_deltas(&params, &deltas, 0, 0.5), deltas);
        // Effective heights never go negative after erosion.
        let effective = effective_heightfield(&params, &eroded);
        assert!(effective.iter().all(|h| *h >= 0.0));
    }

    #[test]
    fn sampling_clamps_outside_and_interpolates_inside() {
        let params = TerrainParams {
            resolution: 8,
            size_m: 80.0,
            ..TerrainParams::default()
        };
        let heights = generate_heightfield(&params);
        let centre = sample_heightfield(&params, &heights, 0.0, 0.0);
        let centre_grid = heights[4 * 9 + 4];
        assert!(
            (centre - centre_grid).abs() < 1e-4,
            "centre sample {centre} != grid {centre_grid}"
        );
        let far_out = sample_heightfield(&params, &heights, 10_000.0, -10_000.0);
        // +x / -z clamps to the first row's last column.
        let corner = heights[8];
        assert!(far_out.is_finite());
        assert!(
            (far_out - corner).abs() < 1e-3,
            "clamped sample {far_out} != corner {corner}"
        );
        assert_eq!(sample_heightfield(&params, &[], 0.0, 0.0), 0.0);
    }
}
