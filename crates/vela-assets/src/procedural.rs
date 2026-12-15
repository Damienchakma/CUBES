//! Deterministic procedural material maps (ART_DIRECTION §6.4, texture form).
//!
//! The §6.4 recipes are written as world-space shader recipes. No per-material
//! UV scale exists in the scene format (`MaterialComponent` carries only map
//! paths), so the recipes are realised here as tileable 512x512 texture maps
//! that the existing pipeline already consumes (`scene.wgsl` group 1:
//! base colour, normal, packed ORM). What carries over unchanged from §6.4 is
//! the structure and the percentages; what changes is the coordinate frame:
//! metres become cycles-per-tile, albedo percentages become near-white linear
//! multipliers (the shader multiplies `baseColorTexture` into the authored
//! base colour, so hue and night grade stay authored), and the plaster
//! wall-base damp gradient is dropped because it is inherently non-tileable
//! in V (it remains a shader-side worldY recipe for later).
//!
//! All noise is seeded value noise with a sine-free integer hash, lattice
//! coordinates wrapped modulo an integer cycle count, so every map tiles on
//! both axes by construction. Normal maps are derived from each material's
//! height field by wrapped central differences. No external assets, no image
//! files are read; generation is pure CPU and byte-deterministic per seed.

/// Default map size for the Dark Fantasy Village set: 512x512 RGBA8.
pub const PROCEDURAL_MAP_SIZE: u32 = 512;

/// Base seed for the shipped village set; per-material seeds derive from it.
pub const DARK_FANTASY_SEED: u64 = 2026_1215;

/// The four §6.4 building materials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProceduralMaterial {
    Stone,
    Timber,
    Plaster,
    Shingle,
}

impl ProceduralMaterial {
    /// Stable file-name stem used for the generated maps.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stone => "stone",
            Self::Timber => "timber",
            Self::Plaster => "plaster",
            Self::Shingle => "shingle",
        }
    }

    /// §6.4 nominal roughness. Baked into the ORM green channel as a
    /// multiplier around this value's *variation*, not the absolute: the
    /// authored scalar roughness keeps its say and the map only varies it
    /// (see `Sample::roughness`).
    pub const fn nominal_roughness(self) -> f32 {
        match self {
            Self::Stone => 0.92,
            Self::Timber => 0.88,
            Self::Plaster => 0.95,
            Self::Shingle => 0.85,
        }
    }

    const fn seed(self) -> u64 {
        // Distinct, fixed streams so the four materials never share noise.
        match self {
            Self::Stone => DARK_FANTASY_SEED.wrapping_add(0x5_705E),
            Self::Timber => DARK_FANTASY_SEED.wrapping_add(0x7_1B8E),
            Self::Plaster => DARK_FANTASY_SEED.wrapping_add(0x9_1A57),
            Self::Shingle => DARK_FANTASY_SEED.wrapping_add(0x5_1116),
        }
    }
}

/// One generated RGBA8 map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProceduralTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The maps one material references: sRGB albedo, linear tangent-space
/// normal, linear packed ORM (R occlusion, G roughness multiplier, B metallic
/// which is always 0 for these dielectrics), plus the occlusion field as its
/// own map because `scene.wgsl` samples a dedicated occlusion binding
/// (`occlusion_texture`, binding 4) while the ORM sample only consumes G/B;
/// the R channel is kept packed for glTF-convention parity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialMaps {
    pub material: ProceduralMaterial,
    pub albedo: ProceduralTexture,
    pub normal: ProceduralTexture,
    pub orm: ProceduralTexture,
}

/// One file the CLI generator writes: a name plus its pixels.
#[derive(Clone, Debug)]
pub struct GeneratedMapFile {
    pub file_name: String,
    pub texture: ProceduralTexture,
}

