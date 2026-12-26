//! A flattened, renderer-ready copy of a scene: world-space triangles,
//! lights and environment, with a BVH over the triangles.
//!
//! [`snapshot_from_scene`] is the full-scene CPU renderer's input
//! (see `render_scene` in `offline.rs`). It is deliberately *not* a path
//! tracer scene: textures are sampled but there is no alpha/cutout
//! (cutout materials render as solid surfaces), no instancing (every
//! entity expands to its own world-space triangles), and no wind
//! displacement (`sway` is carried for leaf translucency only; the
//! snapshot is the rest pose). Splat/layer textures are still ignored.
//!
//! Mesh geometry is supplied by a [`SnapshotMeshProvider`] because the
//! primitive/glTF builders live in `vela-renderer`, which depends on this
//! crate — the dependency cannot run backwards. Hosts (the CLI) pass a
//! provider built on `vela_renderer::Mesh::primitive`,
//! `terrain_mesh_with_deltas` and `load_gltf_primitive`, so the snapshot
//! reuses the one geometry implementation the realtime renderer draws.
//! The provider trait is the seam, not a second geometry library.

use std::collections::HashMap;

use glam::{Mat3, Mat4, Vec3};

use crate::components::{Component, ComponentKind, LightType, MaterialComponent, MeshComponent};
use crate::environment::{SkyMode, ToneMappingMode, WorldEnvironment};
use crate::scene::Scene;

/// The most point lights the full-scene renderer shades per point, nearest
/// to the camera first. Mirrors `MAX_POINT_LIGHTS` in `vela-renderer`
/// (`scene_adapter.rs`); the snapshot itself keeps every valid point light
/// and the renderer applies this cap when it knows the camera.
pub const MAX_SNAPSHOT_POINT_LIGHTS: usize = 12;

/// The most spot lights the full-scene renderer shades per point. Mirrors
/// `MAX_SPOT_LIGHTS` in `vela-renderer`; the snapshot keeps every valid
/// spot and the renderer applies the combined budget (below) with the
/// camera. The capacity equals the combined cap because every selected
/// dynamic light may be a spot.
pub const MAX_SNAPSHOT_SPOT_LIGHTS: usize = 12;

/// The combined point-plus-spot budget the full-scene renderer shades per
/// point, nearest to the camera first. Mirrors the combined twelve-light
/// selection in `vela-renderer` (`MAX_DYNAMIC_LIGHTS`), so the CPU and
/// realtime renderers drop the same lights when a scene overruns.
pub const MAX_SNAPSHOT_DYNAMIC_LIGHTS: usize = 12;

/// Deep-water body colour for the analytic water volume, matching the
/// offline landscape renderer's default water colour (`offline.rs`).
pub const SNAPSHOT_WATER_COLOR: [f32; 3] = [0.035, 0.10, 0.115];

/// One decoded texture in the snapshot pool. The host decodes image files
/// to RGBA8 (the CLI does this with the `image` crate; `vela-scene` carries
/// no image decoder of its own) and the renderer samples with bilinear
/// filtering and repeat wrapping, mirroring the realtime material sampler
/// (`vela-material-sampler`: linear filters, `Repeat` on U and V). Colour
/// space conversion happens here on sample: sRGB images (albedo, emissive)
/// are converted to linear per texel — as the GPU's `Rgba8UnormSrgb` views
/// do — while linear data images (normal, ORM, occlusion) pass through raw.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotImage {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8, row 0 = top of the image (v = 0), exactly as the
    /// `image` crate's `to_rgba8()` lays out pixels and the realtime
    /// renderer uploads them. No V flip is applied anywhere on either path.
    pub rgba: Vec<u8>,
    /// `true` for sRGB roles (base colour, emissive), `false` for linear
    /// data roles (normal, metallic-roughness, occlusion).
    pub srgb: bool,
}

impl SnapshotImage {
    /// Validates dimensions against the pixel buffer. `None` for an empty
    /// image or a buffer that is not exactly `width * height * 4` bytes.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>, srgb: bool) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if width == 0 || height == 0 || rgba.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            rgba,
            srgb,
        })
    }

    fn texel(&self, x: u32, y: u32) -> [f32; 4] {
        let base = ((y * self.width + x) * 4) as usize;
        let decode = |byte: u8| {
            let value = byte as f32 / 255.0;
            if self.srgb {
                srgb_to_linear(value)
            } else {
                value
            }
        };
        [
            decode(self.rgba[base]),
            decode(self.rgba[base + 1]),
            decode(self.rgba[base + 2]),
            self.rgba[base + 3] as f32 / 255.0,
        ]
    }

    /// Bilinear sample with repeat wrapping in both axes, returned in
    /// linear space (see the type doc). Texel centres sit at
    /// `(i + 0.5) / size`, matching GPU texture sampling. A malformed
    /// image (impossible via [`SnapshotImage::new`]) or a non-finite UV
    /// yields opaque white, the neutral multiplier.
    pub fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        if self.width == 0
            || self.height == 0
            || self.rgba.len() != (self.width as usize) * (self.height as usize) * 4
            || !uv.iter().all(|c| c.is_finite())
        {
            return [1.0, 1.0, 1.0, 1.0];
        }
        let wrap = |value: f32| value - value.floor();
        let axis = |value: f32, size: u32| {
            let coordinate = wrap(value) * size as f32 - 0.5;
            let low = coordinate.floor();
            let fraction = coordinate - low;
            let size_i = size as i64;
            let wrap_index = |index: i64| (((index % size_i) + size_i) % size_i) as u32;
            (wrap_index(low as i64), wrap_index(low as i64 + 1), fraction)
        };
        let (x0, x1, fx) = axis(uv[0], self.width);
        let (y0, y1, fy) = axis(uv[1], self.height);
        let top = lerp4(self.texel(x0, y0), self.texel(x1, y0), fx);
        let bottom = lerp4(self.texel(x0, y1), self.texel(x1, y1), fx);
        lerp4(top, bottom, fy)
    }
}

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// sRGB electro-optical transfer function (IEC 61966-2-1), as hardware
/// sRGB texture views apply it.
fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// Texture slots bound to one snapshot material, as indices into
/// [`SceneSnapshot::textures`]. `None` per slot means "absent": the
/// renderer falls back to the authored factor for that slot, exactly as
/// the realtime renderer falls back to its neutral textures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapshotTextureRefs {
    pub base_color: Option<u32>,
    pub normal: Option<u32>,
    pub metallic_roughness: Option<u32>,
    pub occlusion: Option<u32>,
    pub emissive: Option<u32>,
    /// Splat weights (R=layer1, G=layer2, B=layer3, rest=layer0), sampled in
    /// world space like `scene.wgsl`.
    pub splat: Option<u32>,
    pub layer1: Option<u32>,
    pub layer2: Option<u32>,
    pub layer3: Option<u32>,
}

impl SnapshotTextureRefs {
    pub fn any(&self) -> bool {
        self.base_color.is_some()
            || self.normal.is_some()
            || self.metallic_roughness.is_some()
            || self.occlusion.is_some()
            || self.emissive.is_some()
            || self.splat.is_some()
            || self.layer1.is_some()
            || self.layer2.is_some()
            || self.layer3.is_some()
    }
}

/// Decoded textures a mesh carries itself (a glTF primitive's material
/// maps, already decoded by the host's importer). Per slot they win over
/// the authored material's texture path, mirroring the editor's
/// `set_imported_material_maps` merge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotTextureSet {
    pub base_color: Option<SnapshotImage>,
    pub normal: Option<SnapshotImage>,
    pub metallic_roughness: Option<SnapshotImage>,
    pub occlusion: Option<SnapshotImage>,
    pub emissive: Option<SnapshotImage>,
}

impl SnapshotTextureSet {
    pub fn any(&self) -> bool {
        self.base_color.is_some()
            || self.normal.is_some()
            || self.metallic_roughness.is_some()
            || self.occlusion.is_some()
            || self.emissive.is_some()
    }
}

/// One material, resolved for world-space shading. Texture paths from the
/// authored material are resolved into the snapshot's image pool (see
/// [`SnapshotMaterial::textures`]); slots that could not be supplied stay
/// absent and shade by the factors below, as in stage 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotMaterial {
    /// Linear RGB base colour (alpha is dropped: no transparency is
    /// evaluated; the alpha cutout is, see `alpha_cutout`).
    pub base_color: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
    /// Combined emitted light with no emissive map: `emissive_factor`
    /// (the map treated as white, as the realtime fallback is) plus
    /// `base_color * emissive_color`, mirroring `scene.wgsl`. When an
    /// emissive map is bound the renderer recomputes from the two terms
    /// below; this fused value is the fallback and the value external
    /// constructors set directly.
    pub emissive: [f32; 3],
    /// Emissive factor multiplying the emissive map when one is bound.
    pub emissive_factor: [f32; 3],
    /// Authored emissive colour, multiplied by the (textured) base colour.
    pub emissive_color: [f32; 3],
    /// Texture slots resolved into the snapshot pool.
    pub textures: SnapshotTextureRefs,
    /// Shade as water (sky-gradient Fresnel reflection, offline parity).
    pub water: bool,
    /// Carried from the material's `sway` flag. Enables the leaf
    /// translucency term in the renderer; wind displacement is ignored.
    pub sway: bool,
    /// Carried from the material's `two_sided` flag (glTF `doubleSided`):
    /// the CPU tracer lights thin sheets from whichever side the light is on.
    pub two_sided: bool,
    /// Paint rock/snow bands over the authored colour, mirroring
    /// `terrain_paint_color` in `vela-renderer`'s `terrain_paint.rs`.
    pub terrain_paint: bool,
    /// Whether this triangle occludes the sun. Water never casts, even if
    /// the mesh component says so: a transparent surface must not shadow
    /// the bed beneath it in v1.
    pub cast_shadow: bool,
    /// Whether the base-colour alpha cuts texels out (foliage cards).
    pub alpha_cutout: bool,
    /// Alpha below this is discarded when `alpha_cutout` is set.
    pub alpha_threshold: f32,
    /// World Y of the entity transform origin and the Y range the terrain
    /// bands normalise by (`max(y_scale * 0.42, 0.001)`), exactly as the
    /// realtime vertex shader derives them. Meaningful only when
    /// `terrain_paint` is set.
    pub terrain_origin_y: f32,
    pub terrain_height_range: f32,
}

impl Default for SnapshotMaterial {
    fn default() -> Self {
        Self {
            base_color: [0.72, 0.76, 0.82],
            roughness: 0.65,
            metallic: 0.0,
            emissive: [0.0; 3],
            emissive_factor: [0.0; 3],
            emissive_color: [0.0; 3],
            textures: SnapshotTextureRefs::default(),
            water: false,
            sway: false,
            two_sided: false,
            terrain_paint: false,
            cast_shadow: true,
            alpha_cutout: false,
            alpha_threshold: 0.5,
            terrain_origin_y: 0.0,
            terrain_height_range: 1.0,
        }
    }
}

/// One world-space triangle with its material and authored vertex normals
/// transformed into world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotTriangle {
    pub vertices: [[f32; 3]; 3],
    pub normals: [[f32; 3]; 3],
    pub material: SnapshotMaterial,
    /// Per-vertex texture coordinates from the source mesh (unaffected by
    /// the entity transform). Meaningful only when `has_uvs`; otherwise
    /// all-zero and every texture on the material is treated as absent.
    pub uvs: [[f32; 2]; 3],
    /// Whether the source mesh carried a UV array matching its vertices.
    pub has_uvs: bool,
}

/// The sole directional light, in the realtime renderer's semantics: the
/// first directional entity wins, its colour is pre-multiplied by
/// intensity, and `direction` points *toward* the sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotDirectionalLight {
    pub direction: [f32; 3],
    pub color: [f32; 3],
    pub cast_shadow: bool,
}

