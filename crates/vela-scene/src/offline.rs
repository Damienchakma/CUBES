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

use crate::terrain::{TerrainParams, effective_heightfield};

/// Everything the offline renderer needs to know about one terrain entity.
/// `params` are the unit-sheet parameters (as `MeshComponent::terrain_params`
/// returns: `size_m` 2, `mountain_height_m` 0.42); world size and relief
/// come from `scale`, exactly like the entity transform in the real-time path.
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
    let horizon_mix = smoothstep(-0.02, 0.45, direction[1]);
    let mut color = mix3(job.sky_horizon, job.sky_top, horizon_mix);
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
}