/// Generates stone/timber/plaster/shingle albedo+normal+ORM+occlusion at
/// 512x512 with the fixed village seeds. Deterministic: identical calls
/// produce identical bytes.
pub fn dark_fantasy_maps() -> Vec<GeneratedMapFile> {
    let mut files = Vec::with_capacity(16);
    for material in [
        ProceduralMaterial::Stone,
        ProceduralMaterial::Timber,
        ProceduralMaterial::Plaster,
        ProceduralMaterial::Shingle,
    ] {
        let maps = generate_material_maps(material, PROCEDURAL_MAP_SIZE);
        let occlusion = occlusion_from_orm(&maps.orm);
        for (slot, texture) in [
            ("albedo", maps.albedo),
            ("normal", maps.normal),
            ("orm", maps.orm),
            ("occlusion", occlusion),
        ] {
            files.push(GeneratedMapFile {
                file_name: format!("{}_{slot}.png", material.name()),
                texture,
            });
        }
    }
    files
}

/// Extracts the ORM red (occlusion) channel as a standalone linear map.
fn occlusion_from_orm(orm: &ProceduralTexture) -> ProceduralTexture {
    let mut rgba = Vec::with_capacity(orm.rgba.len());
    for px in orm.rgba.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[px[0], px[0], px[0], 255]);
    }
    ProceduralTexture {
        width: orm.width,
        height: orm.height,
        rgba,
    }
}

/// Generates the three maps for one material at `size`x`size` (square; the
/// recipes are written for square tiles, tests use smaller sizes).
pub fn generate_material_maps(material: ProceduralMaterial, size: u32) -> MaterialMaps {
    generate_material_maps_with_seed(material, material.seed(), size)
}

/// As [`generate_material_maps`] with an explicit seed.
pub fn generate_material_maps_with_seed(
    material: ProceduralMaterial,
    seed: u64,
    size: u32,
) -> MaterialMaps {
    assert!(size >= 8, "procedural maps need a usable tile size");
    let n = size as usize;
    let mut albedo = vec![0u8; n * n * 4];
    let mut orm = vec![0u8; n * n * 4];
    let mut height = vec![0.0f32; n * n];
    for y in 0..n {
        let v = y as f32 / size as f32;
        for x in 0..n {
            let u = x as f32 / size as f32;
            let sample = sample(material, seed, u, v);
            let i = y * n + x;
            height[i] = sample.height;
            // Albedo textures upload as sRGB: encode the linear multiplier
            // so the sampled (decoded) value equals the recipe percentage.
            // The 0.92 factor is headroom: recipe multipliers can exceed 1.0
            // (noise means are not exactly 0.5 per seed), and a hard clamp at
            // 1.0 would saturate those areas to flat white.
            let gray = linear_to_srgb_byte((sample.albedo * 0.92).clamp(0.0, 1.0));
            albedo[i * 4] = gray;
            albedo[i * 4 + 1] = gray;
            albedo[i * 4 + 2] = gray;
            albedo[i * 4 + 3] = 255;
            orm[i * 4] = float_to_byte(sample.occlusion.clamp(0.0, 1.0));
            orm[i * 4 + 1] = float_to_byte(sample.roughness.clamp(0.0, 1.0));
            orm[i * 4 + 2] = 0; // metallic: these materials are dielectrics.
            orm[i * 4 + 3] = 255;
        }
    }
    let normal = height_to_normal(&height, n, material.normal_strength());
    MaterialMaps {
        material,
        albedo: ProceduralTexture {
            width: size,
            height: size,
            rgba: albedo,
        },
        normal,
        orm: ProceduralTexture {
            width: size,
            height: size,
            rgba: orm,
        },
    }
}

/// One pixel of the recipe field: linear albedo multiplier (1.0 = authored
/// base colour unchanged), height for the normal derivation, roughness
/// multiplier for ORM green, occlusion for ORM red.
#[derive(Clone, Copy, Debug)]
struct Sample {
    albedo: f32,
    height: f32,
    roughness: f32,
    occlusion: f32,
}

impl ProceduralMaterial {
    const fn normal_strength(self) -> f32 {
        match self {
            Self::Stone => 1.15,
            Self::Timber => 0.95,
            Self::Plaster => 0.45,
            Self::Shingle => 1.35,
        }
    }
}

/// Evaluates a material recipe at normalised tile coordinates `(u, v)`.
/// Periodic in both axes with period 1 (integer cycle counts everywhere and
/// wrapped cell/shingle indices), so `sample(0, v) == sample(1, v)`.
fn sample(material: ProceduralMaterial, seed: u64, u: f32, v: f32) -> Sample {
    match material {
        ProceduralMaterial::Stone => stone(seed, u, v),
        ProceduralMaterial::Timber => timber(seed, u, v),
        ProceduralMaterial::Plaster => plaster(seed, u, v),
        ProceduralMaterial::Shingle => shingle(seed, u, v),
    }
}

