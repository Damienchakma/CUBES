//! Progressive CPU landscape rendering: the Render Lab's offline path.
//!
//! This is a small, honest raymarcher over the same generated heightfields
//! the real-time renderer draws, so an artist can proof a landscape on any
//! machine — including one with no usable GPU — and get pixel-stable output
//! for a given scene and seed. It renders in horizontal bands, reports
//! progress per band, and honours a cancellation flag between bands, which
//! is the shape a queued/gallery render job needs. It is not a path tracer:
//! one bounce of sun visibility (a short horizon march), sky gradient,
//! height fog and a reflective water plane. Those limits are stated here
//! rather than hidden.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::environment::ToneMappingMode;
use crate::snapshot::{
    SceneSnapshot, SnapshotEnvironment, SnapshotSpotLight, select_snapshot_dynamic_lights,
    snapshot_point_light_attenuation, snapshot_spot_cone_factor,
};
use crate::terrain::{TerrainParams, effective_heightfield};

/// Everything the offline renderer needs to know about one terrain entity.
/// `params` are the unit-sheet parameters (as `MeshComponent::terrain_params`
/// returns: `size_m` 2, `mountain_height_m` 0.42); world size and relief
/// come from `scale`, exactly like the entity transform in the real-time path.
/// How much of the sky a leaf lets through: the diffuse transmittance of a
/// thin leaf is roughly a fifth to a third.
const LEAF_TRANSMITTANCE: f32 = 0.38;

/// What blocks the sky in one direction, as classified by
/// [`SceneRenderer::sky_blocker`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SkyBlocker {
    /// Nothing does.
    Clear,
    /// Only a thin sheet (a leaf).
    Leaf,
    /// A solid surface.
    Solid,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OfflineTerrain {
    pub params: TerrainParams,
    /// Sculpted deltas, `(resolution + 1)^2` row-major (may be empty).
    pub deltas: Vec<f32>,
    /// World centre of the sheet.
    pub center: [f32; 3],
    /// World size of the sheet: full footprint width/depth in metres on
    /// x/z, and the relief scale (entity Y scale) on y.
    pub scale: [f32; 3],
}

/// A complete offline landscape render request.
#[derive(Clone, Debug, PartialEq)]
pub struct OfflineRenderJob {
    pub width: u32,
    pub height: u32,
    pub camera_position: [f32; 3],
    pub camera_forward: [f32; 3],
    pub vertical_fov_degrees: f32,
    pub terrain: OfflineTerrain,
    /// World height of the water plane, if the scene wants one.
    pub water_level: Option<f32>,
    /// Water colour (linear RGB).
    pub water_color: [f32; 3],
    /// Direction *toward* the sun, normalised by the caller or here.
    pub sun_direction: [f32; 3],
    pub sun_color: [f32; 3],
    pub sky_top: [f32; 3],
    pub sky_horizon: [f32; 3],
    /// The equirectangular HDRI of the sky when the scene uses one: it
    /// replaces the top/horizon gradient (the sun glow is still added).
    pub sky_hdri: Option<std::sync::Arc<HdriImage>>,
    pub fog_color: [f32; 3],
    pub fog_density: f32,
    pub ambient: [f32; 3],
    pub exposure: f32,
}

impl Default for OfflineRenderJob {
    fn default() -> Self {
        Self {
            width: 320,
            height: 180,
            camera_position: [0.0, 30.0, 120.0],
            camera_forward: [0.0, -0.12, -1.0],
            vertical_fov_degrees: 55.0,
            terrain: OfflineTerrain {
                params: TerrainParams {
                    seed: 1337,
                    resolution: 64,
                    size_m: 2.0,
                    mountain_height_m: 0.42,
                    island: true,
                },
                deltas: Vec::new(),
                center: [0.0, 0.0, 0.0],
                scale: [400.0, 60.0, 400.0],
            },
            water_level: Some(2.0),
            water_color: [0.035, 0.10, 0.115],
            sun_direction: [-0.45, 0.62, -0.35],
            sun_color: [1.0, 0.84, 0.62],
            sky_top: [0.16, 0.34, 0.64],
            sky_horizon: [0.62, 0.78, 0.95],
            sky_hdri: None,
            fog_color: [0.62, 0.74, 0.78],
            fog_density: 0.0012,
            ambient: [0.35, 0.42, 0.38],
            exposure: 1.15,
        }
    }
}

/// Why a render stopped early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfflineRenderError {
    Cancelled,
    /// The requested image is beyond the renderer's size budget.
    TooLarge,
}

fn normalize(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-6 && v.iter().all(|c| c.is_finite()) {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        fallback
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The world-space height of the terrain surface at a point, or `None`
/// outside the sheet.
struct Surface {
    heights: Vec<f32>,
    params: TerrainParams,
    center: [f32; 3],
    scale: [f32; 3],
}

impl Surface {
    fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        let half_x = self.scale[0] * 0.5;
        let half_z = self.scale[2] * 0.5;
        if (x - self.center[0]).abs() > half_x || (z - self.center[2]).abs() > half_z {
            return None;
        }
        // Bilinear over the grid with per-axis footprints: sample_heightfield
        // assumes a square sheet, which would stretch a non-square terrain.
        let resolution = self.params.resolution.max(1);
        let side = resolution as usize + 1;
        let gx = (((x - self.center[0]) / self.scale[0].max(0.001)) + 0.5) * resolution as f32;
        let gz = (((z - self.center[2]) / self.scale[2].max(0.001)) + 0.5) * resolution as f32;
        let ix = (gx.floor() as usize).min(side - 2);
        let iz = (gz.floor() as usize).min(side - 2);
        let fx = (gx - ix as f32).clamp(0.0, 1.0);
        let fz = (gz - iz as f32).clamp(0.0, 1.0);
        let at = |column: usize, row: usize| self.heights[row * side + column];
        let low = at(ix, iz) + (at(ix + 1, iz) - at(ix, iz)) * fx;
        let high = at(ix, iz + 1) + (at(ix + 1, iz + 1) - at(ix, iz + 1)) * fx;
        Some(self.center[1] + (low + (high - low) * fz) * self.scale[1])
    }

    fn normal_at(&self, x: f32, z: f32, height: f32) -> [f32; 3] {
        let resolution = self.params.resolution.max(1) as f32;
        let ex = (self.scale[0] / resolution * 0.5).max(0.01);
        let ez = (self.scale[2] / resolution * 0.5).max(0.01);
        let hx = self.height_at(x + ex, z).unwrap_or(height);
        let lx = self.height_at(x - ex, z).unwrap_or(height);
        let hz = self.height_at(x, z + ez).unwrap_or(height);
        let lz = self.height_at(x, z - ez).unwrap_or(height);
        normalize(
            [-(hx - lx) / (2.0 * ex), 1.0, -(hz - lz) / (2.0 * ez)],
            [0.0, 1.0, 0.0],
        )
    }
}

fn sky_color(job: &OfflineRenderJob, direction: [f32; 3]) -> [f32; 3] {
    let mut color = match job.sky_hdri.as_deref() {
        Some(hdri) => hdri.sample(direction),
        None => {
            let horizon_mix = smoothstep(-0.02, 0.45, direction[1]);
            mix3(job.sky_horizon, job.sky_top, horizon_mix)
        }
    };
    let sun_dir = normalize(job.sun_direction, [0.0, 1.0, 0.0]);
    let alignment =
        (direction[0] * sun_dir[0] + direction[1] * sun_dir[1] + direction[2] * sun_dir[2])
            .max(0.0);
    let glow = alignment.powf(180.0) * 0.35 + smoothstep(0.9985, 0.9995, alignment) * 3.0;
    color[0] += glow * job.sun_color[0];
    color[1] += glow * job.sun_color[1];
    color[2] += glow * job.sun_color[2];
    color
}

/// A decoded equirectangular HDRI: sRGB-encoded RGBA8 pixels, row-major,
/// the first row at the zenith (the same layout the GPU samples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HdriImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl HdriImage {
    /// The colour in a direction, bilinear, wrapping in longitude and
    /// clamping in latitude. The 8-bit sRGB values are decoded to linear.
    pub fn sample(&self, direction: [f32; 3]) -> [f32; 3] {
        if self.width == 0 || self.height == 0 {
            return [0.0; 3];
        }
        let direction = normalize(direction, [0.0, 0.0, -1.0]);
        // The same mapping as the sky shader: longitude around +Y, latitude
        // from the zenith down.
        let u = direction[2].atan2(direction[0]) / std::f32::consts::TAU + 0.5;
        let v = direction[1].clamp(-1.0, 1.0).acos() / std::f32::consts::PI;
        let x = u * self.width as f32 - 0.5;
        let y = v * self.height as f32 - 0.5;
        let x0 = x.floor() as i64;
        let y0 = y.floor() as i64;
        let fx = x - x0 as f32;
        let fy = y - y0 as f32;
        let texel = |x: i64, y: i64| -> [f32; 3] {
            let column = x.rem_euclid(self.width as i64) as usize;
            let row = y.clamp(0, self.height as i64 - 1) as usize;
            let index = (row * self.width as usize + column) * 4;
            let decode = |value: u8| {
                let value = value as f32 / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            [
                decode(self.rgba[index]),
                decode(self.rgba[index + 1]),
                decode(self.rgba[index + 2]),
            ]
        };
        let top = mix3(texel(x0, y0), texel(x0 + 1, y0), fx);
        let bottom = mix3(texel(x0, y0 + 1), texel(x0 + 1, y0 + 1), fx);
        mix3(top, bottom, fy)
    }
}

/// Cheap horizon shadow: marches toward the sun and asks whether the
/// terrain rises above the light ray. Returns 1 for lit, 0.35 for shaded.
fn sun_visibility(surface: &Surface, point: [f32; 3], sun_dir: [f32; 3]) -> f32 {
    // Bound by the sheet diagonal (nothing beyond it can occlude), and cap
    // step growth at two cells so narrow ridges are not jumped over.
    let diagonal =
        (surface.scale[0] * surface.scale[0] + surface.scale[2] * surface.scale[2]).sqrt() * 1.5;
    let cell = (surface.scale[0].max(surface.scale[2]) / surface.params.resolution.max(1) as f32)
        .max(0.01);
    let mut distance = 2.0_f32;
    while distance < diagonal {
        let probe = [
            point[0] + sun_dir[0] * distance,
            point[1] + sun_dir[1] * distance,
            point[2] + sun_dir[2] * distance,
        ];
        if let Some(ground) = surface.height_at(probe[0], probe[2])
            && probe[1] < ground + 0.05
        {
            return 0.35;
        }
        distance = (distance * 1.45).min(distance + cell * 2.0);
    }
    1.0
}

fn terrain_albedo(job: &OfflineRenderJob, height_world: f32, slope: f32) -> [f32; 3] {
    // Height bands in local sheet units (canonical mountain is 0.42 tall):
    // valley grass, rising meadow, rock on steeps and near the peak, snow
    // only at the very top of tall generated mountains.
    let local = (height_world - job.terrain.center[1])
        / job.terrain.scale[1].max(0.001)
        / job.terrain.params.mountain_height_m.max(0.001);
    let grass = [0.16, 0.34, 0.12];
    let meadow = [0.30, 0.42, 0.16];
    let rock = [0.36, 0.33, 0.30];
    let snow = [0.92, 0.94, 0.97];
    let mut color = mix3(grass, meadow, smoothstep(0.1, 0.55, local));
    color = mix3(color, rock, smoothstep(0.35, 0.75, slope));
    color = mix3(color, rock, smoothstep(0.72, 0.95, local) * 0.7);
    color = mix3(
        color,
        snow,
        smoothstep(0.9, 1.0, local) * smoothstep(0.55, 0.25, slope),
    );
    color
}

fn shade_terrain(
    job: &OfflineRenderJob,
    surface: &Surface,
    point: [f32; 3],
    normal: [f32; 3],
) -> [f32; 3] {
    let sun_dir = normalize(job.sun_direction, [0.0, 1.0, 0.0]);
    let ndotl = (normal[0] * sun_dir[0] + normal[1] * sun_dir[1] + normal[2] * sun_dir[2]).max(0.0);
    let visibility = if ndotl > 0.001 {
        sun_visibility(surface, point, sun_dir)
    } else {
        0.35
    };
    let slope = 1.0 - normal[1].clamp(0.0, 1.0);
    let albedo = terrain_albedo(job, point[1], slope);
    [
        albedo[0] * (job.ambient[0] + job.sun_color[0] * ndotl * visibility),
        albedo[1] * (job.ambient[1] + job.sun_color[1] * ndotl * visibility),
        albedo[2] * (job.ambient[2] + job.sun_color[2] * ndotl * visibility),
    ]
}

fn shade_water(job: &OfflineRenderJob, _point: [f32; 3], direction: [f32; 3]) -> [f32; 3] {
    // Mirror reflection of the sky plus the deep body colour, Fresnel by
    // incidence. The reflection is of the sky only — this renderer does not
    // trace reflected terrain (the real-time path does screen-space
    // reflections against the actual scene).
    let reflected = [direction[0], (-direction[1]).abs(), direction[2]];
    let sky = sky_color(job, normalize(reflected, [0.0, 1.0, 0.0]));
    let facing = (-direction[1]).clamp(0.0, 1.0);
    let fresnel = 0.02 + 0.98 * (1.0 - facing).powi(5);
    mix3(job.water_color, sky, fresnel.clamp(0.0, 1.0))
}

fn trace_ray(
    job: &OfflineRenderJob,
    surface: &Surface,
    origin: [f32; 3],
    direction: [f32; 3],
) -> [f32; 3] {
    // March with a growing step, then refine the crossing bracket.
    let mut previous_distance = 0.0_f32;
    let mut distance = 0.0_f32;
    let mut hit: Option<([f32; 3], f32)> = None;
    let mut entered_sheet = false;
    while distance < 3000.0 {
        let step = (distance * 0.03).max(0.25);
        let next = distance + step;
        let px = origin[0] + direction[0] * next;
        let py = origin[1] + direction[1] * next;
        let pz = origin[2] + direction[2] * next;
        let ground_here = surface.height_at(px, pz);
        if ground_here.is_some() {
            entered_sheet = true;
        }
        if let Some(ground) = ground_here
            && py <= ground
        {
            // Binary refinement inside the bracket.
            let (mut lo, mut hi) = (previous_distance, next);
            for _ in 0..8 {
                let mid = (lo + hi) * 0.5;
                let mx = origin[0] + direction[0] * mid;
                let my = origin[1] + direction[1] * mid;
                let mz = origin[2] + direction[2] * mid;
                match surface.height_at(mx, mz) {
                    Some(g) if my <= g => hi = mid,
                    _ => lo = mid,
                }
            }
            let hx = origin[0] + direction[0] * hi;
            let hz = origin[2] + direction[2] * hi;
            let hy = surface.height_at(hx, hz).unwrap_or(py);
            hit = Some(([hx, hy, hz], hi));
            break;
        }
        previous_distance = next;
        distance = next;
        if entered_sheet && ground_here.is_none() && py < origin[1] && direction[1] < -0.05 {
            // Past the sheet and still descending: no hit is coming. (A ray
            // that has not reached the sheet yet never breaks here.)
            break;
        }
    }

    let water = job.water_level.filter(|level| origin[1] > *level);
    let water_distance = water.and_then(|level| {
        if direction[1] < -1e-5 {
            let t = (level - origin[1]) / direction[1];
            if t > 0.0 {
                let px = origin[0] + direction[0] * t;
                let pz = origin[2] + direction[2] * t;
                // The water point must be over land below the surface level
                // (a lake in a basin, not a plane through a mountain).
                if let Some(ground) = surface.height_at(px, pz)
                    && level >= ground - 0.01
                {
                    return Some(t);
                }
            }
        }
        None
    });

    let (color, hit_distance) = match (hit, water_distance) {
        (Some((_point, t_hit)), Some(t_water)) if t_water < t_hit => {
            let point = [
                origin[0] + direction[0] * t_water,
                water.unwrap(),
                origin[2] + direction[2] * t_water,
            ];
            (shade_water(job, point, direction), t_water)
        }
        (Some((point, t)), _) => {
            let normal = surface.normal_at(point[0], point[2], point[1]);
            (shade_terrain(job, surface, point, normal), t)
        }
        (None, Some(t_water)) => {
            let point = [
                origin[0] + direction[0] * t_water,
                water.unwrap(),
                origin[2] + direction[2] * t_water,
            ];
            (shade_water(job, point, direction), t_water)
        }
        (None, None) => (sky_color(job, direction), 3000.0),
    };
    if hit_distance < 3000.0 && job.fog_density > 0.0 {
        let amount = 1.0 - (-job.fog_density * hit_distance).exp();
        return mix3(color, job.fog_color, amount.clamp(0.0, 1.0));
    }
    color
}

fn to_byte(value: f32, exposure: f32) -> u8 {
    let linear = (value * exposure).max(0.0);
    let mapped = (linear * (2.51 * linear + 0.03)) / (linear * (2.43 * linear + 0.59) + 0.14);
    (mapped.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8
}

/// Renders the landscape into an RGBA8 buffer, band by band.
///
/// `cancel` is consulted between bands; `on_row` fires after each finished
/// band with the next row to render (0..=height). Returns the buffer or
/// [`OfflineRenderError::Cancelled`].
pub fn render_landscape(
    job: &OfflineRenderJob,
    cancel: &AtomicBool,
    on_row: &dyn Fn(u32),
) -> Result<Vec<u8>, OfflineRenderError> {
    if job.width > 16_384
        || job.height > 16_384
        || (job.width as u64) * (job.height as u64) > 64_000_000
    {
        return Err(OfflineRenderError::TooLarge);
    }
    let width = job.width.max(1) as usize;
    let height = job.height.max(1) as usize;
    let params = job.terrain.params.validated();
    let heights = effective_heightfield(&params, &job.terrain.deltas);
    let surface = Surface {
        heights,
        params,
        center: job.terrain.center,
        scale: job.terrain.scale,
    };
    let forward = normalize(job.camera_forward, [0.0, 0.0, -1.0]);
    let right = normalize(cross(forward, [0.0, 1.0, 0.0]), [1.0, 0.0, 0.0]);
    let up = cross(right, forward);
    let tan_half = (job.vertical_fov_degrees.to_radians() * 0.5)
        .tan()
        .max(0.01);
    let aspect = width as f32 / height as f32;
    let mut pixels = vec![0_u8; width * height * 4];
    for row in 0..height {
        if cancel.load(Ordering::Relaxed) {
            return Err(OfflineRenderError::Cancelled);
        }
        let v = 1.0 - (row as f32 + 0.5) / height as f32 * 2.0;
        for column in 0..width {
            let u = (column as f32 + 0.5) / width as f32 * 2.0 - 1.0;
            let direction = normalize(
                [
                    forward[0] + right[0] * u * aspect * tan_half + up[0] * v * tan_half,
                    forward[1] + right[1] * u * aspect * tan_half + up[1] * v * tan_half,
                    forward[2] + right[2] * u * aspect * tan_half + up[2] * v * tan_half,
                ],
                forward,
            );
            let color = trace_ray(job, &surface, job.camera_position, direction);
            let base = (row * width + column) * 4;
            pixels[base] = to_byte(color[0], job.exposure);
            pixels[base + 1] = to_byte(color[1], job.exposure);
            pixels[base + 2] = to_byte(color[2], job.exposure);
            pixels[base + 3] = 255;
        }
        on_row((row + 1) as u32);
    }
    Ok(pixels)
}

/// Camera for the full-scene renderer. Perspective matches the realtime
/// `Camera`; orthographic matches its `vertical_size` convention (the
/// host adapter hard-codes 10 m — the snapshot path keeps the value the
/// host passes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneProjection {
    Perspective { vertical_fov_degrees: f32 },
    Orthographic { vertical_size: f32 },
}

/// A snapshot-render camera: position, look direction, projection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneCamera {
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub projection: SceneProjection,
    pub near: f32,
    pub far: f32,
}

