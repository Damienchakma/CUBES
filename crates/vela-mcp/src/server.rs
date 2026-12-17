use glam::Vec3;
use rmcp::{
    ErrorData, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
        GetPromptRequestParams, GetPromptResponse, GetPromptResult, ListPromptsResult,
        ListResourcesResult, ListToolsResult, PaginatedRequestParams, Prompt, PromptMessage,
        ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
        ResourceContents, Role, ServerCapabilities, ServerConfig, Tool,
    },
    service::{RequestContext, RoleServer},
};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vela_core::{EntityId, Project};
use vela_scene::{
    Component, CreateWorldParams, IntentError, MaterialComponent, MeshComponent,
    PlaceVillageParams, PrimitiveKind, Scene, SetMoodParams, TerrainParams, Transform,
    generate_heightfield,
};

const MAX_ASSET_FILES: usize = 500;
const MAX_ASSET_BYTES: usize = 65_536;

/// External-agent guide text, returned by the `cubes://agent-guide`
/// resource. Single source in `docs/AGENT_GUIDE.md` (also printed by
/// `cubes agent-guide`); never duplicate it in Rust.
const AGENT_GUIDE: &str = include_str!("../../../docs/AGENT_GUIDE.md");

#[derive(Clone, Debug)]
pub struct VelaMcpServer {
    workspace_root: PathBuf,
}

impl VelaMcpServer {
    pub fn new(workspace_root: impl Into<PathBuf>) -> Self {
        Self {
            workspace_root: workspace_root.into(),
        }
    }

    pub fn workspace_root(&self) -> &std::path::Path {
        &self.workspace_root
    }

    fn project_path(&self, arguments: &Map<String, Value>) -> Result<PathBuf, ErrorData> {
        let supplied = string_argument(arguments, "project")?;
        let candidate = PathBuf::from(supplied);
        let canonical = candidate.canonicalize().map_err(|error| {
            ErrorData::invalid_params(format!("invalid project path: {error}"), None)
        })?;
        let workspace = self
            .workspace_root
            .canonicalize()
            .unwrap_or_else(|_| self.workspace_root.clone());
        if !canonical.starts_with(&workspace) {
            return Err(ErrorData::invalid_params(
                "project is outside the MCP workspace root",
                None,
            ));
        }
        Ok(canonical)
    }

    fn project(&self, arguments: &Map<String, Value>) -> Result<Project, ErrorData> {
        let root = self.project_path(arguments)?;
        Project::open(&root).map_err(|error| ErrorData::invalid_params(error.to_string(), None))
    }

    fn load_main_scene(&self, project: &Project) -> Result<Scene, ErrorData> {
        let scene_path = project
            .paths()
            .resolve_existing(&project.manifest().main_scene)
            .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
        Scene::load(scene_path).map_err(|error| ErrorData::internal_error(error.to_string(), None))
    }

    fn save_main_scene(&self, project: &Project, scene: &Scene) -> Result<(), ErrorData> {
        let scene_path = project
            .paths()
            .resolve_for_write(&project.manifest().main_scene)
            .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
        scene
            .save(scene_path)
            .map_err(|error| ErrorData::internal_error(error.to_string(), None))
    }
}

fn intent_error(error: IntentError) -> ErrorData {
    match error {
        IntentError::Invalid(message) => ErrorData::invalid_params(message, None),
        IntentError::Scene(error) => ErrorData::internal_error(error.to_string(), None),
    }
}