/// One point light, uncapped in the snapshot (see
/// [`MAX_SNAPSHOT_POINT_LIGHTS`]). `cast_shadow` is carried for meaning
/// but point lights cast no shadows in v1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotPointLight {
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub cast_shadow: bool,
}

/// One spot light, uncapped in the snapshot (see
/// [`MAX_SNAPSHOT_SPOT_LIGHTS`]). `direction` is the entity's world
/// forward, unit length: the same `-Z` convention the camera and the
/// directional collector use (world rotation applied to `Vec3::NEG_Z`).
/// The cosines are the validated pair from
/// `LightComponent::validated_spot_cosines`, so `spot_inner_cos >=
/// spot_outer_cos` always. `cast_shadow` is carried for meaning but spot
/// lights cast no shadows in v1, like point lights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotSpotLight {
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub spot_inner_cos: f32,
    pub spot_outer_cos: f32,
    pub cast_shadow: bool,
}

/// The scene environment, resolved to the numbers the CPU renderer needs.
///
/// Sky modes collapse to a three-colour gradient in v1: `Solid` fills all
/// three bands with the solid colour; `Gradient`, `Procedural` and
/// `Atmosphere` use their authored top/horizon/bottom colours as a
/// gradient (procedural clouds and analytic atmosphere scattering are
/// not reproduced). Presets are already resolved into these values by
/// `WorldEnvironment` itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotEnvironment {
    pub sky_top: [f32; 3],
    pub sky_horizon: [f32; 3],
    pub sky_bottom: [f32; 3],
    pub sun_disc_intensity: f32,
    pub sky_ibl_intensity: f32,
    pub ambient_color: [f32; 3],
    pub ambient_intensity: f32,
    pub fog_color: [f32; 3],
    pub fog_density: f32,
    pub fog_sky_blend: f32,
    pub fog_height_falloff: f32,
    pub fog_base_height: f32,
    /// Body colour of the analytic water volume (mesh water uses its own
    /// material base colour).
    pub water_color: [f32; 3],
    pub exposure: f32,
    pub tone_mapping: ToneMappingMode,
}

impl Default for SnapshotEnvironment {
    fn default() -> Self {
        Self::from_world_environment(&WorldEnvironment::default(), None)
    }
}

impl SnapshotEnvironment {
    /// Resolves a world environment. `exposure_override` lets a host apply
    /// a project-level exposure (the CLI passes the manifest's effective
    /// exposure, as the runtime post pass does); `None` keeps the scene
    /// environment's own exposure.
    pub fn from_world_environment(
        environment: &WorldEnvironment,
        exposure_override: Option<f32>,
    ) -> Self {
        let sky = environment.sky;
        let (top, horizon, bottom) = match sky.mode {
            SkyMode::Solid => (sky.solid_color, sky.solid_color, sky.solid_color),
            // An HDRI sky is a texture the CPU renderer does not sample;
            // its authored colours are the fallback.
            SkyMode::Gradient | SkyMode::Procedural | SkyMode::Atmosphere | SkyMode::Hdri => {
                (sky.top_color, sky.horizon_color, sky.bottom_color)
            }
        };
        let exposure = exposure_override
            .unwrap_or(environment.exposure)
            .clamp_finite_positive(1.0);
        Self {
            sky_top: top,
            sky_horizon: horizon,
            sky_bottom: bottom,
            sun_disc_intensity: sky.sun_disc_intensity,
            sky_ibl_intensity: sky.ibl_intensity,
            ambient_color: environment.ambient_color,
            ambient_intensity: finite_or(environment.ambient_intensity, 0.0).max(0.0),
            fog_color: environment.fog_color,
            fog_density: finite_or(environment.fog_density, 0.0).max(0.0),
            fog_sky_blend: environment.fog_sky_blend.clamp(0.0, 1.0),
            fog_height_falloff: finite_or(environment.fog_height_falloff, 0.0).max(0.0),
            fog_base_height: finite_or(environment.fog_base_height, 0.0),
            water_color: SNAPSHOT_WATER_COLOR,
            exposure,
            tone_mapping: environment.tone_mapping,
        }
    }
}

/// The first authored water volume (centre/radius on x/z, surface height),
/// used by the renderer as an analytic reflective disc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotWaterVolume {
    pub center: [f32; 2],
    pub radius: f32,
    pub level: f32,
}

/// What the flattening skipped, for honest reporting. Counts are exact:
/// every entity that did not contribute triangles is accounted for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapshotStats {
    pub triangles: usize,
    /// Entities with a mesh component whose own `visible` was false.
    pub skipped_invisible_entities: usize,
    /// Reachable entities whose mesh component was invisible.
    pub skipped_invisible_meshes: usize,
    /// Meshes the provider could not supply (missing/failed asset, …).
    pub skipped_no_mesh: usize,
    /// Entities whose mesh is an instance batch ([`ComponentKind::Instances`]).
    /// The flattening path cannot represent a million-instance forest, so they
    /// are skipped as a unit and counted here instead of silently dropped.
    pub skipped_instance_batches: usize,
    /// Indexed triangles dropped for a non-finite vertex or bad index.
    pub skipped_degenerate: usize,
    /// Spot light entities that could not be collected: non-finite or
    /// non-positive intensity/range, a non-finite colour, a non-finite
    /// world position, or a zero/non-finite world direction. Valid spots
    /// are collected uncapped into [`SceneSnapshot::spot_lights`] and
    /// counted in `collected_spot_lights` instead.
    pub skipped_spot_lights: usize,
    /// Spot lights collected into [`SceneSnapshot::spot_lights`], uncapped.
    pub collected_spot_lights: usize,
    /// Materials carrying texture paths (or glTF maps) none of which
    /// could be sampled — the texture was not supplied, or the mesh has
    /// no UVs — plus materials whose only textures are splat/layer maps,
    /// which remain unsupported. A material can count in both fields when
    /// its PBR maps sampled but its splat maps did not.
    pub textured_materials_ignored: usize,
    /// Materials with at least one texture slot resolved into the pool.
    pub textured_materials_sampled: usize,
    /// Triangles built from a mesh that carried no UV array.
    pub triangles_without_uvs: usize,
    /// Water triangles (cast no shadow, shade as sky reflections).
    pub water_triangles: usize,
}

/// A complete flattened scene.
#[derive(Clone, Debug, Default)]
pub struct SceneSnapshot {
    pub triangles: Vec<SnapshotTriangle>,
    /// Decoded texture pool; material texture slots index into this.
    /// Deduplicated by content during flattening.
    pub textures: Vec<SnapshotImage>,
    pub directional: Option<SnapshotDirectionalLight>,
    /// Every valid point light in entity-id order, uncapped.
    pub point_lights: Vec<SnapshotPointLight>,
    /// Every valid spot light in entity-id order, uncapped.
    pub spot_lights: Vec<SnapshotSpotLight>,
    pub environment: SnapshotEnvironment,
    pub water_volume: Option<SnapshotWaterVolume>,
    pub stats: SnapshotStats,
}

/// PBR factors a mesh carries of its own (a glTF primitive's material).
/// When present they replace the authored material's colour/metallic/
/// roughness/emissive-factor, exactly as the editor/runtime hosts merge
/// an imported material over the authored one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotMaterialOverride {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive_factor: [f32; 3],
}

/// One blend shape of a snapshot mesh: per-vertex position and normal
/// deltas in the mesh's space.
#[derive(Clone, Debug, Default)]
pub struct SnapshotMorphTarget {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
}

/// Geometry for one mesh entity, in local space.
#[derive(Clone, Debug, Default)]
pub struct SnapshotMeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Per-vertex UVs. Empty (or a length other than `positions`) means
    /// the mesh has no UVs: any textures on its material are then treated
    /// as absent and the triangles are counted in
    /// `SnapshotStats::triangles_without_uvs`.
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material_override: Option<SnapshotMaterialOverride>,
    /// Textures the mesh itself carries (glTF material maps, already
    /// decoded). Per slot they win over the authored material's path.
    pub textures: SnapshotTextureSet,
    /// Per-vertex joint indices and weights, parallel to `positions`
    /// (empty for a rigid mesh). The flattening skins the geometry when the
    /// entity also carries a skeletal animation component.
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// Blend shapes of the mesh, in the asset's order.
    pub morph_targets: Vec<SnapshotMorphTarget>,
    /// The asset's default weight per morph target.
    pub morph_weights: Vec<f32>,
}

/// One terrain chunk supplied by a provider, already in world metres.
#[derive(Clone, Debug, Default)]
pub struct SnapshotTerrainChunk {
    pub mesh: SnapshotMeshData,
    /// Terrain band normalisation: (base height, height range) of the
    /// terrain's relief, read by the paint bands.
    pub bands: [f32; 2],
}

/// Supplies local geometry for a mesh entity. Implemented for closures so
/// a host can capture its project paths and mesh cache.
pub trait SnapshotMeshProvider {
    fn mesh(&mut self, mesh: &MeshComponent) -> Option<SnapshotMeshData>;

    /// Supplies the LOD chunks of a region terrain around a camera. The
    /// default supplies none, so hosts without region terrain (and every
    /// closure provider) keep working.
    fn terrain_chunks(
        &mut self,
        _terrain: &crate::TerrainComponent,
        _camera: [f32; 3],
        _view_distance: f32,
    ) -> Vec<SnapshotTerrainChunk> {
        Vec::new()
    }

    /// Decodes one authored texture `path` (a project-relative material
    /// texture path) into RGBA8 pixels. `srgb` is the role the path is
    /// bound in (base colour/emissive: `true`; normal/ORM/occlusion:
    /// `false`), mirroring the realtime loader's per-role colour space.
    /// The default supplies nothing, which keeps closure providers (and
    /// every pre-stage-2 host) working with untextured shading.
    fn texture(&mut self, _path: &str, _srgb: bool) -> Option<SnapshotImage> {
        None
    }
}