impl Default for SceneCamera {
    fn default() -> Self {
        Self {
            position: [0.0, 2.5, 7.0],
            forward: [0.0, 0.0, -1.0],
            projection: SceneProjection::Perspective {
                vertical_fov_degrees: 60.0,
            },
            near: 0.05,
            far: 500.0,
        }
    }
}

/// Sampling controls for [`render_scene`]. Primary rays, direct sun (shadow
/// rays against the BVH), direct point lights, hemisphere sky ambient with
/// occlusion rays, and - when `bounce_samples > 0` - a diffuse path tracer:
/// cosine-weighted segments continued up to `max_bounces` with Russian
/// roulette, each hit shaded by the direct lights and its own emission (sky
/// seen on a missed ray counts as zero; the ambient term already carries the
/// sky). Specular transport is not sampled yet. Textures sample per the
/// snapshot's pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneRenderSettings {
    pub width: u32,
    pub height: u32,
    /// Seed for every per-pixel random stream (primary jitter, sun-disc
    /// jitter, hemisphere directions, bounce directions, dither). The
    /// same seed and scene always produce the same bytes.
    pub seed: u64,
    /// Primary-ray samples per pixel (jittered sub-pixel positions),
    /// clamped to `1..=64`.
    pub samples_per_pixel: u32,
    /// Sun shadow samples per shading point: 1 is a hard centre ray,
    /// more jitter inside the sun disc for a soft edge. Clamped to
    /// `1..=16`.
    pub shadow_samples: u32,
    /// Hemisphere ambient occlusion/sky samples per shading point.
    /// 0 keeps only the flat authored ambient. Clamped to `0..=64`.
    pub hemisphere_samples: u32,
    /// Diffuse bounce rays per primary shading point (stage 2). 0 is the
    /// stage-1 direct-only image. Clamped to `0..=64`.
    pub bounce_samples: u32,
    /// The longest path after the primary ray, in bounces, with Russian
    /// roulette after the first segment. Clamped to `1..=32`.
    pub max_bounces: u32,
    /// Angular diameter of the sun in degrees, for the soft-shadow disc.
    pub sun_angular_diameter_degrees: f32,
}

impl Default for SceneRenderSettings {
    fn default() -> Self {
        Self {
            width: 320,
            height: 180,
            seed: 0,
            samples_per_pixel: 1,
            shadow_samples: 1,
            hemisphere_samples: 4,
            bounce_samples: 0,
            max_bounces: 4,
            sun_angular_diameter_degrees: 2.0,
        }
    }
}

struct ValidatedSceneSettings {
    width: usize,
    height: usize,
    seed: u64,
    samples_per_pixel: u32,
    shadow_samples: u32,
    hemisphere_samples: u32,
    bounce_samples: u32,
    max_bounces: u32,
    sun_angular_diameter_degrees: f32,
}

impl ValidatedSceneSettings {
    fn new(settings: &SceneRenderSettings) -> Self {
        Self {
            width: settings.width.max(1) as usize,
            height: settings.height.max(1) as usize,
            seed: settings.seed,
            samples_per_pixel: settings.samples_per_pixel.clamp(1, 64),
            shadow_samples: settings.shadow_samples.clamp(1, 16),
            hemisphere_samples: settings.hemisphere_samples.min(64),
            bounce_samples: settings.bounce_samples.min(64),
            max_bounces: settings.max_bounces.clamp(1, 32),
            sun_angular_diameter_degrees: if settings.sun_angular_diameter_degrees.is_finite() {
                settings.sun_angular_diameter_degrees.clamp(0.0, 10.0)
            } else {
                2.0
            },
        }
    }
}

/// Deterministic per-pixel RNG: a SplitMix64 stream whose state mixes
/// the render seed, pixel coordinates, sample index and a stream id, so
/// every random decision in the renderer is reproducible from the seed
/// alone and independent of row order.
struct PixelRng(u64);

impl PixelRng {
    fn new(seed: u64, x: u32, y: u32, sample: u32, stream: u64) -> Self {
        let mut value = seed
            .wrapping_add(0x9e37_79b9_7f4a_7c15)
            .wrapping_add((x as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9))
            .wrapping_add((y as u64).wrapping_mul(0x94d0_49bb_1331_11eb))
            .wrapping_add((sample as u64).wrapping_mul(0x2545_f491_4f6c_dd1d))
            .wrapping_add(stream.wrapping_mul(0x1656_67b1_9e37_79f9));
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^= value >> 31;
        Self(value)
    }

    fn next_f32(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^= value >> 31;
        ((value >> 11) as f32) * (1.0 / (1_u64 << 53) as f32)
    }
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn mul3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

/// Perturbs `normal` (the interpolated vertex normal) by a tangent-space
/// sample, using the triangle's geometric frame: the cotangent frame from
/// position/UV edges, the same algebra the realtime shader builds from
/// screen-space derivatives (`scene.wgsl` normal mapping).
///
/// Handedness assumptions, stated plainly: the frame is taken exactly as
/// the winding and UVs give it, with no sign correction. A mirrored UV
/// island (negative determinant) therefore yields a left-handed frame and
/// the sample's Y component lands mirrored — matching the realtime
/// derivative formulation bit-for-bit in structure. Tangent-space maps
/// are assumed OpenGL-style (green up), as in glTF, since neither path
/// flips green. V is sampled as stored (row 0 at v = 0, no flip), again
/// matching the realtime upload; if an authored texture was painted
/// expecting a flipped V, both renderers show the same wrongness and the
/// fix belongs in the asset. Degenerate UV triangles (zero determinant)
/// keep the unperturbed normal.
fn perturb_normal(
    normal: [f32; 3],
    triangle: &crate::snapshot::SnapshotTriangle,
    tangent_space: [f32; 3],
) -> [f32; 3] {
    let [p0, p1, p2] = triangle.vertices;
    let [uv0, uv1, uv2] = triangle.uvs;
    let edge1 = sub3(p1, p0);
    let edge2 = sub3(p2, p0);
    let duv1 = [uv1[0] - uv0[0], uv1[1] - uv0[1]];
    let duv2 = [uv2[0] - uv0[0], uv2[1] - uv0[1]];
    let determinant = duv1[0] * duv2[1] - duv2[0] * duv1[1];
    if determinant.abs() < 1e-12 || !determinant.is_finite() {
        return normal;
    }
    let inv = 1.0 / determinant;
    let tangent = scale3(sub3(scale3(edge1, duv2[1]), scale3(edge2, duv1[1])), inv);
    let bitangent = scale3(sub3(scale3(edge2, duv1[0]), scale3(edge1, duv2[0])), inv);
    normalize(
        add3(
            add3(
                scale3(tangent, tangent_space[0]),
                scale3(bitangent, tangent_space[1]),
            ),
            scale3(normal, tangent_space[2]),
        ),
        normal,
    )
}

/// One shading point with every map slot applied: the perturbed,
/// camera-facing normal and the effective PBR factors. `throughput` is
/// deliberately not here — it is derived by the caller from
/// `base_color * (1 - metallic)`.
struct ResolvedSurface {
    normal: [f32; 3],
    base_color: [f32; 3],
    roughness: f32,
    metallic: f32,
    /// Dedicated occlusion map R (1 when absent). ORM.R is *not* used,
    /// mirroring the realtime shader, which binds occlusion separately.
    occlusion: f32,
    emissive: [f32; 3],
}

/// Result of shading one point: outgoing radiance, the diffuse bounce
/// throughput (`base_color * (1 - metallic)`, the weight a cosine-sampled
/// bounce ray carries — see `bounce_irradiance`), and the shading normal.
struct ShadedSurface {
    color: [f32; 3],
    throughput: [f32; 3],
    normal: [f32; 3],
}

fn tangent_basis(direction: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let helper = if direction[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let tangent = normalize(cross(helper, direction), [1.0, 0.0, 0.0]);
    let bitangent = cross(direction, tangent);
    (tangent, bitangent)
}

// Terrain-paint band multipliers. CPU mirror of `terrain_paint_color`
// in `vela-renderer` (`terrain_paint.rs` / `scene.wgsl`); the two live
// in different crates, so the constants are repeated here with the same
// values — keep them in step.
const TERRAIN_GRASS_MULT: [f32; 3] = [0.53, 0.81, 0.75];
const TERRAIN_ROCK_MULT: [f32; 3] = [1.20, 0.79, 1.50];
const TERRAIN_SNOW_MULT: [f32; 3] = [2.60, 2.30, 2.20];

fn terrain_paint_color_snapshot(base_color: [f32; 3], local_height: f32, slope: f32) -> [f32; 3] {
    let valley = smoothstep(0.10, 0.55, local_height);
    let mut color = mul3(
        base_color,
        mix3(TERRAIN_GRASS_MULT, [1.0, 1.0, 1.0], valley),
    );
    let rock = mul3(base_color, TERRAIN_ROCK_MULT);
    color = mix3(color, rock, smoothstep(0.35, 0.75, slope));
    color = mix3(color, rock, smoothstep(0.72, 0.95, local_height) * 0.7);
    let snow = mul3(base_color, TERRAIN_SNOW_MULT);
    let facing_up = 1.0 - smoothstep(0.25, 0.55, slope);
    mix3(color, snow, smoothstep(0.90, 1.0, local_height) * facing_up)
}

fn distribution_ggx(normal_dot_halfway: f32, roughness: f32) -> f32 {
    let alpha = roughness * roughness;
    let alpha_squared = alpha * alpha;
    let denominator = normal_dot_halfway * normal_dot_halfway * (alpha_squared - 1.0) + 1.0;
    alpha_squared / (std::f32::consts::PI * denominator * denominator).max(0.0001)
}

fn geometry_schlick(normal_dot: f32, roughness: f32) -> f32 {
    let k = (roughness + 1.0) * (roughness + 1.0) / 8.0;
    normal_dot / (normal_dot * (1.0 - k) + k).max(0.0001)
}

/// Diffuse + GGX specular terms of one light, without its colour,
/// attenuation or the `N·L` cosine — the same Cook–Torrance evaluation
/// `scene.wgsl` shares between its sun and point lights.
fn cook_torrance_terms(
    normal: [f32; 3],
    view_direction: [f32; 3],
    light_direction: [f32; 3],
    roughness: f32,
    metallic: f32,
    base_color: [f32; 3],
) -> [f32; 3] {
    let halfway = normalize(add3(view_direction, light_direction), normal);
    let normal_dot_light = dot3(normal, light_direction).max(0.0);
    let normal_dot_view = dot3(normal, view_direction).max(0.0);
    let normal_dot_halfway = dot3(normal, halfway).max(0.0);
    let distribution = distribution_ggx(normal_dot_halfway, roughness);
    let geometry = geometry_schlick(normal_dot_view, roughness)
        * geometry_schlick(normal_dot_light, roughness);
    let f0 = [
        0.04 + (base_color[0] - 0.04) * metallic,
        0.04 + (base_color[1] - 0.04) * metallic,
        0.04 + (base_color[2] - 0.04) * metallic,
    ];
    let fresnel = [
        f0[0] + (1.0 - f0[0]) * (1.0 - dot3(halfway, view_direction).max(0.0)).powi(5),
        f0[1] + (1.0 - f0[1]) * (1.0 - dot3(halfway, view_direction).max(0.0)).powi(5),
        f0[2] + (1.0 - f0[2]) * (1.0 - dot3(halfway, view_direction).max(0.0)).powi(5),
    ];
    let specular_scale =
        distribution * geometry / (4.0 * normal_dot_view * normal_dot_light).max(0.001);
    let mut out = [0.0_f32; 3];
    for channel in 0..3 {
        let diffuse = (1.0 - fresnel[channel]) * (1.0 - metallic) * base_color[channel]
            / std::f32::consts::PI;
        out[channel] = diffuse + specular_scale * fresnel[channel];
    }
    out
}

struct SceneRenderer<'a> {
    snapshot: &'a SceneSnapshot,
    bvh: &'a crate::snapshot::Bvh,
    camera: &'a SceneCamera,
    settings: ValidatedSceneSettings,
    points: Vec<crate::snapshot::SnapshotPointLight>,
    spots: Vec<SnapshotSpotLight>,
    /// The scene's HDRI sky, decoded by the host: the CPU renderer cannot
    /// read the project's files itself. `None` keeps the gradient.
    sky_hdri: Option<&'a HdriImage>,
}

impl<'a> SceneRenderer<'a> {
    fn environment(&self) -> &SnapshotEnvironment {
        &self.snapshot.environment
    }