impl ServerHandler for VelaMcpServer {
    #[allow(deprecated)]
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .enable_resources()
                .build(),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let project = json!({
            "type": "object",
            "properties": { "project": { "type": "string", "description": "CUBES project directory" } },
            "required": ["project"]
        });
        let tools = vec![
            Tool::new(
                "vela_hardware",
                "Read the host CPU, memory, thermal, and graphics capability report.",
                schema(json!({ "type": "object", "properties": {} })),
            ),
            Tool::new(
                "vela_project_info",
                "Read a sandboxed CUBES project manifest and scene summary.",
                schema(project.clone()),
            ),
            Tool::new(
                "vela_list_entities",
                "List every entity in a sandboxed project's main scene.",
                schema(project.clone()),
            ),
            Tool::new(
                "vela_get_entity",
                "Read one entity record by numeric id.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "entityId": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["project", "entityId"]
                })),
            ),
            Tool::new(
                "vela_list_assets",
                "List files inside a project's assets directory without following symlinks out of it.",
                schema(project.clone()),
            ),
            Tool::new(
                "vela_read_asset",
                "Read a UTF-8 text asset from inside a project's assets directory.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "path": { "type": "string", "description": "Project-relative path under assets" }
                    },
                    "required": ["project", "path"]
                })),
            ),
            Tool::new(
                "vela_create_entity",
                "Create and save a new empty entity in a project's main scene.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "name": { "type": "string", "minLength": 1 }
                    },
                    "required": ["project", "name"]
                })),
            ),
            Tool::new(
                "vela_scatter_trees",
                "Scatter deterministic two-part trees (trunk + canopy) over a terrain entity. Set dryRun to preview without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "terrainEntityId": { "type": "integer", "minimum": 1 },
                        "count": { "type": "integer", "minimum": 1, "maximum": 1000 },
                        "seed": { "type": "integer", "minimum": 0 },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project", "terrainEntityId"]
                })),
            ),
            Tool::new(
                "vela_instantiate_prefab",
                "Instantiate a prefab scene (under assets/) into the main scene with fresh ids. Set dryRun to preview without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "path": { "type": "string", "description": "Project-relative prefab path under assets" },
                        "parentEntityId": { "type": "integer", "minimum": 1 },
                        "offsetX": { "type": "number" },
                        "offsetZ": { "type": "number" },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project", "path"]
                })),
            ),
            Tool::new(
                "vela_erode_terrain",
                "Run thermal erosion passes over a terrain entity, stored as sculpt deltas. Set dryRun to preview the peak change without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "terrainEntityId": { "type": "integer", "minimum": 1 },
                        "passes": { "type": "integer", "minimum": 1, "maximum": 64 },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project", "terrainEntityId"]
                })),
            ),
            Tool::new(
                "vela_apply_preset",
                "Apply a named artistic environment preset (sky, fog, ambient, exposure) to a project's main scene. Set dryRun to preview without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "preset": { "type": "string", "minLength": 1 },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project", "preset"]
                })),
            ),
            Tool::new(
                "vela_scatter_rocks",
                "Scatter deterministic rocks over a terrain entity's generated surface. Set dryRun to validate without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "terrainEntityId": { "type": "integer", "minimum": 1 },
                        "count": { "type": "integer", "minimum": 1, "maximum": 2000 },
                        "seed": { "type": "integer", "minimum": 0 },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project", "terrainEntityId"]
                })),
            ),
            Tool::new(
                "vela_generate_terrain",
                "Add a generated terrain island entity (mesh, scale and material in one validated operation). Set dryRun to validate without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "name": { "type": "string", "minLength": 1 },
                        "sizeMeters": { "type": "number", "minimum": 10, "maximum": 5000 },
                        "mountainHeightMeters": { "type": "number", "minimum": 0, "maximum": 1000 },
                        "seed": { "type": "integer", "minimum": 0 },
                        "resolution": { "type": "integer", "minimum": 2, "maximum": 256 },
                        "island": { "type": "boolean" },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project"]
                })),
            ),
            Tool::new(
                "vela_create_world",
                "Intent operation: create/update the 'World Terrain' entity (seed, size, resolution, island, mountain height) and optionally apply an artistic environment preset. Set dryRun to preview the change summary without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "seed": { "type": "integer", "minimum": 0 },
                        "preset": { "type": "string", "minLength": 1, "description": "Existing artistic preset name (see artistic_presets); omit to leave the environment unchanged" },
                        "terrainSizeMeters": { "type": "number", "minimum": 10, "maximum": 5000 },
                        "terrainResolution": { "type": "integer", "minimum": 2, "maximum": 256 },
                        "terrainIsland": { "type": "boolean" },
                        "mountainHeightMeters": { "type": "number", "minimum": 0, "maximum": 1000 },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project"]
                })),
            ),
            Tool::new(
                "vela_place_village",
                "Intent operation: place a deterministic village of grouped primitive houses under a 'Village' root, sitting on a terrain entity's surface when one is named/found. Set dryRun to preview without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "seed": { "type": "integer", "minimum": 0 },
                        "houseCount": { "type": "integer", "minimum": 1, "maximum": 64 },
                        "radiusMeters": { "type": "number", "minimum": 5, "maximum": 1000 },
                        "terrainEntityId": { "type": "integer", "minimum": 1 },
                        "centerX": { "type": "number" },
                        "centerZ": { "type": "number" },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project"]
                })),
            ),
            Tool::new(
                "vela_set_mood",
                "Intent operation: apply an existing artistic environment preset by mood/preset name (aliases such as 'dark-fantasy'/'retro' map to Retro Dark Fantasy). Environment fields only. Set dryRun to preview without saving.",
                schema(json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string" },
                        "mood": { "type": "string", "minLength": 1 },
                        "dryRun": { "type": "boolean" }
                    },
                    "required": ["project", "mood"]
                })),
            ),
        ];
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let arguments = request.arguments.as_ref();
        let value = match request.name.as_ref() {
            "vela_hardware" => {
                let report = vela_platform::probe().map_err(|error| {
                    ErrorData::internal_error(format!("hardware probe failed: {error}"), None)
                })?;
                serde_json::to_value(report).map_err(json_error)?
            }
            "vela_project_info" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                json!({
                    "manifest": project.manifest(),
                    "entityCount": scene.entities.len(),
                    "activeEntities": scene.entities.values().filter(|entity| entity.visible).count(),
                })
            }
            "vela_list_entities" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let entities = scene
                    .entities
                    .values()
                    .map(|entity| {
                        json!({
                            "id": entity.id.0,
                            "name": entity.name,
                            "parent": entity.parent.map(|parent| parent.0),
                            "visible": entity.visible,
                            "components": entity.components.keys().map(|kind| kind.as_str()).collect::<Vec<_>>(),
                        })
                    })
                    .collect::<Vec<_>>();
                json!({ "entities": entities })
            }
            "vela_get_entity" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let id = u64_argument(arguments, "entityId")?;
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let entity = scene
                    .entities
                    .get(&EntityId(id))
                    .ok_or_else(|| ErrorData::invalid_params("entity does not exist", None))?;
                serde_json::to_value(entity).map_err(json_error)?
            }
            "vela_list_assets" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let assets = project
                    .paths()
                    .assets_dir()
                    .canonicalize()
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let mut paths = Vec::new();
                collect_assets(&assets, &assets, &mut paths, 0);
                paths.sort();
                json!({ "assets": paths })
            }
            "vela_read_asset" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let relative = string_argument(arguments, "path")?;
                let path = project
                    .paths()
                    .resolve_existing(Path::new("assets").join(relative))
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let assets = project
                    .paths()
                    .assets_dir()
                    .canonicalize()
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                if !path.starts_with(assets) {
                    return Err(ErrorData::invalid_params(
                        "asset path is outside the project assets directory",
                        None,
                    ));
                }
                let bytes = std::fs::read(&path)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                if bytes.len() > MAX_ASSET_BYTES {
                    return Err(ErrorData::invalid_params(
                        format!("asset is larger than {MAX_ASSET_BYTES} bytes"),
                        None,
                    ));
                }
                let text = String::from_utf8(bytes).map_err(|error| {
                    ErrorData::invalid_params(format!("asset is not UTF-8: {error}"), None)
                })?;
                json!({ "path": relative, "contents": text })
            }
            "vela_create_entity" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let name = string_argument(arguments, "name")?;
                if name.trim().is_empty() {
                    return Err(ErrorData::invalid_params("name cannot be empty", None));
                }
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let mut scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let id = scene.create_entity(name);
                scene
                    .save(
                        project
                            .paths()
                            .resolve_for_write(&project.manifest().main_scene)
                            .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?,
                    )
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                json!({ "id": id.0, "name": name })
            }
            "vela_scatter_trees" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let terrain_id = EntityId(u64_argument(arguments, "terrainEntityId")?);
                let count = arguments.get("count").and_then(Value::as_u64).unwrap_or(24);
                let seed = arguments
                    .get("seed")
                    .and_then(Value::as_u64)
                    .unwrap_or(1337);
                let dry_run = arguments
                    .get("dryRun")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if !(1..=1000).contains(&count) {
                    return Err(ErrorData::invalid_params(
                        "count must be within 1..=1000",
                        None,
                    ));
                }
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let mut scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let created = scatter_trees(&mut scene, terrain_id, count as u32, seed)?;
                if !dry_run {
                    scene
                        .save(
                            project
                                .paths()
                                .resolve_for_write(&project.manifest().main_scene)
                                .map_err(|error| {
                                    ErrorData::invalid_params(error.to_string(), None)
                                })?,
                        )
                        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                }
                json!({
                    "terrainEntityId": terrain_id.0,
                    "created": created,
                    "seed": seed,
                    "saved": !dry_run,
                })
            }
            "vela_instantiate_prefab" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let relative = string_argument(arguments, "path")?;
                let parent = arguments
                    .get("parentEntityId")
                    .and_then(Value::as_u64)
                    .map(EntityId);
                let offset_x = optional_number(arguments, "offsetX", 0.0)?;
                let offset_z = optional_number(arguments, "offsetZ", 0.0)?;
                let dry_run = arguments
                    .get("dryRun")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if parent.is_some_and(|id| id.raw() == 0) {
                    return Err(ErrorData::invalid_params(
                        "parentEntityId must be at least 1",
                        None,
                    ));
                }
                let prefab_path = project
                    .paths()
                    .resolve_existing(Path::new("assets").join(relative))
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let assets = project
                    .paths()
                    .assets_dir()
                    .canonicalize()
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                if !prefab_path.starts_with(&assets) {
                    return Err(ErrorData::invalid_params(
                        "prefab path is outside the project assets directory",
                        None,
                    ));
                }
                let prefab = Scene::load(&prefab_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let mut scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let offset = Vec3::new(offset_x, 0.0, offset_z);
                let new_root = instantiate_prefab(&mut scene, &prefab, parent, offset)?;
                if !dry_run {
                    scene
                        .save(
                            project
                                .paths()
                                .resolve_for_write(&project.manifest().main_scene)
                                .map_err(|error| {
                                    ErrorData::invalid_params(error.to_string(), None)
                                })?,
                        )
                        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                }
                json!({
                    "entityId": new_root.0,
                    "path": relative,
                    "saved": !dry_run,
                })
            }
            "vela_erode_terrain" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let terrain_id = EntityId(u64_argument(arguments, "terrainEntityId")?);
                let passes = arguments.get("passes").and_then(Value::as_u64).unwrap_or(6);
                if !(1..=64).contains(&passes) {
                    return Err(ErrorData::invalid_params(
                        "passes must be within 1..=64",
                        None,
                    ));
                }
                let dry_run = arguments
                    .get("dryRun")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let mut scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let (peak_before, peak_after) =
                    erode_terrain(&mut scene, terrain_id, passes as u32)?;
                if !dry_run {
                    scene
                        .save(
                            project
                                .paths()
                                .resolve_for_write(&project.manifest().main_scene)
                                .map_err(|error| {
                                    ErrorData::invalid_params(error.to_string(), None)
                                })?,
                        )
                        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                }
                json!({
                    "terrainEntityId": terrain_id.0,
                    "passes": passes,
                    "peakBefore": peak_before,
                    "peakAfter": peak_after,
                    "saved": !dry_run,
                })
            }
            "vela_apply_preset" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let preset_name = string_argument(arguments, "preset")?;
                let canonical_name = vela_scene::artistic_presets()
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(preset_name.trim()))
                    .map(|(name, _)| *name)
                    .ok_or_else(|| {
                        ErrorData::invalid_params(
                            format!("unknown artistic preset: {preset_name}"),
                            None,
                        )
                    })?;
                let dry_run = arguments
                    .get("dryRun")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let mut scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                apply_preset(&mut scene, canonical_name)?;
                if !dry_run {
                    scene
                        .save(
                            project
                                .paths()
                                .resolve_for_write(&project.manifest().main_scene)
                                .map_err(|error| {
                                    ErrorData::invalid_params(error.to_string(), None)
                                })?,
                        )
                        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                }
                json!({
                    "preset": canonical_name,
                    "saved": !dry_run,
                })
            }
            "vela_scatter_rocks" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let terrain_id = EntityId(u64_argument(arguments, "terrainEntityId")?);
                let count = arguments.get("count").and_then(Value::as_u64).unwrap_or(24);
                let seed = arguments
                    .get("seed")
                    .and_then(Value::as_u64)
                    .unwrap_or(1337);
                let dry_run = arguments
                    .get("dryRun")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if !(1..=2000).contains(&count) {
                    return Err(ErrorData::invalid_params(
                        "count must be within 1..=2000",
                        None,
                    ));
                }
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let mut scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let created = scatter_rocks(&mut scene, terrain_id, count as u32, seed)?;
                if !dry_run {
                    scene
                        .save(
                            project
                                .paths()
                                .resolve_for_write(&project.manifest().main_scene)
                                .map_err(|error| {
                                    ErrorData::invalid_params(error.to_string(), None)
                                })?,
                        )
                        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                }
                json!({
                    "terrainEntityId": terrain_id.0,
                    "created": created,
                    "seed": seed,
                    "saved": !dry_run,
                })
            }
            "vela_generate_terrain" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let name = arguments
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Terrain Island");
                let size_m = optional_number(arguments, "sizeMeters", 200.0)?;
                let mountain_m = optional_number(arguments, "mountainHeightMeters", 30.0)?;
                let seed = arguments
                    .get("seed")
                    .and_then(Value::as_u64)
                    .unwrap_or(1337);
                let resolution = arguments
                    .get("resolution")
                    .and_then(Value::as_u64)
                    .filter(|value| *value <= u32::MAX as u64)
                    .map(|value| value as u32)
                    .unwrap_or(48);
                let island = arguments
                    .get("island")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let dry_run = arguments
                    .get("dryRun")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let scene_path = project
                    .paths()
                    .resolve_existing(&project.manifest().main_scene)
                    .map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
                let mut scene = Scene::load(scene_path)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                let id = add_terrain(
                    &mut scene, name, size_m, mountain_m, seed, resolution, island,
                )?;
                if !dry_run {
                    scene
                        .save(
                            project
                                .paths()
                                .resolve_for_write(&project.manifest().main_scene)
                                .map_err(|error| {
                                    ErrorData::invalid_params(error.to_string(), None)
                                })?,
                        )
                        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
                }
                json!({
                    "entityId": id.0,
                    "name": name,
                    "seed": seed,
                    "resolution": resolution,
                    "island": island,
                    "sizeMeters": size_m,
                    "mountainHeightMeters": mountain_m,
                    "saved": !dry_run,
                })
            }
            "vela_create_world" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let defaults = CreateWorldParams::default();
                let params = CreateWorldParams {
                    seed: optional_u64_argument(arguments, "seed")?.unwrap_or(defaults.seed),
                    preset: match arguments.get("preset") {
                        None => None,
                        Some(_) => Some(string_argument(arguments, "preset")?.to_owned()),
                    },
                    terrain_size_m: optional_number(
                        arguments,
                        "terrainSizeMeters",
                        f64::from(defaults.terrain_size_m),
                    )?,
                    terrain_resolution: optional_u32_argument(arguments, "terrainResolution")?
                        .unwrap_or(defaults.terrain_resolution),
                    terrain_island: optional_bool_argument(arguments, "terrainIsland")?
                        .unwrap_or(defaults.terrain_island),
                    mountain_height_m: optional_number(
                        arguments,
                        "mountainHeightMeters",
                        f64::from(defaults.mountain_height_m),
                    )?,
                };
                let dry_run = optional_bool_argument(arguments, "dryRun")?.unwrap_or(false);
                let mut scene = self.load_main_scene(&project)?;
                let mut summary =
                    vela_scene::create_world(&mut scene, &params, dry_run).map_err(intent_error)?;
                if !dry_run {
                    self.save_main_scene(&project, &scene)?;
                    summary.saved = true;
                }
                serde_json::to_value(&summary).map_err(json_error)?
            }
            "vela_place_village" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let defaults = PlaceVillageParams::default();
                let params = PlaceVillageParams {
                    seed: optional_u64_argument(arguments, "seed")?.unwrap_or(defaults.seed),
                    house_count: optional_u32_argument(arguments, "houseCount")?
                        .unwrap_or(defaults.house_count),
                    radius_m: optional_number(
                        arguments,
                        "radiusMeters",
                        f64::from(defaults.radius_m),
                    )?,
                    terrain_entity_id: optional_u64_argument(arguments, "terrainEntityId")?
                        .map(EntityId),
                    center_x: optional_f32_argument(arguments, "centerX")?,
                    center_z: optional_f32_argument(arguments, "centerZ")?,
                };
                let dry_run = optional_bool_argument(arguments, "dryRun")?.unwrap_or(false);
                let mut scene = self.load_main_scene(&project)?;
                let mut summary = vela_scene::place_village(&mut scene, &params, dry_run)
                    .map_err(intent_error)?;
                if !dry_run {
                    self.save_main_scene(&project, &scene)?;
                    summary.saved = true;
                }
                serde_json::to_value(&summary).map_err(json_error)?
            }
            "vela_set_mood" => {
                let arguments = require_arguments(arguments)?;
                let project = self.project(arguments)?;
                let params = SetMoodParams {
                    mood: string_argument(arguments, "mood")?.to_owned(),
                };
                let dry_run = optional_bool_argument(arguments, "dryRun")?.unwrap_or(false);
                let mut scene = self.load_main_scene(&project)?;
                let mut summary =
                    vela_scene::set_mood(&mut scene, &params, dry_run).map_err(intent_error)?;
                if !dry_run {
                    self.save_main_scene(&project, &scene)?;
                    summary.saved = true;
                }
                serde_json::to_value(&summary).map_err(json_error)?
            }
            other => {
                return Err(ErrorData::invalid_params(
                    format!("unknown tool: {other}"),
                    None,
                ));
            }
        };
        Ok(CallToolResult::success(vec![ContentBlock::text(
            serde_json::to_string_pretty(&value).map_err(json_error)?,
        )])
        .into())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(vec![
            Resource::new("vela://hardware", "Hardware Report")
                .with_description("Live CPU, memory, thermal, and graphics capability report"),
            Resource::new("vela://status", "Engine Status")
                .with_description("Honest implementation status of the CUBES engine"),
            Resource::new("vela://schema/project", "Project Schema")
                .with_description("CUBES project directory and file layout"),
            Resource::new("cubes://agent-guide", "Agent Guide")
                .with_description("External-agent guide: front doors, Intent ops, safety rules"),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let contents = match request.uri.as_ref() {
            "vela://hardware" => {
                let report = vela_platform::probe().map_err(|error| {
                    ErrorData::internal_error(format!("hardware probe failed: {error}"), None)
                })?;
                serde_json::to_string_pretty(&report).map_err(json_error)?
            }
            "vela://status" => serde_json::to_string_pretty(&json!({
                "engine": "CUBES",
                "status": "development",
                "implemented": ["editor", "hardware probe", "scene format", "world environment", "directional shadows", "action-mapped input", "first-person camera", "Lua runtime", "asset checksums", "MCP stdio server"],
                "notVerified": ["current Linux/macOS/Pi builds", "physical gamepad", "player collision", "production export"],
            }))
            .map_err(json_error)?,
            "vela://schema/project" => serde_json::to_string_pretty(&json!({
                "manifest": "project.vela.json",
                "manifestInputField": "inputMap (optional; defaults are used for legacy projects)",
                "scene": "scenes/main.velascene",
                "directories": ["assets", "scripts", "builds", ".vela"],
            }))
            .map_err(json_error)?,
            "cubes://agent-guide" => AGENT_GUIDE.to_owned(),
            other => {
                return Err(ErrorData::invalid_params(
                    format!("unknown resource: {other}"),
                    None,
                ));
            }
        };
        Ok(ReadResourceResult::new(vec![ResourceContents::text(contents, request.uri)]).into())
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        Ok(ListPromptsResult::with_all_items(vec![Prompt::new(
            "build-scene",
            Some("Guide an agent through building a CUBES scene with sandboxed MCP tools"),
            None,
        )]))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        if request.name.as_str() != "build-scene" {
            return Err(ErrorData::invalid_params(
                format!("unknown prompt: {}", request.name),
                None,
            ));
        }
        let goal = request
            .arguments
            .as_ref()
            .and_then(|arguments| arguments.get("goal"))
            .and_then(Value::as_str)
            .unwrap_or("a small playable scene");
        Ok(GetPromptResult::new(vec![
            PromptMessage::new_text(
                Role::User,
                format!("Build {goal} in a CUBES project using only the CUBES MCP tools."),
            ),
            PromptMessage::new_text(
                Role::Assistant,
                "Call vela_project_info to verify the project, vela_list_entities to inspect the scene, vela_create_entity for each new object, vela_generate_terrain (with dryRun first) for land, and vela_list_assets before referencing assets. Never request shell access and never write outside the project root.",
            ),
        ])
        .into())
    }
}