/// §6.4 stone: 6 quantised strata bands per tile (12% edge darkening),
/// cellular value-noise patches at 3 cycles/tile splitting albedo +/-10%,
/// voronoi block joints at 8 cells/tile (edge darkening to -38%, recessed,
/// occlusion down), per-block tint +/-6%.
fn stone(seed: u64, u: f32, v: f32) -> Sample {
    let bands = 6.0;
    let yb = v * bands;
    let band = yb.floor();
    let bf = yb - band;
    let band_edge = bf.min(1.0 - bf);
    let edge_prox = 1.0 - smoothstep(0.0, 0.14, band_edge);
    let mut albedo = 1.0 - 0.12 * edge_prox;

    let patch = fbm(seed ^ 0x5709, u, v, 3.0, 3);
    albedo *= 1.0 + (patch - 0.5) * 0.20;

    let (f1, f2, cell_hash) = voronoi(seed ^ 0xB10C, u, v, 8.0);
    let edge_dist = (f2 - f1) * 8.0; // in cell units
    let joint = 1.0 - smoothstep(0.02, 0.12, edge_dist);
    albedo *= 1.0 - 0.38 * joint;
    albedo *= 0.94 + 0.12 * cell_hash;

    let mut height =
        (patch - 0.5) * 0.7 + (hash2(seed ^ 0xBA7D, (band as i64).rem_euclid(6), 0) - 0.5) * 0.25;
    height -= 0.55 * (1.0 - smoothstep(0.03, 0.18, edge_dist));
    height -= 0.30 * edge_prox;

    Sample {
        albedo: albedo.clamp(0.05, 1.05),
        height,
        roughness: (0.97 + (patch - 0.5) * 0.08 + joint * 0.03).clamp(0.85, 1.0),
        occlusion: (1.0 - 0.28 * joint).clamp(0.6, 1.0),
    }
}

/// §6.4 timber: 8 planks per tile, sine grain modulated +/-12% with noise
/// warp, plank gaps darkened 35% (recessed, occlusion down), per-plank tint
/// +/-8%, knot pits where the coarse noise peaks (-30% albedo, recessed).
fn timber(seed: u64, u: f32, v: f32) -> Sample {
    let planks = 8.0;
    let yb = v * planks;
    let plank = yb.floor();
    let pf = yb - plank;
    let gap_edge = pf.min(1.0 - pf);
    let gap = 1.0 - smoothstep(0.015, 0.11, gap_edge);

    let warp = fbm(seed ^ 0xA123, u, v, 2.0, 2);
    let grain_phase = (yb * 7.0 + warp * 1.6) * std::f32::consts::TAU;
    let grain = grain_phase.sin();
    let fine = fbm(seed ^ 0xF17E, u, v, 24.0, 2);

    let mut albedo = 1.0 + 0.12 * grain + (fine - 0.5) * 0.08;
    albedo *= 0.92 + 0.16 * hash2(seed ^ 0x91A9, (plank as i64).rem_euclid(8), 7);
    albedo *= 1.0 - 0.35 * gap;

    let knot_field = fbm(seed ^ 0x1907, u, v, 3.0, 2);
    let knot = smoothstep(0.72, 0.90, knot_field);
    albedo *= 1.0 - 0.30 * knot;

    Sample {
        albedo: albedo.clamp(0.05, 1.05),
        height: 0.10 * grain + (fine - 0.5) * 0.25 - 0.60 * gap - 0.55 * knot,
        roughness: (0.96 + (fine - 0.5) * 0.10 + gap * 0.04).clamp(0.82, 1.0),
        occlusion: (1.0 - 0.25 * gap - 0.10 * knot).clamp(0.65, 1.0),
    }
}