    fn sky_gradient(&self, direction: [f32; 3]) -> [f32; 3] {
        // A real HDRI sky replaces the authored gradient, exactly as it
        // does in the landscape renderer and on the GPU.
        if let Some(hdri) = self.sky_hdri {
            return hdri.sample(direction);
        }
        let env = self.environment();
        let y = direction[1];
        if y >= 0.0 {
            let t = smoothstep(-0.02, 0.45, y);
            mix3(env.sky_horizon, env.sky_top, t)
        } else {
            let t = smoothstep(0.0, -0.45, y);
            mix3(env.sky_horizon, env.sky_bottom, t)
        }
    }

    fn sky_color(&self, direction: [f32; 3]) -> [f32; 3] {
        let mut color = self.sky_gradient(direction);
        if let Some(sun) = self.snapshot.directional {
            let sun_dir = normalize(sun.direction, [0.0, 1.0, 0.0]);
            let alignment = dot3(direction, sun_dir).max(0.0);
            let glow = alignment.powf(180.0) * 0.35
                + smoothstep(0.9985, 0.9995, alignment)
                    * 3.0
                    * (self.environment().sun_disc_intensity / 8.0);
            for channel in 0..3 {
                color[channel] += glow * sun.color[channel];
            }
        }
        color
    }

    /// Exponential-squared height fog, mirroring the realtime path's
    /// height-integrated density and sky-blend colour (see
    /// `scene.wgsl` `apply_fog`): the optical depth is the height
    /// factor times `density * distance`, and the blend factor is
    /// `1 - exp(-optical^2)` (EXP2). Densities authored for the
    /// realtime linear-exponential therefore read thinner here; the
    /// snapshot keeps the authored density unscaled so the difference
    /// is visible rather than hidden in a fudge factor.
    fn apply_fog(&self, color: [f32; 3], point: [f32; 3], ray_direction: [f32; 3]) -> [f32; 3] {
        let env = self.environment();
        let density = env.fog_density.max(0.0);
        if density <= 0.0 {
            return color;
        }
        let camera_position = self.camera.position;
        let view = [
            point[0] - camera_position[0],
            point[1] - camera_position[1],
            point[2] - camera_position[2],
        ];
        let distance = dot3(view, view).sqrt().max(0.0001);
        let falloff = env.fog_height_falloff.max(0.0);
        let base_height = env.fog_base_height;
        let camera_height = (camera_position[1] - base_height)
            .clamp(-50.0, 1000.0)
            .max(0.0);
        let fragment_height = (point[1] - base_height).clamp(-50.0, 1000.0).max(0.0);
        let height_factor = if falloff <= 0.0 {
            1.0
        } else {
            let camera_density = (-camera_height * falloff).exp();
            let fragment_density = (-fragment_height * falloff).exp();
            let height_delta = falloff * (fragment_height - camera_height);
            if height_delta.abs() > 0.0001 {
                ((camera_density - fragment_density) / height_delta).clamp(0.0, 1.0)
            } else {
                (camera_density + fragment_density) * 0.5
            }
        };
        let optical = density * distance * height_factor;
        let amount = (1.0 - (-optical * optical).exp()).clamp(0.0, 1.0);
        let mut fog_direction = scale3(view, 1.0 / distance);
        if (fog_direction[0] * fog_direction[0] + fog_direction[2] * fog_direction[2]).sqrt() < 0.01
        {
            fog_direction = ray_direction;
        }
        fog_direction[1] = fog_direction[1].clamp(-0.02, 0.18);
        let fog_direction = normalize(fog_direction, [0.0, 0.0, -1.0]);
        let haze = mix3(
            env.fog_color,
            self.sky_gradient(fog_direction),
            env.fog_sky_blend.clamp(0.0, 1.0),
        );
        mix3(color, haze, amount)
    }

    fn shade_water(&self, direction: [f32; 3], body_color: [f32; 3], normal: [f32; 3]) -> [f32; 3] {
        // Offline-parity water: sky-gradient mirror reflection mixed by
        // Schlick Fresnel (F0 = 0.02). No waves, SSR, foam or depth tint
        // in v1 — those need water depth the snapshot does not carry.
        let n = normalize(normal, [0.0, 1.0, 0.0]);
        let reflected = [
            direction[0] - 2.0 * dot3(direction, n) * n[0],
            direction[1] - 2.0 * dot3(direction, n) * n[1],
            direction[2] - 2.0 * dot3(direction, n) * n[2],
        ];
        let sky = self.sky_color(normalize(reflected, [0.0, 1.0, 0.0]));
        let facing = dot3(scale3(direction, -1.0), n).clamp(0.0, 1.0);
        let fresnel = 0.02 + 0.98 * (1.0 - facing).powi(5);
        mix3(body_color, sky, fresnel.clamp(0.0, 1.0))
    }

    /// Whether the material's alpha cutout discards the texel at `u`/`v`.
    ///
    /// Foliage cards are mostly transparent texels around leaves; a
    /// renderer that ignores the alpha shades the whole rectangle.
    fn texel_is_discarded(
        &self,
        triangle: &crate::snapshot::SnapshotTriangle,
        u: f32,
        v: f32,
    ) -> bool {
        let material = &triangle.material;
        if !material.alpha_cutout || !triangle.has_uvs {
            return false;
        }
        let Some(slot) = material.textures.base_color else {
            return false;
        };
        let Some(image) = self.snapshot.textures.get(slot as usize) else {
            return false;
        };
        let w0 = 1.0 - u - v;
        let uv = [
            triangle.uvs[0][0] * w0 + triangle.uvs[1][0] * u + triangle.uvs[2][0] * v,
            triangle.uvs[0][1] * w0 + triangle.uvs[1][1] * u + triangle.uvs[2][1] * v,
        ];
        image.sample(uv)[3] < material.alpha_threshold
    }

    /// The closest hit that survives the alpha cutout of its material.
    ///
    /// A discarded texel lets the ray continue past the triangle; the walk
    /// is bounded so a stack of cards cannot loop forever.
    fn cutout_aware_hit(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        near: f32,
        far: f32,
    ) -> Option<crate::snapshot::RayHit> {
        let mut t_min = near;
        for _ in 0..64 {
            let hit =
                self.bvh
                    .intersect(&self.snapshot.triangles, origin, direction, t_min, far)?;
            if !self.texel_is_discarded(&self.snapshot.triangles[hit.triangle], hit.u, hit.v) {
                return Some(hit);
            }
            t_min = hit.t + (hit.t * 1e-5).max(0.0001);
        }
        None
    }

    /// The BVH's any-hit occlusion, except that cut-out texels do not block.
    ///
    /// The cheap any-hit query runs first; only a real blocker is walked
    /// texel by texel.
    /// What blocks the sky in one direction.
    ///
    /// A thin sheet (a cutout, double-sided or swaying leaf) is not a wall:
    /// leaves transmit part of the light, and treating them as opaque is what
    /// leaves a dense canopy interior black.
    fn sky_blocker(&self, origin: [f32; 3], direction: [f32; 3], far: f32) -> SkyBlocker {
        let mut t_min = 0.0001;
        for _ in 0..64 {
            let Some(hit) =
                self.bvh
                    .intersect(&self.snapshot.triangles, origin, direction, t_min, far)
            else {
                return SkyBlocker::Clear;
            };
            let triangle = &self.snapshot.triangles[hit.triangle];
            if self.texel_is_discarded(triangle, hit.u, hit.v) {
                t_min = hit.t + (hit.t * 1e-5).max(0.0001);
                continue;
            }
            let material = &triangle.material;
            return if material.alpha_cutout || material.sway || material.two_sided {
                SkyBlocker::Leaf
            } else {
                SkyBlocker::Solid
            };
        }
        SkyBlocker::Solid
    }

    fn cutout_occluded(&self, origin: [f32; 3], direction: [f32; 3], far: f32) -> bool {
        if !self
            .bvh
            .occluded(&self.snapshot.triangles, origin, direction, 0.0001, far)
        {
            return false;
        }
        let mut t_min = 0.0001;
        for _ in 0..64 {
            let Some(hit) =
                self.bvh
                    .intersect(&self.snapshot.triangles, origin, direction, t_min, far)
            else {
                return false;
            };
            if !self.texel_is_discarded(&self.snapshot.triangles[hit.triangle], hit.u, hit.v) {
                return true;
            }
            t_min = hit.t + (hit.t * 1e-5).max(0.0001);
        }
        true
    }

    fn sun_visibility(
        &self,
        point: [f32; 3],
        normal: [f32; 3],
        sun_direction: [f32; 3],
        bias: f32,
        rng: &mut PixelRng,
    ) -> f32 {
        let origin = add3(point, scale3(normal, bias));
        let samples = self.settings.shadow_samples;
        let diameter = self.settings.sun_angular_diameter_degrees;
        if samples <= 1 || diameter <= 0.0 {
            return if self.cutout_occluded(origin, sun_direction, f32::MAX) {
                0.0
            } else {
                1.0
            };
        }
        let (tangent, bitangent) = tangent_basis(sun_direction);
        let radius_tan = (diameter.to_radians() * 0.5).tan();
        let mut visible = 0_u32;
        for _ in 0..samples {
            let r = rng.next_f32().sqrt() * radius_tan;
            let theta = rng.next_f32() * std::f32::consts::TAU;
            let jittered = normalize(
                add3(
                    sun_direction,
                    add3(
                        scale3(tangent, r * theta.cos()),
                        scale3(bitangent, r * theta.sin()),
                    ),
                ),
                sun_direction,
            );
            if !self.cutout_occluded(origin, jittered, f32::MAX) {
                visible += 1;
            }
        }
        visible as f32 / samples as f32
    }

    fn hemisphere_average(
        &self,
        point: [f32; 3],
        normal: [f32; 3],
        bias: f32,
        rng: &mut PixelRng,
    ) -> [f32; 3] {
        let samples = self.settings.hemisphere_samples;
        if samples == 0 {
            return [0.0; 3];
        }
        let (tangent, bitangent) = tangent_basis(normal);
        let origin = add3(point, scale3(normal, bias));
        let far = if self.camera.far.is_finite() && self.camera.far > 0.0 {
            self.camera.far
        } else {
            f32::MAX
        };
        let mut sum = [0.0_f32; 3];
        for _ in 0..samples {
            // Cosine-weighted hemisphere direction.
            let u = rng.next_f32();
            let phi = rng.next_f32() * std::f32::consts::TAU;
            let r = u.sqrt();
            let local = [r * phi.cos(), r * phi.sin(), (1.0 - u).max(0.0).sqrt()];
            let direction = normalize(
                add3(
                    add3(scale3(tangent, local[0]), scale3(bitangent, local[1])),
                    scale3(normal, local[2]),
                ),
                normal,
            );
            // The sky that lights the point: the HDRI when the scene has one
            // (it is the real sky the showcase ships with), else the
            // procedural gradient. The sun disc is left out - the direct sun
            // term already carries it.
            let sky = match self.sky_hdri {
                Some(hdri) => hdri.sample(direction),
                None => self.sky_gradient(direction),
            };
            // A leaf transmits part of the sky instead of blocking it all.
            let transmitted = match self.sky_blocker(origin, direction, far) {
                SkyBlocker::Clear => 1.0,
                SkyBlocker::Leaf => LEAF_TRANSMITTANCE,
                SkyBlocker::Solid => 0.0,
            };
            if transmitted > 0.0 {
                for channel in 0..3 {
                    sum[channel] += sky[channel] * transmitted;
                }
            }
        }
        scale3(sum, 1.0 / samples as f32)
    }