fn schema(value: Value) -> Arc<Map<String, Value>> {
    Arc::new(value.as_object().cloned().unwrap_or_default())
}

fn require_arguments(
    arguments: Option<&Map<String, Value>>,
) -> Result<&Map<String, Value>, ErrorData> {
    arguments.ok_or_else(|| ErrorData::invalid_params("tool arguments are required", None))
}

fn string_argument<'a>(
    arguments: &'a Map<String, Value>,
    name: &str,
) -> Result<&'a str, ErrorData> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ErrorData::invalid_params(format!("missing or invalid '{name}'"), None))
}

fn u64_argument(arguments: &Map<String, Value>, name: &str) -> Result<u64, ErrorData> {
    arguments
        .get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| ErrorData::invalid_params(format!("missing or invalid '{name}'"), None))
}

fn json_error(error: serde_json::Error) -> ErrorData {
    ErrorData::internal_error(format!("serialization failed: {error}"), None)
}

fn optional_number(
    arguments: &Map<String, Value>,
    name: &str,
    default: f64,
) -> Result<f32, ErrorData> {
    match arguments.get(name) {
        None => Ok(default as f32),
        Some(Value::Number(number)) => number
            .as_f64()
            .map(|value| value as f32)
            .ok_or_else(|| ErrorData::invalid_params(format!("'{name}' is out of range"), None)),
        Some(_) => Err(ErrorData::invalid_params(
            format!("'{name}' must be a number"),
            None,
        )),
    }
}