/// §6.4 plaster: low-frequency noise at 2 cycles/tile (albedo +/-8%), fine
/// noise at 14 cycles/tile (+/-3%), subtle height from both. The §6.4
/// wall-base damp gradient is a worldY shader term and is intentionally not
/// baked: it cannot tile in V.
fn plaster(seed: u64, u: f32, v: f32) -> Sample {
    let low = fbm(seed ^ 0x10A5, u, v, 2.0, 2);
    let fine = fbm(seed ^ 0xF14E, u, v, 14.0, 3);
    let albedo = 1.0 + (low - 0.5) * 0.16 + (fine - 0.5) * 0.06;
    Sample {
        albedo: albedo.clamp(0.05, 1.05),
        height: (low - 0.5) * 0.35 + (fine - 0.5) * 0.65,
        roughness: (0.98 + (fine - 0.5) * 0.08).clamp(0.88, 1.0),
        occlusion: (0.95 + 0.05 * low).clamp(0.85, 1.0),
    }
}

/// §6.4 shingle: 8 rows per tile, alternate rows offset half a shingle,
/// 6 shingles per row with per-shingle hash tint +/-15%, row shadow line
/// over the bottom 15% of each row (-30% albedo, stepped height), vertical
/// joints darkened 20%.
fn shingle(seed: u64, u: f32, v: f32) -> Sample {
    let rows = 8.0;
    let yb = v * rows;
    let row = yb.floor();
    let rf = yb - row;
    let offset = if (row as i64).rem_euclid(2) == 0 {
        0.0
    } else {
        0.5
    };
    let cols = 6.0;
    let xb = u * cols + offset;
    let col = xb.floor();
    let cf = xb - col;

    // Wrapped indices keep the hash tint periodic across the tile seam.
    let tint_hash = hash2(
        seed ^ 0x51A6,
        (col as i64).rem_euclid(6),
        (row as i64).rem_euclid(8),
    );
    let mut albedo = 1.0 + (tint_hash - 0.5) * 0.30;

    let shadow = smoothstep(0.78, 0.99, rf);
    albedo *= 1.0 - 0.30 * shadow;

    let joint_edge = cf.min(1.0 - cf);
    let joint = 1.0 - smoothstep(0.01, 0.07, joint_edge);
    albedo *= 1.0 - 0.20 * joint;

    let worn = fbm(seed ^ 0x0E12, u, v, 5.0, 2);
    albedo *= 1.0 + (worn - 0.5) * 0.08;

    Sample {
        albedo: albedo.clamp(0.05, 1.05),
        height: -0.45 * shadow - 0.25 * joint + (tint_hash - 0.5) * 0.15,
        roughness: (0.97 + (tint_hash - 0.5) * 0.10 + shadow * 0.03).clamp(0.85, 1.0),
        occlusion: (1.0 - 0.18 * shadow - 0.12 * joint).clamp(0.7, 1.0),
    }
}

// ---------------------------------------------------------------------------
// Tileable noise primitives.
// ---------------------------------------------------------------------------

/// Sine-free integer hash of a lattice point into [0, 1), splitmix64-style.
/// Deterministic across platforms (integer arithmetic only).
fn hash2(seed: u64, x: i64, y: i64) -> f32 {
    let mut z = seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 40) as f32) / (1u64 << 24) as f32
}

/// Smoothstep on [a, b] (a < b), clamped.
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Periodic value noise: `cycles` lattice cells across the tile, lattice
/// coordinates wrapped modulo `cycles`, so the field has period 1 in both
/// axes.
fn value_noise(seed: u64, u: f32, v: f32, cycles: f32) -> f32 {
    let gx = u * cycles;
    let gy = v * cycles;
    let ix = gx.floor();
    let iy = gy.floor();
    let fx = gx - ix;
    let fy = gy - iy;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let period = cycles as i64;
    let x0 = ix as i64;
    let y0 = iy as i64;
    let h00 = hash2(seed, x0.rem_euclid(period), y0.rem_euclid(period));
    let h10 = hash2(seed, (x0 + 1).rem_euclid(period), y0.rem_euclid(period));
    let h01 = hash2(seed, x0.rem_euclid(period), (y0 + 1).rem_euclid(period));
    let h11 = hash2(
        seed,
        (x0 + 1).rem_euclid(period),
        (y0 + 1).rem_euclid(period),
    );
    h00 + (h10 - h00) * sx + (h01 - h00) * sy + (h00 - h10 - h01 + h11) * sx * sy
}