    /// Applies the material's texture slots (when the triangle has UVs)
    /// to the authored factors, mirroring `scene.wgsl`'s order: albedo =
    /// factor × map, ORM scales metallic (B) and roughness (G), the
    /// occlusion map scales ambient only, terrain paint bands over the
    /// textured albedo, and emission is factor × map plus textured base
    /// colour × emissive colour. The shading normal is optionally
    /// perturbed by the normal map and flipped to face the incoming ray
    /// (double-sided surfaces); the terrain-paint slope reads the
    /// pre-perturbation normal, as the realtime shader does.
    fn resolve_surface(
        &self,
        triangle: &crate::snapshot::SnapshotTriangle,
        u: f32,
        v: f32,
        point: [f32; 3],
        ray_direction: [f32; 3],
    ) -> ResolvedSurface {
        let material = &triangle.material;
        let w0 = 1.0 - u - v;
        let vertex_normal = normalize(
            [
                triangle.normals[0][0] * w0
                    + triangle.normals[1][0] * u
                    + triangle.normals[2][0] * v,
                triangle.normals[0][1] * w0
                    + triangle.normals[1][1] * u
                    + triangle.normals[2][1] * v,
                triangle.normals[0][2] * w0
                    + triangle.normals[1][2] * u
                    + triangle.normals[2][2] * v,
            ],
            [0.0, 1.0, 0.0],
        );
        let mut base_color = material.base_color;
        let mut roughness = material.roughness.clamp(0.04, 1.0);
        let mut metallic = material.metallic.clamp(0.0, 1.0);
        let mut occlusion = 1.0_f32;
        let mut normal = vertex_normal;
        let mut emissive_map: Option<[f32; 3]> = None;
        if triangle.has_uvs && material.textures.any() {
            let uv = [
                triangle.uvs[0][0] * w0 + triangle.uvs[1][0] * u + triangle.uvs[2][0] * v,
                triangle.uvs[0][1] * w0 + triangle.uvs[1][1] * u + triangle.uvs[2][1] * v,
            ];
            let sample = |slot: Option<u32>| -> Option<[f32; 4]> {
                slot.and_then(|index| self.snapshot.textures.get(index as usize))
                    .map(|image| image.sample(uv))
            };
            let mut albedo = sample(material.textures.base_color)
                .map(|texel| [texel[0], texel[1], texel[2]])
                .unwrap_or([1.0; 3]);
            if let Some(splat) = material.textures.splat {
                // scene.wgsl: the weights are sampled in world space
                // (world.xz / 1000 + 0.5), the layers at the mesh UV.
                // The same 200 m repeat as scene.wgsl.
                let splat_uv = [point[0] / 200.0 + 0.5, point[2] / 200.0 + 0.5];
                let weights = self
                    .snapshot
                    .textures
                    .get(splat as usize)
                    .map(|image| image.sample(splat_uv))
                    .unwrap_or([0.0; 4]);
                let layer = |slot: Option<u32>| -> [f32; 3] {
                    sample(slot)
                        .map(|texel| [texel[0], texel[1], texel[2]])
                        .unwrap_or([0.0; 3])
                };
                let base_weight = (1.0 - weights[0] - weights[1] - weights[2]).clamp(0.0, 1.0);
                albedo = add3(
                    add3(
                        scale3(albedo, base_weight),
                        scale3(layer(material.textures.layer1), weights[0]),
                    ),
                    add3(
                        scale3(layer(material.textures.layer2), weights[1]),
                        scale3(layer(material.textures.layer3), weights[2]),
                    ),
                );
            }
            base_color = mul3(base_color, albedo);
            if let Some(orm) = sample(material.textures.metallic_roughness) {
                metallic = (metallic * orm[2]).clamp(0.0, 1.0);
                roughness = (roughness * orm[1]).clamp(0.04, 1.0);
            }
            if let Some(ao) = sample(material.textures.occlusion) {
                occlusion = ao[0].clamp(0.0, 1.0);
            }
            if let Some(map) = sample(material.textures.emissive) {
                emissive_map = Some([map[0], map[1], map[2]]);
            }
            if let Some(texel) = sample(material.textures.normal) {
                let tangent_space = [
                    texel[0] * 2.0 - 1.0,
                    texel[1] * 2.0 - 1.0,
                    texel[2] * 2.0 - 1.0,
                ];
                normal = perturb_normal(vertex_normal, triangle, tangent_space);
            }
        }
        // Double-sided shading: back faces flip to face the camera (the
        // realtime opaque pipeline culls them; the CPU path accepts both
        // sides so thin sheets and terrain undersides still render).
        let facing_normal = if dot3(vertex_normal, scale3(ray_direction, -1.0)) < 0.0 {
            scale3(vertex_normal, -1.0)
        } else {
            vertex_normal
        };
        // A leaf is not a wall: thin cards (cutout foliage) are lit from
        // whichever side the light is on. Flipping their normal toward the
        // camera made every card seen from below the canopy black - the sun
        // above gave N.L = 0 and the ambient sampled the ground hemisphere.
        let thin = material.alpha_cutout || material.sway || material.two_sided;
        if !thin && dot3(normal, scale3(ray_direction, -1.0)) < 0.0 {
            normal = scale3(normal, -1.0);
        }
        if material.terrain_paint {
            let local =
                (point[1] - material.terrain_origin_y) / material.terrain_height_range.max(0.001);
            let slope = 1.0 - facing_normal[1].clamp(0.0, 1.0);
            base_color = terrain_paint_color_snapshot(base_color, local, slope);
        }
        let emissive = match emissive_map {
            Some(map) => add3(
                mul3(material.emissive_factor, map),
                mul3(base_color, material.emissive_color),
            ),
            None => material.emissive,
        };
        ResolvedSurface {
            normal,
            base_color,
            roughness,
            metallic,
            occlusion,
            emissive,
        }
    }

    /// Shades one surface point. `bounce_pass` marks the receiver end of
    /// a bounce ray: it gets direct sun/points, the flat ambient (no
    /// hemisphere occlusion rays — the budget is spent on the bounce
    /// rays themselves) and its own emission, with decorrelated random
    /// streams. No further bounce is traced from it.
    #[allow(clippy::too_many_arguments)]
    fn shade_surface(
        &self,
        point: [f32; 3],
        triangle: &crate::snapshot::SnapshotTriangle,
        u: f32,
        v: f32,
        ray_direction: [f32; 3],
        hit_t: f32,
        x: u32,
        y: u32,
        sample: u32,
        bounce_pass: bool,
    ) -> ShadedSurface {
        let env = self.environment();
        let material = &triangle.material;
        let resolved = self.resolve_surface(triangle, u, v, point, ray_direction);
        let normal = resolved.normal;
        let view_direction = scale3(ray_direction, -1.0);
        let roughness = resolved.roughness;
        let metallic = resolved.metallic;
        let base_color = resolved.base_color;
        let stream_offset = if bounce_pass { 16 } else { 0 };
        let bias = (hit_t * 1e-5).max(0.001);

        let mut color = [0.0_f32; 3];

        // Ambient: mix of the flat authored ambient and the occluded
        // hemisphere sky average, by the sky's IBL intensity — the same
        // shape as the realtime `mix(ambient, sky_light, ibl)` without
        // the prefiltered specular reflection (skipped in v1).
        let flat_ambient = mul3(env.ambient_color, [env.ambient_intensity; 3]);
        let ibl = env.sky_ibl_intensity.clamp(0.0, 1.0);
        let ambient_irradiance =
            if !bounce_pass && ibl > 0.0 && self.settings.hemisphere_samples > 0 {
                let mut rng = PixelRng::new(self.settings.seed, x, y, sample, 2 + stream_offset);
                let hemi = self.hemisphere_average(point, normal, bias, &mut rng);
                mix3(flat_ambient, hemi, ibl)
            } else {
                flat_ambient
            };
        // The dedicated occlusion map scales ambient light only (the
        // realtime shader multiplies its ambient/IBL terms by it, never
        // the direct sun), so a crevice texel darkens skylight, not sun.
        let ambient = scale3(mul3(base_color, ambient_irradiance), resolved.occlusion);
        for channel in 0..3 {
            color[channel] += ambient[channel];
        }

        if let Some(sun) = self.snapshot.directional {
            let sun_direction = normalize(sun.direction, [0.0, 1.0, 0.0]);
            let ndotl = dot3(normal, sun_direction).max(0.0);
            if ndotl > 0.0 && sun.color.iter().any(|c| *c > 0.0) {
                let terms = cook_torrance_terms(
                    normal,
                    view_direction,
                    sun_direction,
                    roughness,
                    metallic,
                    base_color,
                );
                let sun_visibility_value = if sun.cast_shadow {
                    let mut rng =
                        PixelRng::new(self.settings.seed, x, y, sample, 1 + stream_offset);
                    self.sun_visibility(point, normal, sun_direction, bias, &mut rng)
                } else {
                    1.0
                };
                for channel in 0..3 {
                    color[channel] +=
                        terms[channel] * sun.color[channel] * ndotl * sun_visibility_value;
                }
                // Leaf translucency for swaying materials, mirroring
                // `scene.wgsl` (0.35 strength, sharpness 4). The wind
                // *displacement* is not in the snapshot; only this term
                // reads the flag.
                if material.sway {
                    let through = dot3(ray_direction, sun_direction).max(0.0).powf(4.0);
                    for channel in 0..3 {
                        color[channel] += base_color[channel]
                            * sun.color[channel]
                            * 0.35
                            * through
                            * sun_visibility_value;
                    }
                }
            }
        }

        // Point lights: direct term only, no shadows in v1 (point shadow
        // maps would be one per light; the budget is spent on the pool).
        for light in &self.points {
            let to_light = [
                light.position[0] - point[0],
                light.position[1] - point[1],
                light.position[2] - point[2],
            ];
            let distance = dot3(to_light, to_light).sqrt();
            let attenuation = snapshot_point_light_attenuation(distance, light.range);
            if attenuation <= 0.0 || distance < 1e-6 {
                continue;
            }
            let light_direction = scale3(to_light, 1.0 / distance);
            let ndotl = dot3(normal, light_direction).max(0.0);
            if ndotl <= 0.0 {
                continue;
            }
            let terms = cook_torrance_terms(
                normal,
                view_direction,
                light_direction,
                roughness,
                metallic,
                base_color,
            );
            for channel in 0..3 {
                color[channel] +=
                    terms[channel] * light.color[channel] * light.intensity * attenuation * ndotl;
            }
        }

        // Spot lights: the point term times the cone factor, mirroring the
        // realtime spot loop in `scene.wgsl` — `cos_theta` is the cosine
        // between the spot direction and the direction from the fragment
        // to the light, negated (`dot(-L, direction)`). No shadows in v1.
        for light in &self.spots {
            let to_light = [
                light.position[0] - point[0],
                light.position[1] - point[1],
                light.position[2] - point[2],
            ];
            let distance = dot3(to_light, to_light).sqrt();
            let attenuation = snapshot_point_light_attenuation(distance, light.range);
            if attenuation <= 0.0 || distance < 1e-6 {
                continue;
            }
            let light_direction = scale3(to_light, 1.0 / distance);
            let ndotl = dot3(normal, light_direction).max(0.0);
            if ndotl <= 0.0 {
                continue;
            }
            let cone = snapshot_spot_cone_factor(
                -dot3(light_direction, light.direction),
                light.spot_inner_cos,
                light.spot_outer_cos,
            );
            if cone <= 0.0 {
                continue;
            }
            let terms = cook_torrance_terms(
                normal,
                view_direction,
                light_direction,
                roughness,
                metallic,
                base_color,
            );
            for channel in 0..3 {
                color[channel] += terms[channel]
                    * light.color[channel]
                    * light.intensity
                    * attenuation
                    * cone
                    * ndotl;
            }
        }

        for channel in 0..3 {
            color[channel] += resolved.emissive[channel];
        }
        ShadedSurface {
            color,
            throughput: scale3(base_color, 1.0 - metallic),
            normal,
        }
    }

    /// One diffuse bounce from a primary shading point, in the honest
    /// estimator sense: cosine-weighted hemisphere directions (pdf =
    /// cos θ / π, the same generator as `hemisphere_average`) cancel the
    /// albedo/π diffuse BRDF, so each sample contributes
    /// `throughput * L(receiver)` with `throughput = albedo * (1 -
    /// metallic)` (diffuse transport only; metals bounce specularly and
    /// this stage ignores that path). Receivers are shaded by direct
    /// lights plus their own emission — an emissive triangle hit by a
    /// bounce ray therefore lights the primary point with
    /// `emission * throughput / samples`, the simple emissive-as-light
    /// behaviour. Missed rays (sky) and water receivers contribute zero:
    /// the sky is already carried by the ambient term, and adding it here
    /// would double-count. It is a diffuse path tracer: after the first
    /// segment the path continues with the receiver's diffuse albedo up to
    /// max_bounces, with Russian roulette keeping it unbiased. Specular
    /// transport is not sampled yet.
    #[allow(clippy::too_many_arguments)]
    fn bounce_irradiance(
        &self,
        point: [f32; 3],
        normal: [f32; 3],
        throughput: [f32; 3],
        bias: f32,
        x: u32,
        y: u32,
        sample: u32,
    ) -> [f32; 3] {
        let samples = self.settings.bounce_samples;
        if samples == 0 {
            return [0.0; 3];
        }
        let max_bounces = self.settings.max_bounces;
        let far = if self.camera.far.is_finite() && self.camera.far > 0.0 {
            self.camera.far
        } else {
            f32::MAX
        };
        let mut rng = PixelRng::new(self.settings.seed, x, y, sample, 3);
        let mut sum = [0.0_f32; 3];
        for _ in 0..samples {
            // The first direction is cosine-weighted around the primary
            // normal; the estimator then walks the path.
            let mut origin = add3(point, scale3(normal, bias));
            let mut path_normal = normal;
            let mut path_throughput = throughput;
            for bounce in 0..max_bounces {
                let (tangent, bitangent) = tangent_basis(path_normal);
                let u = rng.next_f32();
                let phi = rng.next_f32() * std::f32::consts::TAU;
                let r = u.sqrt();
                let local = [r * phi.cos(), r * phi.sin(), (1.0 - u).max(0.0).sqrt()];
                let direction = normalize(
                    add3(
                        add3(scale3(tangent, local[0]), scale3(bitangent, local[1])),
                        scale3(path_normal, local[2]),
                    ),
                    path_normal,
                );
                let Some(hit) =
                    self.bvh
                        .intersect(&self.snapshot.triangles, origin, direction, 0.0001, far)
                else {
                    break;
                };
                let receiver = &self.snapshot.triangles[hit.triangle];
                if receiver.material.water {
                    break;
                }
                let receiver_point = [
                    origin[0] + direction[0] * hit.t,
                    origin[1] + direction[1] * hit.t,
                    origin[2] + direction[2] * hit.t,
                ];
                let shaded = self.shade_surface(
                    receiver_point,
                    receiver,
                    hit.u,
                    hit.v,
                    direction,
                    hit.t,
                    x,
                    y,
                    sample,
                    // Every later hit is a receiver of bounce light, never a
                    // primary point.
                    true,
                );
                // Emission and direct light of this hit, carried by the
                // path's throughput.
                for channel in 0..3 {
                    sum[channel] += path_throughput[channel] * shaded.color[channel];
                }
                // Continue with the receiver's diffuse albedo (metals do not
                // bounce diffusely).
                let albedo = receiver.material.base_color;
                let diffuse = 1.0 - receiver.material.metallic.clamp(0.0, 1.0);
                path_throughput = mul3(
                    path_throughput,
                    [
                        albedo[0] * diffuse,
                        albedo[1] * diffuse,
                        albedo[2] * diffuse,
                    ],
                );
                // Russian roulette after the first segment: unbiased, and a
                // dark path stops instead of costing more rays.
                if bounce > 0 {
                    let brightness = 0.2126 * path_throughput[0]
                        + 0.7152 * path_throughput[1]
                        + 0.0722 * path_throughput[2];
                    let keep = brightness.clamp(0.05, 0.95);
                    if rng.next_f32() > keep {
                        break;
                    }
                    path_throughput = scale3(path_throughput, 1.0 / keep);
                }
                origin = add3(receiver_point, scale3(shaded.normal, bias));
                path_normal = shaded.normal;
            }
        }
        scale3(sum, 1.0 / samples as f32)
    }

