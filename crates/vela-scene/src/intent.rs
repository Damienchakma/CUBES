//! Intent Layer v1: three semantic scene operations shared by every caller.
//!
//! `create_world`, `place_village` and `set_mood` are the operations behind
//! the MCP tools `vela_create_world` / `vela_place_village` / `vela_set_mood`
//! and the `cubes create-world` / `place-village` / `set-mood` subcommands.
//! They live here, once, so both front ends mean exactly the same thing by
//! the same parameter names; the front ends only validate transport-level
//! input, load/save the scene file, and present the returned summary.
//!
//! Everything is built from the existing scene APIs: terrain comes from the
//! deterministic [`crate::generate_heightfield`] recipe (the same peak
//! promise `vela_generate_terrain` makes), mood/preset comes from
//! [`crate::artistic_presets`], and village houses are ordinary
//! mesh/material/transform entities grouped with the scene's parent links —
//! no new renderer or content system. A village is one root entity named
//! `"Village"`; each house is a `"Village House NN"` child of it and each
//! house part (body, roof slabs, ridge, door, windows) is a child of the
//! house, so the grouping is semantic in the hierarchy, not just a name
//! prefix (names carry the same prefix for list views that flatten the
//! tree).
//!
//! Dry-run semantics: with `dry_run` set the operation is applied to a
//! clone of the scene and the clone is discarded, so the caller's scene is
//! untouched and the returned summary still reports exactly what a real run
//! would change. Real runs mutate the passed scene in place; the caller
//! (`vela-mcp` / `vela-cli`) then saves through the normal
//! [`Scene::save`] path and marks [`IntentSummary::saved`].

use glam::{Quat, Vec3};
use serde::Serialize;
use serde_json::{Value, json};
use vela_core::EntityId;

use crate::scene::SceneError;
use crate::{
    Component, ComponentKind, MaterialComponent, MeshComponent, PrimitiveKind, Scene,
    TerrainParams, Transform, WorldEnvironment, artistic_preset, artistic_presets,
    effective_heightfield, generate_heightfield, sample_heightfield,
};

/// Name of the terrain entity `create_world` creates or updates.
pub const WORLD_TERRAIN_NAME: &str = "World Terrain";
/// Name of the root entity `place_village` groups houses under.
pub const VILLAGE_NAME: &str = "Village";

/// Bounds shared with the existing `vela_generate_terrain` tool.
const TERRAIN_SIZE_MIN_M: f32 = 10.0;
const TERRAIN_SIZE_MAX_M: f32 = 5_000.0;
const TERRAIN_HEIGHT_MAX_M: f32 = 1_000.0;
const TERRAIN_RESOLUTION_MIN: u32 = 2;
const TERRAIN_RESOLUTION_MAX: u32 = 256;
/// Village bounds: at most this many houses, at least this far apart.
const MAX_HOUSES: u32 = 64;
const VILLAGE_RADIUS_MIN_M: f32 = 5.0;
const VILLAGE_RADIUS_MAX_M: f32 = 1_000.0;
/// Target neighbour spacing in metres; the radius check in
/// `plan_village` rejects densities that would overlap houses.
const HOUSE_SPACING_M: f32 = 7.0;
const CENTER_LIMIT_M: f32 = 100_000.0;

#[derive(Debug, thiserror::Error)]
pub enum IntentError {
    /// Caller-supplied parameters are invalid; nothing was mutated.
    #[error("{0}")]
    Invalid(String),
    /// The scene itself rejected the operation.
    #[error(transparent)]
    Scene(#[from] SceneError),
}

fn invalid(message: impl Into<String>) -> IntentError {
    IntentError::Invalid(message.into())
}

/// What a finished intent operation changed, in transport-neutral form.
///
/// `op` is `"create_world"`, `"place_village"` or `"set_mood"`; `details`
/// carries the operation-specific structured fields under the same
/// camelCase names the MCP/CLI parameters use.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntentSummary {
    pub op: String,
    pub dry_run: bool,
    /// Set by the caller after the scene file has actually been written.
    pub saved: bool,
    /// Whether the passed scene was mutated (`false` on a dry run).
    pub applied: bool,
    pub entities_before: usize,
    pub entities_after: usize,
    pub entities_created: usize,
    pub entities_modified: usize,
    pub entities_removed: usize,
    /// Human-readable one-line descriptions of the changes, suitable for
    /// both the MCP result text and CLI output.
    pub changes: Vec<String>,
    pub details: Value,
}

/// Parameters for [`create_world`].
///
/// `preset`, when present, must name an existing artistic preset
/// ([`artistic_presets`], exact name ignoring case/whitespace) and applies
/// its environment; when absent the environment is left alone.
#[derive(Clone, Debug, PartialEq)]
pub struct CreateWorldParams {
    pub seed: u64,
    pub preset: Option<String>,
    pub terrain_size_m: f32,
    pub terrain_resolution: u32,
    pub terrain_island: bool,
    pub mountain_height_m: f32,
}

impl Default for CreateWorldParams {
    fn default() -> Self {
        Self {
            seed: 1337,
            preset: None,
            terrain_size_m: 200.0,
            terrain_resolution: 48,
            terrain_island: true,
            mountain_height_m: 30.0,
        }
    }
}

/// Parameters for [`place_village`].
///
/// `terrain_entity_id` selects the terrain to sit houses on (their base
/// height is sampled from its effective heightfield, sculpt deltas
/// included). When omitted the `"World Terrain"` entity wins if present,
/// otherwise the first terrain entity, otherwise flat ground at y = 0.
/// `center_x`/`center_z` default to the terrain centre (or the origin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceVillageParams {
    pub seed: u64,
    pub house_count: u32,
    /// Maximum distance from the village centre to a house, in metres.
    pub radius_m: f32,
    pub terrain_entity_id: Option<EntityId>,
    pub center_x: Option<f32>,
    pub center_z: Option<f32>,
}

impl Default for PlaceVillageParams {
    fn default() -> Self {
        Self {
            seed: 1337,
            house_count: 8,
            radius_m: 40.0,
            terrain_entity_id: None,
            center_x: None,
            center_z: None,
        }
    }
}

/// Parameters for [`set_mood`]: a preset or mood-alias name, see
/// [`resolve_mood`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetMoodParams {
    pub mood: String,
}

#[derive(Default)]
struct EntityStats {
    created: Vec<EntityId>,
    modified: Vec<EntityId>,
    removed: usize,
}

fn build_summary(
    op: &str,
    dry_run: bool,
    entities_before: usize,
    entities_after: usize,
    stats: EntityStats,
    changes: Vec<String>,
    details: Value,
) -> IntentSummary {
    IntentSummary {
        op: op.to_owned(),
        dry_run,
        saved: false,
        applied: !dry_run,
        entities_before,
        entities_after,
        entities_created: stats.created.len(),
        entities_modified: stats.modified.len(),
        entities_removed: stats.removed,
        changes,
        details,
    }
}