/// Fractal value noise with `octaves` doublings of an integer cycle count
/// (periodicity preserved octave by octave).
fn fbm(seed: u64, u: f32, v: f32, cycles: f32, octaves: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut total = 0.0f32;
    let mut c = cycles;
    for octave in 0..octaves {
        sum += amp * value_noise(seed.wrapping_add(octave as u64 * 0x9E37), u, v, c);
        total += amp;
        amp *= 0.5;
        c *= 2.0;
    }
    sum / total
}

/// Tileable voronoi: returns (nearest distance, second-nearest distance,
/// hash of the nearest cell) in tile units. Feature points sit at hashed
/// positions inside each cell; distances use torus deltas so edges wrap.
fn voronoi(seed: u64, u: f32, v: f32, cells: f32) -> (f32, f32, f32) {
    let gx = u * cells;
    let gy = v * cells;
    let cx = gx.floor() as i64;
    let cy = gy.floor() as i64;
    let period = cells as i64;
    let mut f1 = f32::INFINITY;
    let mut f2 = f32::INFINITY;
    let mut nearest_hash = 0.0f32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let cell_x = cx + ox;
            let cell_y = cy + oy;
            let wx = cell_x.rem_euclid(period);
            let wy = cell_y.rem_euclid(period);
            let px = (cell_x as f32 + hash2(seed, wx, wy)) / cells;
            let py = (cell_y as f32 + hash2(seed ^ 0xFE47, wx, wy)) / cells;
            let dx = torus_delta(u - px);
            let dy = torus_delta(v - py);
            let d = (dx * dx + dy * dy).sqrt();
            if d < f1 {
                f2 = f1;
                f1 = d;
                nearest_hash = hash2(seed ^ 0xCE11, wx, wy);
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f1, f2, nearest_hash)
}

/// Shortest signed delta on the unit torus, in [-0.5, 0.5].
fn torus_delta(d: f32) -> f32 {
    d - d.round()
}

// ---------------------------------------------------------------------------
// Height -> tangent-space normal, plus byte helpers.
// ---------------------------------------------------------------------------

/// Wrapped central-difference normals from a row-major height field.
/// Image space: +x right, +y down (row direction); the bitangent the shader
/// derives from screen-space derivatives follows increasing V, which is the
/// image row direction for this loader (no vertical flip on upload), so the
/// green channel is `-dh/dy` in image space.
fn height_to_normal(height: &[f32], n: usize, strength: f32) -> ProceduralTexture {
    let mut rgba = vec![0u8; n * n * 4];
    let at = |x: usize, y: usize| height[y * n + x];
    for y in 0..n {
        let y_prev = (y + n - 1) % n;
        let y_next = (y + 1) % n;
        for x in 0..n {
            let x_prev = (x + n - 1) % n;
            let x_next = (x + 1) % n;
            let dx = (at(x_next, y) - at(x_prev, y)) * strength;
            let dy = (at(x, y_next) - at(x, y_prev)) * strength;
            let len = (dx * dx + dy * dy + 1.0).sqrt();
            let i = (y * n + x) * 4;
            rgba[i] = float_to_byte((-dx / len) * 0.5 + 0.5);
            rgba[i + 1] = float_to_byte((-dy / len) * 0.5 + 0.5);
            rgba[i + 2] = float_to_byte((1.0 / len) * 0.5 + 0.5);
            rgba[i + 3] = 255;
        }
    }
    ProceduralTexture {
        width: n as u32,
        height: n as u32,
        rgba,
    }
}