fn optional_u64_argument(
    arguments: &Map<String, Value>,
    name: &str,
) -> Result<Option<u64>, ErrorData> {
    match arguments.get(name) {
        None => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| {
            ErrorData::invalid_params(format!("'{name}' must be a non-negative integer"), None)
        }),
    }
}

fn optional_u32_argument(
    arguments: &Map<String, Value>,
    name: &str,
) -> Result<Option<u32>, ErrorData> {
    let value = optional_u64_argument(arguments, name)?;
    value
        .map(|value| {
            u32::try_from(value)
                .map_err(|_| ErrorData::invalid_params(format!("'{name}' is out of range"), None))
        })
        .transpose()
}

fn optional_bool_argument(
    arguments: &Map<String, Value>,
    name: &str,
) -> Result<Option<bool>, ErrorData> {
    match arguments.get(name) {
        None => Ok(None),
        Some(value) => value
            .as_bool()
            .map(Some)
            .ok_or_else(|| ErrorData::invalid_params(format!("'{name}' must be a boolean"), None)),
    }
}

fn optional_f32_argument(
    arguments: &Map<String, Value>,
    name: &str,
) -> Result<Option<f32>, ErrorData> {
    match arguments.get(name) {
        None => Ok(None),
        Some(Value::Number(number)) => number
            .as_f64()
            .map(|value| value as f32)
            .filter(|value: &f32| value.is_finite())
            .map(Some)
            .ok_or_else(|| ErrorData::invalid_params(format!("'{name}' is out of range"), None)),
        Some(_) => Err(ErrorData::invalid_params(
            format!("'{name}' must be a number"),
            None,
        )),
    }
}