/// The canonical name of an artistic preset, ignoring case and surrounding
/// whitespace, or `None` when no preset has that name.
pub fn canonical_preset_name(name: &str) -> Option<&'static str> {
    let wanted = name.trim();
    artistic_presets()
        .into_iter()
        .find(|(preset_name, _)| preset_name.eq_ignore_ascii_case(wanted))
        .map(|(preset_name, _)| preset_name)
}

/// Resolves a mood or preset name to a canonical preset and its
/// environment.
///
/// Exact preset names match ignoring case, surrounding whitespace and
/// `-`/`_` separators, so `"Retro Dark Fantasy"`, `"retro-dark-fantasy"`
/// and `"retro_dark_fantasy"` are the same mood. Short aliases map onto
/// the closest preset: `dark fantasy`/`retro` → Retro Dark Fantasy,
/// `emerald` → Emerald Horizons, `misty` → Misty Mountains,
/// `ocean`/`oceanic` → Oceanic World, `classic`/`cgi` → Classic CGI,
/// `dream` → Dreamscape, `alien` → Alien Planet.
pub fn resolve_mood(name: &str) -> Option<(&'static str, WorldEnvironment)> {
    let normalized = normalize_mood_name(name);
    if normalized.is_empty() {
        return None;
    }
    for (preset_name, environment) in artistic_presets() {
        if normalize_mood_name(preset_name) == normalized {
            return Some((preset_name, environment));
        }
    }
    let canonical = match normalized.as_str() {
        "dark fantasy" | "retro dark" | "retro" | "dark" => "Retro Dark Fantasy",
        "emerald" => "Emerald Horizons",
        "misty" => "Misty Mountains",
        "ocean" | "oceanic" => "Oceanic World",
        "classic" | "cgi" => "Classic CGI",
        "dream" => "Dreamscape",
        "alien" => "Alien Planet",
        _ => return None,
    };
    let environment = artistic_preset(canonical)?;
    Some((canonical, environment))
}