fn float_to_byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// sRGB-encode a linear value (the albedo slot uploads as `Rgba8UnormSrgb`).
fn linear_to_srgb_byte(linear: f32) -> u8 {
    let l = linear.clamp(0.0, 1.0);
    let srgb = if l <= 0.003_130_8 {
        12.92 * l
    } else {
        1.055 * l.powf(1.0 / 2.2) - 0.055
    };
    float_to_byte(srgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_SIZE: u32 = 128;
    const ALL: [ProceduralMaterial; 4] = [
        ProceduralMaterial::Stone,
        ProceduralMaterial::Timber,
        ProceduralMaterial::Plaster,
        ProceduralMaterial::Shingle,
    ];

    #[test]
    fn generation_is_deterministic_and_seed_sensitive() {
        for material in ALL {
            let a = generate_material_maps_with_seed(material, 42, TEST_SIZE);
            let b = generate_material_maps_with_seed(material, 42, TEST_SIZE);
            assert_eq!(a.albedo.rgba, b.albedo.rgba, "{material:?} albedo");
            assert_eq!(a.normal.rgba, b.normal.rgba, "{material:?} normal");
            assert_eq!(a.orm.rgba, b.orm.rgba, "{material:?} orm");

            let other = generate_material_maps_with_seed(material, 43, TEST_SIZE);
            assert_ne!(a.albedo.rgba, other.albedo.rgba, "{material:?} seed");
            assert_ne!(a.normal.rgba, other.normal.rgba, "{material:?} seed");
        }
    }

    #[test]
    fn dark_fantasy_set_has_sixteen_named_maps_at_full_size() {
        let files = dark_fantasy_maps();
        assert_eq!(files.len(), 16);
        for material in ALL {
            for slot in ["albedo", "normal", "orm", "occlusion"] {
                let name = format!("{}_{slot}.png", material.name());
                let file = files.iter().find(|f| f.file_name == name).unwrap();
                assert_eq!(file.texture.width, PROCEDURAL_MAP_SIZE);
                assert_eq!(file.texture.height, PROCEDURAL_MAP_SIZE);
                assert_eq!(
                    file.texture.rgba.len(),
                    (PROCEDURAL_MAP_SIZE * PROCEDURAL_MAP_SIZE * 4) as usize
                );
            }
            // The standalone occlusion map must be exactly the ORM red
            // channel (the shader samples it through its own binding).
            let orm = files
                .iter()
                .find(|f| f.file_name == format!("{}_orm.png", material.name()))
                .unwrap();
            let occ = files
                .iter()
                .find(|f| f.file_name == format!("{}_occlusion.png", material.name()))
                .unwrap();
            for (o_px, a_px) in orm
                .texture
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(occ.texture.rgba.as_chunks::<4>().0.iter())
            {
                assert_eq!(a_px[0], o_px[0]);
                assert_eq!(a_px[0], a_px[1]);
                assert_eq!(a_px[1], a_px[2]);
            }
        }
    }

    #[test]
    fn recipe_field_is_periodic_on_both_axes() {
        // The tileability guarantee, at the field level: u=0/u=1 and v=0/v=1
        // must evaluate identically (integer cycle counts + wrapped
        // cell/shingle indices make this exact up to fp trig argument size).
        for material in ALL {
            for step in 0..16 {
                let t = step as f32 / 16.0 + 0.03125;
                let left = sample(material, 7, 0.0, t);
                let right = sample(material, 7, 1.0, t);
                assert_almost_same(left, right, material, "u wrap");
                let top = sample(material, 7, t, 0.0);
                let bottom = sample(material, 7, t, 1.0);
                assert_almost_same(top, bottom, material, "v wrap");
            }
        }
    }

    fn assert_almost_same(a: Sample, b: Sample, material: ProceduralMaterial, what: &str) {
        for (x, y, field) in [
            (a.albedo, b.albedo, "albedo"),
            (a.height, b.height, "height"),
            (a.roughness, b.roughness, "roughness"),
            (a.occlusion, b.occlusion, "occlusion"),
        ] {
            assert!(
                (x - y).abs() < 1e-3,
                "{material:?} {what}: {field} differs ({x} vs {y})"
            );
        }
    }

    #[test]
    fn generated_maps_tile_without_a_seam() {
        // Output-level continuity: the wrap step (last column -> first) must
        // be comparable to ordinary neighbour steps, not a cliff.
        for material in ALL {
            let maps = generate_material_maps_with_seed(material, 99, TEST_SIZE);
            let n = TEST_SIZE as usize;
            let channel =
                |tex: &ProceduralTexture, x: usize, y: usize| tex.rgba[(y * n + x) * 4] as f32;
            for tex in [&maps.albedo, &maps.normal, &maps.orm] {
                let mut wrap_total = 0.0f32;
                let mut neighbour_total = 0.0f32;
                let mut count = 0.0f32;
                for y in 0..n {
                    wrap_total += (channel(tex, 0, y) - channel(tex, n - 1, y)).abs();
                    neighbour_total += (channel(tex, 1, y) - channel(tex, 0, y)).abs();
                    count += 1.0;
                }
                // Horizontal seam only here; the v seam is covered field-level
                // above and by the same construction. Compare means.
                let wrap_mean = wrap_total / count;
                let neighbour_mean = neighbour_total / count;
                assert!(
                    wrap_mean <= neighbour_mean * 6.0 + 24.0,
                    "{material:?} seam too strong: wrap {wrap_mean} vs neighbour {neighbour_mean}"
                );
            }
        }
    }

    #[test]
    fn normal_maps_are_unit_length_with_positive_z() {
        for material in ALL {
            let maps = generate_material_maps_with_seed(material, 5, TEST_SIZE);
            let mut min_z = f32::INFINITY;
            for px in maps.normal.rgba.as_chunks::<4>().0 {
                let nx = px[0] as f32 / 255.0 * 2.0 - 1.0;
                let ny = px[1] as f32 / 255.0 * 2.0 - 1.0;
                let nz = px[2] as f32 / 255.0 * 2.0 - 1.0;
                let len2 = nx * nx + ny * ny + nz * nz;
                assert!(
                    (0.8..=1.2).contains(&len2),
                    "{material:?} normal length^2 {len2}"
                );
                min_z = min_z.min(nz);
                assert_eq!(px[3], 255);
            }
            assert!(min_z > 0.2, "{material:?} min normal z {min_z}");
        }
    }

    #[test]
    fn output_is_not_constant_and_orm_is_sane() {
        for material in ALL {
            let maps = generate_material_maps_with_seed(material, 11, TEST_SIZE);
            let red: Vec<u8> = maps.albedo.rgba.iter().step_by(4).copied().collect();
            // Measure contrast in decoded linear space: near-white bytes
            // compress under sRGB encoding, and plaster is deliberately the
            // subtlest recipe (spec: +/-8% low frequency, +/-3% fine), so a
            // byte-space threshold would misjudge it.
            let linear: Vec<f32> = red.iter().map(|v| (*v as f32 / 255.0).powf(2.2)).collect();
            let mean = linear.iter().sum::<f32>() / linear.len() as f32;
            let variance =
                linear.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / linear.len() as f32;
            assert!(
                variance.sqrt() > 0.008,
                "{material:?} albedo linear std {} too low",
                variance.sqrt()
            );
            let mut distinct = std::collections::HashSet::new();
            distinct.extend(red.iter().copied());
            // Near-white sRGB bytes quantise coarsely; even plaster (the
            // subtlest recipe) spans ~10 distinct byte values at +/-8%.
            assert!(distinct.len() > 8, "{material:?} too few distinct values");

            // ORM: metallic channel is always 0, roughness G stays in a
            // plausible multiplier band, occlusion never exceeds opaque.
            for px in maps.orm.rgba.as_chunks::<4>().0 {
                assert_eq!(px[2], 0, "{material:?} metallic must be 0");
                assert_eq!(px[3], 255);
                assert!(px[0] > 120, "{material:?} occlusion byte {}", px[0]);
                assert!(
                    (180..=255).contains(&px[1]),
                    "{material:?} roughness byte {}",
                    px[1]
                );
            }
            // Albedo is a near-white multiplier: every channel equal (grey),
            // so authored hues pass through untouched.
            for px in maps.albedo.rgba.as_chunks::<4>().0 {
                assert_eq!(px[0], px[1]);
                assert_eq!(px[1], px[2]);
            }
        }
    }

    #[test]
    fn nominal_roughness_matches_the_spec_table() {
        assert_eq!(ProceduralMaterial::Stone.nominal_roughness(), 0.92);
        assert_eq!(ProceduralMaterial::Timber.nominal_roughness(), 0.88);
        assert_eq!(ProceduralMaterial::Plaster.nominal_roughness(), 0.95);
        assert_eq!(ProceduralMaterial::Shingle.nominal_roughness(), 0.85);
    }
}