/// The peak of a terrain with these generation parameters, in the unit
/// metres of the primitive sheet.
///
/// The renderer builds terrain meshes from the same deterministic
/// generator; reading its actual peak here is what lets the tool promise
/// a mountain height and then keep the promise through the entity scale.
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

/// Adds a scaled terrain island entity to `scene`, or explains why not.
///
/// Ranges are the tool's contract: a size or height outside them is an
/// error before anything is created, so a bad call never half-writes a
/// scene. The Y scale is derived from the canonical peak, so the tallest
/// point of the placed terrain is `mountain_height_m` by construction.
fn add_terrain(
    scene: &mut Scene,
    name: &str,
    size_m: f32,
    mountain_height_m: f32,
    seed: u64,
    resolution: u32,
    island: bool,
) -> Result<EntityId, ErrorData> {
    let invalid = |message: &str| ErrorData::invalid_params(message.to_owned(), None);
    if name.trim().is_empty() || name.chars().count() > 128 {
        return Err(invalid("terrain name must be 1..=128 characters"));
    }
    if !size_m.is_finite() || !(10.0..=5000.0).contains(&size_m) {
        return Err(invalid("sizeMeters must be within 10..=5000"));
    }
    if !mountain_height_m.is_finite() || !(0.0..=1000.0).contains(&mountain_height_m) {
        return Err(invalid("mountainHeightMeters must be within 0..=1000"));
    }
    if !(2..=256).contains(&resolution) {
        return Err(invalid("resolution must be within 2..=256"));
    }
    let peak = terrain_peak_unit(seed, resolution, island);
    let scale_y = if peak > 1e-6 {
        mountain_height_m / peak
    } else {
        1.0
    };
    let id = scene.create_entity(name);
    scene
        .add_component(
            id,
            Component::Mesh(MeshComponent {
                primitive: PrimitiveKind::Terrain,
                terrain_seed: Some(seed),
                terrain_resolution: Some(resolution),
                terrain_island: Some(island),
                ..MeshComponent::default()
            }),
        )
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
    scene
        .add_component(
            id,
            Component::Transform(Transform {
                scale: Vec3::new(size_m * 0.5, scale_y, size_m * 0.5),
                ..Default::default()
            }),
        )
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
    scene
        .add_component(
            id,
            Component::Material(MaterialComponent {
                base_color: [0.34, 0.54, 0.28, 1.0],
                roughness: 1.0,
                ..MaterialComponent::default()
            }),
        )
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
    Ok(id)
}