impl<F> SnapshotMeshProvider for F
where
    F: FnMut(&MeshComponent) -> Option<SnapshotMeshData>,
{
    fn mesh(&mut self, mesh: &MeshComponent) -> Option<SnapshotMeshData> {
        self(mesh)
    }
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

trait ClampFinitePositive {
    fn clamp_finite_positive(self, fallback: f32) -> f32;
}

impl ClampFinitePositive for f32 {
    fn clamp_finite_positive(self, fallback: f32) -> f32 {
        if self.is_finite() && self > 0.0 {
            self
        } else {
            fallback
        }
    }
}

fn clean_color(color: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    if color.iter().all(|c| c.is_finite()) {
        color
    } else {
        fallback
    }
}

fn snapshot_material(
    authored: &MaterialComponent,
    material_override: Option<&SnapshotMaterialOverride>,
    cast_shadow: bool,
    terrain_origin_y: f32,
    terrain_height_range: f32,
    textures: SnapshotTextureRefs,
) -> SnapshotMaterial {
    let authored_base = clean_color(
        [
            authored.base_color[0],
            authored.base_color[1],
            authored.base_color[2],
        ],
        [0.72, 0.76, 0.82],
    );
    let base_color = match material_override {
        Some(over) => clean_color(
            [over.base_color[0], over.base_color[1], over.base_color[2]],
            authored_base,
        ),
        None => authored_base,
    };
    let metallic = match material_override {
        Some(over) => finite_or(over.metallic, authored.metallic),
        None => authored.metallic,
    }
    .clamp(0.0, 1.0);
    let roughness = match material_override {
        Some(over) => finite_or(over.roughness, authored.roughness),
        None => authored.roughness,
    }
    .clamp(0.04, 1.0);
    let emissive_factor = material_override
        .map(|over| over.emissive_factor)
        .unwrap_or(authored.emissive_factor);
    let mut emissive = [0.0_f32; 3];
    let mut clean_factor = [0.0_f32; 3];
    let mut clean_color_term = [0.0_f32; 3];
    for channel in 0..3 {
        clean_factor[channel] = finite_or(emissive_factor[channel], 0.0).max(0.0);
        clean_color_term[channel] = finite_or(authored.emissive[channel], 0.0).max(0.0);
        emissive[channel] = clean_factor[channel] + base_color[channel] * clean_color_term[channel];
    }
    SnapshotMaterial {
        base_color,
        roughness,
        metallic,
        emissive,
        emissive_factor: clean_factor,
        emissive_color: clean_color_term,
        textures,
        water: authored.water,
        sway: authored.sway,
        two_sided: authored.two_sided,
        terrain_paint: authored.terrain_paint,
        cast_shadow: cast_shadow && !authored.water,
        alpha_cutout: authored.alpha_cutout,
        alpha_threshold: authored.alpha_threshold,
        terrain_origin_y,
        terrain_height_range,
    }
}

/// Deduplicating image pool built during one flattening pass. Authored
/// paths decode once per (path, role); mesh-carried images dedupe by
/// content, so the many entities sharing one village texture set (or one
/// glTF file) land on a single pool entry.
#[derive(Default)]
struct TexturePool {
    images: Vec<SnapshotImage>,
    by_path: HashMap<(String, bool), Option<u32>>,
    by_content: HashMap<(bool, u32, u32, usize, u64), u32>,
}

impl TexturePool {
    fn insert(&mut self, image: SnapshotImage) -> u32 {
        let key = (
            image.srgb,
            image.width,
            image.height,
            image.rgba.len(),
            fnv1a(&image.rgba),
        );
        if let Some(&index) = self.by_content.get(&key) {
            return index;
        }
        let index = self.images.len() as u32;
        self.images.push(image);
        self.by_content.insert(key, index);
        index
    }

    /// Decodes an authored path through the provider (once per path+role,
    /// failures cached), forcing the role's colour-space flag onto the
    /// returned pixels.
    fn authored<P: SnapshotMeshProvider>(
        &mut self,
        provider: &mut P,
        path: &str,
        srgb: bool,
    ) -> Option<u32> {
        let key = (path.to_owned(), srgb);
        if let Some(&cached) = self.by_path.get(&key) {
            return cached;
        }
        let resolved = provider
            .texture(path, srgb)
            .and_then(|image| {
                SnapshotImage::new(image.width, image.height, image.rgba.clone(), srgb)
            })
            .map(|image| self.insert(image));
        self.by_path.insert(key, resolved);
        resolved
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// One texture slot for one entity: the mesh's own (glTF) image when it
/// carries one, else the authored path decoded through the provider —
/// the per-slot merge the editor's `set_imported_material_maps` applies.
fn resolve_texture_slot<P: SnapshotMeshProvider>(
    pool: &mut TexturePool,
    provider: &mut P,
    own: Option<SnapshotImage>,
    authored_path: &Option<String>,
    srgb: bool,
) -> Option<u32> {
    if let Some(image) = own {
        return Some(pool.insert(image));
    }
    authored_path
        .as_deref()
        .and_then(|path| pool.authored(provider, path, srgb))
}

/// Flattens a scene into a [`SceneSnapshot`].
///
/// Semantics mirror the realtime hosts (`scene_adapter.rs` and the
/// editor/runtime instance builders): invisible entities and invisible
/// meshes are skipped (ancestors are not consulted), the first
/// directional light wins, point and spot lights are collected uncapped
/// in entity-id order with non-finite/non-positive ones skipped (spot
/// cone cosines are validated, never a reason to skip), world transforms
/// compose through parents, and a
/// mesh's own glTF material factors override the authored material.
/// `exposure_override` is forwarded to
/// [`SnapshotEnvironment::from_world_environment`].
pub fn snapshot_from_scene<P: SnapshotMeshProvider>(
    scene: &Scene,
    provider: &mut P,
    exposure_override: Option<f32>,
) -> SceneSnapshot {
    let mut stats = SnapshotStats::default();
    let mut triangles: Vec<SnapshotTriangle> = Vec::new();
    let mut pool = TexturePool::default();
    let mut directional: Option<SnapshotDirectionalLight> = None;
    let mut point_lights: Vec<SnapshotPointLight> = Vec::new();
    let mut spot_lights: Vec<SnapshotSpotLight> = Vec::new();
    let mut water_volume: Option<SnapshotWaterVolume> = None;

    // The camera the region terrain streams around, when the scene has one:
    // its world position and far plane bound the chunks an offline render
    // needs (the same LOD selection the realtime hosts run).
    let (camera_position, view_distance) = scene
        .entities
        .values()
        .find_map(|entity| {
            let Component::Camera(camera) = entity.components.get(&ComponentKind::Camera)? else {
                return None;
            };
            let world = scene.world_transform(entity.id).ok()?;
            Some((world.w_axis.truncate().to_array(), camera.far))
        })
        .unwrap_or(([0.0; 3], 2000.0));

    // `entities` is a BTreeMap: iteration is entity-id order, which is
    // what makes the first-directional and first-water-volume choices
    // deterministic.
    for entity in scene.entities.values() {
        if water_volume.is_none()
            && let Some(Component::WaterVolume(volume)) =
                entity.components.get(&ComponentKind::WaterVolume)
            && volume.radius.is_finite()
            && volume.radius > 0.0
            && volume.level.is_finite()
            && volume.center.iter().all(|c| c.is_finite())
        {
            water_volume = Some(SnapshotWaterVolume {
                center: volume.center,
                radius: volume.radius,
                level: volume.level,
            });
        }

        if let Some(Component::Light(light)) = entity.components.get(&ComponentKind::Light) {
            match light.light_type {
                LightType::Directional => {
                    if directional.is_none()
                        && let Ok(world) = scene.world_transform(entity.id)
                    {
                        let (_, rotation, _) = world.to_scale_rotation_translation();
                        let toward_scene = rotation * Vec3::NEG_Z;
                        if toward_scene != Vec3::ZERO
                            && toward_scene.is_finite()
                            && light.color.iter().all(|c| c.is_finite())
                            && light.intensity.is_finite()
                        {
                            let scaled = [
                                light.color[0] * light.intensity,
                                light.color[1] * light.intensity,
                                light.color[2] * light.intensity,
                            ];
                            directional = Some(SnapshotDirectionalLight {
                                direction: (-toward_scene).to_array(),
                                color: scaled,
                                cast_shadow: light.cast_shadow,
                            });
                        }
                    }
                }
                LightType::Point => {
                    if light.intensity.is_finite()
                        && light.intensity > 0.0
                        && light.range.is_finite()
                        && light.range > 0.0
                        && light.color.iter().all(|c| c.is_finite())
                        && let Ok(world) = scene.world_transform(entity.id)
                    {
                        let position = world.w_axis.truncate();
                        if position.is_finite() {
                            point_lights.push(SnapshotPointLight {
                                position: position.to_array(),
                                color: light.color,
                                intensity: light.intensity,
                                range: light.range,
                                cast_shadow: light.cast_shadow,
                            });
                        }
                    }
                }
                LightType::Spot => {
                    // Mirror the point arm's validity, plus a usable world
                    // direction: the entity forward is the world rotation
                    // applied to -Z, the convention the camera
                    // (`camera_from_entity`) and the directional collector
                    // already use in this codebase. The cone cosines go
                    // through `validated_spot_cosines`, so a non-finite or
                    // swapped pair shades with defaults/swapped values
                    // instead of skipping the light.
                    let mut collected = false;
                    if light.intensity.is_finite()
                        && light.intensity > 0.0
                        && light.range.is_finite()
                        && light.range > 0.0
                        && light.color.iter().all(|c| c.is_finite())
                        && let Ok(world) = scene.world_transform(entity.id)
                    {
                        let (_, rotation, _) = world.to_scale_rotation_translation();
                        let direction = (rotation * Vec3::NEG_Z).normalize_or_zero();
                        let position = world.w_axis.truncate();
                        if direction.is_finite() && direction != Vec3::ZERO && position.is_finite()
                        {
                            let (spot_inner_cos, spot_outer_cos) = light.validated_spot_cosines();
                            spot_lights.push(SnapshotSpotLight {
                                position: position.to_array(),
                                direction: direction.to_array(),
                                color: light.color,
                                intensity: light.intensity,
                                range: light.range,
                                spot_inner_cos,
                                spot_outer_cos,
                                cast_shadow: light.cast_shadow,
                            });
                            collected = true;
                        }
                    }
                    if !collected {
                        stats.skipped_spot_lights += 1;
                    }
                }
            }
        }

        if !entity.visible {
            stats.skipped_invisible_entities += 1;
            continue;
        }
        let authored = match entity.components.get(&ComponentKind::Material) {
            Some(Component::Material(material)) => material.clone(),
            _ => MaterialComponent::default(),
        };

        // Region terrain expands to several chunk meshes, already in world
        // metres; the entity transform is not applied to it.
        if let Some(Component::Terrain(terrain)) = entity.components.get(&ComponentKind::Terrain) {
            if !terrain.visible {
                stats.skipped_invisible_meshes += 1;
                continue;
            }
            // The geometry is terrain: paint its bands even when the shared
            // material did not opt in (the realtime path does the same).
            let mut terrain_material = authored.clone();
            terrain_material.terrain_paint = true;
            for mut chunk in provider.terrain_chunks(terrain, camera_position, view_distance) {
                append_mesh_triangles(
                    &mut chunk.mesh,
                    &terrain_material,
                    terrain.cast_shadow,
                    Mat4::IDENTITY,
                    Some(chunk.bands),
                    &mut triangles,
                    &mut stats,
                    &mut pool,
                    provider,
                );
            }
            continue;
        }

        // A spline entity draws as a ribbon in the realtime hosts. It is
        // flattened here too, or offline renders and the path tracer would
        // silently lose every trail.
        if let Some(Component::Spline(spline)) = entity.components.get(&ComponentKind::Spline) {
            if !spline.visible || spline.spline.points.len() < 2 {
                stats.skipped_invisible_meshes += usize::from(!spline.visible);
                continue;
            }
            let Ok(world) = scene.world_transform(entity.id) else {
                stats.skipped_no_mesh += 1;
                continue;
            };
            // The same tessellation density the realtime hosts use.
            let samples = ((spline.spline.length(256) / 0.5).ceil() as usize).clamp(8, 512);
            let ribbon = spline.spline.ribbon(spline.width, samples);
            let mut mesh_data = SnapshotMeshData {
                positions: ribbon.positions,
                normals: ribbon.normals,
                uvs: ribbon.uvs,
                indices: ribbon.indices,
                ..SnapshotMeshData::default()
            };
            append_mesh_triangles(
                &mut mesh_data,
                &authored,
                false,
                world,
                None,
                &mut triangles,
                &mut stats,
                &mut pool,
                provider,
            );
            continue;
        }

        let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
            continue;
        };
        if entity.components.contains_key(&ComponentKind::Instances) {
            // The realtime batch renderer draws these; flattening a
            // million-instance forest into one triangle soup would exhaust
            // memory for no useful artifact. Skip the whole batch.
            stats.skipped_instance_batches += 1;
            continue;
        }
        if !mesh.visible {
            stats.skipped_invisible_meshes += 1;
            continue;
        }
        let Ok(world) = scene.world_transform(entity.id) else {
            stats.skipped_no_mesh += 1;
            continue;
        };
        let Some(mut mesh_data) = provider.mesh(mesh) else {
            stats.skipped_no_mesh += 1;
            continue;
        };
        // Blend shapes first (the glTF order): the entity's weights win
        // over the asset's defaults.
        let morph_weights: Vec<f32> = match entity.components.get(&ComponentKind::MorphWeights) {
            Some(Component::MorphWeights(component)) => component.weights.clone(),
            _ => mesh_data.morph_weights.clone(),
        };
        apply_morph(&mut mesh_data, &morph_weights);
        // A skinned mesh is posed by its skeleton before it is flattened:
        // the snapshot is what the viewport shows, not the bind pose.
        if let Some(Component::SkeletalAnimation(animation)) =
            entity.components.get(&ComponentKind::SkeletalAnimation)
            && !mesh_data.joints.is_empty()
        {
            let palette = animation.joint_matrices();
            crate::skeleton::skin_mesh(
                &mut mesh_data.positions,
                &mut mesh_data.normals,
                &mesh_data.joints,
                &mesh_data.weights,
                &palette,
            );
        }
        append_mesh_triangles(
            &mut mesh_data,
            &authored,
            mesh.cast_shadow,
            world,
            None,
            &mut triangles,
            &mut stats,
            &mut pool,
            provider,
        );
    }

    stats.triangles = triangles.len();
    stats.collected_spot_lights = spot_lights.len();
    SceneSnapshot {
        triangles,
        textures: pool.images,
        directional,
        point_lights,
        spot_lights,
        environment: SnapshotEnvironment::from_world_environment(
            &scene.effective_environment(),
            exposure_override,
        ),
        water_volume,
        stats,
    }
}

fn transform_point(world: Mat4, point: [f32; 3]) -> [f32; 3] {
    world.transform_point3(Vec3::from_array(point)).to_array()
}

/// Applies blend shapes to a snapshot mesh's positions and normals.
fn apply_morph(mesh_data: &mut SnapshotMeshData, weights: &[f32]) {
    if mesh_data.morph_targets.is_empty() {
        return;
    }
    for (target, weight) in mesh_data.morph_targets.iter().zip(weights) {
        let weight = if weight.is_finite() { *weight } else { 0.0 };
        if weight == 0.0 {
            continue;
        }
        for (index, position) in mesh_data.positions.iter_mut().enumerate() {
            if let Some(delta) = target.positions.get(index) {
                for axis in 0..3 {
                    position[axis] += delta[axis] * weight;
                }
            }
        }
        for (index, normal) in mesh_data.normals.iter_mut().enumerate() {
            if let Some(delta) = target.normals.get(index) {
                for axis in 0..3 {
                    normal[axis] += delta[axis] * weight;
                }
            }
        }
    }
    for normal in &mut mesh_data.normals {
        let vector = Vec3::from_array(*normal);
        if vector.length_squared() > 1e-12 {
            *normal = vector.normalize().to_array();
        }
    }
}

/// Emits the triangles of one mesh (a scene mesh or a terrain chunk) into the
/// snapshot, resolving its material texture slots through the provider.
///
/// `terrain_bands` carries the (base height, height range) of a chunked
/// terrain; the legacy sheet instead derives them from the instance model.
#[allow(clippy::too_many_arguments)]
fn append_mesh_triangles<P: SnapshotMeshProvider>(
    mesh_data: &mut SnapshotMeshData,
    authored: &MaterialComponent,
    cast_shadow: bool,
    world: Mat4,
    terrain_bands: Option<[f32; 2]>,
    triangles: &mut Vec<SnapshotTriangle>,
    stats: &mut SnapshotStats,
    pool: &mut TexturePool,
    provider: &mut P,
) {
    let has_uvs = !mesh_data.uvs.is_empty() && mesh_data.uvs.len() == mesh_data.positions.len();
    let splat_present = authored.splat_texture.is_some()
        || authored.layer1_texture.is_some()
        || authored.layer2_texture.is_some()
        || authored.layer3_texture.is_some();
    let has_any_texture = authored.base_color_texture.is_some()
        || authored.normal_texture.is_some()
        || authored.metallic_roughness_texture.is_some()
        || authored.occlusion_texture.is_some()
        || authored.emissive_texture.is_some()
        || splat_present
        || mesh_data.textures.any();
    // Resolve slots only when the mesh can sample them; without UVs
    // every texture on this material is treated as absent (and no
    // decode work is spent on it).
    let mut refs = SnapshotTextureRefs::default();
    if has_uvs {
        refs.base_color = resolve_texture_slot(
            pool,
            provider,
            mesh_data.textures.base_color.take(),
            &authored.base_color_texture,
            true,
        );
        refs.normal = resolve_texture_slot(
            pool,
            provider,
            mesh_data.textures.normal.take(),
            &authored.normal_texture,
            false,
        );
        refs.metallic_roughness = resolve_texture_slot(
            pool,
            provider,
            mesh_data.textures.metallic_roughness.take(),
            &authored.metallic_roughness_texture,
            false,
        );
        refs.occlusion = resolve_texture_slot(
            pool,
            provider,
            mesh_data.textures.occlusion.take(),
            &authored.occlusion_texture,
            false,
        );
        refs.emissive = resolve_texture_slot(
            pool,
            provider,
            mesh_data.textures.emissive.take(),
            &authored.emissive_texture,
            true,
        );
        // The splat weights and their layers, sampled like scene.wgsl: the
        // weights in world space, the layers at the mesh UV.
        refs.splat = resolve_texture_slot(pool, provider, None, &authored.splat_texture, false);
        refs.layer1 = resolve_texture_slot(pool, provider, None, &authored.layer1_texture, true);
        refs.layer2 = resolve_texture_slot(pool, provider, None, &authored.layer2_texture, true);
        refs.layer3 = resolve_texture_slot(pool, provider, None, &authored.layer3_texture, true);
    }
    if refs.any() {
        stats.textured_materials_sampled += 1;
    }
    if (has_any_texture && !refs.any()) || (splat_present && !has_uvs) {
        stats.textured_materials_ignored += 1;
    }
    let [terrain_base, terrain_range] = terrain_bands.unwrap_or_else(|| {
        let (_, _, terrain_origin) = world.to_scale_rotation_translation();
        [terrain_origin.y, (world.y_axis.length() * 0.42).max(0.001)]
    });
    let material = snapshot_material(
        authored,
        mesh_data.material_override.as_ref(),
        cast_shadow,
        terrain_base,
        terrain_range,
        refs,
    );

    let normal_matrix = normal_matrix(world);
    let has_normals = mesh_data.normals.len() == mesh_data.positions.len();
    for indices in mesh_data.indices.as_chunks::<3>().0 {
        let [a, b, c] = [
            indices[0] as usize,
            indices[1] as usize,
            indices[2] as usize,
        ];
        let (Some(p0), Some(p1), Some(p2)) = (
            mesh_data.positions.get(a).copied(),
            mesh_data.positions.get(b).copied(),
            mesh_data.positions.get(c).copied(),
        ) else {
            stats.skipped_degenerate += 1;
            continue;
        };
        if !p0
            .iter()
            .chain(p1.iter())
            .chain(p2.iter())
            .all(|v| v.is_finite())
        {
            stats.skipped_degenerate += 1;
            continue;
        }
        let world_points = [p0, p1, p2].map(|p| transform_point(world, p));
        let face_normal = geometric_normal(world_points);
        let normals = [a, b, c].map(|index| {
            if has_normals {
                let n = mesh_data.normals[index];
                if n.iter().all(|v| v.is_finite()) {
                    let transformed = normal_matrix * Vec3::from_array(n);
                    if transformed.length_squared() > 1e-12 {
                        return transformed.normalize().to_array();
                    }
                }
            }
            face_normal
        });
        if material.water {
            stats.water_triangles += 1;
        }
        if !has_uvs {
            stats.triangles_without_uvs += 1;
        }
        let uvs = if has_uvs {
            [a, b, c].map(|index| {
                let uv = mesh_data.uvs[index];
                if uv.iter().all(|v| v.is_finite()) {
                    uv
                } else {
                    [0.0, 0.0]
                }
            })
        } else {
            [[0.0, 0.0]; 3]
        };
        triangles.push(SnapshotTriangle {
            vertices: world_points,
            normals,
            material,
            uvs,
            has_uvs,
        });
    }
}

/// Inverse-transpose of the upper 3x3, so normals stay perpendicular under
/// non-uniform scale. A singular matrix (zero scale) falls back to the
/// plain 3x3; zero-length results fall back to the face normal at the
/// call site.
fn normal_matrix(world: Mat4) -> Mat3 {
    let mat3 = Mat3::from_mat4(world);
    match mat3.inverse() {
        mat3_inv if mat3_inv.is_finite() => mat3_inv.transpose(),
        _ => mat3,
    }
}

fn geometric_normal(vertices: [[f32; 3]; 3]) -> [f32; 3] {
    let a = Vec3::from_array(vertices[0]);
    let b = Vec3::from_array(vertices[1]);
    let c = Vec3::from_array(vertices[2]);
    let normal = (b - a).cross(c - a);
    if normal.length_squared() > 1e-20 && normal.is_finite() {
        normal.normalize().to_array()
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Möller–Trumbore intersection, double-sided. Returns `(t, u, v)` with
/// `t` in metres along the (not necessarily normalised) direction and
/// `u`/`v` the barycentric weights of vertices 1 and 2. Degenerate
/// triangles (zero area, collinear, repeated vertices) never hit.
pub(crate) fn intersect_triangle(
    triangle: &SnapshotTriangle,
    origin: [f32; 3],
    direction: [f32; 3],
    t_min: f32,
    t_max: f32,
) -> Option<(f32, f32, f32)> {
    let v0 = Vec3::from_array(triangle.vertices[0]);
    let v1 = Vec3::from_array(triangle.vertices[1]);
    let v2 = Vec3::from_array(triangle.vertices[2]);
    let dir = Vec3::from_array(direction);
    let edge1 = v1 - v0;
    let edge2 = v2 - v0;
    let pvec = dir.cross(edge2);
    let det = edge1.dot(pvec);
    if det.abs() < 1e-9 || !det.is_finite() {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = Vec3::from_array(origin) - v0;
    let u = tvec.dot(pvec) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let qvec = tvec.cross(edge1);
    let v = dir.dot(qvec) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = edge2.dot(qvec) * inv_det;
    if t < t_min || t > t_max || !t.is_finite() {
        return None;
    }
    Some((t, u, v))
}

/// The closest hit a ray found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// Index into the snapshot's triangle slice.
    pub triangle: usize,
    pub t: f32,
    /// Barycentric weights of vertices 1 and 2.
    pub u: f32,
    pub v: f32,
}

/// Build/traversal statistics for a [`Bvh`], so a render can report what
/// it actually accelerated over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BvhStats {
    /// Triangles present in the snapshot.
    pub triangles: usize,
    /// Triangles excluded from the tree (non-finite vertices).
    pub excluded: usize,
    pub nodes: usize,
    pub leaves: usize,
    pub max_depth: usize,
}

#[derive(Clone, Copy, Debug)]
struct BvhBounds {
    min: [f32; 3],
    max: [f32; 3],
}

impl BvhBounds {
    fn empty() -> Self {
        Self {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        }
    }

    fn extend(&mut self, point: [f32; 3]) {
        for axis in 0..3 {
            self.min[axis] = self.min[axis].min(point[axis]);
            self.max[axis] = self.max[axis].max(point[axis]);
        }
    }

    fn extend_bounds(&mut self, other: &Self) {
        for axis in 0..3 {
            self.min[axis] = self.min[axis].min(other.min[axis]);
            self.max[axis] = self.max[axis].max(other.max[axis]);
        }
    }

    fn centroid(&self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    fn longest_axis(&self) -> usize {
        let extent = [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ];
        if extent[1] >= extent[0] && extent[1] >= extent[2] {
            1
        } else if extent[2] >= extent[0] {
            2
        } else {
            0
        }
    }

    /// Slab interval of the ray through this box, computed per axis so an
    /// exactly axis-aligned ray cannot produce NaNs.
    fn interval(&self, origin: [f32; 3], direction: [f32; 3]) -> Option<(f32, f32)> {
        let mut lo = f32::NEG_INFINITY;
        let mut hi = f32::INFINITY;
        for axis in 0..3 {
            let d = direction[axis];
            if d.abs() < 1e-12 {
                if origin[axis] < self.min[axis] || origin[axis] > self.max[axis] {
                    return None;
                }
                continue;
            }
            let inv = 1.0 / d;
            let mut t0 = (self.min[axis] - origin[axis]) * inv;
            let mut t1 = (self.max[axis] - origin[axis]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            lo = lo.max(t0);
            hi = hi.min(t1);
            if lo > hi {
                return None;
            }
        }
        Some((lo, hi))
    }
}

#[derive(Clone, Debug)]
struct BvhNode {
    bounds: BvhBounds,
    left: Option<u32>,
    right: Option<u32>,
    /// Leaf range into `order` (empty for internal nodes).
    start: u32,
    count: u32,
}

const BVH_LEAF_SIZE: usize = 4;

/// A bounding-volume hierarchy over snapshot triangles: median-split by
/// centroid along the longest axis (deterministic tie-breaks), iterative
/// traversal. The tree stores a permutation of triangle indices; the
/// triangles themselves stay in the snapshot.
#[derive(Clone, Debug)]
pub struct Bvh {
    nodes: Vec<BvhNode>,
    order: Vec<u32>,
    stats: BvhStats,
}

impl Default for Bvh {
    fn default() -> Self {
        Self::build(&[])
    }
}

impl Bvh {
    pub fn build(triangles: &[SnapshotTriangle]) -> Self {
        let mut order: Vec<u32> = Vec::with_capacity(triangles.len());
        let mut excluded = 0_usize;
        // Per-triangle bounds and centroids, computed once and indexed by
        // the original triangle index (excluded triangles keep inert
        // entries and are never referenced by the tree).
        let mut prepared = PreparedTriangles::default();
        for (index, triangle) in triangles.iter().enumerate() {
            if triangle.vertices.iter().flatten().all(|v| v.is_finite()) {
                order.push(index as u32);
                let triangle_bounds = triangle_bounds(triangle);
                prepared.centroids.push(triangle_bounds.centroid());
                prepared.bounds.push(triangle_bounds);
            } else {
                excluded += 1;
                prepared.centroids.push([0.0; 3]);
                prepared.bounds.push(BvhBounds::empty());
            }
        }
        let mut nodes: Vec<BvhNode> = Vec::new();
        let mut stats = BvhStats {
            triangles: triangles.len(),
            excluded,
            ..BvhStats::default()
        };
        if !order.is_empty() {
            let total = order.len();
            build_range(&prepared, &mut order, 0, total, &mut nodes, &mut stats, 0);
        }
        Self {
            nodes,
            order,
            stats,
        }
    }

    pub fn stats(&self) -> BvhStats {
        self.stats
    }

    /// Closest hit with `t` in `[t_min, t_max]`. Ties (shared edges) go to
    /// the lower triangle index, so the result does not depend on the
    /// traversal order.
    pub fn intersect(
        &self,
        triangles: &[SnapshotTriangle],
        origin: [f32; 3],
        direction: [f32; 3],
        t_min: f32,
        t_max: f32,
    ) -> Option<RayHit> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<RayHit> = None;
        let mut stack: Vec<u32> = vec![0];
        while let Some(node_index) = stack.pop() {
            let node = &self.nodes[node_index as usize];
            let limit = best.map_or(t_max, |hit| hit.t);
            let Some((lo, hi)) = node.bounds.interval(origin, direction) else {
                continue;
            };
            if hi < t_min || lo > limit {
                continue;
            }
            if let (Some(left), Some(right)) = (node.left, node.right) {
                // Right pushed first so the left child pops first; the
                // tie-break above makes the answer order-independent.
                stack.push(right);
                stack.push(left);
                continue;
            }
            // Leaf (or a degenerate node with one child, which cannot
            // happen from `build_range` but is handled by the range).
            let start = node.start as usize;
            let end = start + node.count as usize;
            for &triangle_index in &self.order[start..end] {
                let triangle = &triangles[triangle_index as usize];
                let Some((t, u, v)) = intersect_triangle(triangle, origin, direction, t_min, t_max)
                else {
                    continue;
                };
                let better = match &best {
                    None => true,
                    Some(hit) => {
                        t < hit.t - 1e-6
                            || ((t - hit.t).abs() <= 1e-6
                                && (triangle_index as usize) < hit.triangle)
                    }
                };
                if better {
                    best = Some(RayHit {
                        triangle: triangle_index as usize,
                        t,
                        u,
                        v,
                    });
                }
            }
        }
        best
    }

    /// Whether any shadow-casting triangle blocks the segment
    /// `[t_min, t_max]` (used by sun shadow rays).
    pub fn occluded(
        &self,
        triangles: &[SnapshotTriangle],
        origin: [f32; 3],
        direction: [f32; 3],
        t_min: f32,
        t_max: f32,
    ) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let mut stack: Vec<u32> = vec![0];
        while let Some(node_index) = stack.pop() {
            let node = &self.nodes[node_index as usize];
            let Some((lo, hi)) = node.bounds.interval(origin, direction) else {
                continue;
            };
            if hi < t_min || lo > t_max {
                continue;
            }
            if let (Some(left), Some(right)) = (node.left, node.right) {
                stack.push(right);
                stack.push(left);
                continue;
            }
            let start = node.start as usize;
            let end = start + node.count as usize;
            for &triangle_index in &self.order[start..end] {
                let triangle = &triangles[triangle_index as usize];
                if !triangle.material.cast_shadow {
                    continue;
                }
                if intersect_triangle(triangle, origin, direction, t_min, t_max).is_some() {
                    return true;
                }
            }
        }
        false
    }
}

fn triangle_bounds(triangle: &SnapshotTriangle) -> BvhBounds {
    let mut bounds = BvhBounds::empty();
    for vertex in triangle.vertices {
        bounds.extend(vertex);
    }
    bounds
}

/// Bounds and centroids for every snapshot triangle, indexed by the
/// original triangle index.
#[derive(Default)]
struct PreparedTriangles {
    bounds: Vec<BvhBounds>,
    centroids: Vec<[f32; 3]>,
}

fn build_range(
    prepared: &PreparedTriangles,
    order: &mut [u32],
    start: usize,
    end: usize,
    nodes: &mut Vec<BvhNode>,
    stats: &mut BvhStats,
    depth: usize,
) -> u32 {
    let node_index = nodes.len() as u32;
    nodes.push(BvhNode {
        bounds: BvhBounds::empty(),
        left: None,
        right: None,
        start: start as u32,
        count: (end - start) as u32,
    });
    stats.nodes += 1;
    stats.max_depth = stats.max_depth.max(depth);

    let mut bounds = BvhBounds::empty();
    let mut centroid_bounds = BvhBounds::empty();
    for &triangle_index in &order[start..end] {
        bounds.extend_bounds(&prepared.bounds[triangle_index as usize]);
        centroid_bounds.extend(prepared.centroids[triangle_index as usize]);
    }
    nodes[node_index as usize].bounds = bounds;

    let count = end - start;
    if count <= BVH_LEAF_SIZE {
        stats.leaves += 1;
        return node_index;
    }
    let axis = centroid_bounds.longest_axis();
    // Median split: sort the range by centroid on the longest axis, ties
    // by triangle index. Fully deterministic for a given input slice.
    order[start..end].sort_by(|&a, &b| {
        prepared.centroids[a as usize][axis]
            .total_cmp(&prepared.centroids[b as usize][axis])
            .then_with(|| a.cmp(&b))
    });
    let mid = start + count / 2;
    // Internal node: children replace the leaf range.
    nodes[node_index as usize].count = 0;
    let left = build_range(prepared, order, start, mid, nodes, stats, depth + 1);
    let right = build_range(prepared, order, mid, end, nodes, stats, depth + 1);
    nodes[node_index as usize].left = Some(left);
    nodes[node_index as usize].right = Some(right);
    node_index
}

/// The snapshot form of
/// the realtime point-light attenuation (`point_light_attenuation` in
/// `scene.wgsl` / `scene_adapter.rs`). A smooth window reaches exactly
/// zero at `range`; inside, the falloff is `1 / (1 + d^2)`.
pub(crate) fn snapshot_point_light_attenuation(distance: f32, range: f32) -> f32 {
    if !distance.is_finite() || distance < 0.0 || !range.is_finite() || range <= 0.0 {
        return 0.0;
    }
    if distance >= range {
        return 0.0;
    }
    let x = (distance / range).clamp(0.0, 1.0);
    let window = 1.0 - x * x * x * x;
    window * window / (1.0 + distance * distance)
}

/// The spot cone factor for a fragment whose direction from the light
/// makes cosine `cos_theta` with the spot direction
/// (`dot(-L, spot direction)` in `scene.wgsl`): 1 inside the inner cone,
/// 0 outside the outer cone, and a smoothstep penumbra between. This is
/// the CPU mirror of `spot_cone_factor` in `scene.wgsl` /
/// `spot_cone_factor` in `vela-renderer`'s `scene_adapter.rs`; keep the
/// three in step. Equal cosines are a hard edge (`cos_theta >= inner`),
/// because WGSL `smoothstep` is undefined for equal or reversed edges;
/// a reversed pair is swapped first, as the validated authoring pair
/// already guarantees. A non-finite `cos_theta` contributes nothing.
pub(crate) fn snapshot_spot_cone_factor(cos_theta: f32, inner_cos: f32, outer_cos: f32) -> f32 {
    if !cos_theta.is_finite() {
        return 0.0;
    }
    let clean = |value: f32, fallback: f32| {
        if value.is_finite() {
            value.clamp(-1.0, 1.0)
        } else {
            fallback
        }
    };
    let mut inner = clean(inner_cos, crate::components::SPOT_INNER_COS_DEFAULT);
    let mut outer = clean(outer_cos, crate::components::SPOT_OUTER_COS_DEFAULT);
    if inner < outer {
        std::mem::swap(&mut inner, &mut outer);
    }
    if inner <= outer {
        return if cos_theta >= inner { 1.0 } else { 0.0 };
    }
    let t = ((cos_theta - outer) / (inner - outer)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The point and spot lights nearest to `camera_position` under the
/// combined [`MAX_SNAPSHOT_DYNAMIC_LIGHTS`] budget, nearest first within
/// each kind. Distance is compared squared; ties keep snapshot order
/// within a kind, and a point beats a spot at the same distance (snapshot
/// lights carry no entity id, so the combined entity-id tie-break the
/// realtime selector uses cannot be reproduced exactly here — the rule
/// stays deterministic for a given snapshot). Mirrors
/// `select_dynamic_lights` in `vela-renderer`.
pub(crate) fn select_snapshot_dynamic_lights(
    points: &[SnapshotPointLight],
    spots: &[SnapshotSpotLight],
    camera_position: [f32; 3],
) -> (Vec<SnapshotPointLight>, Vec<SnapshotSpotLight>) {
    let camera = Vec3::from_array(camera_position);
    // (distance squared, kind rank: point 0 before spot 1, index within kind)
    let mut entries: Vec<(f32, u8, usize)> = Vec::with_capacity(points.len() + spots.len());
    for (index, light) in points.iter().enumerate() {
        let distance = Vec3::from_array(light.position).distance_squared(camera);
        entries.push((distance, 0, index));
    }
    for (index, light) in spots.iter().enumerate() {
        let distance = Vec3::from_array(light.position).distance_squared(camera);
        entries.push((distance, 1, index));
    }
    entries.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    entries.truncate(MAX_SNAPSHOT_DYNAMIC_LIGHTS);
    // Entries were nearest-first combined; each split keeps that order.
    let mut selected_points = Vec::new();
    let mut selected_spots = Vec::new();
    for &(_, kind, index) in &entries {
        if kind == 0 {
            selected_points.push(points[index]);
        } else {
            selected_spots.push(spots[index]);
        }
    }
    // Per-kind capacity guards, mirroring the renderer's packing guards:
    // the combined budget already bounds each kind, so these never cut.
    selected_points.truncate(MAX_SNAPSHOT_POINT_LIGHTS);
    selected_spots.truncate(MAX_SNAPSHOT_SPOT_LIGHTS);
    (selected_points, selected_spots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{
        CameraComponent, LightComponent, MaterialComponent, MeshComponent, PrimitiveKind, Transform,
    };

    fn triangle(vertices: [[f32; 3]; 3]) -> SnapshotTriangle {
        SnapshotTriangle {
            vertices,
            normals: [[0.0, 0.0, 1.0]; 3],
            material: SnapshotMaterial::default(),
            uvs: [[0.0, 0.0]; 3],
            has_uvs: false,
        }
    }

    /// SplitMix64 stream, the same integer hash family the renderer
    /// seeds per pixel with.
    struct Rng(u64);

    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut value = self.0;
            value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            value ^ (value >> 31)
        }

        fn next_f32(&mut self) -> f32 {
            ((self.next_u64() >> 11) as f32) * (1.0 / (1_u64 << 53) as f32)
        }
    }

    fn brute_force(
        triangles: &[SnapshotTriangle],
        origin: [f32; 3],
        direction: [f32; 3],
    ) -> Option<RayHit> {
        let mut best: Option<RayHit> = None;
        for (index, tri) in triangles.iter().enumerate() {
            let Some((t, u, v)) = intersect_triangle(tri, origin, direction, 0.0, f32::MAX) else {
                continue;
            };
            let better = match &best {
                None => true,
                Some(hit) => {
                    t < hit.t - 1e-6 || ((t - hit.t).abs() <= 1e-6 && index < hit.triangle)
                }
            };
            if better {
                best = Some(RayHit {
                    triangle: index,
                    t,
                    u,
                    v,
                });
            }
        }
        best
    }

    #[test]
    fn bvh_matches_brute_force_on_seeded_random_scenes() {
        for seed in [1_u64, 42, 1337] {
            let mut rng = Rng(seed ^ 0xB17);
            let triangles: Vec<SnapshotTriangle> = (0..160)
                .map(|_| {
                    let centre = [
                        (rng.next_f32() - 0.5) * 30.0,
                        (rng.next_f32() - 0.5) * 30.0,
                        (rng.next_f32() - 0.5) * 30.0,
                    ];
                    let vertices = [0, 1, 2].map(|_| {
                        [
                            centre[0] + (rng.next_f32() - 0.5) * 4.0,
                            centre[1] + (rng.next_f32() - 0.5) * 4.0,
                            centre[2] + (rng.next_f32() - 0.5) * 4.0,
                        ]
                    });
                    triangle(vertices)
                })
                .collect();
            let bvh = Bvh::build(&triangles);
            assert_eq!(bvh.stats().triangles, 160);
            assert_eq!(bvh.stats().excluded, 0);
            assert!(bvh.stats().nodes >= 2);
            assert!(bvh.stats().leaves >= 2);

            for ray in 0..400 {
                let origin = [
                    (rng.next_f32() - 0.5) * 40.0,
                    (rng.next_f32() - 0.5) * 40.0,
                    (rng.next_f32() - 0.5) * 40.0,
                ];
                let mut direction = [
                    rng.next_f32() - 0.5,
                    rng.next_f32() - 0.5,
                    rng.next_f32() - 0.5,
                ];
                let length = (direction[0] * direction[0]
                    + direction[1] * direction[1]
                    + direction[2] * direction[2])
                    .sqrt();
                if length < 1e-3 {
                    continue;
                }
                for c in &mut direction {
                    *c /= length;
                }
                let from_bvh = bvh.intersect(&triangles, origin, direction, 0.0, f32::MAX);
                let from_brute = brute_force(&triangles, origin, direction);
                match (from_bvh, from_brute) {
                    (None, None) => {}
                    (Some(a), Some(b)) => {
                        assert_eq!(
                            a.triangle, b.triangle,
                            "seed {seed} ray {ray}: bvh hit {} brute {}",
                            a.triangle, b.triangle
                        );
                        assert!((a.t - b.t).abs() < 1e-4, "seed {seed} ray {ray} t");
                        assert!((a.u - b.u).abs() < 1e-4 && (a.v - b.v).abs() < 1e-4);
                    }
                    other => panic!(
                        "seed {seed} ray {ray}: bvh/brute disagree: {other:?} origin {origin:?} dir {direction:?}"
                    ),
                }
            }
        }
    }

    #[test]
    fn bvh_empty_scene_hits_nothing() {
        let bvh = Bvh::build(&[]);
        assert_eq!(bvh.stats().triangles, 0);
        assert_eq!(bvh.stats().nodes, 0);
        assert!(
            bvh.intersect(&[], [0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 0.0, f32::MAX)
                .is_none()
        );
        assert!(!bvh.occluded(&[], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.0, f32::MAX));
    }

    #[test]
    fn degenerate_triangles_never_hit() {
        let triangles = vec![
            // Collinear vertices: zero area.
            triangle([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]),
            // A single repeated point.
            triangle([[1.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0, 0.0]]),
            // Two coincident vertices.
            triangle([[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 2.0, 0.0]]),
            // One healthy triangle the rays below do hit.
            triangle([[-1.0, -1.0, -5.0], [2.0, -1.0, -5.0], [0.0, 2.0, -5.0]]),
        ];
        let bvh = Bvh::build(&triangles);
        // Straight at the healthy triangle's interior.
        let hit = bvh
            .intersect(&triangles, [0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 0.0, f32::MAX)
            .expect("healthy triangle");
        assert_eq!(hit.triangle, 3);
        assert!((hit.t - 5.0).abs() < 1e-5);
        // Along the degenerate line's plane: no hit from the first three.
        assert!(
            bvh.intersect(&triangles, [0.5, 5.0, 0.0], [0.0, -1.0, 0.0], 0.0, f32::MAX)
                .is_none(),
            "degenerate triangles must not produce hits"
        );
        // Back-to-front: the healthy triangle is double-sided.
        let back = bvh
            .intersect(
                &triangles,
                [0.0, 0.0, -10.0],
                [0.0, 0.0, 1.0],
                0.0,
                f32::MAX,
            )
            .expect("double-sided hit");
        assert_eq!(back.triangle, 3);
    }

    #[test]
    fn non_finite_triangles_are_excluded_from_the_tree() {
        let triangles = vec![
            triangle([[f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
            triangle([[-1.0, -1.0, -5.0], [2.0, -1.0, -5.0], [0.0, 2.0, -5.0]]),
        ];
        let bvh = Bvh::build(&triangles);
        assert_eq!(bvh.stats().excluded, 1);
        let hit = bvh
            .intersect(&triangles, [0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 0.0, f32::MAX)
            .unwrap();
        assert_eq!(hit.triangle, 1, "original indices are preserved");
    }

    #[test]
    fn occluded_respects_cast_shadow_flags() {
        let mut blocker = triangle([[-1.0, -1.0, -5.0], [2.0, -1.0, -5.0], [0.0, 2.0, -5.0]]);
        let triangles = vec![blocker];
        let bvh = Bvh::build(&triangles);
        assert!(bvh.occluded(&triangles, [0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 0.0, f32::MAX));
        blocker.material.cast_shadow = false;
        let triangles = vec![blocker];
        let bvh = Bvh::build(&triangles);
        assert!(!bvh.occluded(&triangles, [0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 0.0, f32::MAX));
        // Range limits matter: stopping before the blocker is not occluded.
        let mut blocker = triangle([[-1.0, -1.0, -5.0], [2.0, -1.0, -5.0], [0.0, 2.0, -5.0]]);
        blocker.material.cast_shadow = true;
        let triangles = vec![blocker];
        let bvh = Bvh::build(&triangles);
        assert!(!bvh.occluded(&triangles, [0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 0.0, 4.0));
    }

    /// A single facing quad in local space, the test provider's stand-in
    /// for a primitive (the real provider is the CLI's, over
    /// `vela-renderer`'s builders).
    fn quad_mesh() -> SnapshotMeshData {
        SnapshotMeshData {
            positions: vec![
                [-1.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
                [1.0, 1.0, 0.0],
                [-1.0, 1.0, 0.0],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: Vec::new(),
            indices: vec![0, 1, 2, 0, 2, 3],
            material_override: None,
            textures: SnapshotTextureSet::default(),
            joints: Vec::new(),
            weights: Vec::new(),
            morph_targets: Vec::new(),
            morph_weights: Vec::new(),
        }
    }

    fn uv_quad_mesh() -> SnapshotMeshData {
        SnapshotMeshData {
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            ..quad_mesh()
        }
    }

    fn solid_image(value: u8, srgb: bool) -> SnapshotImage {
        SnapshotImage {
            width: 2,
            height: 2,
            rgba: [value, value, value, 255].repeat(4),
            srgb,
        }
    }

    /// Provider that records texture requests and answers with a solid
    /// image, standing in for the CLI's PNG-decoding provider.
    struct RecordingProvider {
        data: SnapshotMeshData,
        requested: Vec<(String, bool)>,
    }

    impl SnapshotMeshProvider for RecordingProvider {
        fn mesh(&mut self, _: &MeshComponent) -> Option<SnapshotMeshData> {
            Some(self.data.clone())
        }

        fn texture(&mut self, path: &str, srgb: bool) -> Option<SnapshotImage> {
            self.requested.push((path.to_owned(), srgb));
            Some(solid_image(200, srgb))
        }
    }

    #[test]
    fn snapshot_flattens_spline_ribbons() {
        // A spline entity is drawn as a ribbon by the realtime hosts; the
        // snapshot has to carry it too, or offline renders and the path
        // tracer silently lose every trail.
        let mut scene = Scene::default();
        let trail = scene.create_entity("Trail");
        scene
            .add_component(
                trail,
                Component::Spline(crate::SplineComponent {
                    spline: crate::Spline {
                        points: vec![Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)],
                        ..crate::Spline::default()
                    },
                    width: 2.0,
                    ..crate::SplineComponent::default()
                }),
            )
            .unwrap();
        scene
            .add_component(
                trail,
                Component::Material(MaterialComponent {
                    base_color_texture: Some("assets/trail.png".to_owned()),
                    ..MaterialComponent::default()
                }),
            )
            .unwrap();
        let mut provider = RecordingProvider {
            data: SnapshotMeshData::default(),
            requested: Vec::new(),
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert!(snapshot.stats.triangles > 0, "the ribbon did not flatten");
        assert!(
            provider
                .requested
                .iter()
                .any(|(path, _)| path == "assets/trail.png"),
            "{:?}",
            provider.requested
        );
    }

    #[test]
    fn snapshot_flattens_transforms_lights_and_environment() {
        let mut scene = Scene {
            environment: Some(WorldEnvironment::legacy([0.1, 0.2, 0.3, 1.0])),
            ..Scene::default()
        };

        // A parent at x=10 carrying a scaled mesh child.
        let parent = scene.create_entity("Rig");
        scene
            .add_component(
                parent,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(10.0, 0.0, 0.0),
                    ..Transform::default()
                }),
            )
            .unwrap();
        let mesh_entity = scene.create_entity_with_parent("Quad", parent).unwrap();
        scene
            .add_component(
                mesh_entity,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(0.0, 2.0, -6.0),
                    scale: glam::Vec3::new(2.0, 3.0, 1.0),
                    ..Transform::default()
                }),
            )
            .unwrap();
        scene
            .add_component(
                mesh_entity,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Cube,
                    ..MeshComponent::default()
                }),
            )
            .unwrap();
        scene
            .add_component(
                mesh_entity,
                Component::Material(MaterialComponent {
                    base_color: [0.8, 0.2, 0.1, 1.0],
                    emissive: [0.0, 0.0, 0.25],
                    emissive_factor: [0.1, 0.0, 0.0],
                    ..MaterialComponent::default()
                }),
            )
            .unwrap();

        // Invisible mesh and invisible entity are skipped and counted.
        let hidden_mesh = scene.create_entity("HiddenMesh");
        scene
            .add_component(
                hidden_mesh,
                Component::Mesh(MeshComponent {
                    visible: false,
                    ..MeshComponent::default()
                }),
            )
            .unwrap();
        let hidden_entity = scene.create_entity("HiddenEntity");
        scene
            .add_component(hidden_entity, Component::Mesh(MeshComponent::default()))
            .unwrap();
        scene.entity_mut(hidden_entity).unwrap().visible = false;

        // Directional (first wins), a point, and a spot that is collected.
        let sun = scene.create_entity("Sun");
        scene
            .add_component(sun, Component::Light(LightComponent::default()))
            .unwrap();
        let lantern = scene.create_entity("Lantern");
        scene
            .add_component(
                lantern,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(1.0, 2.0, 3.0),
                    ..Transform::default()
                }),
            )
            .unwrap();
        scene
            .add_component(
                lantern,
                Component::Light(LightComponent {
                    light_type: LightType::Point,
                    color: [1.0, 0.6, 0.2],
                    intensity: 9.0,
                    range: 7.0,
                    cast_shadow: false,
                    ..LightComponent::default()
                }),
            )
            .unwrap();
        let spot = scene.create_entity("Spot");
        scene
            .add_component(
                spot,
                Component::Light(LightComponent {
                    light_type: LightType::Spot,
                    ..LightComponent::default()
                }),
            )
            .unwrap();

        let mut calls = 0_usize;
        let mut provider = |_: &MeshComponent| {
            calls += 1;
            Some(quad_mesh())
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, Some(1.7));

        // Only the visible quad was meshed: 2 triangles at parent*local.
        assert_eq!(calls, 1);
        assert_eq!(snapshot.triangles.len(), 2);
        let xs: Vec<f32> = snapshot.triangles[0]
            .vertices
            .iter()
            .map(|v| v[0])
            .collect();
        assert!(
            xs.iter().all(|x| (8.0..=12.0).contains(x)),
            "parent+scale: {xs:?}"
        );
        let ys: Vec<f32> = snapshot.triangles[1]
            .vertices
            .iter()
            .map(|v| v[1])
            .collect();
        assert!(
            ys.iter().all(|y| (-1.0..=5.0).contains(y)),
            "y scale: {ys:?}"
        );
        let material = snapshot.triangles[0].material;
        assert_eq!(material.base_color, [0.8, 0.2, 0.1]);
        // Emissive = factor (white map) + base * emissive colour.
        assert!((material.emissive[0] - 0.1).abs() < 1e-6);
        assert!((material.emissive[2] - 0.025).abs() < 1e-6);
        assert_eq!(snapshot.stats.skipped_invisible_meshes, 1);
        assert_eq!(snapshot.stats.skipped_invisible_entities, 1);
        // The spot is valid, so it is collected (and counted), not skipped.
        assert_eq!(snapshot.stats.skipped_spot_lights, 0);
        assert_eq!(snapshot.stats.collected_spot_lights, 1);

        let sun = snapshot.directional.expect("directional light");
        // Identity rotation: light travels along -Z, so toward-sun is +Z.
        assert_eq!(sun.direction, [0.0, 0.0, 1.0]);
        assert_eq!(snapshot.point_lights.len(), 1);
        assert_eq!(snapshot.point_lights[0].position, [1.0, 2.0, 3.0]);
        assert_eq!(snapshot.point_lights[0].range, 7.0);
        assert_eq!(snapshot.spot_lights.len(), 1);
        // No transform component: identity rotation aims the cone along -Z
        // at the origin, with the default 25/40-degree cosines.
        assert_eq!(snapshot.spot_lights[0].position, [0.0, 0.0, 0.0]);
        assert_eq!(snapshot.spot_lights[0].direction, [0.0, 0.0, -1.0]);
        assert_eq!(
            snapshot.spot_lights[0].spot_inner_cos,
            crate::components::SPOT_INNER_COS_DEFAULT
        );
        assert_eq!(
            snapshot.spot_lights[0].spot_outer_cos,
            crate::components::SPOT_OUTER_COS_DEFAULT
        );

        // Legacy environment: solid sky everywhere, Linear tonemap, and
        // the host exposure override wins over the environment's own.
        assert_eq!(snapshot.environment.sky_top, [0.1, 0.2, 0.3]);
        assert_eq!(snapshot.environment.sky_bottom, [0.1, 0.2, 0.3]);
        assert_eq!(snapshot.environment.tone_mapping, ToneMappingMode::Linear);
        assert_eq!(snapshot.environment.exposure, 1.7);
    }

    #[test]
    fn unusable_spot_lights_are_counted_as_skipped_and_bad_cosines_validated() {
        let mut scene = Scene::default();
        let dead = scene.create_entity("DeadSpot");
        scene
            .add_component(
                dead,
                Component::Light(LightComponent {
                    light_type: LightType::Spot,
                    intensity: 0.0,
                    ..LightComponent::default()
                }),
            )
            .unwrap();
        let nan_cone = scene.create_entity("NanConeSpot");
        scene
            .add_component(
                nan_cone,
                Component::Light(LightComponent {
                    light_type: LightType::Spot,
                    spot_inner_cos: f32::NAN,
                    spot_outer_cos: 0.5,
                    ..LightComponent::default()
                }),
            )
            .unwrap();

        let mut provider = |_: &MeshComponent| None;
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        // The dead spot is skipped and counted; the NaN cone is validated
        // to the inner default and still collected (never a skip reason).
        assert_eq!(snapshot.stats.skipped_spot_lights, 1);
        assert_eq!(snapshot.stats.collected_spot_lights, 1);
        assert_eq!(snapshot.spot_lights.len(), 1);
        assert_eq!(
            snapshot.spot_lights[0].spot_inner_cos,
            crate::components::SPOT_INNER_COS_DEFAULT
        );
        assert_eq!(snapshot.spot_lights[0].spot_outer_cos, 0.5);
    }

    #[test]
    fn spot_cone_factor_is_one_at_centre_half_in_the_band_and_zero_outside() {
        let inner = crate::components::SPOT_INNER_COS_DEFAULT;
        let outer = crate::components::SPOT_OUTER_COS_DEFAULT;
        // On the cone axis the factor is full; at the outer edge and beyond
        // (including behind the light) it is gone.
        assert_eq!(snapshot_spot_cone_factor(1.0, inner, outer), 1.0);
        assert_eq!(snapshot_spot_cone_factor(inner, inner, outer), 1.0);
        assert_eq!(snapshot_spot_cone_factor(outer, inner, outer), 0.0);
        assert_eq!(snapshot_spot_cone_factor(0.0, inner, outer), 0.0);
        assert_eq!(snapshot_spot_cone_factor(-1.0, inner, outer), 0.0);
        // Midway through the penumbra band the smoothstep is exactly half.
        let midway = (inner + outer) * 0.5;
        assert!((snapshot_spot_cone_factor(midway, inner, outer) - 0.5).abs() < 1e-6);
        // Equal cosines are the documented hard edge, and reversed pairs
        // swap instead of inverting the penumbra.
        assert_eq!(snapshot_spot_cone_factor(0.8, 0.8, 0.8), 1.0);
        assert_eq!(snapshot_spot_cone_factor(0.79, 0.8, 0.8), 0.0);
        assert_eq!(snapshot_spot_cone_factor(1.0, outer, inner), 1.0);
        assert_eq!(snapshot_spot_cone_factor(f32::NAN, inner, outer), 0.0);
    }

    #[test]
    fn dynamic_selection_shares_one_budget_across_points_and_spots() {
        let point = |x: f32| SnapshotPointLight {
            position: [x, 0.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            range: 30.0,
            cast_shadow: false,
        };
        let spot = |x: f32| SnapshotSpotLight {
            position: [x, 0.0, 0.0],
            direction: [0.0, 0.0, -1.0],
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            range: 30.0,
            spot_inner_cos: crate::components::SPOT_INNER_COS_DEFAULT,
            spot_outer_cos: crate::components::SPOT_OUTER_COS_DEFAULT,
            cast_shadow: false,
        };
        // Eight of each at distances 1..=8 (points nearer on odd calls):
        // the combined twelve nearest survive, whatever their kind.
        let points: Vec<_> = (1..=8).map(|d| point(d as f32)).collect();
        let spots: Vec<_> = (1..=8).map(|d| spot(d as f32)).collect();
        let (sel_points, sel_spots) =
            select_snapshot_dynamic_lights(&points, &spots, [0.0, 0.0, 0.0]);
        assert_eq!(
            sel_points.len() + sel_spots.len(),
            MAX_SNAPSHOT_DYNAMIC_LIGHTS
        );
        // Distances 1..=6 of both kinds (12 lights); distance 7+ is dropped.
        assert_eq!(sel_points.len(), 6);
        assert_eq!(sel_spots.len(), 6);
        assert!(sel_points.iter().all(|l| l.position[0] <= 6.0));
        assert!(sel_spots.iter().all(|l| l.position[0] <= 6.0));
    }

    #[test]
    fn snapshot_counts_a_missing_mesh_and_textured_materials() {
        let mut scene = Scene::default();
        let entity = scene.create_entity("Textured");
        scene
            .add_component(entity, Component::Mesh(MeshComponent::default()))
            .unwrap();
        scene
            .add_component(
                entity,
                Component::Material(MaterialComponent {
                    base_color_texture: Some("assets/stone.png".to_owned()),
                    ..MaterialComponent::default()
                }),
            )
            .unwrap();
        let missing = scene.create_entity("Missing");
        scene
            .add_component(missing, Component::Mesh(MeshComponent::default()))
            .unwrap();

        let mut first = true;
        let mut provider = |_: &MeshComponent| {
            if first {
                first = false;
                Some(quad_mesh())
            } else {
                None
            }
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert_eq!(snapshot.triangles.len(), 2);
        // The quad carries no UVs and the closure supplies no textures:
        // the textured material is ignored, not sampled.
        assert_eq!(snapshot.stats.textured_materials_ignored, 1);
        assert_eq!(snapshot.stats.textured_materials_sampled, 0);
        assert_eq!(snapshot.stats.triangles_without_uvs, 2);
        assert_eq!(snapshot.stats.skipped_no_mesh, 1);
    }

    #[test]
    fn snapshot_carries_uvs_and_resolves_authored_textures() {
        let mut scene = Scene::default();
        let entity = scene.create_entity("Textured");
        scene
            .add_component(
                entity,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(0.0, 0.0, -6.0),
                    ..Transform::default()
                }),
            )
            .unwrap();
        scene
            .add_component(entity, Component::Mesh(MeshComponent::default()))
            .unwrap();
        scene
            .add_component(
                entity,
                Component::Material(MaterialComponent {
                    base_color_texture: Some("assets/stone.png".to_owned()),
                    normal_texture: Some("assets/stone_normal.png".to_owned()),
                    ..MaterialComponent::default()
                }),
            )
            .unwrap();

        let mut provider = RecordingProvider {
            data: uv_quad_mesh(),
            requested: Vec::new(),
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert_eq!(snapshot.triangles.len(), 2);
        assert!(snapshot.triangles.iter().all(|t| t.has_uvs));
        assert_eq!(
            snapshot.triangles[0].uvs,
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]
        );
        assert_eq!(
            snapshot.triangles[1].uvs,
            [[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
        );
        // Both authored paths decoded once, albedo as sRGB, normal linear.
        assert_eq!(
            provider.requested,
            vec![
                ("assets/stone.png".to_owned(), true),
                ("assets/stone_normal.png".to_owned(), false),
            ]
        );
        // Identical bytes but different colour-space roles land on
        // distinct pool entries.
        assert_eq!(snapshot.textures.len(), 2);
        let refs = snapshot.triangles[0].material.textures;
        assert_eq!(refs.base_color, Some(0));
        assert_eq!(refs.normal, Some(1));
        assert!(snapshot.textures[0].srgb);
        assert!(!snapshot.textures[1].srgb);
        assert_eq!(snapshot.stats.textured_materials_sampled, 1);
        assert_eq!(snapshot.stats.textured_materials_ignored, 0);
        assert_eq!(snapshot.stats.triangles_without_uvs, 0);
    }

    #[test]
    fn snapshot_without_uvs_treats_textures_as_absent() {
        let mut scene = Scene::default();
        let entity = scene.create_entity("TexturedNoUv");
        scene
            .add_component(entity, Component::Mesh(MeshComponent::default()))
            .unwrap();
        scene
            .add_component(
                entity,
                Component::Material(MaterialComponent {
                    base_color_texture: Some("assets/stone.png".to_owned()),
                    ..MaterialComponent::default()
                }),
            )
            .unwrap();

        // quad_mesh() has no UV array: nothing may be decoded or sampled.
        let mut provider = RecordingProvider {
            data: quad_mesh(),
            requested: Vec::new(),
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert!(snapshot.triangles.iter().all(|t| !t.has_uvs));
        assert_eq!(snapshot.triangles[0].uvs, [[0.0, 0.0]; 3]);
        assert_eq!(snapshot.textures.len(), 0);
        assert_eq!(
            snapshot.triangles[0].material.textures,
            SnapshotTextureRefs::default()
        );
        assert!(provider.requested.is_empty(), "no decode without UVs");
        assert_eq!(snapshot.stats.textured_materials_sampled, 0);
        assert_eq!(snapshot.stats.textured_materials_ignored, 1);
        assert_eq!(snapshot.stats.triangles_without_uvs, 2);
    }

    #[test]
    fn mesh_carried_textures_win_over_authored_paths_per_slot() {
        let mut scene = Scene::default();
        let entity = scene.create_entity("Gltf");
        scene
            .add_component(entity, Component::Mesh(MeshComponent::default()))
            .unwrap();
        scene
            .add_component(
                entity,
                Component::Material(MaterialComponent {
                    base_color_texture: Some("assets/authored.png".to_owned()),
                    normal_texture: Some("assets/authored_normal.png".to_owned()),
                    ..MaterialComponent::default()
                }),
            )
            .unwrap();

        let mut data = uv_quad_mesh();
        data.textures.base_color = Some(solid_image(90, true));
        let mut provider = RecordingProvider {
            data,
            requested: Vec::new(),
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        // glTF base wins its slot (authored path never requested); the
        // normal slot has no glTF map, so the authored path is decoded.
        assert_eq!(
            provider.requested,
            vec![("assets/authored_normal.png".to_owned(), false)]
        );
        let refs = snapshot.triangles[0].material.textures;
        assert_eq!(refs.base_color, Some(0));
        assert_eq!(snapshot.textures[0].rgba[0], 90);
        assert_eq!(refs.normal, Some(1));
        assert_eq!(snapshot.stats.textured_materials_sampled, 1);
    }

    #[test]
    fn srgb_texels_decode_to_linear_on_sample() {
        let mid = solid_image(128, true);
        let sampled = mid.sample([0.25, 0.25]);
        // ((128/255 + 0.055) / 1.055)^2.4 = 0.2159 (linear), not 0.502.
        assert!((sampled[0] - 0.2159).abs() < 0.001, "{sampled:?}");
        assert!((sampled[1] - 0.2159).abs() < 0.001);
        assert_eq!(solid_image(255, true).sample([0.0, 0.0])[0], 1.0);
        assert_eq!(solid_image(0, true).sample([0.0, 0.0])[0], 0.0);
        // Linear-role images pass bytes through unchanged.
        let linear = solid_image(128, false);
        assert!((linear.sample([0.25, 0.25])[0] - 128.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn bilinear_sampling_interpolates_and_wraps_repeat() {
        // 2x1 linear ramp: black texel then white texel.
        let ramp = SnapshotImage {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 0, 255, 255, 255, 255, 255],
            srgb: false,
        };
        // Texel centres are u=0.25 and u=0.75; u=0.5 is the midpoint.
        let midpoint = ramp.sample([0.5, 0.5]);
        assert!((midpoint[0] - 0.5).abs() < 1e-6, "{midpoint:?}");
        assert!((ramp.sample([0.25, 0.5])[0]).abs() < 1e-6);
        assert!((ramp.sample([0.75, 0.5])[0] - 1.0).abs() < 1e-6);
        // Repeat wrap: whole periods and negative coordinates alias.
        assert!((ramp.sample([1.5, 0.5])[0] - 0.5).abs() < 1e-6);
        assert!((ramp.sample([-0.5, 0.5])[0] - 0.5).abs() < 1e-6);
        assert!((ramp.sample([2.75, 0.5])[0] - 1.0).abs() < 1e-6);
        // The wrap seam blends the last texel back into the first:
        // u=0.0 sits halfway between texel 1 (centre .75) and texel 0
        // (centre .25 of the *next* period), i.e. 0.5 again.
        assert!((ramp.sample([0.0, 0.5])[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_constant_texture_samples_constant_everywhere() {
        let image = SnapshotImage {
            width: 4,
            height: 4,
            rgba: [200, 100, 50, 255].repeat(16),
            srgb: false,
        };
        let first = image.sample([0.13, 0.87]);
        for uv in [[0.0, 0.0], [0.5, 0.5], [3.7, -2.2], [0.99, 0.01]] {
            assert_eq!(image.sample(uv), first, "uv {uv:?}");
        }
        assert!((first[0] - 200.0 / 255.0).abs() < 1e-6);
        assert!((first[1] - 100.0 / 255.0).abs() < 1e-6);
        assert!((first[2] - 50.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn scene_camera_component_is_not_mistaken_for_a_mesh() {
        // A camera-only scene flattens to an empty snapshot (sky-only
        // renders are legal), and the provider is never called.
        let mut scene = Scene::default();
        let camera = scene.create_entity("Camera");
        scene
            .add_component(camera, Component::Camera(CameraComponent::default()))
            .unwrap();
        let mut provider = |_: &MeshComponent| -> Option<SnapshotMeshData> {
            panic!("provider must not be called without meshes")
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert!(snapshot.triangles.is_empty());
        assert_eq!(snapshot.stats.triangles, 0);
    }

    /// Provider that supplies one world-space terrain chunk and no meshes.
    struct TerrainProvider {
        camera: [f32; 3],
    }

    impl SnapshotMeshProvider for TerrainProvider {
        fn mesh(&mut self, _: &MeshComponent) -> Option<SnapshotMeshData> {
            None
        }

        fn terrain_chunks(
            &mut self,
            _: &crate::TerrainComponent,
            camera: [f32; 3],
            view_distance: f32,
        ) -> Vec<SnapshotTerrainChunk> {
            assert_eq!(camera, self.camera);
            assert!(view_distance > 0.0);
            vec![SnapshotTerrainChunk {
                mesh: SnapshotMeshData {
                    positions: vec![[0.0, 2.0, 0.0], [4.0, 2.0, 0.0], [0.0, 2.0, 4.0]],
                    normals: vec![[0.0, 1.0, 0.0]; 3],
                    uvs: vec![[0.0, 0.0], [0.5, 0.0], [0.0, 0.5]],
                    indices: vec![0, 1, 2],
                    ..SnapshotMeshData::default()
                },
                bands: [-5.0, 50.0],
            }]
        }
    }

    #[test]
    fn a_morphed_mesh_is_flattened_with_its_blend_shape() {
        let mut scene = Scene::default();
        let id = scene.create_entity("Face");
        scene
            .add_component(
                id,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Cube,
                    ..MeshComponent::default()
                }),
            )
            .unwrap();
        let data = SnapshotMeshData {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            morph_targets: vec![crate::SnapshotMorphTarget {
                positions: vec![[0.0, 2.0, 0.0]; 3],
                normals: Vec::new(),
            }],
            ..SnapshotMeshData::default()
        };
        let mut provider = RecordingProvider {
            data: data.clone(),
            requested: Vec::new(),
        };
        // No component: the asset's own default weight applies (none here).
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert_eq!(snapshot.triangles[0].vertices[0], [0.0, 0.0, 0.0]);

        // The entity's weights drive the blend shape.
        scene
            .add_component(
                id,
                Component::MorphWeights(crate::MorphWeightsComponent { weights: vec![0.5] }),
            )
            .unwrap();
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert_eq!(snapshot.triangles[0].vertices[0], [0.0, 1.0, 0.0]);

        // The asset defaults apply when the component is absent but the
        // mesh has default weights.
        scene
            .remove_component(id, ComponentKind::MorphWeights)
            .unwrap();
        let mut provider = RecordingProvider {
            data: SnapshotMeshData {
                morph_weights: vec![0.25],
                ..data
            },
            requested: Vec::new(),
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert_eq!(snapshot.triangles[0].vertices[0], [0.0, 0.5, 0.0]);
    }

    #[test]
    fn a_skinned_mesh_is_flattened_in_its_posed_shape() {
        let mut scene = Scene::default();
        let id = scene.create_entity("Skinned");
        scene
            .add_component(
                id,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Cube,
                    ..MeshComponent::default()
                }),
            )
            .unwrap();
        // One joint that sits 5 m along x: its palette matrix translates.
        scene
            .add_component(
                id,
                Component::SkeletalAnimation(crate::SkeletalAnimationComponent {
                    skeleton: crate::Skeleton {
                        joints: vec![crate::Joint {
                            name: "root".to_owned(),
                            parent: None,
                            rest_local: Transform {
                                translation: glam::Vec3::new(5.0, 0.0, 0.0),
                                ..Transform::default()
                            },
                            inverse_bind: Mat4::IDENTITY,
                        }],
                    },
                    ..crate::SkeletalAnimationComponent::default()
                }),
            )
            .unwrap();
        let mut provider = RecordingProvider {
            data: SnapshotMeshData {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                uvs: Vec::new(),
                indices: vec![0, 1, 2],
                material_override: None,
                textures: SnapshotTextureSet::default(),
                joints: vec![[0, 0, 0, 0]; 3],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
                morph_targets: Vec::new(),
                morph_weights: Vec::new(),
            },
            requested: Vec::new(),
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert_eq!(snapshot.stats.triangles, 1);
        let triangle = &snapshot.triangles[0];
        assert_eq!(triangle.vertices[0], [5.0, 0.0, 0.0]);
        assert_eq!(triangle.vertices[1], [6.0, 0.0, 0.0]);
        assert_eq!(triangle.normals[0], [0.0, 0.0, 1.0]);
    }

    #[test]
    fn region_terrain_expands_into_provider_chunks_with_its_bands() {
        let mut scene = Scene::default();
        let camera = scene.create_entity("Camera");
        scene
            .add_component(
                camera,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(1.0, 2.0, 3.0),
                    ..Transform::default()
                }),
            )
            .unwrap();
        scene
            .add_component(
                camera,
                Component::Camera(CameraComponent {
                    far: 900.0,
                    ..CameraComponent::default()
                }),
            )
            .unwrap();
        let terrain = scene.create_entity("Terrain");
        scene
            .add_component(
                terrain,
                Component::Terrain(crate::TerrainComponent::default()),
            )
            .unwrap();

        let mut provider = TerrainProvider {
            camera: [1.0, 2.0, 3.0],
        };
        let snapshot = snapshot_from_scene(&scene, &mut provider, None);
        assert_eq!(snapshot.stats.triangles, 1);
        let triangle = &snapshot.triangles[0];
        assert_eq!(triangle.material.terrain_origin_y, -5.0);
        assert_eq!(triangle.material.terrain_height_range, 50.0);
        assert!(triangle.material.terrain_paint);
        // The chunk geometry is world-space: no entity transform applied.
        assert_eq!(triangle.vertices[0], [0.0, 2.0, 0.0]);
        assert_eq!(triangle.vertices[1], [4.0, 2.0, 0.0]);
    }
}