fn normalize_mood_name(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .replace(['-', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn known_preset_list() -> String {
    artistic_presets()
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ")
}

fn sky_mode_name(environment: &WorldEnvironment) -> &'static str {
    match environment.sky.mode {
        crate::SkyMode::Solid => "solid",
        crate::SkyMode::Gradient => "gradient",
        crate::SkyMode::Procedural => "procedural",
        crate::SkyMode::Atmosphere => "atmosphere",
        crate::SkyMode::Hdri => "hdri",
    }
}

/// Seed of the canonical unit terrain (2 m sheet, 0.42 m peak) the renderer
/// builds from `TerrainParams`, and its highest generated point. Reading
/// the real peak is what lets `create_world` promise a mountain height and
/// keep the promise through the entity scale — the same derivation
/// `vela_generate_terrain` uses.
fn terrain_peak_unit(seed: u64, resolution: u32, island: bool) -> f32 {
    let params = TerrainParams {
        seed,
        resolution,
        size_m: 2.0,
        mountain_height_m: 0.42,
        island,
    };
    generate_heightfield(&params)
        .iter()
        .copied()
        .fold(0.0_f32, f32::max)
}

fn validate_create_world(
    params: &CreateWorldParams,
) -> Result<Option<(&'static str, WorldEnvironment)>, IntentError> {
    if !params.terrain_size_m.is_finite()
        || !(TERRAIN_SIZE_MIN_M..=TERRAIN_SIZE_MAX_M).contains(&params.terrain_size_m)
    {
        return Err(invalid(format!(
            "terrainSizeMeters must be within {TERRAIN_SIZE_MIN_M}..={TERRAIN_SIZE_MAX_M}"
        )));
    }
    if !params.mountain_height_m.is_finite()
        || !(0.0..=TERRAIN_HEIGHT_MAX_M).contains(&params.mountain_height_m)
    {
        return Err(invalid(format!(
            "mountainHeightMeters must be within 0..={TERRAIN_HEIGHT_MAX_M}"
        )));
    }
    if !(TERRAIN_RESOLUTION_MIN..=TERRAIN_RESOLUTION_MAX).contains(&params.terrain_resolution) {
        return Err(invalid(format!(
            "terrainResolution must be within {TERRAIN_RESOLUTION_MIN}..={TERRAIN_RESOLUTION_MAX}"
        )));
    }
    match &params.preset {
        Some(preset) if preset.trim().is_empty() => Err(invalid("preset cannot be empty")),
        Some(preset) => {
            let canonical = canonical_preset_name(preset).ok_or_else(|| {
                invalid(format!(
                    "unknown artistic preset '{preset}'; expected one of: {}",
                    known_preset_list()
                ))
            })?;
            let environment = artistic_preset(canonical)
                .ok_or_else(|| invalid(format!("unknown artistic preset '{preset}'")))?;
            Ok(Some((canonical, environment)))
        }
        None => Ok(None),
    }
}

fn is_terrain_entity(scene: &Scene, id: EntityId) -> bool {
    matches!(
        scene.entity(id).ok().and_then(|entity| entity.components.get(&ComponentKind::Mesh)),
        Some(Component::Mesh(mesh)) if mesh.primitive == PrimitiveKind::Terrain
    )
}

fn find_world_terrain(scene: &Scene) -> Option<EntityId> {
    scene
        .entities
        .values()
        .find(|entity| entity.name == WORLD_TERRAIN_NAME)
        .map(|entity| entity.id)
        .filter(|id| is_terrain_entity(scene, *id))
}

fn apply_create_world_inner(
    scene: &mut Scene,
    params: &CreateWorldParams,
    preset: Option<(&'static str, WorldEnvironment)>,
) -> Result<(EntityStats, Vec<String>, Value), IntentError> {
    let mut stats = EntityStats::default();
    let mut changes = Vec::new();
    let peak_unit = terrain_peak_unit(
        params.seed,
        params.terrain_resolution,
        params.terrain_island,
    );
    let scale_y = if peak_unit > 1e-6 {
        params.mountain_height_m / peak_unit
    } else {
        1.0
    };
    let peak_m = peak_unit * scale_y;
    let mesh = MeshComponent {
        primitive: PrimitiveKind::Terrain,
        terrain_seed: Some(params.seed),
        terrain_resolution: Some(params.terrain_resolution),
        terrain_island: Some(params.terrain_island),
        ..MeshComponent::default()
    };
    let transform = Transform {
        scale: Vec3::new(
            params.terrain_size_m * 0.5,
            scale_y,
            params.terrain_size_m * 0.5,
        ),
        ..Default::default()
    };
    let material = MaterialComponent {
        base_color: [0.34, 0.54, 0.28, 1.0],
        roughness: 1.0,
        ..MaterialComponent::default()
    };

    let (terrain_id, terrain_created) = match find_world_terrain(scene) {
        Some(id) => {
            // Upsert: re-recipe the existing terrain in place (sculpt
            // deltas belong to the old recipe, so they go with it).
            scene.add_component(id, Component::Mesh(mesh))?;
            scene.add_component(id, Component::Transform(transform))?;
            scene.add_component(id, Component::Material(material))?;
            stats.modified.push(id);
            changes.push(format!(
                "Updated terrain '{WORLD_TERRAIN_NAME}' (entity {}): seed={}, resolution={}, island={}, size={:.1} m, peak={:.1} m",
                id.raw(),
                params.seed,
                params.terrain_resolution,
                params.terrain_island,
                params.terrain_size_m,
                peak_m
            ));
            (id, false)
        }
        None => {
            let id = scene.create_entity(WORLD_TERRAIN_NAME);
            scene.add_component(id, Component::Mesh(mesh))?;
            scene.add_component(id, Component::Transform(transform))?;
            scene.add_component(id, Component::Material(material))?;
            stats.created.push(id);
            changes.push(format!(
                "Created terrain '{WORLD_TERRAIN_NAME}' (entity {}): seed={}, resolution={}, island={}, size={:.1} m, peak={:.1} m",
                id.raw(),
                params.seed,
                params.terrain_resolution,
                params.terrain_island,
                params.terrain_size_m,
                peak_m
            ));
            (id, true)
        }
    };

    let (preset_name, environment_changed) = match preset {
        Some((canonical, environment)) => {
            let changed = scene.environment.as_ref() != Some(&environment);
            scene.environment = Some(environment);
            if changed {
                changes.push(format!(
                    "Applied artistic preset '{canonical}' to the scene environment (sky {}, fog density {:.4}, exposure {:.2})",
                    sky_mode_name(&environment),
                    environment.fog_density,
                    environment.exposure
                ));
            } else {
                changes.push(format!(
                    "Scene environment already matches preset '{canonical}'; left unchanged"
                ));
            }
            (Some(canonical), changed)
        }
        None => (None, false),
    };

    // Frame the new world: the camera of a starter scene sits at eye height
    // near the origin and ends up buried once a hill exists under it, so the
    // first render of a created world showed nothing but sky.
    if let Some(camera_id) = scene
        .entities
        .values()
        .find(|entity| entity.components.contains_key(&ComponentKind::Camera))
        .map(|entity| entity.id)
    {
        let vantage = Vec3::new(0.0, peak_m + 8.0, params.terrain_size_m * 0.45);
        let target = Vec3::new(0.0, peak_m * 0.3, 0.0);
        let rotation =
            glam::Quat::from_rotation_arc(Vec3::NEG_Z, (target - vantage).normalize_or_zero());
        if let Ok(Component::Transform(transform)) =
            scene.component_mut(camera_id, ComponentKind::Transform)
        {
            transform.translation = vantage;
            transform.rotation = rotation;
            stats.modified.push(camera_id);
            changes.push(format!(
                "Framed the camera above the terrain at ({:.0}, {:.0}, {:.0})",
                vantage.x, vantage.y, vantage.z
            ));
        }
    }

    let details = json!({
        "seed": params.seed,
        "preset": preset_name,
        "terrainEntityId": terrain_id.raw(),
        "terrainCreated": terrain_created,
        "terrainSizeMeters": params.terrain_size_m,
        "terrainResolution": params.terrain_resolution,
        "terrainIsland": params.terrain_island,
        "mountainHeightMeters": params.mountain_height_m,
        "peakMeters": peak_m,
        "environmentChanged": environment_changed,
    });
    Ok((stats, changes, details))
}

/// Creates or updates the world terrain and (optionally) applies an
/// artistic environment preset. See the module docs for dry-run semantics.
pub fn create_world(
    scene: &mut Scene,
    params: &CreateWorldParams,
    dry_run: bool,
) -> Result<IntentSummary, IntentError> {
    let preset = validate_create_world(params)?;
    let entities_before = scene.entities.len();
    let (stats, changes, details, entities_after) = if dry_run {
        let mut probe = scene.clone();
        let (stats, changes, details) = apply_create_world_inner(&mut probe, params, preset)?;
        let after = probe.entities.len();
        (stats, changes, details, after)
    } else {
        let (stats, changes, details) = apply_create_world_inner(scene, params, preset)?;
        let after = scene.entities.len();
        (stats, changes, details, after)
    };
    Ok(build_summary(
        "create_world",
        dry_run,
        entities_before,
        entities_after,
        stats,
        changes,
        details,
    ))
}

/// Applies a mood/preset environment to the scene and nothing else.
pub fn set_mood(
    scene: &mut Scene,
    params: &SetMoodParams,
    dry_run: bool,
) -> Result<IntentSummary, IntentError> {
    if params.mood.trim().is_empty() {
        return Err(invalid("mood cannot be empty"));
    }
    let (canonical, environment) = resolve_mood(&params.mood).ok_or_else(|| {
        invalid(format!(
            "unknown mood or preset '{}'; expected one of: {} (or a short alias such as 'dark-fantasy' or 'retro')",
            params.mood,
            known_preset_list()
        ))
    })?;
    let entities_before = scene.entities.len();
    let run = |scene: &mut Scene| -> (Vec<String>, Value) {
        let mut changes = Vec::new();
        let changed = scene.environment.as_ref() != Some(&environment);
        if changed {
            scene.environment = Some(environment);
            changes.push(format!(
                "Set mood '{}' (preset '{canonical}'): sky {}, fog density {:.4}, fog color [{:.2}, {:.2}, {:.2}], ambient [{:.2}, {:.2}, {:.2}] x{:.2}, exposure {:.2}",
                params.mood.trim(),
                sky_mode_name(&environment),
                environment.fog_density,
                environment.fog_color[0],
                environment.fog_color[1],
                environment.fog_color[2],
                environment.ambient_color[0],
                environment.ambient_color[1],
                environment.ambient_color[2],
                environment.ambient_intensity,
                environment.exposure
            ));
        } else {
            changes.push(format!(
                "Scene environment already matches mood '{}' (preset '{canonical}'); left unchanged",
                params.mood.trim()
            ));
        }
        let details = json!({
            "mood": params.mood.trim(),
            "preset": canonical,
            "environmentChanged": changed,
            "skyMode": sky_mode_name(&environment),
            "fogDensity": environment.fog_density,
            "exposure": environment.exposure,
        });
        (changes, details)
    };
    let (changes, details, entities_after) = if dry_run {
        let mut probe = scene.clone();
        let (changes, details) = run(&mut probe);
        let after = probe.entities.len();
        (changes, details, after)
    } else {
        let (changes, details) = run(scene);
        let after = scene.entities.len();
        (changes, details, after)
    };
    let stats = EntityStats::default();
    Ok(build_summary(
        "set_mood",
        dry_run,
        entities_before,
        entities_after,
        stats,
        changes,
        details,
    ))
}

/// One seeded house placement: centre-relative offsets plus the dims the
/// builder turns into primitive parts.
struct HousePlan {
    offset_x: f32,
    offset_z: f32,
    ground_y: f32,
    yaw: f32,
    width_m: f32,
    height_m: f32,
    depth_m: f32,
    body_color: [f32; 4],
    roof_color: [f32; 4],
}

struct VillagePlan {
    center: [f32; 2],
    requested_radius_m: f32,
    effective_radius_m: f32,
    terrain_entity_id: Option<EntityId>,
    houses: Vec<HousePlan>,
}

/// SplitMix64 unit draws, the same generator family the terrain scatter
/// uses, so village layouts are reproducible cross-platform.
fn splitmix_unit(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    ((value >> 11) as f32) * (1.0 / (1_u64 << 53) as f32)
}

/// The terrain the village sits on, resolved once for planning.
struct TerrainContext {
    center: Vec3,
    scale_x: f32,
    scale_y: f32,
    sample_params: TerrainParams,
    heights: Vec<f32>,
}

impl TerrainContext {
    fn ground_y(&self, world_x: f32, world_z: f32) -> f32 {
        self.center.y
            + sample_heightfield(
                &self.sample_params,
                &self.heights,
                world_x - self.center.x,
                world_z - self.center.z,
            ) * self.scale_y
    }
}

fn terrain_context(scene: &Scene, terrain_id: EntityId) -> Result<TerrainContext, IntentError> {
    let entity = scene.entity(terrain_id).map_err(|_| {
        invalid(format!(
            "terrain entity {} does not exist",
            terrain_id.raw()
        ))
    })?;
    let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
        return Err(invalid(format!(
            "entity {} has no mesh component",
            terrain_id.raw()
        )));
    };
    if mesh.primitive != PrimitiveKind::Terrain {
        return Err(invalid(format!(
            "entity {} is not a terrain",
            terrain_id.raw()
        )));
    }
    let params = mesh.terrain_params();
    let heights = effective_heightfield(&params, &mesh.terrain_deltas);
    let world = scene
        .world_transform(terrain_id)
        .map_err(IntentError::from)?;
    let scale_x = world.x_axis.length().max(0.001);
    let sample_params = TerrainParams {
        size_m: 2.0 * scale_x,
        ..params
    };
    Ok(TerrainContext {
        center: world.w_axis.truncate(),
        scale_x,
        scale_y: world.y_axis.length(),
        sample_params,
        heights,
    })
}

fn resolve_village_terrain(
    scene: &Scene,
    params: &PlaceVillageParams,
) -> Result<Option<EntityId>, IntentError> {
    if let Some(id) = params.terrain_entity_id {
        if id.raw() == 0 {
            return Err(invalid("terrainEntityId must be at least 1"));
        }
        // Validate existence/shape now, before anything is mutated.
        let _ = terrain_context(scene, id)?;
        return Ok(Some(id));
    }
    if let Some(id) = find_world_terrain(scene) {
        return Ok(Some(id));
    }
    Ok(scene
        .entities
        .values()
        .find(|entity| {
            matches!(
                entity.components.get(&ComponentKind::Mesh),
                Some(Component::Mesh(mesh)) if mesh.primitive == PrimitiveKind::Terrain
            )
        })
        .map(|entity| entity.id))
}

fn plan_village(scene: &Scene, params: &PlaceVillageParams) -> Result<VillagePlan, IntentError> {
    if params.house_count == 0 || params.house_count > MAX_HOUSES {
        return Err(invalid(format!(
            "houseCount must be within 1..={MAX_HOUSES}"
        )));
    }
    if !params.radius_m.is_finite()
        || !(VILLAGE_RADIUS_MIN_M..=VILLAGE_RADIUS_MAX_M).contains(&params.radius_m)
    {
        return Err(invalid(format!(
            "radiusMeters must be within {VILLAGE_RADIUS_MIN_M}..={VILLAGE_RADIUS_MAX_M}"
        )));
    }
    for (name, value) in [("centerX", params.center_x), ("centerZ", params.center_z)] {
        if let Some(value) = value
            && (!value.is_finite() || value.abs() > CENTER_LIMIT_M)
        {
            return Err(invalid(format!(
                "{name} must be finite and within ±{CENTER_LIMIT_M}"
            )));
        }
    }

    let terrain_id = resolve_village_terrain(scene, params)?;
    let terrain = terrain_id
        .map(|id| terrain_context(scene, id))
        .transpose()?;

    let center = [
        params
            .center_x
            .unwrap_or_else(|| terrain.as_ref().map(|t| t.center.x).unwrap_or(0.0)),
        params
            .center_z
            .unwrap_or_else(|| terrain.as_ref().map(|t| t.center.z).unwrap_or(0.0)),
    ];
    let effective_radius_m = match &terrain {
        Some(terrain) => {
            // Keep the whole village inside the terrain sheet with a
            // margin, measured from wherever the centre actually is.
            let dx = center[0] - terrain.center.x;
            let dz = center[1] - terrain.center.z;
            let usable = terrain.scale_x * 0.84 - (dx * dx + dz * dz).sqrt();
            if usable <= 0.0 {
                return Err(invalid(format!(
                    "village centre ({:.1}, {:.1}) is outside terrain entity {}",
                    center[0],
                    center[1],
                    terrain_id.expect("terrain").raw()
                )));
            }
            params.radius_m.min(usable)
        }
        None => params.radius_m,
    };

    let min_radius_m = HOUSE_SPACING_M * (params.house_count as f32 / std::f32::consts::PI).sqrt();
    if effective_radius_m < min_radius_m {
        return Err(invalid(format!(
            "radiusMeters {:.1} is too small for {} houses at a {:.0} m spacing; minimum radius is {min_radius_m:.1} m (increase radiusMeters or reduce houseCount)",
            effective_radius_m, params.house_count, HOUSE_SPACING_M
        )));
    }

    const BODY_COLORS: [[f32; 3]; 5] = [
        [0.55, 0.48, 0.38],
        [0.48, 0.38, 0.30],
        [0.62, 0.55, 0.44],
        [0.42, 0.40, 0.36],
        [0.58, 0.44, 0.34],
    ];
    const ROOF_COLORS: [[f32; 3]; 3] = [[0.16, 0.12, 0.10], [0.20, 0.14, 0.12], [0.13, 0.15, 0.14]];

    let mut rng = params.seed ^ 0x5177_1a6e_u64;
    let golden_angle = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
    let mut houses = Vec::with_capacity(params.house_count as usize);
    for index in 0..params.house_count {
        let i = index as f32;
        let angle = i * golden_angle + (splitmix_unit(&mut rng) - 0.5) * 0.7;
        // Sqrt distribution spreads houses evenly over the disc; the
        // jitter keeps the ring from looking machined.
        let radial = ((i + 0.5) / params.house_count as f32).sqrt();
        let radius = effective_radius_m * radial * (0.75 + 0.25 * splitmix_unit(&mut rng));
        let offset_x = angle.cos() * radius;
        let offset_z = angle.sin() * radius;
        let world_x = center[0] + offset_x;
        let world_z = center[1] + offset_z;
        let ground_y = terrain
            .as_ref()
            .map(|terrain| terrain.ground_y(world_x, world_z))
            .unwrap_or(0.0);
        // Door (+Z local) faces the village centre, jittered a little.
        let yaw = -angle - std::f32::consts::FRAC_PI_2 + (splitmix_unit(&mut rng) - 0.5) * 0.5;
        let width_m = 3.5 + splitmix_unit(&mut rng) * 2.5;
        let height_m = 2.6 + splitmix_unit(&mut rng) * 1.2;
        let depth_m = 3.5 + splitmix_unit(&mut rng) * 2.0;
        let body_index = ((splitmix_unit(&mut rng) * BODY_COLORS.len() as f32) as usize)
            .min(BODY_COLORS.len() - 1);
        let body = BODY_COLORS[body_index];
        let roof_index = ((splitmix_unit(&mut rng) * ROOF_COLORS.len() as f32) as usize)
            .min(ROOF_COLORS.len() - 1);
        let roof = ROOF_COLORS[roof_index];
        houses.push(HousePlan {
            offset_x,
            offset_z,
            ground_y,
            yaw,
            width_m,
            height_m,
            depth_m,
            body_color: [body[0], body[1], body[2], 1.0],
            roof_color: [roof[0], roof[1], roof[2], 1.0],
        });
    }

    Ok(VillagePlan {
        center,
        requested_radius_m: params.radius_m,
        effective_radius_m,
        terrain_entity_id: terrain_id,
        houses,
    })
}

#[allow(clippy::too_many_arguments)]
fn add_part(
    scene: &mut Scene,
    stats: &mut EntityStats,
    parent: EntityId,
    name: String,
    primitive: PrimitiveKind,
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    material: MaterialComponent,
) -> Result<EntityId, IntentError> {
    let id = scene.create_entity_with_parent(name, parent)?;
    scene.add_component(
        id,
        Component::Mesh(MeshComponent {
            primitive,
            ..MeshComponent::default()
        }),
    )?;
    scene.add_component(
        id,
        Component::Transform(Transform {
            translation,
            rotation,
            scale,
        }),
    )?;
    scene.add_component(id, Component::Material(material))?;
    stats.created.push(id);
    Ok(id)
}

fn build_house(
    scene: &mut Scene,
    stats: &mut EntityStats,
    village_id: EntityId,
    index: usize,
    plan: &HousePlan,
) -> Result<EntityId, IntentError> {
    let label = format!("Village House {:02}", index + 1);
    let house = scene.create_entity_with_parent(&label, village_id)?;
    stats.created.push(house);
    // Sink the base slightly so a sloped surface never leaves a visible
    // gap under the walls; slope flattening is deliberately out of v1.
    scene.add_component(
        house,
        Component::Transform(Transform {
            translation: Vec3::new(plan.offset_x, plan.ground_y - 0.25, plan.offset_z),
            rotation: Quat::from_rotation_y(plan.yaw),
            scale: Vec3::ONE,
        }),
    )?;

    let (w, h, d) = (plan.width_m, plan.height_m, plan.depth_m);
    let body_material = MaterialComponent {
        base_color: plan.body_color,
        roughness: 0.95,
        ..MaterialComponent::default()
    };
    let roof_material = MaterialComponent {
        base_color: plan.roof_color,
        roughness: 0.95,
        ..MaterialComponent::default()
    };

    add_part(
        scene,
        stats,
        house,
        format!("{label} Body"),
        PrimitiveKind::Cube,
        Vec3::new(0.0, h * 0.5, 0.0),
        Quat::IDENTITY,
        Vec3::new(w, h, d),
        body_material,
    )?;

    // Two sloped slabs make the pitched roof from cubes, the same recipe
    // the showcase village uses; a ridge bar caps the joint.
    let roof_h = h * 0.55;
    let half_run = d * 0.62;
    let slope_len = (half_run * half_run + roof_h * roof_h).sqrt();
    let tilt = roof_h.atan2(half_run);
    for (suffix, sign) in [("Roof Front", 1.0_f32), ("Roof Back", -1.0_f32)] {
        add_part(
            scene,
            stats,
            house,
            format!("{label} {suffix}"),
            PrimitiveKind::Cube,
            Vec3::new(0.0, h + roof_h * 0.5, sign * d * 0.31),
            Quat::from_axis_angle(Vec3::X, sign * tilt),
            Vec3::new(w * 1.25, 0.18, slope_len),
            roof_material.clone(),
        )?;
    }
    add_part(
        scene,
        stats,
        house,
        format!("{label} Roof Ridge"),
        PrimitiveKind::Cube,
        Vec3::new(0.0, h + roof_h, 0.0),
        Quat::IDENTITY,
        Vec3::new(w * 1.25, 0.18, 0.35),
        roof_material.clone(),
    )?;
    add_part(
        scene,
        stats,
        house,
        format!("{label} Door"),
        PrimitiveKind::Cube,
        Vec3::new(0.0, 0.85, d * 0.5 + 0.07),
        Quat::IDENTITY,
        Vec3::new(0.95, 1.7, 0.14),
        MaterialComponent {
            base_color: [0.25, 0.16, 0.10, 1.0],
            roughness: 0.9,
            ..MaterialComponent::default()
        },
    )?;
    for window in 1..=2 {
        let side = if window == 1 { -1.0 } else { 1.0 };
        add_part(
            scene,
            stats,
            house,
            format!("{label} Window {window}"),
            PrimitiveKind::Cube,
            Vec3::new(side * w * 0.28, h * 0.58, d * 0.5 + 0.05),
            Quat::IDENTITY,
            Vec3::new(0.75, 0.75, 0.1),
            MaterialComponent {
                base_color: [1.0, 0.58, 0.18, 1.0],
                emissive: [3.2, 1.8, 0.6],
                roughness: 0.45,
                ..MaterialComponent::default()
            },
        )?;
    }
    Ok(house)
}

fn apply_place_village_inner(
    scene: &mut Scene,
    seed: u64,
    plan: &VillagePlan,
) -> Result<(EntityStats, Vec<String>, Value), IntentError> {
    let mut stats = EntityStats::default();
    let mut changes = Vec::new();

    let village_id = match scene
        .entities
        .values()
        .find(|entity| entity.name == VILLAGE_NAME)
        .map(|entity| entity.id)
    {
        Some(id) => {
            // Re-placing a village replaces its houses (whole subtrees),
            // which keeps a re-run with the same seed idempotent in shape.
            let children: Vec<EntityId> = scene
                .entities
                .values()
                .filter(|entity| entity.parent == Some(id))
                .map(|entity| entity.id)
                .collect();
            let before = scene.entities.len();
            for child in children {
                scene.delete_entity(child)?;
            }
            stats.removed = before - scene.entities.len();
            if stats.removed > 0 {
                changes.push(format!(
                    "Removed {} existing entities under '{VILLAGE_NAME}' (entity {}) before placing the new village",
                    stats.removed,
                    id.raw()
                ));
            }
            stats.modified.push(id);
            id
        }
        None => {
            let id = scene.create_entity(VILLAGE_NAME);
            stats.created.push(id);
            changes.push(format!(
                "Created village group '{VILLAGE_NAME}' (entity {})",
                id.raw()
            ));
            id
        }
    };

    scene.add_component(
        village_id,
        Component::Transform(Transform {
            translation: Vec3::new(plan.center[0], 0.0, plan.center[1]),
            ..Default::default()
        }),
    )?;

    let mut house_ids = Vec::with_capacity(plan.houses.len());
    let mut house_details = Vec::with_capacity(plan.houses.len());
    for (index, house_plan) in plan.houses.iter().enumerate() {
        let house_id = build_house(scene, &mut stats, village_id, index, house_plan)?;
        house_ids.push(house_id.raw());
        house_details.push(json!({
            "entityId": house_id.raw(),
            "name": format!("Village House {:02}", index + 1),
            "x": plan.center[0] + house_plan.offset_x,
            "z": plan.center[1] + house_plan.offset_z,
            "groundY": house_plan.ground_y,
            "yaw": house_plan.yaw,
        }));
    }

    changes.push(format!(
        "Placed {} houses under '{VILLAGE_NAME}' (entity {}) around centre ({:.1}, {:.1}) within {:.1} m",
        plan.houses.len(),
        village_id.raw(),
        plan.center[0],
        plan.center[1],
        plan.effective_radius_m
    ));
    if plan.effective_radius_m < plan.requested_radius_m {
        changes.push(format!(
            "Radius clamped from {:.1} m to {:.1} m to stay on terrain entity {}",
            plan.requested_radius_m,
            plan.effective_radius_m,
            plan.terrain_entity_id
                .expect("clamped radius implies terrain")
                .raw()
        ));
    }

    let details = json!({
        "seed": seed,
        "houseCount": plan.houses.len(),
        "radiusMeters": plan.requested_radius_m,
        "effectiveRadiusMeters": plan.effective_radius_m,
        "centerX": plan.center[0],
        "centerZ": plan.center[1],
        "terrainEntityId": plan.terrain_entity_id.map(|id| id.raw()),
        "villageEntityId": village_id.raw(),
        "houseEntityIds": house_ids,
        "houses": house_details,
    });
    Ok((stats, changes, details))
}

/// Places a deterministic village of primitive houses in the scene. See the
/// module docs for dry-run semantics and [`PlaceVillageParams`] for the
/// placement rules.
pub fn place_village(
    scene: &mut Scene,
    params: &PlaceVillageParams,
    dry_run: bool,
) -> Result<IntentSummary, IntentError> {
    let plan = plan_village(scene, params)?;
    let entities_before = scene.entities.len();
    let (stats, changes, details, entities_after) = if dry_run {
        let mut probe = scene.clone();
        let (stats, changes, details) = apply_place_village_inner(&mut probe, params.seed, &plan)?;
        let after = probe.entities.len();
        (stats, changes, details, after)
    } else {
        let (stats, changes, details) = apply_place_village_inner(scene, params.seed, &plan)?;
        let after = scene.entities.len();
        (stats, changes, details, after)
    };
    Ok(build_summary(
        "place_village",
        dry_run,
        entities_before,
        entities_after,
        stats,
        changes,
        details,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene_bytes(scene: &Scene) -> Vec<u8> {
        serde_json::to_vec(scene).expect("scene serializes")
    }

    fn terrain_mesh(scene: &Scene, id: EntityId) -> crate::MeshComponent {
        match scene
            .entity(id)
            .expect("entity")
            .components
            .get(&ComponentKind::Mesh)
        {
            Some(Component::Mesh(mesh)) => mesh.clone(),
            other => panic!("expected mesh, got {other:?}"),
        }
    }

    #[test]
    fn create_world_creates_terrain_and_applies_preset() {
        let mut scene = Scene::default();
        let params = CreateWorldParams {
            seed: 7,
            preset: Some("retro dark fantasy".to_owned()),
            terrain_size_m: 300.0,
            terrain_resolution: 32,
            terrain_island: false,
            mountain_height_m: 45.0,
        };
        let summary = create_world(&mut scene, &params, false).expect("create world");
        assert_eq!(summary.op, "create_world");
        assert!(!summary.dry_run && summary.applied);
        assert_eq!(summary.entities_created, 1);
        assert_eq!(summary.details["terrainCreated"], true);
        assert_eq!(summary.details["preset"], "Retro Dark Fantasy");

        let terrain_id = EntityId(summary.details["terrainEntityId"].as_u64().unwrap());
        assert_eq!(
            scene.entity(terrain_id).expect("terrain").name,
            WORLD_TERRAIN_NAME
        );
        let mesh = terrain_mesh(&scene, terrain_id);
        assert_eq!(mesh.primitive, PrimitiveKind::Terrain);
        assert_eq!(mesh.terrain_seed, Some(7));
        assert_eq!(mesh.terrain_resolution, Some(32));
        assert_eq!(mesh.terrain_island, Some(false));
        match scene
            .entity(terrain_id)
            .expect("terrain")
            .components
            .get(&ComponentKind::Transform)
        {
            Some(Component::Transform(transform)) => {
                assert_eq!(transform.scale.x, 150.0);
                let peak = terrain_peak_unit(7, 32, false) * transform.scale.y;
                assert!((peak - 45.0).abs() < 0.01, "promised peak, got {peak}");
            }
            other => panic!("expected transform, got {other:?}"),
        }
        assert_eq!(scene.environment, artistic_preset("Retro Dark Fantasy"));
    }

    #[test]
    fn create_world_frames_the_camera_above_the_terrain() {
        let mut scene = Scene::default();
        let camera = scene.create_entity("Main Camera");
        scene
            .add_component(
                camera,
                Component::Camera(crate::components::CameraComponent::default()),
            )
            .unwrap();
        let params = CreateWorldParams::default();
        let summary = create_world(&mut scene, &params, false).unwrap();
        let Component::Transform(transform) =
            scene.component(camera, ComponentKind::Transform).unwrap()
        else {
            panic!("the camera lost its transform");
        };
        // Above the peak, so it can never be inside the hill.
        assert!(
            transform.translation.y > params.mountain_height_m,
            "{:?}",
            transform.translation
        );
        // Looking down at the world, not straight up.
        let forward = transform.rotation * Vec3::NEG_Z;
        assert!(forward.y < 0.0, "{forward:?}");
        assert_eq!(summary.entities_modified, 1);
        // A dry run reports the same without moving anything: the terrain
        // is upserted again and the camera is framed again.
        let before = serde_json::to_value(&scene.entities[&camera].components).unwrap();
        let dry = create_world(&mut scene, &params, true).unwrap();
        assert_eq!(dry.entities_modified, 2);
        assert_eq!(
            serde_json::to_value(&scene.entities[&camera].components).unwrap(),
            before,
            "a dry run does not move the camera"
        );
    }

    #[test]
    fn create_world_updates_the_same_terrain_on_a_second_run() {
        let mut scene = Scene::default();
        create_world(&mut scene, &CreateWorldParams::default(), false).unwrap();
        let count = scene.entities.len();
        let params = CreateWorldParams {
            seed: 99,
            preset: Some("Emerald Horizons".to_owned()),
            ..CreateWorldParams::default()
        };
        let summary = create_world(&mut scene, &params, false).unwrap();
        assert_eq!(
            scene.entities.len(),
            count,
            "second run must upsert, not add"
        );
        assert_eq!(summary.entities_modified, 1);
        assert_eq!(summary.details["terrainCreated"], false);
        let terrain_id = EntityId(summary.details["terrainEntityId"].as_u64().unwrap());
        assert_eq!(terrain_mesh(&scene, terrain_id).terrain_seed, Some(99));
        assert_eq!(scene.environment, artistic_preset("Emerald Horizons"));
    }

    #[test]
    fn create_world_rejects_invalid_params_without_mutating() {
        let mut scene = Scene::default();
        let before = scene_bytes(&scene);
        let cases = [
            CreateWorldParams {
                terrain_size_m: 5.0,
                ..CreateWorldParams::default()
            },
            CreateWorldParams {
                terrain_size_m: f32::NAN,
                ..CreateWorldParams::default()
            },
            CreateWorldParams {
                terrain_resolution: 999,
                ..CreateWorldParams::default()
            },
            CreateWorldParams {
                mountain_height_m: -1.0,
                ..CreateWorldParams::default()
            },
            CreateWorldParams {
                preset: Some("No Such Place".to_owned()),
                ..CreateWorldParams::default()
            },
            CreateWorldParams {
                preset: Some("  ".to_owned()),
                ..CreateWorldParams::default()
            },
        ];
        for params in &cases {
            assert!(
                create_world(&mut scene, params, false).is_err(),
                "{params:?}"
            );
            assert_eq!(
                scene_bytes(&scene),
                before,
                "rejected run mutated the scene"
            );
        }
    }

    #[test]
    fn set_mood_maps_names_and_aliases_to_presets() {
        for (mood, canonical) in [
            ("Retro Dark Fantasy", "Retro Dark Fantasy"),
            ("retro-dark-fantasy", "Retro Dark Fantasy"),
            ("retro_dark_fantasy", "Retro Dark Fantasy"),
            ("dark-fantasy", "Retro Dark Fantasy"),
            ("retro", "Retro Dark Fantasy"),
            ("  Misty Mountains ", "Misty Mountains"),
            ("oceanic", "Oceanic World"),
            ("cgi", "Classic CGI"),
        ] {
            let mut scene = Scene::default();
            let summary = set_mood(
                &mut scene,
                &SetMoodParams {
                    mood: mood.to_owned(),
                },
                false,
            )
            .expect(mood);
            assert_eq!(summary.details["preset"], canonical, "mood {mood}");
            assert_eq!(scene.environment, artistic_preset(canonical));
            assert_eq!(summary.entities_created, 0);
            assert_eq!(summary.entities_before, summary.entities_after);
        }
    }

    #[test]
    fn set_mood_rejects_unknown_names_without_mutating() {
        let mut scene = Scene {
            environment: artistic_preset("Emerald Horizons"),
            ..Scene::default()
        };
        let before = scene_bytes(&scene);
        for mood in ["", "  ", "underwater disco"] {
            assert!(
                set_mood(
                    &mut scene,
                    &SetMoodParams {
                        mood: mood.to_owned()
                    },
                    false
                )
                .is_err(),
                "accepted mood {mood:?}"
            );
            assert_eq!(scene_bytes(&scene), before);
        }
    }

    fn village_root(scene: &Scene) -> EntityId {
        scene
            .entities
            .values()
            .find(|entity| entity.name == VILLAGE_NAME)
            .expect("village root")
            .id
    }

    #[test]
    fn place_village_groups_houses_and_parts_under_the_village() {
        let mut scene = Scene::default();
        let params = PlaceVillageParams {
            seed: 5,
            house_count: 3,
            radius_m: 40.0,
            ..PlaceVillageParams::default()
        };
        let summary = place_village(&mut scene, &params, false).expect("village");
        assert_eq!(summary.op, "place_village");
        // village root + per house: house + body + 2 roof slabs + ridge + door + 2 windows.
        assert_eq!(scene.entities.len(), 1 + 3 * 8);
        assert_eq!(summary.entities_created, 1 + 3 * 8);

        let root = village_root(&scene);
        assert_eq!(summary.details["villageEntityId"], root.raw());
        assert_eq!(summary.details["terrainEntityId"], Value::Null);
        let houses: Vec<_> = scene
            .entities
            .values()
            .filter(|entity| entity.parent == Some(root))
            .collect();
        assert_eq!(houses.len(), 3);
        for house in &houses {
            assert!(house.name.starts_with("Village House "), "{}", house.name);
            let parts: Vec<_> = scene
                .entities
                .values()
                .filter(|entity| entity.parent == Some(house.id))
                .collect();
            assert_eq!(parts.len(), 7, "parts of {}", house.name);
            for part in &parts {
                assert!(part.name.starts_with(&house.name), "{}", part.name);
                assert!(matches!(
                    part.components.get(&ComponentKind::Mesh),
                    Some(Component::Mesh(mesh)) if mesh.primitive == PrimitiveKind::Cube
                ));
                assert!(part.components.contains_key(&ComponentKind::Material));
            }
        }

        // Same seed, fresh scene: identical layout.
        let mut again = Scene::default();
        place_village(&mut again, &params, false).unwrap();
        let translations = |scene: &Scene| {
            let root = village_root(scene);
            let mut points: Vec<(f32, f32, f32)> = scene
                .entities
                .values()
                .filter(|entity| entity.parent == Some(root))
                .map(
                    |entity| match entity.components.get(&ComponentKind::Transform) {
                        Some(Component::Transform(t)) => {
                            (t.translation.x, t.translation.y, t.translation.z)
                        }
                        other => panic!("house transform {other:?}"),
                    },
                )
                .collect();
            points.sort_by(|a, b| a.2.total_cmp(&b.2));
            points
        };
        assert_eq!(translations(&scene), translations(&again));
    }

    #[test]
    fn place_village_sits_houses_on_the_generated_terrain_surface() {
        let mut scene = Scene::default();
        let world = create_world(
            &mut scene,
            &CreateWorldParams {
                seed: 11,
                terrain_size_m: 200.0,
                terrain_resolution: 32,
                mountain_height_m: 0.0,
                ..CreateWorldParams::default()
            },
            false,
        )
        .unwrap();
        let terrain_id = EntityId(world.details["terrainEntityId"].as_u64().unwrap());
        let params = PlaceVillageParams {
            seed: 3,
            house_count: 4,
            radius_m: 30.0,
            terrain_entity_id: Some(terrain_id),
            ..PlaceVillageParams::default()
        };
        let summary = place_village(&mut scene, &params, false).unwrap();
        assert_eq!(summary.details["terrainEntityId"], terrain_id.raw());
        // Flat terrain (0 m peak) at y=0: every house base sits at the
        // sunk ground height, inside the terrain footprint.
        let root = village_root(&scene);
        for house in scene
            .entities
            .values()
            .filter(|entity| entity.parent == Some(root))
        {
            let world = scene.world_transform(house.id).unwrap();
            let pos = world.w_axis.truncate();
            assert!(pos.x.abs() <= 100.0 && pos.z.abs() <= 100.0, "{pos}");
            assert!(
                (pos.y - (0.0 - 0.25)).abs() < 1e-3,
                "house base should sit on flat terrain, y={}",
                pos.y
            );
        }
    }

    #[test]
    fn place_village_defaults_to_the_world_terrain() {
        let mut scene = Scene::default();
        let world = create_world(&mut scene, &CreateWorldParams::default(), false).unwrap();
        let terrain_id = world.details["terrainEntityId"].as_u64().unwrap();
        let summary = place_village(&mut scene, &PlaceVillageParams::default(), false).unwrap();
        assert_eq!(summary.details["terrainEntityId"], terrain_id);
    }

    #[test]
    fn place_village_rejects_bad_density_and_entities_without_mutating() {
        let mut scene = Scene::default();
        let _world = create_world(&mut scene, &CreateWorldParams::default(), false).unwrap();
        let plain = scene.create_entity("Plain");
        let before = scene_bytes(&scene);
        let cases = [
            PlaceVillageParams {
                house_count: 0,
                ..PlaceVillageParams::default()
            },
            PlaceVillageParams {
                house_count: 65,
                ..PlaceVillageParams::default()
            },
            PlaceVillageParams {
                // 64 houses need a minimum radius of ~32 m at 7 m spacing.
                house_count: 64,
                radius_m: 10.0,
                ..PlaceVillageParams::default()
            },
            PlaceVillageParams {
                radius_m: f32::NAN,
                ..PlaceVillageParams::default()
            },
            PlaceVillageParams {
                terrain_entity_id: Some(EntityId(9999)),
                ..PlaceVillageParams::default()
            },
            PlaceVillageParams {
                terrain_entity_id: Some(plain),
                ..PlaceVillageParams::default()
            },
            PlaceVillageParams {
                center_x: Some(f32::INFINITY),
                ..PlaceVillageParams::default()
            },
        ];
        for params in &cases {
            assert!(
                place_village(&mut scene, params, false).is_err(),
                "{params:?}"
            );
            assert_eq!(
                scene_bytes(&scene),
                before,
                "rejected run mutated: {params:?}"
            );
        }
    }

    #[test]
    fn place_village_rerun_replaces_rather_than_duplicates() {
        let mut scene = Scene::default();
        let params = PlaceVillageParams {
            house_count: 2,
            ..PlaceVillageParams::default()
        };
        place_village(&mut scene, &params, false).unwrap();
        let first_count = scene.entities.len();
        let first_houses: Vec<EntityId> = summary_house_ids(&scene);
        let summary = place_village(&mut scene, &params, false).unwrap();
        assert_eq!(scene.entities.len(), first_count);
        assert!(summary.entities_removed > 0);
        for id in first_houses {
            assert!(
                scene.entity(id).is_err(),
                "old house entity survived a re-place"
            );
        }
    }

    fn summary_house_ids(scene: &Scene) -> Vec<EntityId> {
        let root = village_root(scene);
        scene
            .entities
            .values()
            .filter(|entity| entity.parent == Some(root))
            .map(|entity| entity.id)
            .collect()
    }

    #[test]
    fn dry_runs_mutate_nothing_but_report_the_real_change() {
        let params_world = CreateWorldParams {
            preset: Some("Retro Dark Fantasy".to_owned()),
            ..CreateWorldParams::default()
        };
        let mut scene = Scene::default();
        let before = scene_bytes(&scene);
        let summary = create_world(&mut scene, &params_world, true).unwrap();
        assert!(summary.dry_run && !summary.applied && !summary.saved);
        assert_eq!(summary.entities_before, 0);
        assert_eq!(summary.entities_after, 1);
        assert_eq!(summary.entities_created, 1);
        assert!(!summary.changes.is_empty());
        assert_eq!(scene_bytes(&scene), before);

        let summary = set_mood(
            &mut scene,
            &SetMoodParams {
                mood: "retro".to_owned(),
            },
            true,
        )
        .unwrap();
        assert_eq!(summary.details["preset"], "Retro Dark Fantasy");
        assert_eq!(scene_bytes(&scene), before);

        let village = PlaceVillageParams {
            house_count: 3,
            ..PlaceVillageParams::default()
        };
        let summary = place_village(&mut scene, &village, true).unwrap();
        assert_eq!(summary.entities_after, 1 + 3 * 8);
        assert_eq!(scene_bytes(&scene), before);

        // The same calls for real do apply.
        create_world(&mut scene, &params_world, false).unwrap();
        assert_ne!(scene_bytes(&scene), before);
    }
}