/// Scatters rocks over one terrain entity, using the same placement
/// function as the editor so both put rocks in the same places.
fn scatter_rocks(
    scene: &mut Scene,
    terrain_id: EntityId,
    count: u32,
    seed: u64,
) -> Result<usize, ErrorData> {
    let invalid = |message: String| ErrorData::invalid_params(message, None);
    let entity = scene
        .entity(terrain_id)
        .map_err(|_| invalid(format!("terrain entity {terrain_id} does not exist")))?;
    let Some(Component::Mesh(mesh)) = entity.components.get(&vela_scene::ComponentKind::Mesh)
    else {
        return Err(invalid(format!(
            "entity {terrain_id} has no mesh component"
        )));
    };
    if mesh.primitive != PrimitiveKind::Terrain {
        return Err(invalid(format!("entity {terrain_id} is not a terrain")));
    }
    let params = mesh.terrain_params();
    let world = scene
        .world_transform(terrain_id)
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
    let placements = vela_scene::scatter_placements(
        &params,
        world.w_axis.truncate().to_array(),
        world.x_axis.length().max(0.001),
        world.y_axis.length(),
        count,
        seed,
        &mesh.terrain_deltas,
    );
    let created = placements.len();
    for placement in placements {
        let rock = scene.create_entity("Rock");
        let _ = scene.add_component(
            rock,
            Component::Mesh(MeshComponent {
                primitive: PrimitiveKind::Sphere,
                ..MeshComponent::default()
            }),
        );
        let _ = scene.add_component(
            rock,
            Component::Transform(Transform {
                translation: Vec3::from_array(placement.position),
                rotation: glam::Quat::from_rotation_y(placement.yaw),
                scale: Vec3::new(placement.scale, placement.scale * 0.7, placement.scale),
            }),
        );
        let _ = scene.add_component(
            rock,
            Component::Material(MaterialComponent {
                base_color: [
                    placement.shade,
                    placement.shade * 1.02,
                    placement.shade * 0.96,
                    1.0,
                ],
                roughness: 1.0,
                ..MaterialComponent::default()
            }),
        );
    }
    Ok(created)
}

/// Applies one named artistic preset to a scene's environment.
fn apply_preset(scene: &mut Scene, name: &str) -> Result<(), ErrorData> {
    let environment = vela_scene::artistic_preset(name).ok_or_else(|| {
        ErrorData::invalid_params(format!("unknown artistic preset: {name}"), None)
    })?;
    scene.environment = Some(environment);
    Ok(())
}

/// Erodes one terrain entity in place; returns (peak before, peak after)
/// in local sheet metres so callers can report what changed.
fn erode_terrain(
    scene: &mut Scene,
    terrain_id: EntityId,
    passes: u32,
) -> Result<(f32, f32), ErrorData> {
    let invalid = |message: String| ErrorData::invalid_params(message, None);
    let entity = scene
        .entity(terrain_id)
        .map_err(|_| invalid(format!("terrain entity {terrain_id} does not exist")))?;
    let Some(Component::Mesh(mesh)) = entity.components.get(&vela_scene::ComponentKind::Mesh)
    else {
        return Err(invalid(format!(
            "entity {terrain_id} has no mesh component"
        )));
    };
    if mesh.primitive != PrimitiveKind::Terrain {
        return Err(invalid(format!("entity {terrain_id} is not a terrain")));
    }
    let params = mesh.terrain_params();
    let peak_of = |deltas: &[f32]| {
        vela_scene::effective_heightfield(&params, deltas)
            .iter()
            .copied()
            .fold(0.0_f32, f32::max)
    };
    let peak_before = peak_of(&mesh.terrain_deltas);
    let eroded = vela_scene::erode_deltas(&params, &mesh.terrain_deltas, passes, 0.015);
    let peak_after = peak_of(&eroded);
    let Some(Component::Mesh(mesh)) = scene
        .entity_mut(terrain_id)
        .ok()
        .and_then(|entity| entity.components.get_mut(&vela_scene::ComponentKind::Mesh))
    else {
        return Err(ErrorData::internal_error(
            "terrain mesh vanished while eroding".to_owned(),
            None,
        ));
    };
    mesh.terrain_deltas = eroded;
    Ok((peak_before, peak_after))
}