    fn trace(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        x: u32,
        y: u32,
        sample: u32,
    ) -> [f32; 3] {
        let near = if self.camera.near.is_finite() && self.camera.near > 0.0 {
            self.camera.near
        } else {
            0.0
        };
        let far = if self.camera.far.is_finite() && self.camera.far > 0.0 {
            self.camera.far
        } else {
            f32::MAX
        };
        let mesh_hit = self.cutout_aware_hit(origin, direction, near, far);
        // Analytic water volume disc (first authored volume), intersected
        // like the offline landscape path's plane.
        let mut water_hit: Option<(f32, [f32; 3])> = None;
        if let Some(volume) = self.snapshot.water_volume
            && direction[1] < -1e-6
        {
            let t = (volume.level - origin[1]) / direction[1];
            if (near..=far).contains(&t) {
                let point = [
                    origin[0] + direction[0] * t,
                    volume.level,
                    origin[2] + direction[2] * t,
                ];
                let dx = point[0] - volume.center[0];
                let dz = point[2] - volume.center[1];
                if dx * dx + dz * dz <= volume.radius * volume.radius {
                    water_hit = Some((t, point));
                }
            }
        }

        if let Some(water) = water_hit
            && mesh_hit.as_ref().is_none_or(|hit| water.0 < hit.t)
        {
            let (t, point) = water;
            let _ = t;
            let color =
                self.shade_water(direction, self.environment().water_color, [0.0, 1.0, 0.0]);
            return self.apply_fog(color, point, direction);
        }

        let Some(hit) = mesh_hit else {
            return self.sky_color(direction);
        };
        let triangle = &self.snapshot.triangles[hit.triangle];
        let point = [
            origin[0] + direction[0] * hit.t,
            origin[1] + direction[1] * hit.t,
            origin[2] + direction[2] * hit.t,
        ];
        if triangle.material.water {
            let color =
                self.shade_water(direction, triangle.material.base_color, triangle.normals[0]);
            return self.apply_fog(color, point, direction);
        }
        let shaded = self.shade_surface(
            point, triangle, hit.u, hit.v, direction, hit.t, x, y, sample, false,
        );
        let mut color = shaded.color;
        if self.settings.bounce_samples > 0 {
            let bias = (hit.t * 1e-5).max(0.001);
            color = add3(
                color,
                self.bounce_irradiance(point, shaded.normal, shaded.throughput, bias, x, y, sample),
            );
        }
        self.apply_fog(color, point, direction)
    }
}

fn scene_to_byte(value: f32, exposure: f32, mode: ToneMappingMode, dither: f32) -> u8 {
    let linear = (value * exposure).max(0.0);
    // ACES is the same rational approximation the landscape path and
    // the post pass use; Linear and Reinhard mirror the realtime
    // `apply_tone_mapping` choices. Gamma 1/2.2 follows, then the
    // display-space dither of ART_DIRECTION §6.3 (1.5/255, after
    // gamma) that the terrain path does not yet have.
    let mapped = match mode {
        ToneMappingMode::Linear => linear.clamp(0.0, 1.0),
        ToneMappingMode::Reinhard => linear / (1.0 + linear),
        ToneMappingMode::Aces => {
            (linear * (2.51 * linear + 0.03)) / (linear * (2.43 * linear + 0.59) + 0.14)
        }
    };
    let gamma = mapped.clamp(0.0, 1.0).powf(1.0 / 2.2);
    let dithered = gamma + (dither - 0.5) * (1.5 / 255.0);
    (dithered.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Renders a flattened scene with the CPU renderer: direct lighting plus
/// an optional single diffuse bounce (see [`SceneRenderSettings`]).
///
/// Additive with [`render_landscape`]: same RGBA8 output convention,
/// same 64-megapixel / 16,384-per-side budget, same cancel-between-rows
/// and `on_row` progress hook. Linear HDR is averaged over
/// `samples_per_pixel` jittered primary rays before tonemapping; every
/// random stream is seeded from `settings.seed` and the pixel
/// coordinates, so output bytes are deterministic for a given seed.
/// With `bounce_samples = 0` (the default) the image is the stage-1
/// direct-lighting image, bit for bit.
pub fn render_scene(
    snapshot: &SceneSnapshot,
    camera: &SceneCamera,
    settings: &SceneRenderSettings,
    sky_hdri: Option<&HdriImage>,
    cancel: &AtomicBool,
    on_row: &dyn Fn(u32),
) -> Result<Vec<u8>, OfflineRenderError> {
    let width = settings.width.max(1) as usize;
    let mut pixels = vec![0_u8; width * settings.height.max(1) as usize * 4];
    trace_scene_rows(
        snapshot,
        camera,
        settings,
        sky_hdri,
        cancel,
        on_row,
        None,
        |index, color| {
            let column = (index % width) as u32;
            let row = (index / width) as u32;
            let mut dither_rng = PixelRng::new(settings.seed, column, row, 0, 9);
            let dither = dither_rng.next_f32();
            let base = index * 4;
            for channel in 0..3 {
                pixels[base + channel] = scene_to_byte(
                    color[channel],
                    snapshot.environment.exposure,
                    snapshot.environment.tone_mapping,
                    dither,
                );
            }
            pixels[base + 3] = 255;
        },
    )?;
    Ok(pixels)
}

/// The scene's linear radiance, one triple per pixel, before exposure and
/// tone mapping.
///
/// The path-traced mode accumulates these: the average of tone-mapped
/// passes is not the tone map of the average, so noise converges in
/// display space with [`render_scene`] and in light with this.
pub fn render_scene_hdr(
    snapshot: &SceneSnapshot,
    camera: &SceneCamera,
    settings: &SceneRenderSettings,
    sky_hdri: Option<&HdriImage>,
    cancel: &AtomicBool,
    on_row: &dyn Fn(u32),
) -> Result<Vec<[f32; 3]>, OfflineRenderError> {
    let mut pixels =
        vec![[0.0_f32; 3]; settings.width.max(1) as usize * settings.height.max(1) as usize];
    trace_scene_rows(
        snapshot,
        camera,
        settings,
        sky_hdri,
        cancel,
        on_row,
        None,
        |index, color| pixels[index] = color,
    )?;
    Ok(pixels)
}

/// [`render_scene_hdr`] reusing an acceleration structure already built for
/// the same snapshot.
///
/// An accumulation renders one scene many times; rebuilding the BVH per pass
/// is pure waste, and for a large scene the build dominates a small pass.
pub fn render_scene_hdr_with_bvh(
    snapshot: &SceneSnapshot,
    camera: &SceneCamera,
    settings: &SceneRenderSettings,
    sky_hdri: Option<&HdriImage>,
    cancel: &AtomicBool,
    on_row: &dyn Fn(u32),
    bvh: &crate::snapshot::Bvh,
) -> Result<Vec<[f32; 3]>, OfflineRenderError> {
    let mut pixels =
        vec![[0.0_f32; 3]; settings.width.max(1) as usize * settings.height.max(1) as usize];
    trace_scene_rows(
        snapshot,
        camera,
        settings,
        sky_hdri,
        cancel,
        on_row,
        Some(bvh),
        |index, color| pixels[index] = color,
    )?;
    Ok(pixels)
}

/// The shared row loop of the scene renderers: traces every pixel and hands
/// its averaged linear colour to `emit` with the pixel index.
///
/// `bvh` may be a structure already built for the same snapshot (an
/// accumulation renders the same scene many times; rebuilding the
/// acceleration structure per pass is pure waste). `None` builds one.
#[allow(clippy::too_many_arguments)]
fn trace_scene_rows(
    snapshot: &SceneSnapshot,
    camera: &SceneCamera,
    settings: &SceneRenderSettings,
    sky_hdri: Option<&HdriImage>,
    cancel: &AtomicBool,
    on_row: &dyn Fn(u32),
    bvh: Option<&crate::snapshot::Bvh>,
    mut emit: impl FnMut(usize, [f32; 3]),
) -> Result<(), OfflineRenderError> {
    if settings.width > 16_384
        || settings.height > 16_384
        || (settings.width as u64) * (settings.height as u64) > 64_000_000
    {
        return Err(OfflineRenderError::TooLarge);
    }
    let validated = ValidatedSceneSettings::new(settings);
    let built_bvh;
    let bvh = match bvh {
        Some(bvh) => bvh,
        None => {
            built_bvh = crate::snapshot::Bvh::build(&snapshot.triangles);
            &built_bvh
        }
    };
    // Points and spots share the one combined twelve-light budget, nearest
    // to the camera first, exactly as the realtime renderer selects.
    let (points, spots) = select_snapshot_dynamic_lights(
        &snapshot.point_lights,
        &snapshot.spot_lights,
        camera.position,
    );
    let forward = normalize(camera.forward, [0.0, 0.0, -1.0]);
    let right = normalize(cross(forward, [0.0, 1.0, 0.0]), [1.0, 0.0, 0.0]);
    let up = cross(right, forward);
    let renderer = SceneRenderer {
        snapshot,
        bvh,
        camera,
        settings: validated,
        points,
        spots,
        sky_hdri,
    };
    let width = renderer.settings.width;
    let height = renderer.settings.height;
    let aspect = width as f32 / height as f32;
    let (tan_half, ortho_half_height) = match camera.projection {
        SceneProjection::Perspective {
            vertical_fov_degrees,
        } => (
            (vertical_fov_degrees.to_radians() * 0.5).tan().max(0.001),
            0.0,
        ),
        SceneProjection::Orthographic { vertical_size } => (0.0, (vertical_size.max(0.001)) * 0.5),
    };
    for row in 0..height {
        if cancel.load(Ordering::Relaxed) {
            return Err(OfflineRenderError::Cancelled);
        }
        for column in 0..width {
            let mut sum = [0.0_f32; 3];
            for sample in 0..renderer.settings.samples_per_pixel {
                let mut jitter =
                    PixelRng::new(renderer.settings.seed, column as u32, row as u32, sample, 0);
                let jx = jitter.next_f32();
                let jy = jitter.next_f32();
                let u = ((column as f32 + jx) / width as f32) * 2.0 - 1.0;
                let v = 1.0 - ((row as f32 + jy) / height as f32) * 2.0;
                let (origin, direction) = match camera.projection {
                    SceneProjection::Perspective { .. } => (
                        camera.position,
                        normalize(
                            add3(
                                forward,
                                add3(
                                    scale3(right, u * aspect * tan_half),
                                    scale3(up, v * tan_half),
                                ),
                            ),
                            forward,
                        ),
                    ),
                    SceneProjection::Orthographic { .. } => {
                        let half_width = ortho_half_height * aspect;
                        let origin = add3(
                            camera.position,
                            add3(
                                scale3(right, u * half_width),
                                scale3(up, v * ortho_half_height),
                            ),
                        );
                        (origin, forward)
                    }
                };
                let color = renderer.trace(origin, direction, column as u32, row as u32, sample);
                for channel in 0..3 {
                    sum[channel] += color[channel];
                }
            }
            let inv = 1.0 / renderer.settings.samples_per_pixel as f32;
            emit(
                row * width + column,
                [sum[0] * inv, sum[1] * inv, sum[2] * inv],
            );
        }
        on_row((row + 1) as u32);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_job() -> OfflineRenderJob {
        OfflineRenderJob {
            width: 48,
            height: 32,
            camera_position: [0.0, 26.0, 130.0],
            camera_forward: [0.0, -0.18, -1.0],
            ..OfflineRenderJob::default()
        }
    }

    fn pixel(pixels: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let base = (y * width + x) * 4;
        [
            pixels[base],
            pixels[base + 1],
            pixels[base + 2],
            pixels[base + 3],
        ]
    }

    #[test]
    fn an_hdri_sky_replaces_the_gradient() {
        // A 4x2 equirect image: the top row bright, the bottom row dark.
        let mut rgba = vec![0u8; 4 * 2 * 4];
        for column in 0..4 {
            for row in 0..2 {
                let index = (row * 4 + column) * 4;
                let value = if row == 0 { 255 } else { 32 };
                rgba[index] = value;
                rgba[index + 1] = value;
                rgba[index + 2] = value;
                rgba[index + 3] = 255;
            }
        }
        let hdri = HdriImage {
            width: 4,
            height: 2,
            rgba,
        };
        // Up samples the bright top row, down the dark bottom one.
        let up = hdri.sample([0.0, 1.0, 0.0]);
        let down = hdri.sample([0.0, -1.0, 0.0]);
        assert!(up[0] > down[0] * 3.0, "{up:?} vs {down:?}");
        // Longitude wraps without a seam.
        let east = hdri.sample([1.0, 0.0, 0.0]);
        let west = hdri.sample([-1.0, 0.0, 0.0]);
        assert!((east[0] - west[0]).abs() < 0.2, "{east:?} vs {west:?}");
        // An empty image is black.
        assert_eq!(
            HdriImage {
                width: 0,
                height: 0,
                rgba: Vec::new()
            }
            .sample([0.0, 1.0, 0.0]),
            [0.0; 3]
        );

        // The job shades from it instead of the gradient.
        let job = OfflineRenderJob {
            sky_hdri: Some(std::sync::Arc::new(hdri)),
            sun_color: [0.0; 3],
            ..OfflineRenderJob::default()
        };
        let with_hdri = sky_color(&job, [0.0, 1.0, 0.0]);
        assert!(with_hdri[0] > 0.5, "{with_hdri:?}");
        let gradient_job = OfflineRenderJob {
            sky_hdri: None,
            ..job
        };
        let gradient = sky_color(&gradient_job, [0.0, 1.0, 0.0]);
        assert_ne!(with_hdri, gradient);
    }

    #[test]
    fn renders_a_deterministic_landscape_with_sky_above_terrain() {
        let job = small_job();
        let cancel = AtomicBool::new(false);
        let rows = std::sync::atomic::AtomicU32::new(0);
        let pixels = render_landscape(&job, &cancel, &|row| {
            rows.store(row, Ordering::Relaxed);
        })
        .unwrap();
        assert_eq!(pixels.len(), 48 * 32 * 4);
        assert_eq!(rows.load(Ordering::Relaxed), 32);

        // Deterministic: same job, same bytes.
        let again = render_landscape(&job, &cancel, &|_| {}).unwrap();
        assert_eq!(pixels, again);

        // Top row: sky (blue-dominant). Bottom-centre: terrain (green).
        let sky = pixel(&pixels, 48, 24, 1);
        assert!(
            sky[2] > sky[0] + 20,
            "top-centre should be sky blue: {sky:?}"
        );
        let ground = pixel(&pixels, 48, 24, 28);
        assert!(
            ground[1] >= ground[0],
            "foreground should read as land: {ground:?}"
        );
        assert_eq!(sky[3], 255);
    }

    #[test]
    fn progress_hook_reports_every_row_band_monotonically_to_one() {
        // The existing `on_row` callback is the Render Lab queue's progress
        // hook: it fires once per finished row band with the next row to
        // render, so `row / height` is real progress, never an animation.
        let job = OfflineRenderJob {
            width: 64,
            height: 36,
            ..small_job()
        };
        let cancel = AtomicBool::new(false);
        let rows = std::cell::RefCell::new(Vec::new());
        let pixels = render_landscape(&job, &cancel, &|row| {
            rows.borrow_mut().push(row);
        })
        .unwrap();
        assert_eq!(pixels.len(), 64 * 36 * 4);
        let rows = rows.borrow();
        assert_eq!(rows.len(), 36);
        assert_eq!(*rows.first().unwrap(), 1);
        assert_eq!(*rows.last().unwrap(), 36);
        let mut previous = 0.0_f32;
        for &row in rows.iter() {
            let fraction = row as f32 / job.height as f32;
            assert!(fraction > previous, "progress must advance: {fraction}");
            assert!((0.0..=1.0).contains(&fraction));
            previous = fraction;
        }
        assert_eq!(previous, 1.0);
    }

    #[test]
    fn progress_hook_can_cancel_mid_render() {
        // A queue's Cancel button sets the same flag this hook sets: the
        // render stops at the next band boundary and reports Cancelled
        // instead of a partial image.
        let job = OfflineRenderJob {
            width: 64,
            height: 36,
            ..small_job()
        };
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let rows = std::cell::RefCell::new(Vec::new());
        let hook_cancel = std::sync::Arc::clone(&cancel);
        let result = render_landscape(&job, &cancel, &|row| {
            rows.borrow_mut().push(row);
            if row >= 3 {
                hook_cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(result, Err(OfflineRenderError::Cancelled));
        let rows = rows.borrow();
        assert_eq!(*rows, vec![1, 2, 3], "cancel lands between bands");
    }

    #[test]
    fn cancellation_stops_between_bands() {
        let job = small_job();
        let cancel = AtomicBool::new(true);
        let result = render_landscape(&job, &cancel, &|_| {});
        assert_eq!(result, Err(OfflineRenderError::Cancelled));
    }

    #[test]
    fn a_lower_camera_sees_the_water_band() {
        // Camera just above the water plane looking across it: some row must
        // land on the reflective water colour (bright sky reflection).
        let job = OfflineRenderJob {
            camera_position: [0.0, 16.0, 150.0],
            camera_forward: [0.0, -0.3, -1.0],
            water_level: Some(10.0),
            ..small_job()
        };
        let cancel = AtomicBool::new(false);
        let pixels = render_landscape(&job, &cancel, &|_| {}).unwrap();
        let mut water_like = 0_usize;
        for y in 4..28 {
            for x in 0..48 {
                let p = pixel(&pixels, 48, x, y);
                if p[2] > p[0] + 25 && p[1] > p[0] + 15 {
                    water_like += 1;
                }
            }
        }
        assert!(
            water_like > 40,
            "expected a visible water band, got {water_like}"
        );
    }

    // ---- Full-scene direct-lighting renderer (`render_scene`) ----

    use crate::snapshot::{
        SceneSnapshot, SnapshotDirectionalLight, SnapshotEnvironment, SnapshotMaterial,
        SnapshotPointLight, SnapshotSpotLight, SnapshotStats, SnapshotTriangle,
    };

    fn scene_test_material(base_color: [f32; 3], emissive: [f32; 3]) -> SnapshotMaterial {
        SnapshotMaterial {
            base_color,
            roughness: 0.85,
            metallic: 0.0,
            emissive,
            ..SnapshotMaterial::default()
        }
    }

    fn scene_env() -> SnapshotEnvironment {
        SnapshotEnvironment {
            sky_top: [0.08, 0.15, 0.45],
            sky_horizon: [0.55, 0.65, 0.80],
            sky_bottom: [0.05, 0.06, 0.08],
            sun_disc_intensity: 8.0,
            sky_ibl_intensity: 0.0,
            ambient_color: [0.5, 0.55, 0.65],
            ambient_intensity: 0.35,
            fog_color: [0.62, 0.74, 0.78],
            fog_density: 0.0,
            fog_sky_blend: 0.0,
            fog_height_falloff: 0.0,
            fog_base_height: 0.0,
            water_color: [0.035, 0.10, 0.115],
            exposure: 1.0,
            tone_mapping: crate::environment::ToneMappingMode::Aces,
        }
    }

    fn scene_snapshot(
        triangles: Vec<SnapshotTriangle>,
        environment: SnapshotEnvironment,
    ) -> SceneSnapshot {
        SceneSnapshot {
            triangles,
            textures: Vec::new(),
            directional: None,
            point_lights: Vec::new(),
            spot_lights: Vec::new(),
            environment,
            water_volume: None,
            stats: SnapshotStats::default(),
        }
    }

    fn scene_quad(
        corners: [[f32; 3]; 4],
        normal: [f32; 3],
        material: SnapshotMaterial,
    ) -> Vec<SnapshotTriangle> {
        vec![
            SnapshotTriangle {
                vertices: [corners[0], corners[1], corners[2]],
                normals: [normal; 3],
                material,
                uvs: [[0.0, 0.0]; 3],
                has_uvs: false,
            },
            SnapshotTriangle {
                vertices: [corners[0], corners[2], corners[3]],
                normals: [normal; 3],
                material,
                uvs: [[0.0, 0.0]; 3],
                has_uvs: false,
            },
        ]
    }

    fn scene_cube(
        center: [f32; 3],
        half: f32,
        material: SnapshotMaterial,
    ) -> Vec<SnapshotTriangle> {
        let at = |dx: f32, dy: f32, dz: f32| {
            [
                center[0] + dx * half,
                center[1] + dy * half,
                center[2] + dz * half,
            ]
        };
        let mut triangles = Vec::new();
        let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
            (
                [
                    at(-1.0, -1.0, 1.0),
                    at(1.0, -1.0, 1.0),
                    at(1.0, 1.0, 1.0),
                    at(-1.0, 1.0, 1.0),
                ],
                [0.0, 0.0, 1.0],
            ),
            (
                [
                    at(1.0, -1.0, -1.0),
                    at(-1.0, -1.0, -1.0),
                    at(-1.0, 1.0, -1.0),
                    at(1.0, 1.0, -1.0),
                ],
                [0.0, 0.0, -1.0],
            ),
            (
                [
                    at(1.0, -1.0, 1.0),
                    at(1.0, -1.0, -1.0),
                    at(1.0, 1.0, -1.0),
                    at(1.0, 1.0, 1.0),
                ],
                [1.0, 0.0, 0.0],
            ),
            (
                [
                    at(-1.0, -1.0, -1.0),
                    at(-1.0, -1.0, 1.0),
                    at(-1.0, 1.0, 1.0),
                    at(-1.0, 1.0, -1.0),
                ],
                [-1.0, 0.0, 0.0],
            ),
            (
                [
                    at(-1.0, 1.0, 1.0),
                    at(1.0, 1.0, 1.0),
                    at(1.0, 1.0, -1.0),
                    at(-1.0, 1.0, -1.0),
                ],
                [0.0, 1.0, 0.0],
            ),
            (
                [
                    at(-1.0, -1.0, -1.0),
                    at(1.0, -1.0, -1.0),
                    at(1.0, -1.0, 1.0),
                    at(-1.0, -1.0, 1.0),
                ],
                [0.0, -1.0, 0.0],
            ),
        ];
        for (corners, normal) in faces {
            triangles.extend(scene_quad(corners, normal, material));
        }
        triangles
    }

    fn scene_settings() -> SceneRenderSettings {
        SceneRenderSettings {
            width: 64,
            height: 36,
            seed: 7,
            samples_per_pixel: 1,
            shadow_samples: 1,
            hemisphere_samples: 0,
            bounce_samples: 0,
            max_bounces: 4,
            sun_angular_diameter_degrees: 2.0,
        }
    }

    fn scene_camera(position: [f32; 3], forward: [f32; 3]) -> SceneCamera {
        SceneCamera {
            position,
            forward,
            projection: SceneProjection::Perspective {
                vertical_fov_degrees: 55.0,
            },
            near: 0.05,
            far: 500.0,
        }
    }

    fn brightness(p: [u8; 4]) -> u32 {
        p[0] as u32 + p[1] as u32 + p[2] as u32
    }

    fn render_test_scene(
        snapshot: &SceneSnapshot,
        camera: &SceneCamera,
        settings: &SceneRenderSettings,
    ) -> Vec<u8> {
        let cancel = AtomicBool::new(false);
        render_scene(snapshot, camera, settings, None, &cancel, &|_| {}).unwrap()
    }

    #[test]
    fn an_hdri_sky_replaces_the_gradient_in_the_scene_renderer() {
        let snapshot = scene_snapshot(Vec::new(), scene_env());
        let camera = scene_camera([0.0, 2.0, 0.0], [0.0, 0.15, -1.0]);
        let settings = scene_settings();
        let gradient = render_test_scene(&snapshot, &camera, &settings);
        // One opaque warm texel: every sky ray samples it instead of the
        // gradient.
        let hdri = HdriImage {
            width: 1,
            height: 1,
            rgba: vec![200, 90, 20, 255],
        };
        let cancel = AtomicBool::new(false);
        let with_hdri =
            render_scene(&snapshot, &camera, &settings, Some(&hdri), &cancel, &|_| {}).unwrap();
        assert_ne!(gradient, with_hdri);
        let top = pixel(&with_hdri, 64, 32, 0);
        assert!(top[0] > top[2], "the HDRI's warm texel wins: {top:?}");
    }

    #[test]
    fn empty_scene_renders_sky_gradient_only() {
        let snapshot = scene_snapshot(Vec::new(), scene_env());
        let camera = scene_camera([0.0, 2.0, 0.0], [0.0, 0.15, -1.0]);
        let pixels = render_test_scene(&snapshot, &camera, &scene_settings());
        assert_eq!(pixels.len(), 64 * 36 * 4);
        // Top row looks toward the sky top (blue-dominant); the bottom
        // row sits near the dark sky bottom. Neither is black ether.
        let top = pixel(&pixels, 64, 32, 0);
        assert!(top[2] > top[0] + 20, "top should be sky blue: {top:?}");
        let bottom = pixel(&pixels, 64, 32, 35);
        assert_ne!(top, bottom, "gradient must vary with direction");
        assert_eq!(top[3], 255);
        assert_eq!(bottom[3], 255);
    }

    #[test]
    fn emissive_cube_centre_is_brighter_than_sky() {
        let material = scene_test_material([0.05, 0.05, 0.08], [2.0, 1.1, 0.25]);
        let snapshot = scene_snapshot(scene_cube([0.0, 0.0, -6.0], 1.5, material), scene_env());
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let pixels = render_test_scene(&snapshot, &camera, &scene_settings());
        let centre = pixel(&pixels, 64, 32, 18);
        let sky = pixel(&pixels, 64, 2, 2);
        assert!(
            brightness(centre) > brightness(sky) + 60,
            "emissive cube centre {centre:?} should outshine sky {sky:?}"
        );
        assert!(centre[0] > centre[2], "warm emissive: {centre:?}");
    }

    #[test]
    fn orthographic_camera_sees_the_cube() {
        let material = scene_test_material([0.05, 0.05, 0.08], [1.6, 0.9, 0.2]);
        let snapshot = scene_snapshot(scene_cube([0.0, 0.0, -6.0], 1.5, material), scene_env());
        let camera = SceneCamera {
            projection: SceneProjection::Orthographic { vertical_size: 5.0 },
            ..scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0])
        };
        let pixels = render_test_scene(&snapshot, &camera, &scene_settings());
        let centre = pixel(&pixels, 64, 32, 18);
        let corner = pixel(&pixels, 64, 1, 1);
        // The emissive face is warm-bright; the corner is pale horizon
        // sky, whose summed brightness rivals it, so compare the red
        // channel the emissive term dominates.
        assert!(
            centre[0] > corner[0] + 20 && centre[0] > centre[2] + 40,
            "ortho centre {centre:?} vs corner {corner:?}"
        );
    }

    #[test]
    fn sun_shadow_occlusion_darkens_the_ground_behind_the_wall() {
        let ground_material = scene_test_material([0.60, 0.55, 0.48], [0.0; 3]);
        let mut ground = scene_quad(
            [
                [-20.0, 0.0, -20.0],
                [20.0, 0.0, -20.0],
                [20.0, 0.0, 20.0],
                [-20.0, 0.0, 20.0],
            ],
            [0.0, 1.0, 0.0],
            ground_material,
        );
        let mut lit = scene_snapshot(ground.clone(), scene_env());
        lit.directional = Some(SnapshotDirectionalLight {
            direction: [0.89, 0.40, 0.13],
            color: [1.2, 1.15, 1.0],
            cast_shadow: true,
        });
        let camera = scene_camera([0.0, 7.0, 16.0], [0.0, -0.36, -0.93]);
        let settings = scene_settings();
        let lit_pixels = render_test_scene(&lit, &camera, &settings);
        let lit_centre = pixel(&lit_pixels, 64, 32, 18);

        // A wall between the sun (from +x) and the ground centre.
        let wall = scene_quad(
            [
                [4.0, 0.0, -3.0],
                [4.0, 0.0, 3.0],
                [4.0, 6.0, 3.0],
                [4.0, 6.0, -3.0],
            ],
            [-1.0, 0.0, 0.0],
            ground_material,
        );
        ground.extend(wall);
        let shadowed = scene_snapshot(ground, scene_env());
        let shadowed = SceneSnapshot {
            directional: lit.directional,
            ..shadowed
        };
        let shadow_pixels = render_test_scene(&shadowed, &camera, &settings);
        let shadow_centre = pixel(&shadow_pixels, 64, 32, 18);
        assert!(
            brightness(shadow_centre) + 10 < brightness(lit_centre),
            "shadowed ground {shadow_centre:?} should be darker than lit {lit_centre:?}"
        );
    }

    #[test]
    fn point_light_illuminates_a_dark_surface() {
        let material = scene_test_material([0.5, 0.45, 0.4], [0.0; 3]);
        let quad = scene_quad(
            [
                [-3.0, -3.0, -6.0],
                [3.0, -3.0, -6.0],
                [3.0, 3.0, -6.0],
                [-3.0, 3.0, -6.0],
            ],
            [0.0, 0.0, 1.0],
            material,
        );
        let mut env = scene_env();
        env.ambient_intensity = 0.05;
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let settings = scene_settings();

        let dark = scene_snapshot(quad.clone(), env);
        let dark_pixels = render_test_scene(&dark, &camera, &settings);
        let dark_centre = pixel(&dark_pixels, 64, 32, 18);

        let mut lit = scene_snapshot(quad, env);
        lit.point_lights = vec![SnapshotPointLight {
            position: [0.5, 0.5, -2.0],
            color: [1.0, 0.7, 0.4],
            intensity: 20.0,
            range: 15.0,
            cast_shadow: false,
        }];
        let lit_pixels = render_test_scene(&lit, &camera, &settings);
        let lit_centre = pixel(&lit_pixels, 64, 32, 18);
        assert!(
            brightness(lit_centre) > brightness(dark_centre) + 30,
            "point-lit {lit_centre:?} should beat ambient-only {dark_centre:?}"
        );
    }

    #[test]
    fn spot_light_illuminates_only_inside_its_cone() {
        let material = scene_test_material([0.5, 0.45, 0.4], [0.0; 3]);
        let quad = scene_quad(
            [
                [-3.0, -3.0, -6.0],
                [3.0, -3.0, -6.0],
                [3.0, 3.0, -6.0],
                [-3.0, 3.0, -6.0],
            ],
            [0.0, 0.0, 1.0],
            material,
        );
        let mut env = scene_env();
        env.ambient_intensity = 0.05;
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let settings = scene_settings();
        let spot = |direction: [f32; 3]| SnapshotSpotLight {
            position: [0.5, 0.5, -2.0],
            direction,
            color: [1.0, 0.7, 0.4],
            intensity: 20.0,
            range: 15.0,
            spot_inner_cos: crate::components::SPOT_INNER_COS_DEFAULT,
            spot_outer_cos: crate::components::SPOT_OUTER_COS_DEFAULT,
            cast_shadow: false,
        };

        let dark = scene_snapshot(quad.clone(), env);
        let dark_centre = pixel(&render_test_scene(&dark, &camera, &settings), 64, 32, 18);

        // Aimed at the quad (-Z, on axis from this position): the cone
        // factor is 1 at the centre and the surface lights like a point.
        let mut aimed = scene_snapshot(quad.clone(), env);
        aimed.spot_lights = vec![spot([0.0, 0.0, -1.0])];
        let aimed_centre = pixel(&render_test_scene(&aimed, &camera, &settings), 64, 32, 18);
        assert!(
            brightness(aimed_centre) > brightness(dark_centre) + 30,
            "spot-lit {aimed_centre:?} should beat ambient-only {dark_centre:?}"
        );

        // Aimed back at the camera: every fragment is outside the cone, so
        // the surface stays at the ambient-only level.
        let mut away = scene_snapshot(quad, env);
        away.spot_lights = vec![spot([0.0, 0.0, 1.0])];
        let away_centre = pixel(&render_test_scene(&away, &camera, &settings), 64, 32, 18);
        assert!(
            brightness(away_centre) < brightness(dark_centre) + 10,
            "cone-missed {away_centre:?} should stay near ambient-only {dark_centre:?}"
        );
    }

    #[test]
    fn fog_blends_distant_ground_toward_the_fog_colour() {
        let material = scene_test_material([0.20, 0.50, 0.20], [0.0; 3]);
        let ground = scene_quad(
            [
                [-300.0, 0.0, -300.0],
                [300.0, 0.0, -300.0],
                [300.0, 0.0, 60.0],
                [-300.0, 0.0, 60.0],
            ],
            [0.0, 1.0, 0.0],
            material,
        );
        let mut env = scene_env();
        env.fog_color = [0.85, 0.25, 0.20];
        env.fog_density = 0.02;
        env.fog_sky_blend = 0.0;
        let mut snapshot = scene_snapshot(ground, env);
        snapshot.directional = Some(SnapshotDirectionalLight {
            direction: [0.2, 0.9, 0.2],
            color: [0.9, 0.9, 0.85],
            cast_shadow: false,
        });
        let camera = SceneCamera {
            projection: SceneProjection::Perspective {
                vertical_fov_degrees: 45.0,
            },
            ..scene_camera([0.0, 3.0, 40.0], [0.0, -0.03, -1.0])
        };
        let pixels = render_test_scene(&snapshot, &camera, &scene_settings());
        let far = pixel(&pixels, 64, 32, 19);
        let near = pixel(&pixels, 64, 32, 34);
        assert!(
            far[0] > near[0] + 25,
            "far ground {far:?} should be fog-redder than near {near:?}"
        );
        assert!(far[0] > far[2], "fog colour should dominate far: {far:?}");
    }

    #[test]
    fn scene_rendering_is_deterministic_per_seed() {
        let material = scene_test_material([0.3, 0.35, 0.4], [0.4, 0.2, 0.05]);
        let mut snapshot = scene_snapshot(scene_cube([0.0, 0.0, -6.0], 1.5, material), scene_env());
        snapshot.environment.sky_ibl_intensity = 0.8;
        snapshot.directional = Some(SnapshotDirectionalLight {
            direction: [0.3, 0.8, 0.4],
            color: [1.0, 0.95, 0.85],
            cast_shadow: true,
        });
        let camera = scene_camera([1.0, 0.5, 2.0], [-0.1, 0.0, -1.0]);
        let settings = SceneRenderSettings {
            samples_per_pixel: 2,
            shadow_samples: 2,
            hemisphere_samples: 2,
            bounce_samples: 2,
            ..scene_settings()
        };
        let first = render_test_scene(&snapshot, &camera, &settings);
        let again = render_test_scene(&snapshot, &camera, &settings);
        assert_eq!(first, again, "same seed must give identical bytes");

        let other_seed = SceneRenderSettings {
            seed: 8,
            ..settings
        };
        let different = render_test_scene(&snapshot, &camera, &other_seed);
        assert_ne!(
            first, different,
            "a different seed must change jitter/dither somewhere"
        );
    }

    #[test]
    fn scene_render_cancel_stops_between_rows() {
        let snapshot = scene_snapshot(Vec::new(), scene_env());
        let camera = scene_camera([0.0, 2.0, 0.0], [0.0, 0.0, -1.0]);
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let rows = std::cell::RefCell::new(Vec::new());
        let hook_cancel = std::sync::Arc::clone(&cancel);
        let result = render_scene(
            &snapshot,
            &camera,
            &scene_settings(),
            None,
            &cancel,
            &|row| {
                rows.borrow_mut().push(row);
                if row >= 3 {
                    hook_cancel.store(true, Ordering::Relaxed);
                }
            },
        );
        assert_eq!(result, Err(OfflineRenderError::Cancelled));
        assert_eq!(*rows.borrow(), vec![1, 2, 3]);
    }

    #[test]
    fn scene_render_rejects_oversized_images() {
        let snapshot = scene_snapshot(Vec::new(), scene_env());
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let settings = SceneRenderSettings {
            width: 9000,
            height: 9000,
            ..scene_settings()
        };
        let cancel = AtomicBool::new(false);
        let result = render_scene(&snapshot, &camera, &settings, None, &cancel, &|_| {});
        assert_eq!(result, Err(OfflineRenderError::TooLarge));
    }

    fn textured_quad(material: SnapshotMaterial) -> Vec<SnapshotTriangle> {
        let corners = [
            [-3.0, -3.0, -6.0],
            [3.0, -3.0, -6.0],
            [3.0, 3.0, -6.0],
            [-3.0, 3.0, -6.0],
        ];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        vec![
            SnapshotTriangle {
                vertices: [corners[0], corners[1], corners[2]],
                normals: [[0.0, 0.0, 1.0]; 3],
                material,
                uvs: [uvs[0], uvs[1], uvs[2]],
                has_uvs: true,
            },
            SnapshotTriangle {
                vertices: [corners[0], corners[2], corners[3]],
                normals: [[0.0, 0.0, 1.0]; 3],
                material,
                uvs: [uvs[0], uvs[2], uvs[3]],
                has_uvs: true,
            },
        ]
    }

    fn solid_image(rgba: [u8; 4], srgb: bool) -> crate::snapshot::SnapshotImage {
        crate::snapshot::SnapshotImage {
            width: 2,
            height: 2,
            rgba: rgba.repeat(4),
            srgb,
        }
    }

    #[test]
    fn constant_texture_multiplies_the_authored_base_colour() {
        // A white sRGB albedo is the neutral multiplier: the textured
        // render must equal the untextured stage-1 render byte for byte.
        let material = scene_test_material([0.5, 0.45, 0.4], [0.0; 3]);
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let settings = scene_settings();
        let env = scene_env();

        let untextured = scene_snapshot(
            scene_quad(
                [
                    [-3.0, -3.0, -6.0],
                    [3.0, -3.0, -6.0],
                    [3.0, 3.0, -6.0],
                    [-3.0, 3.0, -6.0],
                ],
                [0.0, 0.0, 1.0],
                material,
            ),
            env,
        );
        let untextured_pixels = render_test_scene(&untextured, &camera, &settings);

        let mut white_material = material;
        white_material.textures.base_color = Some(0);
        let mut white = scene_snapshot(textured_quad(white_material), env);
        white.textures = vec![solid_image([255, 255, 255, 255], true)];
        let white_pixels = render_test_scene(&white, &camera, &settings);
        assert_eq!(white_pixels, untextured_pixels, "white texture is neutral");

        // A mid-grey sRGB texel (linear ≈ 0.216) darkens the same quad.
        let mut grey = scene_snapshot(textured_quad(white_material), env);
        grey.textures = vec![solid_image([128, 128, 128, 255], true)];
        let grey_pixels = render_test_scene(&grey, &camera, &settings);
        let white_centre = pixel(&white_pixels, 64, 32, 18);
        let grey_centre = pixel(&grey_pixels, 64, 32, 18);
        assert!(
            brightness(grey_centre) + 10 < brightness(white_centre),
            "grey texture centre {grey_centre:?} should darken vs white {white_centre:?}"
        );
    }

    #[test]
    fn flat_normal_map_leaves_the_geometric_normal_alone() {
        let triangle = SnapshotTriangle {
            vertices: [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
            normals: [[0.0, 0.0, 1.0]; 3],
            material: SnapshotMaterial::default(),
            uvs: [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
            has_uvs: true,
        };
        // (128,128,255) decodes to (-0.0039, -0.0039, 1): no perturbation
        // beyond sub-degree quantisation.
        let flat = 128.0 / 255.0 * 2.0 - 1.0;
        let perturbed = perturb_normal([0.0, 0.0, 1.0], &triangle, [flat, flat, 1.0]);
        assert!(
            perturbed[2] > 0.9999,
            "flat normal map must not tilt the surface: {perturbed:?}"
        );
        // A fully tilted tangent-space sample really does tilt it (the
        // frame is live, not a no-op): tangent +X maps to world +X here.
        let tilted = perturb_normal([0.0, 0.0, 1.0], &triangle, [1.0, 0.0, 0.0]);
        assert!(tilted[0] > 0.9, "tilted sample should tilt: {tilted:?}");
    }

    #[test]
    fn orm_occlusion_and_emissive_maps_resolve_like_the_shader() {
        // ORM texel (R ignored, G=0.5, B=0.5), occlusion R=0.25, emissive
        // map (1, 128/255, 0) — all linear-role images for exact values.
        let mut material = scene_test_material([0.5, 0.4, 0.3], [0.0; 3]);
        material.roughness = 0.8;
        material.metallic = 0.6;
        material.emissive_factor = [2.0, 1.0, 0.5];
        material.emissive_color = [0.1, 0.1, 0.1];
        material.textures.metallic_roughness = Some(0);
        material.textures.occlusion = Some(1);
        material.textures.emissive = Some(2);
        let triangles = textured_quad(material);
        let mut snapshot = scene_snapshot(triangles.clone(), scene_env());
        snapshot.textures = vec![
            solid_image([0, 128, 128, 255], false),
            solid_image([64, 0, 0, 255], false),
            solid_image([255, 128, 0, 255], false),
        ];
        let camera = SceneCamera::default();
        let renderer = SceneRenderer {
            snapshot: &snapshot,
            bvh: &crate::snapshot::Bvh::build(&snapshot.triangles),
            camera: &camera,
            settings: ValidatedSceneSettings::new(&SceneRenderSettings::default()),
            points: Vec::new(),
            spots: Vec::new(),
            sky_hdri: None,
        };
        let resolved =
            renderer.resolve_surface(&triangles[0], 0.25, 0.25, [0.0, 0.0, -6.0], [0.0, 0.0, 1.0]);
        // scene.wgsl: metallic = factor * B, roughness = factor * G.
        assert!((resolved.metallic - 0.6 * (128.0 / 255.0)).abs() < 1e-6);
        assert!((resolved.roughness - 0.8 * (128.0 / 255.0)).abs() < 1e-6);
        assert!((resolved.occlusion - 64.0 / 255.0).abs() < 1e-6);
        // emissive = factor * map + base * emissive_colour.
        let expected = [
            2.0 * 1.0 + 0.5 * 0.1,
            1.0 * (128.0 / 255.0) + 0.4 * 0.1,
            0.5 * 0.0 + 0.3 * 0.1,
        ];
        for channel in 0..3 {
            assert!(
                (resolved.emissive[channel] - expected[channel]).abs() < 1e-6,
                "channel {channel}: {:?} vs {expected:?}",
                resolved.emissive
            );
        }
    }

    #[test]
    fn splat_layers_blend_like_the_shader() {
        // Base white, splat weights R=1 (all layer1), layer1 mid grey: the
        // blended albedo is exactly the layer's, and layers 2/3 contribute
        // nothing.
        let mut material = scene_test_material([1.0, 1.0, 1.0], [0.0; 3]);
        material.textures.base_color = Some(0);
        material.textures.splat = Some(1);
        material.textures.layer1 = Some(2);
        material.textures.layer2 = Some(3);
        material.textures.layer3 = Some(4);
        let triangles = textured_quad(material);
        let mut snapshot = scene_snapshot(triangles.clone(), scene_env());
        snapshot.textures = vec![
            solid_image([255, 255, 255, 255], false),
            solid_image([255, 0, 0, 255], false),
            solid_image([128, 128, 128, 255], false),
            solid_image([0, 0, 0, 255], false),
            solid_image([0, 0, 0, 255], false),
        ];
        let camera = SceneCamera::default();
        let renderer = SceneRenderer {
            snapshot: &snapshot,
            bvh: &crate::snapshot::Bvh::build(&snapshot.triangles),
            camera: &camera,
            settings: ValidatedSceneSettings::new(&SceneRenderSettings::default()),
            points: Vec::new(),
            spots: Vec::new(),
            sky_hdri: None,
        };
        let resolved =
            renderer.resolve_surface(&triangles[0], 0.25, 0.25, [0.0, 0.0, -6.0], [0.0, 0.0, 1.0]);
        for channel in 0..3 {
            assert!(
                (resolved.base_color[channel] - 128.0 / 255.0).abs() < 1e-6,
                "channel {channel}: {:?}",
                resolved.base_color
            );
        }
    }

    #[test]
    fn a_prebuilt_bvh_renders_the_same_image() {
        // Accumulation reuses one BVH across passes: that must be byte for
        // byte what building it per pass produces.
        let material = scene_test_material([0.5, 0.5, 0.5], [0.2, 0.2, 0.2]);
        let snapshot = scene_snapshot(
            scene_quad(
                [
                    [-3.0, -3.0, -6.0],
                    [3.0, -3.0, -6.0],
                    [3.0, 3.0, -6.0],
                    [-3.0, 3.0, -6.0],
                ],
                [0.0, 0.0, 1.0],
                material,
            ),
            scene_env(),
        );
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let settings = scene_settings();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let bvh = crate::snapshot::Bvh::build(&snapshot.triangles);
        let plain =
            render_scene_hdr(&snapshot, &camera, &settings, None, &cancel, &|_| {}).unwrap();
        let reused =
            render_scene_hdr_with_bvh(&snapshot, &camera, &settings, None, &cancel, &|_| {}, &bvh)
                .unwrap();
        assert_eq!(plain, reused);
    }

    #[test]
    fn the_sky_blocker_tells_leaves_from_walls() {
        // A leaf transmits, a wall does not, nothing blocks nothing.
        let card = |material| {
            scene_quad(
                [
                    [-3.0, 6.0, -6.0],
                    [3.0, 6.0, -6.0],
                    [3.0, 6.0, 6.0],
                    [-3.0, 6.0, 6.0],
                ],
                [0.0, 1.0, 0.0],
                material,
            )
        };
        let up = [0.0, 1.0, 0.0];
        let classify = |triangles| {
            let snapshot = scene_snapshot(triangles, scene_env());
            let camera = SceneCamera::default();
            let settings = ValidatedSceneSettings::new(&SceneRenderSettings::default());
            let renderer = SceneRenderer {
                snapshot: &snapshot,
                bvh: &crate::snapshot::Bvh::build(&snapshot.triangles),
                camera: &camera,
                settings,
                points: Vec::new(),
                spots: Vec::new(),
                sky_hdri: None,
            };
            renderer.sky_blocker([0.0, 0.0, 0.0], up, f32::MAX)
        };
        let mut thin = scene_test_material([0.6, 0.6, 0.6], [0.0; 3]);
        thin.alpha_cutout = true;
        assert_eq!(classify(card(thin)), SkyBlocker::Leaf);
        assert_eq!(
            classify(card(scene_test_material([0.6, 0.6, 0.6], [0.0; 3]))),
            SkyBlocker::Solid
        );
        assert_eq!(classify(Vec::new()), SkyBlocker::Clear);
    }

    #[test]
    fn a_leaf_seen_from_below_is_lit_from_either_side() {
        // Camera under a horizontal card with the sun above it: a thin
        // cutout leaf keeps its upward normal and is lit, while an opaque
        // sheet flips toward the camera and goes dark.
        let mut thin = scene_test_material([0.6, 0.6, 0.6], [0.0; 3]);
        thin.alpha_cutout = true;
        let wall = scene_test_material([0.6, 0.6, 0.6], [0.0; 3]);
        let quad = |material| {
            scene_quad(
                [
                    [-3.0, 6.0, -6.0],
                    [3.0, 6.0, -6.0],
                    [3.0, 6.0, 6.0],
                    [-3.0, 6.0, 6.0],
                ],
                [0.0, 1.0, 0.0],
                material,
            )
        };
        let mut env = scene_env();
        // Isolate the sun: no ambient, no IBL.
        env.sky_ibl_intensity = 0.0;
        env.ambient_intensity = 0.0;
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let settings = scene_settings();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mean = |material| {
            let mut snapshot = scene_snapshot(quad(material), env);
            snapshot.directional = Some(SnapshotDirectionalLight {
                direction: [0.0, 1.0, 0.0],
                color: [3.0; 3],
                cast_shadow: false,
            });
            let pixels =
                render_scene_hdr(&snapshot, &camera, &settings, None, &cancel, &|_| {}).unwrap();
            pixels.iter().map(|pixel| f64::from(pixel[0])).sum::<f64>() / pixels.len() as f64
        };
        let lit = mean(thin);
        let dark = mean(wall);
        assert!(
            lit > dark + 0.01,
            "a thin leaf must stay lit from below: thin {lit:.3} vs opaque {dark:.3}"
        );
        // glTF doubleSided reaches the same branch without a cutout.
        let mut two_sided = scene_test_material([0.6, 0.6, 0.6], [0.0; 3]);
        two_sided.two_sided = true;
        let sided = mean(two_sided);
        assert!(
            sided > dark + 0.01,
            "a doubleSided surface must stay lit from below: {sided:.3} vs {dark:.3}"
        );
    }

    #[test]
    fn an_hdri_sky_lights_the_ambient() {
        // The visible background is not the point: the HDRI must reach the
        // hemisphere sampling that lights surfaces, or a scene lit by its
        // real sky stays as dark as its gradient.
        let material = scene_test_material([0.6, 0.6, 0.6], [0.0; 3]);
        let snapshot = scene_snapshot(
            scene_quad(
                [
                    [-3.0, -3.0, -6.0],
                    [3.0, -3.0, -6.0],
                    [3.0, 3.0, -6.0],
                    [-3.0, 3.0, -6.0],
                ],
                [0.0, 0.0, 1.0],
                material,
            ),
            scene_env(),
        );
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let settings = SceneRenderSettings {
            hemisphere_samples: 8,
            ..scene_settings()
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let uniform = |value: u8| HdriImage {
            width: 2,
            height: 1,
            rgba: vec![value, value, value, 255, value, value, value, 255],
        };
        let mean = |sky: &HdriImage| {
            let pixels =
                render_scene_hdr(&snapshot, &camera, &settings, Some(sky), &cancel, &|_| {})
                    .unwrap();
            pixels.iter().map(|pixel| f64::from(pixel[0])).sum::<f64>() / pixels.len() as f64
        };
        let bright = mean(&uniform(255));
        let dark = mean(&uniform(0));
        assert!(
            bright > dark + 0.05,
            "the HDRI must light the ambient: bright {bright:.3} vs dark {dark:.3}"
        );
    }

    #[test]
    fn a_higher_exposure_brightens_the_picture() {
        // The manifest exposure is forwarded into the snapshot environment;
        // this pins that it actually reaches the tone map.
        let material = scene_test_material([0.5, 0.5, 0.5], [0.4, 0.4, 0.4]);
        let mut snapshot = scene_snapshot(
            scene_quad(
                [
                    [-3.0, -3.0, -6.0],
                    [3.0, -3.0, -6.0],
                    [3.0, 3.0, -6.0],
                    [-3.0, 3.0, -6.0],
                ],
                [0.0, 0.0, 1.0],
                material,
            ),
            scene_env(),
        );
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let settings = scene_settings();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mean = |snapshot: &SceneSnapshot| {
            let pixels =
                render_scene(snapshot, &camera, &settings, None, &cancel, &|_| {}).unwrap();
            pixels.iter().map(|value| f64::from(*value)).sum::<f64>() / pixels.len() as f64
        };
        snapshot.environment.exposure = 1.0;
        let dim = mean(&snapshot);
        snapshot.environment.exposure = 1.35;
        let bright = mean(&snapshot);
        assert!(
            bright > dim + 0.5,
            "exposure 1.35 ({bright:.1}) should beat 1.0 ({dim:.1})"
        );
    }

    #[test]
    fn the_hdr_output_is_the_linear_radiance() {
        // The path-traced mode accumulates linear radiance: it must not be
        // clamped, and the byte renderer must be exactly its tone map.
        let material = scene_test_material([0.5, 0.5, 0.5], [3.0, 3.0, 3.0]);
        let snapshot = scene_snapshot(
            scene_quad(
                [
                    [-3.0, -3.0, -6.0],
                    [3.0, -3.0, -6.0],
                    [3.0, 3.0, -6.0],
                    [-3.0, 3.0, -6.0],
                ],
                [0.0, 0.0, 1.0],
                material,
            ),
            scene_env(),
        );
        let camera = scene_camera([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let settings = scene_settings();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let bytes = render_scene(&snapshot, &camera, &settings, None, &cancel, &|_| {}).unwrap();
        let hdr = render_scene_hdr(&snapshot, &camera, &settings, None, &cancel, &|_| {}).unwrap();
        assert_eq!(hdr.len(), (settings.width * settings.height) as usize);
        // Brighter than white is preserved linearly...
        let brightest = hdr.iter().map(|color| color[0]).fold(0.0_f32, f32::max);
        assert!(brightest > 1.0, "{brightest}");
        // ...while every byte is exactly the tone map of its value.
        for (index, color) in hdr.iter().enumerate() {
            let column = index as u32 % settings.width;
            let row = index as u32 / settings.width;
            let mut dither_rng = PixelRng::new(settings.seed, column, row, 0, 9);
            let dither = dither_rng.next_f32();
            for channel in 0..3 {
                assert_eq!(
                    bytes[index * 4 + channel],
                    scene_to_byte(
                        color[channel],
                        snapshot.environment.exposure,
                        snapshot.environment.tone_mapping,
                        dither
                    ),
                    "pixel {index} channel {channel}"
                );
            }
        }
    }

    #[test]
    fn one_bounce_lifts_a_floor_facing_an_emissive_wall() {
        // Floor + emissive wall, no sun, near-black ambient: the floor's
        // only real light is the wall's emission arriving via the bounce.
        let floor = scene_quad(
            [
                [-15.0, 0.0, -15.0],
                [15.0, 0.0, -15.0],
                [15.0, 0.0, 15.0],
                [-15.0, 0.0, 15.0],
            ],
            [0.0, 1.0, 0.0],
            scene_test_material([0.7, 0.7, 0.7], [0.0; 3]),
        );
        let mut triangles = floor;
        triangles.extend(scene_quad(
            [
                [-7.0, 0.0, -4.0],
                [7.0, 0.0, -4.0],
                [7.0, 5.0, -4.0],
                [-7.0, 5.0, -4.0],
            ],
            [0.0, 0.0, 1.0],
            scene_test_material([0.04, 0.04, 0.05], [7.0, 3.2, 1.1]),
        ));
        let mut env = scene_env();
        env.ambient_intensity = 0.06;
        env.sky_ibl_intensity = 0.0;
        let snapshot = scene_snapshot(triangles, env);
        let camera = scene_camera([0.0, 3.0, 7.0], [0.0, -0.26, -0.97]);
        let base = scene_settings();
        let direct = render_test_scene(
            &snapshot,
            &camera,
            &SceneRenderSettings {
                bounce_samples: 0,
                ..base
            },
        );
        let bounced = render_test_scene(
            &snapshot,
            &camera,
            &SceneRenderSettings {
                bounce_samples: 16,
                ..base
            },
        );
        let mean_brightness = |pixels: &[u8]| -> f64 {
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[0] as f64 + p[1] as f64 + p[2] as f64)
                .sum::<f64>()
                / (pixels.len() / 4) as f64
        };
        let direct_mean = mean_brightness(&direct);
        let bounced_mean = mean_brightness(&bounced);
        assert!(
            bounced_mean > direct_mean + 4.0,
            "bounce should lift the scene: direct {direct_mean:.2} bounced {bounced_mean:.2}"
        );
        assert_ne!(direct, bounced);
    }

    #[test]
    fn a_cutout_texel_lets_the_ray_through() {
        // A textured card with one transparent texel column and one opaque,
        // and a wall behind it. Through the transparent texel the ray must
        // reach the wall; through the opaque one it must stop at the card -
        // for the eye ray and for the shadow ray alike.
        let mut card_material = scene_test_material([1.0, 1.0, 1.0], [0.0; 3]);
        card_material.alpha_cutout = true;
        card_material.alpha_threshold = 0.5;
        card_material.textures.base_color = Some(0);
        let mut triangles = textured_quad(card_material);
        triangles.extend(scene_quad(
            [
                [-3.0, -3.0, -8.0],
                [3.0, -3.0, -8.0],
                [3.0, 3.0, -8.0],
                [-3.0, 3.0, -8.0],
            ],
            [0.0, 0.0, 1.0],
            scene_test_material([0.0, 0.0, 1.0], [0.0; 3]),
        ));
        let mut snapshot = scene_snapshot(triangles, scene_env());
        // Left texel transparent, right texel opaque red.
        snapshot.textures = vec![crate::snapshot::SnapshotImage {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 0, 255, 0, 0, 255],
            srgb: true,
        }];
        let camera = SceneCamera::default();
        let renderer = SceneRenderer {
            snapshot: &snapshot,
            bvh: &crate::snapshot::Bvh::build(&snapshot.triangles),
            camera: &camera,
            settings: ValidatedSceneSettings::new(&SceneRenderSettings::default()),
            points: Vec::new(),
            spots: Vec::new(),
            sky_hdri: None,
        };
        // The card spans x in [-3, 3] with u = (x + 3) / 6: u = 0.25 and
        // 0.75 are the texel centres.
        let ray = [0.0, 0.0, -1.0];
        let through = renderer.trace([-1.5, 0.0, 0.0], ray, 0, 0, 0);
        let blocked = renderer.trace([1.5, 0.0, 0.0], ray, 0, 0, 0);
        assert!(
            through[2] > through[0],
            "the ray should reach the blue wall: {through:?}"
        );
        assert!(
            blocked[0] > blocked[2],
            "the ray should stop at the red card: {blocked:?}"
        );
        // The shadow ray is bounded before the wall (t = 8), so only the
        // card can occlude it: transparent texels do not, opaque ones do.
        assert!(!renderer.cutout_occluded([-1.5, 0.0, 0.0], ray, 7.0));
        assert!(renderer.cutout_occluded([1.5, 0.0, 0.0], ray, 7.0));
        // Unbounded, the wall behind blocks both rays.
        assert!(renderer.cutout_occluded([-1.5, 0.0, 0.0], ray, f32::MAX));
    }
}
