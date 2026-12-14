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