/// Scatters two-part trees over one terrain entity, using the same
/// placement definition as the editor so both plant the same grove.
fn scatter_trees(
    scene: &mut Scene,
    terrain_id: EntityId,
    count: u32,
    seed: u64,
) -> Result<usize, ErrorData> {
    let invalid = |message: String| ErrorData::invalid_params(message, None);
    let entity = scene
        .entity(terrain_id)
        .map_err(|_| invalid(format!("terrain entity {terrain_id} does not exist")))?;
    let Some(Component::Mesh(mesh)) = entity.components.get(&vela_scene::ComponentKind::Mesh)
    else {
        return Err(invalid(format!(
            "entity {terrain_id} has no mesh component"
        )));
    };
    if mesh.primitive != PrimitiveKind::Terrain {
        return Err(invalid(format!("entity {terrain_id} is not a terrain")));
    }
    let params = mesh.terrain_params();
    let world = scene
        .world_transform(terrain_id)
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
    let placements = vela_scene::scatter_placements(
        &params,
        world.w_axis.truncate().to_array(),
        world.x_axis.length().max(0.001),
        world.y_axis.length(),
        count,
        seed,
        &mesh.terrain_deltas,
    );
    let created = placements.len();
    for placement in placements {
        let ground_y = placement.position[1] - placement.scale * 0.35;
        let ground = Vec3::new(placement.position[0], ground_y, placement.position[2]);
        let trunk_h = placement.scale * 6.0;
        let trunk = scene.create_entity("Tree Trunk");
        let _ = scene.add_component(
            trunk,
            Component::Mesh(MeshComponent {
                primitive: PrimitiveKind::Cylinder,
                ..MeshComponent::default()
            }),
        );
        let _ = scene.add_component(
            trunk,
            Component::Transform(Transform {
                translation: ground + Vec3::new(0.0, trunk_h * 0.5 - 0.3, 0.0),
                rotation: glam::Quat::from_rotation_y(placement.yaw),
                scale: Vec3::new(
                    placement.scale * 0.35,
                    trunk_h * 0.5,
                    placement.scale * 0.35,
                ),
            }),
        );
        let _ = scene.add_component(
            trunk,
            Component::Material(MaterialComponent {
                base_color: [0.32, 0.22, 0.14, 1.0],
                roughness: 1.0,
                ..MaterialComponent::default()
            }),
        );
        let canopy = scene.create_entity("Tree Canopy");
        let _ = scene.add_component(
            canopy,
            Component::Mesh(MeshComponent {
                primitive: PrimitiveKind::Sphere,
                ..MeshComponent::default()
            }),
        );
        let _ = scene.add_component(
            canopy,
            Component::Transform(Transform {
                translation: ground + Vec3::new(0.0, trunk_h * 0.95, 0.0),
                rotation: glam::Quat::from_rotation_y(placement.yaw),
                scale: Vec3::new(
                    placement.scale * 2.2,
                    placement.scale * 3.0,
                    placement.scale * 2.2,
                ),
            }),
        );
        let shade = placement.shade;
        let _ = scene.add_component(
            canopy,
            Component::Material(MaterialComponent {
                base_color: [shade * 0.55, shade * 1.15, shade * 0.5, 1.0],
                roughness: 1.0,
                // The canopy is foliage: it sways in the wind and lets
                // sunlight through (leaf translucency keys off the sway
                // reaching the shader). The trunk above stays still — its
                // material keeps the default `sway: false`.
                sway: true,
                ..MaterialComponent::default()
            }),
        );
    }
    Ok(created)
}

/// Instantiates a prefab scene into `scene`, validating the parent link
/// before anything is created.
fn instantiate_prefab(
    scene: &mut Scene,
    prefab: &Scene,
    parent: Option<EntityId>,
    offset: Vec3,
) -> Result<EntityId, ErrorData> {
    if let Some(parent_id) = parent
        && scene.entity(parent_id).is_err()
    {
        return Err(ErrorData::invalid_params(
            format!("parent entity {parent_id} does not exist"),
            None,
        ));
    }
    vela_scene::append_prefab(scene, prefab, parent, offset).ok_or_else(|| {
        ErrorData::invalid_params("prefab scene has no root entity".to_owned(), None)
    })
}

fn collect_assets(root: &Path, directory: &Path, output: &mut Vec<String>, depth: usize) {
    if depth > 8 || output.len() >= MAX_ASSET_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_assets(root, &path, output, depth + 1);
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if canonical.starts_with(root)
            && let Ok(relative) = canonical.strip_prefix(root)
        {
            output.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vela_scene::ComponentKind;

    #[test]
    fn generated_terrain_has_mesh_material_and_the_promised_peak() {
        let mut scene = Scene::default();
        let id = add_terrain(&mut scene, "My Island", 300.0, 45.0, 99, 32, false)
            .expect("valid terrain");
        let entity = scene.entity(id).expect("terrain entity");
        match entity.components.get(&ComponentKind::Mesh) {
            Some(Component::Mesh(mesh)) => {
                assert_eq!(mesh.primitive, PrimitiveKind::Terrain);
                assert_eq!(mesh.terrain_seed, Some(99));
                assert_eq!(mesh.terrain_resolution, Some(32));
                assert_eq!(mesh.terrain_island, Some(false));
            }
            other => panic!("expected terrain mesh, got {other:?}"),
        }
        match entity.components.get(&ComponentKind::Transform) {
            Some(Component::Transform(transform)) => {
                assert_eq!(transform.scale.x, 150.0);
                assert_eq!(transform.scale.z, 150.0);
                let peak = terrain_peak_unit(99, 32, false) * transform.scale.y;
                assert!(
                    (peak - 45.0).abs() < 0.01,
                    "promised peak 45 m, scale gives {peak}"
                );
            }
            other => panic!("expected transform, got {other:?}"),
        }
    }

    #[test]
    fn scattering_rocks_on_a_generated_terrain() {
        let mut scene = Scene::default();
        let terrain = add_terrain(&mut scene, "Island", 200.0, 20.0, 5, 32, true).unwrap();
        let before = scene.entities.len();
        assert_eq!(scatter_rocks(&mut scene, terrain, 6, 42).unwrap(), 6);
        assert_eq!(scene.entities.len(), before + 6);
        let rocks = scene
            .entities
            .values()
            .filter(|entity| entity.name == "Rock")
            .count();
        assert_eq!(rocks, 6);

        let plain = scene.create_entity("Plain");
        assert!(scatter_rocks(&mut scene, plain, 4, 42).is_err());
        assert!(scatter_rocks(&mut scene, EntityId(9999), 4, 42).is_err());
    }

    #[test]
    fn applying_a_preset_sets_the_scene_environment() {
        let mut scene = Scene::default();
        apply_preset(&mut scene, "Emerald Horizons").unwrap();
        let expected = vela_scene::artistic_preset("Emerald Horizons").unwrap();
        assert_eq!(scene.environment, Some(expected));
        assert!(apply_preset(&mut scene, "No Such Place").is_err());
        // A rejected preset leaves the previous environment untouched.
        assert_eq!(scene.environment, Some(expected));
    }

    #[test]
    fn eroding_a_generated_terrain_lowers_its_peak() {
        let mut scene = Scene::default();
        let terrain = add_terrain(&mut scene, "Island", 200.0, 20.0, 5, 32, true).unwrap();
        let (before, after) = erode_terrain(&mut scene, terrain, 6).unwrap();
        assert!(before > 0.0);
        assert!(after <= before, "erosion lowered {before} to {after}");
        let plain = scene.create_entity("Plain");
        assert!(erode_terrain(&mut scene, plain, 6).is_err());
    }

    #[test]
    fn scattering_trees_plants_trunk_canopy_pairs() {
        let mut scene = Scene::default();
        let terrain = add_terrain(&mut scene, "Island", 200.0, 20.0, 5, 32, true).unwrap();
        let before = scene.entities.len();
        assert_eq!(scatter_trees(&mut scene, terrain, 4, 7).unwrap(), 4);
        assert_eq!(scene.entities.len(), before + 8);
        // Canopies are flagged foliage (sway drives the wind bend and the
        // leaf translucency in the shader); trunks keep the default still.
        let mut canopy_sway = 0;
        let mut trunk_still = 0;
        for entity in scene.entities.values() {
            let Some(Component::Material(material)) =
                entity.components.get(&ComponentKind::Material)
            else {
                continue;
            };
            match entity.name.as_str() {
                "Tree Canopy" if material.sway => canopy_sway += 1,
                "Tree Trunk" if !material.sway => trunk_still += 1,
                _ => {}
            }
        }
        assert_eq!(canopy_sway, 4, "every canopy material sways");
        assert_eq!(trunk_still, 4, "every trunk material stays still");
        let plain = scene.create_entity("Plain");
        assert!(scatter_trees(&mut scene, plain, 4, 7).is_err());
    }

    #[test]
    fn instantiating_a_prefab_assigns_fresh_ids_under_the_parent() {
        // Build a prefab by collecting a terrain from a scratch scene.
        let mut source = Scene::default();
        let terrain = add_terrain(&mut source, "Island", 120.0, 15.0, 3, 16, true).unwrap();
        scatter_rocks(&mut source, terrain, 2, 9).unwrap();
        // Scatter leaves rocks top-level; parent them so the prefab subtree
        // is terrain + rocks, as a user composing a prefab would arrange.
        let rocks: Vec<EntityId> = source
            .entities
            .values()
            .filter(|entity| entity.name == "Rock")
            .map(|entity| entity.id)
            .collect();
        for rock in rocks {
            source.set_parent(rock, Some(terrain)).unwrap();
        }
        let prefab = vela_scene::collect_subtree(&source, terrain).unwrap();

        let mut scene = Scene::default();
        let host = scene.create_entity("Host");
        let root =
            instantiate_prefab(&mut scene, &prefab, Some(host), Vec3::new(4.0, 0.0, -1.0)).unwrap();
        assert_ne!(root, host);
        assert_eq!(scene.entity(root).unwrap().parent, Some(host));
        assert_eq!(scene.entities.len(), 1 + 3, "host + terrain + 2 rocks");
        assert!(instantiate_prefab(&mut scene, &prefab, Some(EntityId(9999)), Vec3::ZERO).is_err());
        let empty = Scene::default();
        assert!(instantiate_prefab(&mut scene, &empty, None, Vec3::ZERO).is_err());
    }

    #[test]
    fn generated_terrain_rejects_out_of_range_requests() {
        let mut scene = Scene::default();
        let before = scene.entities.len();
        for (name, size, height) in [
            ("", 200.0, 30.0),
            ("Ok", 5.0, 30.0),
            ("Ok", 6000.0, 30.0),
            ("Ok", 200.0, -1.0),
            ("Ok", 200.0, 2000.0),
            ("Ok", f32::NAN, 30.0),
        ] {
            assert!(
                add_terrain(&mut scene, name, size, height, 1337, 48, true).is_err(),
                "accepted name={name:?} size={size} height={height}"
            );
        }
        assert!(add_terrain(&mut scene, "Ok", 200.0, 30.0, 1, 999, true).is_err());
        assert_eq!(
            scene.entities.len(),
            before,
            "a rejected request must not create anything"
        );
    }

    #[test]
    fn intent_optional_arguments_are_type_checked() {
        let args = |value: Value| {
            let mut map = Map::new();
            map.insert("value".to_owned(), value);
            map
        };
        assert_eq!(
            optional_u64_argument(&args(json!(7)), "value").unwrap(),
            Some(7)
        );
        assert_eq!(
            optional_u64_argument(&args(json!(null)), "absent").unwrap(),
            None
        );
        assert!(optional_u64_argument(&args(json!(-1)), "value").is_err());
        assert!(optional_u64_argument(&args(json!(1.5)), "value").is_err());
        assert!(optional_u64_argument(&args(json!("7")), "value").is_err());
        assert!(optional_u32_argument(&args(json!(4_294_967_296_u64)), "value").is_err());
        assert_eq!(
            optional_bool_argument(&args(json!(true)), "value").unwrap(),
            Some(true)
        );
        assert!(optional_bool_argument(&args(json!("yes")), "value").is_err());
        assert_eq!(
            optional_f32_argument(&args(json!(2.5)), "value").unwrap(),
            Some(2.5)
        );
        assert!(optional_f32_argument(&args(json!("2.5")), "value").is_err());
        // A present-but-wrong-typed intent parameter is rejected instead
        // of silently falling back to the default.
        let bad = args(json!("not-a-number"));
        assert!(optional_number(&bad, "value", 0.0).is_err());
    }
}
