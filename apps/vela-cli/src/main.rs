use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use vela_core::Project;
use vela_platform::probe;
use vela_renderer::{BackendPolicy, GpuContext};
use vela_scene::Scene;

/// External-agent guide text, printed by `cubes agent-guide`. Single
/// source in `docs/AGENT_GUIDE.md` (also returned by the MCP
/// `cubes://agent-guide` resource); never duplicate it in Rust.
const AGENT_GUIDE: &str = include_str!("../../../docs/AGENT_GUIDE.md");

#[derive(Debug, Parser)]
#[command(
    name = "cubes",
    bin_name = "cubes",
    version,
    about = "CUBES game creation tools"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Inspect CPU, memory, thermal state, and the selected graphics adapter.
    Hardware {
        /// Graphics backend: auto, vulkan, opengl, d3d12, metal, or software.
        #[arg(long, default_value = "auto")]
        backend: String,
    },
    /// Create a project with a valid starter scene.
    NewProject {
        /// Directory in which the project will be created.
        path: PathBuf,
        /// Human-readable project name.
        name: String,
    },
    /// Print a project's manifest and scene summary.
    InspectProject { path: PathBuf },
    /// Export a playable copy of a project: its files plus the runtime
    /// binary that sits beside this tool. The output must be outside the
    /// project directory.
    Export {
        path: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Import a file into a project's assets directory (the editor's
    /// pipeline), printing the imported path and its import status.
    Import {
        /// CUBES project directory.
        project: PathBuf,
        /// The file to import.
        source: PathBuf,
        /// Import setting `key=value`; `gltfDependencies=false` skips the
        /// buffers and images a .gltf references.
        #[arg(long = "param", value_parser = parse_import_param)]
        params: Vec<(String, String)>,
    },
    /// Re-encode an asset texture (PNG, JPEG, WebP, KTX2 or HDR) as a PNG.
    ExportTexture {
        /// The texture file to read.
        source: PathBuf,
        /// The PNG to write.
        output: PathBuf,
    },
    /// Render a project's terrain landscape with the CPU offline renderer
    /// (Render Lab). No GPU is used.
    RenderLand {
        path: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
    },
    /// Render a project's whole scene (terrain, props, lights) with the
    /// CPU renderer: direct lighting, sampled PBR textures (authored PNGs
    /// and glTF maps) and one diffuse bounce. No GPU is used.
    RenderScene {
        path: PathBuf,
        /// Output PNG path. Either positional (the documented form) or
        /// `--output`, like `render-land`; the flag wins if both are given.
        output: Option<PathBuf>,
        #[arg(long = "output")]
        output_flag: Option<PathBuf>,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
        /// Primary-ray samples per pixel (also drives soft-shadow samples,
        /// capped at 4, and the bounce-ray count â€” see `--bounce-samples`).
        /// Default 4.
        #[arg(long)]
        samples: Option<u32>,
        /// Deterministic sampling/dither seed. Default 0.
        #[arg(long)]
        seed: Option<u64>,
        /// Camera override position "x,y,z" in metres, replacing the
        /// scene camera. Must be given together with `--camera-target`
        /// (the runtime's staged-capture semantics).
        #[arg(long = "camera-position", value_parser = parse_xyz_flag, allow_hyphen_values = true)]
        camera_position: Option<[f32; 3]>,
        /// Camera override target "x,y,z" in metres. Must be given
        /// together with `--camera-position`.
        #[arg(long = "camera-target", value_parser = parse_xyz_flag, allow_hyphen_values = true)]
        camera_target: Option<[f32; 3]>,
        /// Vertical FOV in degrees for the override; also usable alone
        /// (keeps the scene camera's position/target).
        #[arg(long = "fov-degrees", value_parser = parse_fov_flag)]
        fov_degrees: Option<f32>,
        /// Diffuse bounce rays per primary hit. Default: same as
        /// `--samples`. 0 disables bouncing (direct lighting only).
        #[arg(long = "bounce-samples")]
        bounce_samples: Option<u32>,
        /// Hemisphere ambient/GI rays per shading point (default 4).
        #[arg(long = "gi-samples")]
        gi_samples: Option<u32>,
    },
    /// Measure the path tracer's convergence on a project's main scene:
    /// accumulate one-sample passes and print the PSNR against a
    /// high-sample reference, raw and denoised. No GPU is used.
    PathTraceReport {
        path: PathBuf,
        #[arg(long, default_value_t = 96)]
        width: u32,
        #[arg(long, default_value_t = 54)]
        height: u32,
        #[arg(long, default_value_t = 4)]
        passes: u32,
        #[arg(long, default_value_t = 16)]
        reference_samples: u32,
    },
    /// Intent Layer: create/update the world terrain and optionally apply
    /// an artistic environment preset (same operation and parameters as
    /// the MCP `vela_create_world` tool).
    CreateWorld {
        /// CUBES project directory.
        project: PathBuf,
        #[arg(long)]
        seed: Option<u64>,
        /// Existing artistic preset name; omit to leave the environment alone.
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        terrain_size_meters: Option<f32>,
        #[arg(long)]
        terrain_resolution: Option<u32>,
        /// Emit an island whose land falls away at the edges (`--terrain-island=false` for a continent slice).
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        terrain_island: Option<bool>,
        #[arg(long)]
        mountain_height_meters: Option<f32>,
        /// Report what would change without writing the scene.
        #[arg(long)]
        dry_run: bool,
    },
    /// Intent Layer: place a deterministic village of grouped houses
    /// (same operation and parameters as the MCP `vela_place_village` tool).
    PlaceVillage {
        /// CUBES project directory.
        project: PathBuf,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        house_count: Option<u32>,
        #[arg(long)]
        radius_meters: Option<f32>,
        /// Terrain entity to sit houses on; defaults to the world terrain.
        #[arg(long)]
        terrain_entity_id: Option<u64>,
        #[arg(long, allow_negative_numbers = true)]
        center_x: Option<f32>,
        #[arg(long, allow_negative_numbers = true)]
        center_z: Option<f32>,
        /// Report what would change without writing the scene.
        #[arg(long)]
        dry_run: bool,
    },
    /// Generate deterministic procedural material textures (stone, timber,
    /// plaster, shingle: albedo + normal + ORM + occlusion PNGs at 512x512)
    /// into a directory. Pure CPU; no GPU is touched. Used by
    /// tools/make_dark_fantasy.py to emit the village's texture set.
    GenMaterials {
        /// Directory the PNG files are written into (created if missing).
        output: PathBuf,
    },
    /// Intent Layer: apply an artistic preset by mood/preset name,
    /// environment fields only (same operation and parameters as the MCP
    /// `vela_set_mood` tool).
    SetMood {
        /// CUBES project directory.
        project: PathBuf,
        /// Preset or mood alias, e.g. "Retro Dark Fantasy" or "dark-fantasy".
        #[arg(long)]
        mood: String,
        /// Report what would change without writing the scene.
        #[arg(long)]
        dry_run: bool,
    },
    /// Import a grayscale heightmap into chunked terrain region storage and
    /// attach (or update) the Terrain component of a scene entity.
    TerrainImport {
        /// CUBES project directory.
        project: PathBuf,
        /// Heightmap image (8- or 16-bit PNG among others).
        image: PathBuf,
        /// Region directory inside the project, addressed through `vela://`.
        #[arg(long, default_value = "vela://assets/terrain")]
        source: String,
        /// Metres between neighbouring vertices.
        #[arg(long, default_value_t = 2.0)]
        spacing: f32,
        /// Vertical metres per unit of normalised height.
        #[arg(long, default_value_t = 100.0)]
        height_scale: f32,
        /// Vertical offset of the terrain, in metres.
        #[arg(long, default_value_t = 0.0)]
        translation_y: f32,
        /// Existing entity to attach the Terrain component to; a new
        /// "Terrain" entity is created when omitted.
        #[arg(long)]
        entity_id: Option<u64>,
    },
    /// Export a project's chunked terrain as a Wavefront OBJ (edges and
    /// skirts dropped) for DCC tools.
    TerrainExport {
        /// CUBES project directory.
        project: PathBuf,
        /// Output OBJ path.
        output: PathBuf,
        /// Region directory inside the project, addressed through `vela://`.
        #[arg(long, default_value = "vela://assets/terrain")]
        source: String,
        /// LOD level: 0 is full detail.
        #[arg(long, default_value_t = 0)]
        lod: u32,
    },
    /// Print the external-agent guide (docs/AGENT_GUIDE.md) and exit.
    AgentGuide,
}

fn main() -> Result<()> {
    // First, before anything can fail silently: with panic="abort" an
    // unhooked panic is a silent 0xc0000409.
    vela_core::panic_log::install_panic_log("cubes");
    let cli = Cli::parse();
    match cli.command {
        Command::Hardware { backend } => hardware(&backend),
        Command::NewProject { path, name } => new_project(&path, &name),
        Command::InspectProject { path } => inspect_project(&path),
        Command::Export { path, output } => export(&path, &output),
        Command::Import {
            project,
            source,
            params,
        } => import(&project, &source, &params),
        Command::ExportTexture { source, output } => export_texture(&source, &output),
        Command::RenderLand {
            path,
            output,
            width,
            height,
        } => render_land(&path, &output, width, height),
        Command::RenderScene {
            path,
            output,
            output_flag,
            width,
            height,
            samples,
            seed,
            camera_position,
            camera_target,
            fov_degrees,
            bounce_samples,
            gi_samples,
        } => {
            let output = resolve_render_output(output, output_flag)
                .ok_or_else(|| anyhow::anyhow!("render-scene requires an output PNG path"))?;
            let overrides = RenderSceneOverrides {
                camera_position,
                camera_target,
                fov_degrees,
                bounce_samples,
                gi_samples,
            };
            render_scene_project(&path, &output, width, height, samples, seed, &overrides)
                .map(|_| ())
        }
        Command::PathTraceReport {
            path,
            width,
            height,
            passes,
            reference_samples,
        } => pathtrace_report(&path, width, height, passes, reference_samples),
        Command::CreateWorld {
            project,
            seed,
            preset,
            terrain_size_meters,
            terrain_resolution,
            terrain_island,
            mountain_height_meters,
            dry_run,
        } => {
            let mut params = vela_scene::CreateWorldParams {
                preset,
                ..vela_scene::CreateWorldParams::default()
            };
            if let Some(seed) = seed {
                params.seed = seed;
            }
            if let Some(value) = terrain_size_meters {
                params.terrain_size_m = value;
            }
            if let Some(value) = terrain_resolution {
                params.terrain_resolution = value;
            }
            if let Some(value) = terrain_island {
                params.terrain_island = value;
            }
            if let Some(value) = mountain_height_meters {
                params.mountain_height_m = value;
            }
            let summary = create_world_command(&project, &params, dry_run)?;
            print_intent_summary(&summary);
            Ok(())
        }
        Command::PlaceVillage {
            project,
            seed,
            house_count,
            radius_meters,
            terrain_entity_id,
            center_x,
            center_z,
            dry_run,
        } => {
            let mut params = vela_scene::PlaceVillageParams {
                terrain_entity_id: terrain_entity_id.map(vela_core::EntityId),
                center_x,
                center_z,
                ..vela_scene::PlaceVillageParams::default()
            };
            if let Some(seed) = seed {
                params.seed = seed;
            }
            if let Some(value) = house_count {
                params.house_count = value;
            }
            if let Some(value) = radius_meters {
                params.radius_m = value;
            }
            let summary = place_village_command(&project, &params, dry_run)?;
            print_intent_summary(&summary);
            Ok(())
        }
        Command::SetMood {
            project,
            mood,
            dry_run,
        } => {
            let params = vela_scene::SetMoodParams { mood };
            let summary = set_mood_command(&project, &params, dry_run)?;
            print_intent_summary(&summary);
            Ok(())
        }
        Command::GenMaterials { output } => gen_materials(&output),
        Command::TerrainImport {
            project,
            image,
            source,
            spacing,
            height_scale,
            translation_y,
            entity_id,
        } => terrain_import(
            &project,
            &image,
            &source,
            spacing,
            height_scale,
            translation_y,
            entity_id,
        ),
        Command::TerrainExport {
            project,
            output,
            source,
            lod,
        } => terrain_export(&project, &output, &source, lod),
        Command::AgentGuide => agent_guide(),
    }
}

/// Prints the agent guide verbatim (see [`AGENT_GUIDE`]); CPU-only, no
/// project needed, exit 0.
fn agent_guide() -> Result<()> {
    print!("{AGENT_GUIDE}");
    Ok(())
}

fn hardware(backend: &str) -> Result<()> {
    let policy = BackendPolicy::parse(backend).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown backend '{backend}'; expected auto, vulkan, opengl, d3d12, metal, or software"
        )
    })?;
    let hardware = probe();
    let hardware_json = match &hardware {
        Ok(report) => serde_json::json!(report),
        Err(error) => serde_json::json!({ "error": error.to_string() }),
    };
    let gpu = pollster::block_on(GpuContext::create(policy));
    let graphics = match &gpu {
        Ok(gpu) => serde_json::json!({
            "requestedBackend": policy.as_str(),
            "adapter": gpu.report,
            "capabilities": gpu.capabilities,
        }),
        Err(error) => serde_json::json!({
            "requestedBackend": policy.as_str(),
            "error": error.to_string(),
        }),
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "hardware": hardware_json,
            "graphics": graphics,
        }))?
    );
    hardware.context("hardware probe failed")?;
    let gpu = gpu.context("graphics adapter probe failed")?;
    if gpu.report.is_software {
        eprintln!("warning: the selected adapter is a software renderer");
    }
    Ok(())
}

fn new_project(path: &std::path::Path, name: &str) -> Result<()> {
    let project = Project::create(path, name).context("project creation failed")?;
    let scene_path = project
        .paths()
        .resolve_for_write(&project.manifest().main_scene)
        .context("main scene path is outside the project")?;
    let scene = Scene::starter_scene();
    scene
        .save(&scene_path)
        .context("starter scene creation failed")?;
    println!("Created '{}' at {}", name, project.paths().root().display());
    Ok(())
}

fn inspect_project(path: &std::path::Path) -> Result<()> {
    let project = Project::open(path).context("project could not be opened")?;
    println!("{}", serde_json::to_string_pretty(project.manifest())?);
    let scene_path = project
        .paths()
        .resolve_existing(&project.manifest().main_scene)
        .context("main scene is missing")?;
    let scene = Scene::load(scene_path).context("main scene could not be loaded")?;
    println!(
        "Scene '{}' contains {} entities",
        scene.name,
        scene.entities.len()
    );
    for entity in scene.entities.values() {
        println!(
            "  {} {} [{}]",
            entity.id,
            entity.name,
            entity
                .components
                .keys()
                .map(|kind| kind.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let root = project.paths().root();
    let stale = stale_imports(root);
    if stale.is_empty() {
        println!("Import status: every imported asset is current");
    } else {
        println!("Import status: {} asset(s) need re-import", stale.len());
        for (path, reason) in stale.iter().take(10) {
            let relative = path.strip_prefix(root).unwrap_or(path);
            println!("  {}: {reason}", relative.display());
        }
        if stale.len() > 10 {
            println!("  ... and {} more", stale.len() - 10);
        }
    }
    Ok(())
}

/// Every file under `root` whose import sidecar is out of date, with the
/// reason. Cache and build directories are skipped.
fn stale_imports(root: &std::path::Path) -> Vec<(std::path::PathBuf, vela_assets::ReimportReason)> {
    let mut stale = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if path.is_dir() {
                if !matches!(name.as_ref(), ".vela" | "target" | ".git") {
                    stack.push(path);
                }
            } else if let vela_assets::ImportStatus::Stale(reason) =
                vela_assets::import_status(&path)
            {
                stale.push((path, reason));
            }
        }
    }
    stale.sort_by(|a, b| a.0.cmp(&b.0));
    stale
}

/// Loads a project's main scene for an intent operation.
fn load_intent_scene(project_path: &std::path::Path) -> Result<(Project, Scene)> {
    let project = Project::open(project_path).context("project could not be opened")?;
    let scene_path = project
        .paths()
        .resolve_existing(&project.manifest().main_scene)
        .context("main scene is missing")?;
    let scene = Scene::load(scene_path).context("main scene could not be loaded")?;
    Ok((project, scene))
}

/// Runs one intent operation against a project's main scene, saving through
/// the normal scene path unless `dry_run`. On a dry run the operation is
/// applied to a clone inside `vela-scene` and nothing is written, so the
/// scene file stays byte-identical.
fn run_intent(
    project_path: &std::path::Path,
    dry_run: bool,
    apply: impl FnOnce(&mut Scene, bool) -> Result<vela_scene::IntentSummary, vela_scene::IntentError>,
) -> Result<vela_scene::IntentSummary> {
    let (project, mut scene) = load_intent_scene(project_path)?;
    let mut summary =
        apply(&mut scene, dry_run).map_err(|error| anyhow::anyhow!(error.to_string()))?;
    if !dry_run {
        let scene_path = project
            .paths()
            .resolve_for_write(&project.manifest().main_scene)
            .context("main scene path is outside the project")?;
        scene
            .save(&scene_path)
            .context("scene could not be saved")?;
        summary.saved = true;
    }
    Ok(summary)
}

fn create_world_command(
    project_path: &std::path::Path,
    params: &vela_scene::CreateWorldParams,
    dry_run: bool,
) -> Result<vela_scene::IntentSummary> {
    run_intent(project_path, dry_run, |scene, dry_run| {
        vela_scene::create_world(scene, params, dry_run)
    })
}

fn place_village_command(
    project_path: &std::path::Path,
    params: &vela_scene::PlaceVillageParams,
    dry_run: bool,
) -> Result<vela_scene::IntentSummary> {
    run_intent(project_path, dry_run, |scene, dry_run| {
        vela_scene::place_village(scene, params, dry_run)
    })
}

fn set_mood_command(
    project_path: &std::path::Path,
    params: &vela_scene::SetMoodParams,
    dry_run: bool,
) -> Result<vela_scene::IntentSummary> {
    run_intent(project_path, dry_run, |scene, dry_run| {
        vela_scene::set_mood(scene, params, dry_run)
    })
}

/// Imports a heightmap into region storage and attaches the Terrain
/// component to a scene entity.
#[allow(clippy::too_many_arguments)]
fn terrain_import(
    project_path: &std::path::Path,
    image_path: &std::path::Path,
    source: &str,
    spacing: f32,
    height_scale: f32,
    translation_y: f32,
    entity_id: Option<u64>,
) -> Result<()> {
    let (project, mut scene) = load_intent_scene(project_path)?;
    let mut storage = vela_scene::TerrainStorage::new(spacing, height_scale, translation_y);
    let (width, height) = storage
        .import_heightmap(image_path)
        .with_context(|| format!("heightmap '{}' could not be imported", image_path.display()))?;
    let component = vela_scene::TerrainComponent {
        source: source.to_owned(),
        ..vela_scene::TerrainComponent::default()
    };
    let regions = component
        .save_storage(project.paths(), &storage)
        .context("terrain regions could not be written")?;
    let entity = match entity_id {
        Some(raw) => {
            let id = vela_core::EntityId(raw);
            scene.entity(id).context("terrain entity does not exist")?;
            id
        }
        None => scene
            .entities
            .values()
            .find(|entity| {
                entity
                    .components
                    .contains_key(&vela_scene::ComponentKind::Terrain)
            })
            .map(|entity| entity.id)
            .unwrap_or_else(|| scene.create_entity("Terrain")),
    };
    scene
        .add_component(entity, vela_scene::Component::Terrain(component))
        .context("terrain component could not be attached")?;
    let scene_path = project
        .paths()
        .resolve_for_write(&project.manifest().main_scene)
        .context("main scene path is outside the project")?;
    scene
        .save(&scene_path)
        .context("scene could not be saved")?;
    println!("Imported {width}x{height} heightmap into {regions} region file(s) at {source}");
    println!(
        "Terrain component on entity {entity} (spacing {spacing} m, height scale {height_scale} m)"
    );
    Ok(())
}

/// Exports a project's chunked terrain to Wavefront OBJ: every region's
/// surface at one LOD, skirts dropped (the edge ring exists for rendering
/// crack hiding, not for the exported model).
fn terrain_export(
    project_path: &std::path::Path,
    output: &std::path::Path,
    source: &str,
    lod: u32,
) -> Result<()> {
    let project = Project::open(project_path).context("project could not be opened")?;
    let component = vela_scene::TerrainComponent {
        source: source.to_owned(),
        ..vela_scene::TerrainComponent::default()
    };
    let storage = component
        .load_storage(project.paths())
        .with_context(|| format!("terrain '{source}' could not be loaded"))?;
    let mut combined = vela_renderer::MeshData::default();
    for coord in storage.regions().keys().copied().collect::<Vec<_>>() {
        let Some(chunk) = storage.chunk_mesh(coord, lod) else {
            continue;
        };
        // The surface grid is the whole mesh minus the border skirt ring;
        // the ring exists to hide rendering cracks, not for the export.
        let step = 1_i64 << lod.min(vela_scene::TERRAIN_MAX_LOD);
        let side = (vela_scene::TERRAIN_REGION_CELLS as i64 / step + 1) as u32;
        let surface = side * side;
        // The chunk's vertices are shared by many triangles and the skirts
        // are dropped, so only the referenced ones are written.
        let mut remap: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        let mut used: Vec<u32> = Vec::new();
        let mut local_indices: Vec<u32> = Vec::new();
        for triangle in chunk.indices.as_chunks::<3>().0 {
            if triangle.iter().any(|index| *index >= surface) {
                continue;
            }
            for index in triangle {
                let next = *remap.entry(*index).or_insert_with(|| {
                    used.push(*index);
                    (used.len() - 1) as u32
                });
                local_indices.push(next);
            }
        }
        let base = combined.vertices.len() as u32;
        combined.vertices.extend(used.into_iter().map(|index| {
            let index = index as usize;
            vela_renderer::Vertex::new(
                chunk.positions[index],
                chunk.normals[index],
                chunk.uvs[index],
            )
        }));
        combined
            .indices
            .extend(local_indices.iter().map(|index| index + base));
    }
    if combined.vertices.is_empty() {
        anyhow::bail!("terrain '{source}' has no regions to export");
    }
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    vela_renderer::write_obj(output, &combined).map_err(anyhow::Error::from)?;
    println!(
        "Exported {} vertices / {} triangles to {}",
        combined.vertices.len(),
        combined.indices.len() / 3,
        output.display()
    );
    Ok(())
}

fn print_intent_summary(summary: &vela_scene::IntentSummary) {
    let op = match summary.op.as_str() {
        "create_world" => "create-world",
        "place_village" => "place-village",
        "set_mood" => "set-mood",
        other => other,
    };
    if summary.dry_run {
        println!("{op} (dry-run, no changes saved)");
    } else {
        println!("{op} (saved)");
    }
    for change in &summary.changes {
        println!("  - {change}");
    }
    println!(
        "Entities: {} -> {} ({} created, {} modified, {} removed)",
        summary.entities_before,
        summary.entities_after,
        summary.entities_created,
        summary.entities_modified,
        summary.entities_removed
    );
}

/// Writes the 16 deterministic procedural material PNGs (4 materials x
/// albedo/normal/ORM/occlusion) into `output`. Generation lives in
/// `vela_assets::procedural`; this command only encodes PNGs (same `image`
/// path as `render-land`) and overwrites previous output in place.
fn gen_materials(output: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(output).context("material output directory could not be created")?;
    for file in vela_assets::procedural::dark_fantasy_maps() {
        let path = output.join(&file.file_name);
        image::save_buffer(
            &path,
            &file.texture.rgba,
            file.texture.width,
            file.texture.height,
            image::ColorType::Rgba8,
        )
        .with_context(|| format!("material texture {} could not be written", path.display()))?;
        println!("{}", path.display());
    }
    Ok(())
}

fn render_land(
    project_path: &std::path::Path,
    output: &std::path::Path,
    width: u32,
    height: u32,
) -> Result<()> {
    let project = Project::open(project_path).context("project could not be opened")?;
    let scene_path = project
        .paths()
        .resolve_existing(&project.manifest().main_scene)
        .context("main scene is missing")?;
    let scene = Scene::load(scene_path).context("main scene could not be loaded")?;
    let mut job = landscape_job(&scene, width, height)?;
    // An HDRI sky replaces the gradient in the CPU renderer too.
    if let Some(relative) = scene.sky_hdri.as_ref() {
        match project.paths().resolve_existing(relative) {
            Ok(path) => match vela_renderer::decode_texture_file(&path) {
                Ok((width, height, rgba)) => {
                    job.sky_hdri = Some(std::sync::Arc::new(vela_scene::HdriImage {
                        width,
                        height,
                        rgba,
                    }));
                }
                Err(error) => eprintln!("sky HDRI '{relative}' could not be decoded: {error}"),
            },
            Err(error) => eprintln!("sky HDRI '{relative}' could not be resolved: {error}"),
        }
    }
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let height_total = height.max(1);
    let pixels = vela_scene::render_landscape(&job, &cancel, &|row| {
        if row == height_total || row % (height_total / 10).max(1) == 0 {
            eprintln!("render-land: {row}/{height_total} rows");
        }
    })
    .map_err(|_| anyhow::anyhow!("render cancelled"))?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).context("output directory could not be created")?;
    }
    image::save_buffer(
        output,
        &pixels,
        job.width,
        job.height,
        image::ColorType::Rgba8,
    )
    .context("rendered image could not be written")?;
    println!(
        "Rendered {}x{} landscape to {}",
        job.width,
        job.height,
        output.display()
    );
    Ok(())
}

/// The output path for `render-scene`: `--output` (render-land's form)
/// wins over the positional form when both are supplied.
fn resolve_render_output(positional: Option<PathBuf>, flag: Option<PathBuf>) -> Option<PathBuf> {
    flag.or(positional)
}

/// Parses an `x,y,z` flag value into three finite floats â€” the same
/// grammar the runtime's `--camera-position`/`--camera-target` staged
/// capture flags accept (`parse_xyz` in vela-runtime).
fn parse_xyz_flag(value: &str) -> Result<[f32; 3], String> {
    let mut parts = value.split(',');
    let parse_part = |parts: &mut std::str::Split<'_, char>| -> Result<f32, String> {
        parts
            .next()
            .ok_or_else(|| "expected three comma-separated numbers".to_owned())?
            .trim()
            .parse::<f32>()
            .map_err(|_| "expected three comma-separated numbers".to_owned())
    };
    let x = parse_part(&mut parts)?;
    let y = parse_part(&mut parts)?;
    let z = parse_part(&mut parts)?;
    if parts.next().is_some() || ![x, y, z].iter().all(|v| v.is_finite()) {
        return Err("expected three finite comma-separated numbers".to_owned());
    }
    Ok([x, y, z])
}

/// Parses a vertical FOV in degrees; finite and positive, as the
/// runtime's `--camera-fov` filter requires.
fn parse_fov_flag(value: &str) -> Result<f32, String> {
    let degrees: f32 = value
        .trim()
        .parse()
        .map_err(|_| "expected a number of degrees".to_owned())?;
    if degrees.is_finite() && degrees > 0.0 {
        Ok(degrees)
    } else {
        Err("FOV must be finite and greater than zero".to_owned())
    }
}

/// Camera/bounce overrides for `render-scene`, decoded from the flag set
/// by the caller (see the `RenderScene` variant docs).
#[derive(Clone, Copy, Debug, Default)]
struct RenderSceneOverrides {
    camera_position: Option<[f32; 3]>,
    camera_target: Option<[f32; 3]>,
    fov_degrees: Option<f32>,
    bounce_samples: Option<u32>,
    gi_samples: Option<u32>,
}

/// Everything one CPU scene render needs: the flattened scene, the
/// camera, the sampling settings and the decoded sky.
struct PreparedSceneRender {
    snapshot: vela_scene::SceneSnapshot,
    camera: vela_scene::SceneCamera,
    settings: vela_scene::SceneRenderSettings,
    sky_hdri: Option<vela_scene::HdriImage>,
}

/// Loads a project's main scene and prepares it for the CPU renderer
/// (`vela_scene::render_scene`): loads the project like `render-land`,
/// flattens its main scene (mesh geometry comes from `vela-renderer`'s own
/// builders via [`vela_renderer::ProjectMeshProvider`], which also decodes authored texture
/// PNGs), resolves the camera and its overrides, and decodes the HDRI sky.
fn prepare_scene_render(
    project_path: &std::path::Path,
    width: u32,
    height: u32,
    samples: Option<u32>,
    seed: Option<u64>,
    overrides: &RenderSceneOverrides,
) -> Result<PreparedSceneRender> {
    let (project, scene) = load_intent_scene(project_path)?;
    let camera = vela_renderer::scene_camera(&scene)
        .ok_or_else(|| anyhow::anyhow!("the scene has no camera"))?;
    let exposure = project.manifest().render.effective_values().exposure;
    let mut provider = vela_renderer::ProjectMeshProvider::new(project.paths().clone());
    let snapshot = vela_scene::snapshot_from_scene(&scene, &mut provider, Some(exposure));
    if snapshot.stats.skipped_no_mesh > 0 {
        eprintln!(
            "render-scene: warning: {} mesh(es) could not be loaded and were skipped",
            snapshot.stats.skipped_no_mesh
        );
    }
    let mut scene_camera = vela_scene::SceneCamera {
        position: camera.position.to_array(),
        forward: (camera.target - camera.position).to_array(),
        projection: match camera.projection {
            vela_renderer::CameraProjection::Perspective {
                vertical_fov_degrees,
            } => vela_scene::SceneProjection::Perspective {
                vertical_fov_degrees,
            },
            vela_renderer::CameraProjection::Orthographic { vertical_size } => {
                vela_scene::SceneProjection::Orthographic { vertical_size }
            }
        },
        near: camera.near,
        far: camera.far,
    };
    // Camera override, mirroring the runtime's staged-capture semantics:
    // position+target replace the scene camera as a pair (an unpaired
    // value is a usage error here rather than silently dropped, so a
    // mistyped capture cannot quietly frame the wrong shot), and an FOV
    // switches to perspective with that vertical angle, usable alone.
    match (overrides.camera_position, overrides.camera_target) {
        (Some(position), Some(target)) => {
            scene_camera.position = position;
            scene_camera.forward = [
                target[0] - position[0],
                target[1] - position[1],
                target[2] - position[2],
            ];
        }
        (Some(_), None) | (None, Some(_)) => {
            anyhow::bail!("--camera-position and --camera-target must be given together");
        }
        (None, None) => {}
    }
    if let Some(vertical_fov_degrees) = overrides.fov_degrees {
        scene_camera.projection = vela_scene::SceneProjection::Perspective {
            vertical_fov_degrees,
        };
    }
    let samples_per_pixel = samples.unwrap_or(4).clamp(1, 64);
    // Bounce rays follow --samples unless --bounce-samples says otherwise;
    // 0 disables the bounce (stage-1 direct-lighting image).
    let bounce_samples = overrides.bounce_samples.unwrap_or(samples_per_pixel);
    // The scene's HDRI sky, decoded exactly like `render-land` does: the CPU
    // renderer takes the image from the host, it cannot read the project.
    let sky_hdri = scene.sky_hdri.as_ref().and_then(|relative| {
        match project.paths().resolve_existing(relative) {
            Ok(path) => match vela_renderer::decode_texture_file(&path) {
                Ok((width, height, rgba)) => Some(vela_scene::HdriImage {
                    width,
                    height,
                    rgba,
                }),
                Err(error) => {
                    eprintln!("sky HDRI '{relative}' could not be decoded: {error}");
                    None
                }
            },
            Err(error) => {
                eprintln!("sky HDRI '{relative}' could not be resolved: {error}");
                None
            }
        }
    });
    let settings = vela_scene::SceneRenderSettings {
        width: width.max(1),
        height: height.max(1),
        seed: seed.unwrap_or(0),
        samples_per_pixel,
        shadow_samples: samples_per_pixel.clamp(1, 4),
        hemisphere_samples: overrides.gi_samples.unwrap_or(4).clamp(0, 64),
        bounce_samples,
        max_bounces: 4,
        sun_angular_diameter_degrees: 2.0,
    };
    Ok(PreparedSceneRender {
        snapshot,
        camera: scene_camera,
        settings,
        sky_hdri,
    })
}

/// Renders a prepared scene with the CPU renderer, returning RGBA8 pixels.
fn render_prepared(
    prepared: &PreparedSceneRender,
    settings: &vela_scene::SceneRenderSettings,
) -> Result<Vec<u8>> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let height_total = settings.height;
    vela_scene::render_scene(
        &prepared.snapshot,
        &prepared.camera,
        settings,
        prepared.sky_hdri.as_ref(),
        &cancel,
        &|row| {
            if row == height_total || row % (height_total / 10).max(1) == 0 {
                eprintln!("render-scene: {row}/{height_total} rows");
            }
        },
    )
    .map_err(|error| match error {
        vela_scene::OfflineRenderError::Cancelled => anyhow::anyhow!("render cancelled"),
        vela_scene::OfflineRenderError::TooLarge => {
            anyhow::anyhow!("image exceeds the renderer's size budget")
        }
    })
}

/// Renders a project's whole scene with the CPU renderer and saves a PNG.
/// The project manifest's effective exposure overrides the scene
/// environment's, as in the runtime post pass.
/// Returns the snapshot stats so callers (tests) can assert what was
/// actually sampled.
fn render_scene_project(
    project_path: &std::path::Path,
    output: &std::path::Path,
    width: u32,
    height: u32,
    samples: Option<u32>,
    seed: Option<u64>,
    overrides: &RenderSceneOverrides,
) -> Result<vela_scene::SnapshotStats> {
    let prepared = prepare_scene_render(project_path, width, height, samples, seed, overrides)?;
    let settings = prepared.settings;
    let pixels = render_prepared(&prepared, &settings)?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).context("output directory could not be created")?;
    }
    image::save_buffer(
        output,
        &pixels,
        settings.width,
        settings.height,
        image::ColorType::Rgba8,
    )
    .context("rendered image could not be written")?;
    let snapshot = &prepared.snapshot;
    if snapshot.stats.textured_materials_ignored > 0 {
        eprintln!(
            "render-scene: warning: {} textured material(s) could not be sampled (missing files, no UVs, or splat maps) and shaded untextured",
            snapshot.stats.textured_materials_ignored
        );
    }
    println!(
        "Rendered {}x{} scene ({} triangles, {} point lights, {} textured materials sampled, {} ignored, {} bounce samples, {} textures decoded) to {}",
        settings.width,
        settings.height,
        snapshot.stats.triangles,
        snapshot.point_lights.len(),
        snapshot.stats.textured_materials_sampled,
        snapshot.stats.textured_materials_ignored,
        settings.bounce_samples,
        snapshot.textures.len(),
        output.display()
    );
    Ok(prepared.snapshot.stats)
}

/// Renders a prepared scene with the CPU renderer, returning linear
/// radiance (what the path-traced mode accumulates).
fn render_prepared_hdr(
    prepared: &PreparedSceneRender,
    settings: &vela_scene::SceneRenderSettings,
    bvh: Option<&vela_scene::Bvh>,
) -> Result<Vec<[f32; 3]>> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let rendered = match bvh {
        Some(bvh) => vela_scene::render_scene_hdr_with_bvh(
            &prepared.snapshot,
            &prepared.camera,
            settings,
            prepared.sky_hdri.as_ref(),
            &cancel,
            &|_| {},
            bvh,
        ),
        None => vela_scene::render_scene_hdr(
            &prepared.snapshot,
            &prepared.camera,
            settings,
            prepared.sky_hdri.as_ref(),
            &cancel,
            &|_| {},
        ),
    };
    rendered.map_err(|error| match error {
        vela_scene::OfflineRenderError::Cancelled => anyhow::anyhow!("render cancelled"),
        vela_scene::OfflineRenderError::TooLarge => {
            anyhow::anyhow!("image exceeds the renderer's size budget")
        }
    })
}

/// One row of the path-tracer convergence report.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ConvergenceRow {
    /// Accumulated one-sample passes so far.
    samples: u32,
    /// PSNR of the raw average against the reference, in dB.
    raw_db: f32,
    /// PSNR of the edge-aware denoised average.
    denoised_db: f32,
}

/// Measures how the path tracer converges: renders a high-sample reference,
/// then accumulates one-sample passes in the `PathTracePlan`, reporting the
/// PSNR of the raw and the denoised image after each pass.
///
/// This is the runtime's pipeline (accumulate, denoise, compare) on the
/// project's own scene, so the numbers are the engine's, not a mock's.
/// What one convergence measurement produced: the rows and where the time
/// went (an accumulation pays one BVH build, then the traced passes).
struct ConvergenceReport {
    rows: Vec<ConvergenceRow>,
    bvh_build_seconds: f64,
    trace_seconds: f64,
}

fn convergence_rows(
    prepared: &PreparedSceneRender,
    passes: u32,
    reference_samples: u32,
) -> Result<ConvergenceReport> {
    let reference_settings = vela_scene::SceneRenderSettings {
        samples_per_pixel: reference_samples.clamp(1, 64),
        shadow_samples: reference_samples.clamp(1, 4),
        seed: 10_000,
        ..prepared.settings
    };
    // One acceleration structure for every pass: an accumulation is the same
    // scene rendered many times.
    let build_started = std::time::Instant::now();
    let bvh = vela_scene::Bvh::build(&prepared.snapshot.triangles);
    let bvh_build_seconds = build_started.elapsed().as_secs_f64();
    let trace_started = std::time::Instant::now();
    let reference = render_prepared_hdr(prepared, &reference_settings, Some(&bvh))?;
    let passes = passes.max(1);
    let mut plan = vela_scene::PathTracePlan::new(passes);
    let mut rows = Vec::with_capacity(passes as usize);
    for pass in 0..passes {
        let settings = vela_scene::SceneRenderSettings {
            samples_per_pixel: 1,
            shadow_samples: 1,
            seed: u64::from(pass),
            ..prepared.settings
        };
        let pixels = render_prepared_hdr(prepared, &settings, Some(&bvh))?;
        plan.begin_frame(u64::from(pass), (settings.width, settings.height), 1.0);
        if !plan.add_pass(&pixels) {
            anyhow::bail!("a pass did not match the accumulation size");
        }
        let raw_db = plan
            .resolved()
            .and_then(|image| vela_scene::psnr(&reference, image))
            .unwrap_or(f32::NAN);
        let denoised_db = plan
            .resolved_denoised(2)
            .and_then(|image| vela_scene::psnr(&reference, &image))
            .unwrap_or(f32::NAN);
        rows.push(ConvergenceRow {
            samples: pass + 1,
            raw_db,
            denoised_db,
        });
    }
    Ok(ConvergenceReport {
        rows,
        bvh_build_seconds,
        trace_seconds: trace_started.elapsed().as_secs_f64(),
    })
}

/// Prints the convergence table of `path-trace-report`.
fn pathtrace_report(
    project_path: &std::path::Path,
    width: u32,
    height: u32,
    passes: u32,
    reference_samples: u32,
) -> Result<()> {
    let prepared = prepare_scene_render(
        project_path,
        width,
        height,
        Some(1),
        None,
        &RenderSceneOverrides::default(),
    )?;
    let report = convergence_rows(&prepared, passes, reference_samples)?;
    println!(
        "Path-trace convergence at {}x{} ({} triangles), reference {} spp:",
        prepared.settings.width,
        prepared.settings.height,
        prepared.snapshot.stats.triangles,
        reference_samples.clamp(1, 64)
    );
    println!(
        "  timing: BVH build {:.3} s, traced passes {:.3} s",
        report.bvh_build_seconds, report.trace_seconds
    );
    println!("  samples  raw PSNR dB  denoised PSNR dB");
    for row in report.rows {
        println!(
            "  {:7}  {:11.2}  {:16.2}",
            row.samples, row.raw_db, row.denoised_db
        );
    }
    Ok(())
}

/// Builds the offline render job for a scene: the terrain under the camera
/// wins (background mountain sheets in a showcase are larger but the camera
/// is not on them), the scene camera frames it, the first directional light
/// is the sun, and the first water volume (if any) sets the lake level.
fn landscape_job(scene: &Scene, width: u32, height: u32) -> Result<vela_scene::OfflineRenderJob> {
    use vela_scene::{Component, ComponentKind, PrimitiveKind};
    let camera = vela_renderer::scene_camera(scene)
        .ok_or_else(|| anyhow::anyhow!("the scene has no camera"))?;
    // (contains_camera, area, terrain); containment outranks area.
    let mut terrain_choice: Option<(bool, f32, vela_scene::OfflineTerrain)> = None;
    let mut water_level: Option<f32> = None;
    for entity in scene.entities.values() {
        if water_level.is_none()
            && let Some(Component::WaterVolume(volume)) =
                entity.components.get(&ComponentKind::WaterVolume)
        {
            water_level = Some(volume.level);
        }
        let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
            continue;
        };
        if mesh.primitive != PrimitiveKind::Terrain {
            continue;
        }
        let Ok(world) = scene.world_transform(entity.id) else {
            continue;
        };
        let scale_x = world.x_axis.length();
        let scale_z = world.z_axis.length();
        let center = world.w_axis.truncate();
        // The sheet is 2 m in local space, so the world half-extent is the
        // entity scale itself; the offline scale stores the full footprint.
        let contains_camera = (camera.position.x - center.x).abs() <= scale_x
            && (camera.position.z - center.z).abs() <= scale_z;
        let horizontal_area = scale_x * scale_z;
        let candidate = vela_scene::OfflineTerrain {
            params: mesh.terrain_params(),
            deltas: mesh.terrain_deltas.clone(),
            center: center.to_array(),
            scale: [2.0 * scale_x, world.y_axis.length(), 2.0 * scale_z],
        };
        let better = match &terrain_choice {
            None => true,
            Some((best_contains, best_area, _)) => {
                contains_camera && !*best_contains
                    || (contains_camera == *best_contains && horizontal_area > *best_area)
            }
        };
        if better {
            terrain_choice = Some((contains_camera, horizontal_area, candidate));
        }
    }
    let Some((_, _, terrain)) = terrain_choice else {
        anyhow::bail!("the scene has no terrain entity to render");
    };
    let environment = scene.effective_environment();
    let (sun_direction, sun_color) = match vela_renderer::scene_directional_light(scene) {
        Some(light) => {
            let toward_sun = (-light.direction).to_array();
            let color = [
                light.color[0] * light.intensity,
                light.color[1] * light.intensity,
                light.color[2] * light.intensity,
            ];
            (toward_sun, color)
        }
        None => ([-0.45, 0.62, -0.35], [1.0, 0.84, 0.62]),
    };
    let vertical_fov = match camera.projection {
        vela_renderer::CameraProjection::Perspective {
            vertical_fov_degrees,
        } => vertical_fov_degrees,
        vela_renderer::CameraProjection::Orthographic { .. } => 55.0,
    };
    Ok(vela_scene::OfflineRenderJob {
        width: width.max(2),
        height: height.max(2),
        camera_position: camera.position.to_array(),
        camera_forward: (camera.target - camera.position).to_array(),
        vertical_fov_degrees: vertical_fov,
        terrain,
        water_level,
        water_color: [0.035, 0.10, 0.115],
        sun_direction,
        sun_color,
        sky_top: environment.sky.top_color,
        sky_horizon: environment.sky.horizon_color,
        fog_color: environment.fog_color,
        fog_density: environment.fog_density,
        sky_hdri: None,
        ambient: [
            environment.ambient_color[0] * environment.ambient_intensity,
            environment.ambient_color[1] * environment.ambient_intensity,
            environment.ambient_color[2] * environment.ambient_intensity,
        ],
        exposure: environment.exposure.max(0.05),
    })
}

/// What one export produced, for the report file and the tests.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ExportReport {
    files: usize,
    bytes: u64,
    runtime_file_name: String,
    skipped_links: usize,
}

/// Parses `key=value` into an import setting.
fn parse_import_param(value: &str) -> Result<(String, String), String> {
    let (key, value) = value
        .split_once('=')
        .ok_or_else(|| "expected key=value".to_owned())?;
    if key.is_empty() {
        return Err("the setting name is empty".to_owned());
    }
    Ok((key.to_owned(), value.to_owned()))
}

/// Imports a file into the project's assets folder with `params` as its
/// settings, and reports the sidecar's status afterwards.
fn import(
    project_path: &std::path::Path,
    source: &std::path::Path,
    params: &[(String, String)],
) -> Result<()> {
    let project = Project::open(project_path).context("project could not be opened")?;
    let map: std::collections::BTreeMap<String, String> = params.iter().cloned().collect();
    for key in map.keys() {
        if key != vela_assets::ImportSettings::GLTF_DEPENDENCIES {
            eprintln!("import: warning: unknown setting '{key}' is ignored");
        }
    }
    let settings = vela_assets::ImportSettings::from_params(&map);
    let asset =
        vela_assets::import_asset_into_with(source, &project.paths().assets_dir(), &settings)
            .context("the asset could not be imported")?;
    let path = std::path::Path::new(&asset.imported_path);
    let relative = path.strip_prefix(project.paths().root()).unwrap_or(path);
    println!(
        "Imported {:?} '{}' ({})",
        asset.kind,
        relative.display(),
        asset.checksum
    );
    match vela_assets::import_status(path) {
        vela_assets::ImportStatus::Current => println!("Import status: current"),
        vela_assets::ImportStatus::Stale(reason) => println!("Import status: stale ({reason})"),
        vela_assets::ImportStatus::NotImported => println!("Import status: no sidecar"),
    }
    Ok(())
}

/// Decodes any supported texture and writes it as a PNG.
fn export_texture(source: &std::path::Path, output: &std::path::Path) -> Result<()> {
    let (width, height, rgba) = vela_renderer::decode_texture_file(source)
        .map_err(|error| anyhow::anyhow!("{}: {error}", source.display()))?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).context("output directory could not be created")?;
    }
    vela_renderer::write_rgba_png(output, &rgba, width, height)
        .map_err(|error| anyhow::anyhow!("{}: {error}", output.display()))?;
    println!("Exported {width}x{height} texture to {}", output.display());
    Ok(())
}

fn export(path: &std::path::Path, output: &std::path::Path) -> Result<()> {
    let runtime = sibling_runtime();
    let report = export_project(path, output, &runtime)?;
    println!(
        "Exported {} files ({:.1} MiB) plus {} to {}",
        report.files,
        report.bytes as f64 / (1024.0 * 1024.0),
        report.runtime_file_name,
        output.display()
    );
    Ok(())
}

fn sibling_runtime() -> PathBuf {
    let exe_name = if cfg!(windows) {
        "vela-runtime.exe"
    } else {
        "vela-runtime"
    };
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(exe_name)))
        .unwrap_or_else(|| PathBuf::from(exe_name))
}

/// Drops the `\\?\` verbatim prefix canonicalize adds on Windows, so
/// canonical and plain absolute paths compare component-wise.
fn strip_verbatim_prefix(path: &std::path::Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// Lexical absolute form of a path (no filesystem access): relative paths
/// join the working directory and `.`/`..` components fold away.
/// Resolves symlinks on the deepest existing ancestor of `path` and reattaches
/// the remaining components. On CI runners the temp directory is often a
/// symlink (`/var` -> `/private/var`, or a Windows junction), so comparing a
/// purely lexical absolute path against a canonicalised project root misses
/// outputs that actually live inside the project.
fn canonicalize_existing_prefix(path: &std::path::Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        if current.exists() {
            let mut result = current.canonicalize().unwrap_or(current);
            for component in missing.iter().rev() {
                result.push(component);
            }
            return strip_verbatim_prefix(&result);
        }
        let Some(name) = current.file_name().map(|name| name.to_os_string()) else {
            return strip_verbatim_prefix(&normalize_absolute(path));
        };
        missing.push(name);
        if !current.pop() {
            return strip_verbatim_prefix(&normalize_absolute(path));
        }
    }
}

fn normalize_absolute(path: &std::path::Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn export_project(
    project_path: &std::path::Path,
    output: &std::path::Path,
    runtime: &std::path::Path,
) -> Result<ExportReport> {
    let project = Project::open(project_path).context("project could not be opened")?;
    let root = project.paths().root().to_path_buf();
    let root_canonical = strip_verbatim_prefix(
        &root
            .canonicalize()
            .context("project root could not be resolved")?,
    );
    // The scene must load before anything is copied: exporting a project
    // the engine cannot open would ship a broken game with confidence.
    let scene_path = project
        .paths()
        .resolve_existing(&project.manifest().main_scene)
        .context("main scene is missing")?;
    let _scene = Scene::load(scene_path).context("main scene could not be loaded")?;

    let output_absolute = canonicalize_existing_prefix(output);
    if output_absolute.starts_with(&root_canonical) || root_canonical == output_absolute {
        anyhow::bail!("export output must be outside the project directory");
    }
    if !runtime.is_file() {
        anyhow::bail!(
            "runtime binary not found at {} (export expects it beside the cubes tool)",
            runtime.display()
        );
    }
    std::fs::create_dir_all(output).context("export directory could not be created")?;
    let skipped = ["builds", "target", ".git", ".vela"];
    let mut stats = CopyStats::default();
    copy_tree(&root, output, &skipped, 0, &mut stats)
        .context("project files could not be copied")?;
    let runtime_file_name = runtime
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("runtime path has no file name"))?
        .to_string_lossy()
        .into_owned();
    std::fs::copy(runtime, output.join(&runtime_file_name))
        .context("runtime binary could not be copied")?;
    let report = ExportReport {
        files: stats.files,
        bytes: stats.bytes,
        runtime_file_name: runtime_file_name.clone(),
        skipped_links: stats.skipped_links,
    };
    let report_json = serde_json::json!({
        "project": project.manifest().name,
        "files": report.files,
        "bytes": report.bytes,
        "runtimeFile": runtime_file_name,
        "skippedLinks": report.skipped_links,
        "skippedTopLevelDirectories": skipped,
    });
    std::fs::write(
        output.join("export-report.json"),
        serde_json::to_string_pretty(&report_json)?,
    )
    .context("export report could not be written")?;
    Ok(report)
}

#[derive(Default)]
struct CopyStats {
    files: usize,
    bytes: u64,
    skipped_links: usize,
}

/// Recursive copy that never follows symlinks and skips the named
/// directories at the top level only (a project's own `builds/` output
/// must not recursively export itself).
fn copy_tree(
    source: &std::path::Path,
    target: &std::path::Path,
    skipped_top_level: &[&str],
    depth: usize,
    stats: &mut CopyStats,
) -> Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            stats.skipped_links += 1;
            continue;
        }
        let name = entry.file_name();
        if depth == 0 && skipped_top_level.iter().any(|skipped| name == *skipped) {
            continue;
        }
        let from = entry.path();
        let to = target.join(&name);
        if file_type.is_dir() {
            copy_tree(&from, &to, skipped_top_level, depth + 1, stats)?;
        } else if file_type.is_file() {
            let bytes = std::fs::copy(&from, &to)?;
            stats.files += 1;
            stats.bytes += bytes;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_project(label: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "cubes-export-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = Project::create(&root, "Export Test").unwrap();
        let scene_path = project
            .paths()
            .resolve_for_write(&project.manifest().main_scene)
            .unwrap();
        Scene::starter_scene().save(&scene_path).unwrap();
        let runtime = root
            .parent()
            .unwrap()
            .join(format!("fake-runtime-{label}-{}.exe", std::process::id()));
        std::fs::write(&runtime, b"fake runtime bytes").unwrap();
        (root, runtime)
    }

    #[test]
    fn stale_imports_lists_outdated_sidecars() {
        let (root, _runtime) = temp_project("stale-imports");
        let assets = root.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let source = assets.join("tex.png");
        std::fs::write(&source, b"png").unwrap();
        let mut record = vela_assets::ImportRecord {
            importer: "texture".to_owned(),
            importer_version: 0,
            valid: true,
            ..Default::default()
        };
        vela_assets::filesystem::write_import_sidecar(&source, &record).unwrap();
        let stale = stale_imports(&root);
        assert_eq!(stale.len(), 1, "{stale:?}");
        assert!(matches!(
            stale[0].1,
            vela_assets::ReimportReason::ImporterVersion {
                recorded: 0,
                current: 1
            }
        ));
        // Imported by the current build: nothing stale.
        record.importer_version = vela_assets::current_importer_version("texture");
        vela_assets::filesystem::write_import_sidecar(&source, &record).unwrap();
        assert!(stale_imports(&root).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_convergence_report_improves_with_samples() {
        let (root, _runtime) = temp_project("convergence");
        let prepared = prepare_scene_render(
            &root,
            32,
            18,
            Some(1),
            None,
            &RenderSceneOverrides::default(),
        )
        .unwrap();
        let report = convergence_rows(&prepared, 3, 8).unwrap();
        // The timing split is reported, never asserted (it is machine noise).
        assert!(report.bvh_build_seconds >= 0.0 && report.trace_seconds >= 0.0);
        let rows = report.rows;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].samples, 1);
        assert!(
            rows[2].raw_db > rows[0].raw_db,
            "raw PSNR should grow: {rows:?}"
        );
        assert!(
            rows[0].denoised_db >= rows[0].raw_db,
            "denoising should not hurt: {rows:?}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn import_honors_the_dependency_setting() {
        let (root, _runtime) = temp_project("import");
        std::fs::create_dir_all(root.join("incoming/textures")).unwrap();
        let source = root.join("incoming/model.gltf");
        std::fs::write(
            &source,
            r#"{ "asset": { "version": "2.0" }, "images": [ { "uri": "textures/albedo.png" } ] }"#,
        )
        .unwrap();
        std::fs::write(root.join("incoming/textures/albedo.png"), b"png").unwrap();

        import(
            &root,
            &source,
            &[("gltfDependencies".to_owned(), "false".to_owned())],
        )
        .unwrap();
        assert!(!root.join("assets/textures/albedo.png").exists());

        // The default copies the referenced image.
        import(&root, &source, &[]).unwrap();
        assert!(root.join("assets/textures/albedo.png").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exporting_a_texture_round_trips_its_pixels() {
        let (root, _runtime) = temp_project("texture-export");
        let source = root.join("in.png");
        image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255]))
            .save(&source)
            .unwrap();
        let output = root.join("out.png");
        export_texture(&source, &output).unwrap();
        let read = image::open(&output).unwrap().to_rgba8();
        assert_eq!(read.dimensions(), (3, 2));
        assert_eq!(read.get_pixel(1, 1).0, [10, 20, 30, 255]);
        // A file that is not a texture fails with a message, not a panic.
        let broken = root.join("broken.png");
        std::fs::write(&broken, b"nope").unwrap();
        assert!(export_texture(&broken, &root.join("x.png")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn landscape_job_extracts_terrain_camera_sun_and_water() {
        use vela_scene::{
            CameraComponent, Component, LightComponent, LightType, MeshComponent, PrimitiveKind,
            Transform, WaterVolumeComponent,
        };
        let mut scene = Scene::default();
        let terrain = scene.create_entity("Island");
        scene
            .add_component(
                terrain,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Terrain,
                    terrain_seed: Some(42),
                    ..MeshComponent::default()
                }),
            )
            .unwrap();
        scene
            .add_component(
                terrain,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(10.0, 1.0, 20.0),
                    scale: glam::Vec3::new(100.0, 50.0, 100.0),
                    ..Default::default()
                }),
            )
            .unwrap();
        scene
            .add_component(
                terrain,
                Component::WaterVolume(WaterVolumeComponent {
                    level: 3.5,
                    ..Default::default()
                }),
            )
            .unwrap();
        let camera = scene.create_entity("Camera");
        scene
            .add_component(camera, Component::Camera(CameraComponent::default()))
            .unwrap();
        scene
            .add_component(
                camera,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(0.0, 40.0, 160.0),
                    ..Default::default()
                }),
            )
            .unwrap();
        let sun = scene.create_entity("Sun");
        scene
            .add_component(
                sun,
                Component::Light(LightComponent {
                    light_type: LightType::Directional,
                    intensity: 2.0,
                    ..Default::default()
                }),
            )
            .unwrap();

        let job = landscape_job(&scene, 64, 48).unwrap();
        assert_eq!(job.width, 64);
        assert_eq!(job.terrain.params.seed, 42);
        assert_eq!(job.terrain.center, [10.0, 1.0, 20.0]);
        assert_eq!(job.terrain.scale, [200.0, 50.0, 200.0]);
        assert_eq!(job.water_level, Some(3.5));
        assert_eq!(job.camera_position, [0.0, 40.0, 160.0]);
        assert!(job.sun_color.iter().all(|v| *v > 0.0));

        let mut no_terrain = Scene::default();
        no_terrain.create_entity("Empty");
        assert!(landscape_job(&no_terrain, 64, 48).is_err());
    }

    #[test]
    fn export_copies_project_runtime_and_report() {
        let (root, runtime) = temp_project("happy");
        // The editor's local cache must not ship.
        std::fs::create_dir_all(root.join(".vela")).unwrap();
        std::fs::write(root.join(".vela/filesystem_cache.json"), b"{}").unwrap();
        let output = root.parent().unwrap().join(format!(
            "cubes-export-out-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let report = export_project(&root, &output, &runtime).unwrap();
        assert!(report.files >= 2, "manifest and scene at least");
        assert!(output.join("project.vela.json").is_file());
        assert!(output.join(runtime.file_name().unwrap()).is_file());
        assert!(
            !output.join(".vela").exists(),
            "the local editor cache is not shipped"
        );
        let report_json: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(output.join("export-report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(report_json["project"], "Export Test");
        assert!(report_json["files"].as_u64().unwrap() >= 2);
        let _ = std::fs::remove_dir_all(&output);
        let _ = std::fs::remove_file(&runtime);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn export_refuses_output_inside_the_project_and_missing_runtime() {
        let (root, runtime) = temp_project("guarded");
        let inside = root.join("builds").join("out");
        assert!(export_project(&root, &inside, &runtime).is_err());
        assert!(
            !inside.exists(),
            "nothing may be created inside the project"
        );

        let outside = root.parent().unwrap().join(format!(
            "cubes-export-missing-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let missing = root.join("no-such-runtime.exe");
        assert!(export_project(&root, &outside, &missing).is_err());
        assert!(!outside.exists(), "a refused export must not create output");
        let _ = std::fs::remove_file(&runtime);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn intent_scene_file(root: &std::path::Path) -> PathBuf {
        let project = Project::open(root).unwrap();
        project
            .paths()
            .resolve_existing(&project.manifest().main_scene)
            .unwrap()
    }

    #[test]
    fn terrain_export_writes_a_parseable_obj() {
        let root = std::env::temp_dir().join(format!(
            "cubes-terrain-export-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = Project::create(&root, "Terrain Export").unwrap();
        let mut storage = vela_scene::TerrainStorage::new(1.0, 1.0, 0.0);
        for x in 0..8 {
            for z in 0..8 {
                storage.set_vertex(x, z, 0.5);
            }
        }
        vela_scene::TerrainComponent {
            source: "vela://assets/terrain".to_owned(),
            ..Default::default()
        }
        .save_storage(project.paths(), &storage)
        .unwrap();
        let output = root.join("exports").join("terrain.obj");
        terrain_export(&root, &output, "vela://assets/terrain", 0).unwrap();
        let text = std::fs::read_to_string(&output).unwrap();
        let parsed = vela_renderer::parse_obj(&text, &output).unwrap();
        // One full region surface at LOD 0, skirts compacted away.
        let side = vela_scene::TERRAIN_REGION_CELLS + 1;
        assert_eq!(parsed.data.vertices.len(), (side * side) as usize);
        assert_eq!(
            parsed.data.indices.len(),
            (vela_scene::TERRAIN_REGION_CELLS * vela_scene::TERRAIN_REGION_CELLS * 6) as usize
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn terrain_import_writes_region_files_and_attaches_the_component() {
        let root = std::env::temp_dir().join(format!(
            "cubes-terrain-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = Project::create(&root, "Terrain Import").unwrap();
        let scene_path = project
            .paths()
            .resolve_for_write(&project.manifest().main_scene)
            .unwrap();
        Scene::starter_scene().save(&scene_path).unwrap();

        let image_path = root.join("height.png");
        let mut map = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::new(32, 32);
        for (x, y, pixel) in map.enumerate_pixels_mut() {
            *pixel = image::Luma([((x * 500 + y * 7) % 65536) as u16]);
        }
        map.save(&image_path).unwrap();

        terrain_import(
            &root,
            &image_path,
            "vela://assets/terrain",
            1.0,
            10.0,
            0.0,
            None,
        )
        .unwrap();
        // A second run updates the same entity instead of piling up more.
        terrain_import(
            &root,
            &image_path,
            "vela://assets/terrain",
            1.0,
            10.0,
            0.0,
            None,
        )
        .unwrap();

        let project = Project::open(&root).unwrap();
        let scene = Scene::load(
            project
                .paths()
                .resolve_existing(&project.manifest().main_scene)
                .unwrap(),
        )
        .unwrap();
        let terrains: Vec<_> = scene
            .entities
            .values()
            .filter_map(
                |entity| match entity.components.get(&vela_scene::ComponentKind::Terrain) {
                    Some(vela_scene::Component::Terrain(terrain)) => Some(terrain.clone()),
                    _ => None,
                },
            )
            .collect();
        assert_eq!(terrains.len(), 1, "one terrain entity after two imports");
        let storage = terrains[0].load_storage(project.paths()).unwrap();
        assert_eq!(storage.region_count(), 1);
        // The 32x32 PNG covers half a region; the imported height at vertex
        // (5, 3) is the 16-bit value of the source pixel.
        let expected = (5 * 500 + 3 * 7) as u16;
        let actual = vela_scene::height_to_u16(storage.sample_height(5.0, 3.0));
        assert!(
            (actual as i32 - expected as i32).abs() <= 1,
            "{actual} vs {expected}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn intent_subcommands_parse_the_mcp_parameter_names() {
        // CLI/MCP parity: these flag names are the kebab-case spellings of
        // the MCP parameters seed/preset/terrainSizeMeters/
        // terrainResolution/terrainIsland/mountainHeightMeters/dryRun.
        let cli = Cli::try_parse_from([
            "cubes",
            "create-world",
            "proj",
            "--seed",
            "7",
            "--preset",
            "Retro Dark Fantasy",
            "--terrain-size-meters",
            "300",
            "--terrain-resolution",
            "32",
            "--terrain-island=false",
            "--mountain-height-meters",
            "45",
            "--dry-run",
        ])
        .unwrap();
        match cli.command {
            Command::CreateWorld {
                project,
                seed,
                preset,
                terrain_size_meters,
                terrain_resolution,
                terrain_island,
                mountain_height_meters,
                dry_run,
            } => {
                assert_eq!(project, PathBuf::from("proj"));
                assert_eq!(seed, Some(7));
                assert_eq!(preset.as_deref(), Some("Retro Dark Fantasy"));
                assert_eq!(terrain_size_meters, Some(300.0));
                assert_eq!(terrain_resolution, Some(32));
                assert_eq!(terrain_island, Some(false));
                assert_eq!(mountain_height_meters, Some(45.0));
                assert!(dry_run);
            }
            other => panic!("expected create-world, got {other:?}"),
        }

        let cli =
            Cli::try_parse_from(["cubes", "create-world", "proj", "--terrain-island"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::CreateWorld {
                terrain_island: Some(true),
                ..
            }
        ));

        let cli = Cli::try_parse_from([
            "cubes",
            "place-village",
            "proj",
            "--seed",
            "3",
            "--house-count",
            "4",
            "--radius-meters",
            "30",
            "--terrain-entity-id",
            "9",
            "--center-x",
            "1.5",
            "--center-z",
            "-2",
            "--dry-run",
        ])
        .unwrap();
        match cli.command {
            Command::PlaceVillage {
                seed,
                house_count,
                radius_meters,
                terrain_entity_id,
                center_x,
                center_z,
                dry_run,
                ..
            } => {
                assert_eq!(seed, Some(3));
                assert_eq!(house_count, Some(4));
                assert_eq!(radius_meters, Some(30.0));
                assert_eq!(terrain_entity_id, Some(9));
                assert_eq!(center_x, Some(1.5));
                assert_eq!(center_z, Some(-2.0));
                assert!(dry_run);
            }
            other => panic!("expected place-village, got {other:?}"),
        }

        let cli =
            Cli::try_parse_from(["cubes", "set-mood", "proj", "--mood", "dark-fantasy"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::SetMood {
                mood,
                dry_run: false,
                ..
            } if mood == "dark-fantasy"
        ));
        assert!(
            Cli::try_parse_from(["cubes", "set-mood", "proj"]).is_err(),
            "set-mood without --mood must be rejected by the parser"
        );
    }

    #[test]
    fn agent_guide_mentions_every_mcp_tool_and_intent_cli_op() {
        // Expected MCP tool names, defined once here. Keep in sync with
        // the Tool::new(...) registry in `list_tools` (and the `call_tool`
        // dispatch) in crates/vela-mcp/src/server.rs. The scan below
        // re-reads that registry from source and fails if this list and
        // server.rs drift apart; the contains checks then fail if the
        // guide (docs/AGENT_GUIDE.md, include_str!'d as AGENT_GUIDE)
        // drifts from either list.
        const EXPECTED_MCP_TOOLS: &[&str] = &[
            "vela_hardware",
            "vela_project_info",
            "vela_list_entities",
            "vela_get_entity",
            "vela_list_assets",
            "vela_read_asset",
            "vela_create_entity",
            "vela_scatter_trees",
            "vela_instantiate_prefab",
            "vela_erode_terrain",
            "vela_apply_preset",
            "vela_scatter_rocks",
            "vela_generate_terrain",
            "vela_create_world",
            "vela_place_village",
            "vela_set_mood",
        ];
        // Intent Layer CLI subcommands (Command::CreateWorld /
        // PlaceVillage / SetMood above; ops in vela-scene intent.rs).
        const INTENT_CLI_OPS: &[&str] = &["create-world", "place-village", "set-mood"];

        assert!(
            AGENT_GUIDE.starts_with("# CUBES agent guide"),
            "guide should start with its title line"
        );
        let cli = Cli::try_parse_from(["cubes", "agent-guide"]).unwrap();
        assert!(matches!(cli.command, Command::AgentGuide));

        let server_src = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/vela-mcp/src/server.rs"),
        )
        .expect("vela-mcp server.rs should be readable from the vela-cli manifest dir");
        let mut scanned: Vec<&str> = Vec::new();
        let mut rest = server_src.as_str();
        while let Some(idx) = rest.find("Tool::new(") {
            let after = &rest[idx + "Tool::new(".len()..];
            let Some(start) = after.find('"') else { break };
            let Some(end_rel) = after[start + 1..].find('"') else {
                break;
            };
            scanned.push(&after[start + 1..start + 1 + end_rel]);
            rest = &after[start + 1 + end_rel..];
        }
        assert_eq!(
            scanned, EXPECTED_MCP_TOOLS,
            "MCP tool registry in crates/vela-mcp/src/server.rs drifted from \
             EXPECTED_MCP_TOOLS in this test (and therefore from AGENT_GUIDE.md)"
        );

        for tool in EXPECTED_MCP_TOOLS {
            assert!(
                AGENT_GUIDE.contains(tool),
                "AGENT_GUIDE.md must mention MCP tool {tool}"
            );
        }
        for op in INTENT_CLI_OPS {
            assert!(
                AGENT_GUIDE.contains(op),
                "AGENT_GUIDE.md must mention Intent CLI subcommand {op}"
            );
        }
    }

    #[test]
    fn intent_dry_runs_leave_the_scene_file_byte_identical() {
        let (root, runtime) = temp_project("intent-dry");
        let scene_file = intent_scene_file(&root);
        let before = std::fs::read(&scene_file).unwrap();

        let summary = create_world_command(
            &root,
            &vela_scene::CreateWorldParams {
                preset: Some("Retro Dark Fantasy".to_owned()),
                ..vela_scene::CreateWorldParams::default()
            },
            true,
        )
        .unwrap();
        assert!(summary.dry_run && !summary.applied && !summary.saved);
        assert_eq!(summary.entities_created, 1);
        assert_eq!(std::fs::read(&scene_file).unwrap(), before);

        let summary = set_mood_command(
            &root,
            &vela_scene::SetMoodParams {
                mood: "retro".to_owned(),
            },
            true,
        )
        .unwrap();
        assert_eq!(summary.details["preset"], "Retro Dark Fantasy");
        assert_eq!(std::fs::read(&scene_file).unwrap(), before);

        let summary = place_village_command(
            &root,
            &vela_scene::PlaceVillageParams {
                house_count: 3,
                ..vela_scene::PlaceVillageParams::default()
            },
            true,
        )
        .unwrap();
        assert_eq!(summary.entities_after, summary.entities_before + 1 + 3 * 8);
        assert_eq!(std::fs::read(&scene_file).unwrap(), before);

        let _ = std::fs::remove_file(&runtime);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn intent_real_runs_apply_through_the_scene_save_path() {
        let (root, runtime) = temp_project("intent-real");
        let scene_file = intent_scene_file(&root);
        let before = std::fs::read(&scene_file).unwrap();

        let summary = create_world_command(
            &root,
            &vela_scene::CreateWorldParams {
                preset: Some("Emerald Horizons".to_owned()),
                ..vela_scene::CreateWorldParams::default()
            },
            false,
        )
        .unwrap();
        assert!(summary.saved && summary.applied);
        assert_ne!(std::fs::read(&scene_file).unwrap(), before);

        let scene = Scene::load(&scene_file).unwrap();
        assert!(
            scene
                .entities
                .values()
                .any(|entity| entity.name == vela_scene::WORLD_TERRAIN_NAME)
        );
        assert_eq!(
            scene.environment,
            vela_scene::artistic_preset("Emerald Horizons")
        );

        let summary = set_mood_command(
            &root,
            &vela_scene::SetMoodParams {
                mood: "dark-fantasy".to_owned(),
            },
            false,
        )
        .unwrap();
        assert_eq!(summary.details["preset"], "Retro Dark Fantasy");
        let scene = Scene::load(&scene_file).unwrap();
        assert_eq!(
            scene.environment,
            vela_scene::artistic_preset("Retro Dark Fantasy")
        );

        let summary = place_village_command(
            &root,
            &vela_scene::PlaceVillageParams {
                house_count: 2,
                ..vela_scene::PlaceVillageParams::default()
            },
            false,
        )
        .unwrap();
        assert!(summary.saved);
        let scene = Scene::load(&scene_file).unwrap();
        let village = scene
            .entities
            .values()
            .find(|entity| entity.name == vela_scene::VILLAGE_NAME)
            .expect("village root saved");
        let houses = scene
            .entities
            .values()
            .filter(|entity| entity.parent == Some(village.id))
            .count();
        assert_eq!(houses, 2);

        // Invalid parameters are rejected and the file is untouched.
        let settled = std::fs::read(&scene_file).unwrap();
        assert!(
            create_world_command(
                &root,
                &vela_scene::CreateWorldParams {
                    preset: Some("No Such Place".to_owned()),
                    ..vela_scene::CreateWorldParams::default()
                },
                false,
            )
            .is_err()
        );
        assert!(
            place_village_command(
                &root,
                &vela_scene::PlaceVillageParams {
                    house_count: 64,
                    radius_m: 10.0,
                    ..vela_scene::PlaceVillageParams::default()
                },
                false,
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&scene_file).unwrap(), settled);

        let _ = std::fs::remove_file(&runtime);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn render_scene_subcommand_parses_its_flags() {
        // Documented form: positional output PNG.
        let cli = Cli::try_parse_from([
            "cubes",
            "render-scene",
            "proj",
            "out.png",
            "--width",
            "640",
            "--samples",
            "8",
            "--seed",
            "3",
        ])
        .unwrap();
        match cli.command {
            Command::RenderScene {
                path,
                output,
                output_flag,
                width,
                height,
                samples,
                seed,
                camera_position,
                camera_target,
                fov_degrees,
                bounce_samples,
                gi_samples,
            } => {
                assert_eq!(path, PathBuf::from("proj"));
                assert_eq!(output, Some(PathBuf::from("out.png")));
                assert_eq!(output_flag, None);
                assert_eq!(width, 640);
                assert_eq!(height, 720);
                assert_eq!(samples, Some(8));
                assert_eq!(seed, Some(3));
                assert_eq!(camera_position, None);
                assert_eq!(camera_target, None);
                assert_eq!(fov_degrees, None);
                assert_eq!(bounce_samples, None);
                assert_eq!(gi_samples, None);
                assert_eq!(
                    resolve_render_output(output, output_flag),
                    Some(PathBuf::from("out.png"))
                );
            }
            other => panic!("expected render-scene, got {other:?}"),
        }

        // render-land's `--output` form parses too, and wins over the
        // positional path when both are supplied.
        let cli = Cli::try_parse_from([
            "cubes",
            "render-scene",
            "proj",
            "positional.png",
            "--output",
            "flag.png",
        ])
        .unwrap();
        match cli.command {
            Command::RenderScene {
                output,
                output_flag,
                ..
            } => {
                assert_eq!(
                    resolve_render_output(output, output_flag),
                    Some(PathBuf::from("flag.png"))
                );
            }
            other => panic!("expected render-scene, got {other:?}"),
        }
        assert_eq!(resolve_render_output(None, None), None);

        // Stage-2 camera override + bounce flags, in the runtime's
        // `x,y,z` grammar (negative components included).
        let cli = Cli::try_parse_from([
            "cubes",
            "render-scene",
            "proj",
            "out.png",
            "--camera-position",
            "-38,6,62",
            "--camera-target",
            "5,18,-80",
            "--fov-degrees",
            "38",
            "--bounce-samples",
            "0",
        ])
        .unwrap();
        match cli.command {
            Command::RenderScene {
                camera_position,
                camera_target,
                fov_degrees,
                bounce_samples,
                ..
            } => {
                assert_eq!(camera_position, Some([-38.0, 6.0, 62.0]));
                assert_eq!(camera_target, Some([5.0, 18.0, -80.0]));
                assert_eq!(fov_degrees, Some(38.0));
                assert_eq!(bounce_samples, Some(0));
            }
            other => panic!("expected render-scene, got {other:?}"),
        }
        // Malformed xyz / non-positive FOV are usage errors at parse time.
        assert!(
            Cli::try_parse_from([
                "cubes",
                "render-scene",
                "proj",
                "out.png",
                "--camera-position",
                "1,2",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "cubes",
                "render-scene",
                "proj",
                "out.png",
                "--fov-degrees",
                "-5",
            ])
            .is_err()
        );
    }

    #[test]
    fn render_scene_writes_a_png_from_a_project() {
        // The starter scene (camera, sun, cube, ground plane) rendered at
        // tiny size through the real mesh builders: a PNG signature and a
        // non-uniform image prove geometry reached the CPU renderer.
        let (root, runtime) = temp_project("render-scene");
        let output = root.parent().unwrap().join(format!(
            "cubes-render-scene-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        render_scene_project(
            &root,
            &output,
            64,
            36,
            Some(1),
            Some(0),
            &RenderSceneOverrides::default(),
        )
        .unwrap();
        let bytes = std::fs::read(&output).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "output must be a PNG");
        // A uniform image would mean the cube/ground never rendered.
        let varied = bytes.windows(2).any(|pair| pair[0] != pair[1]);
        assert!(varied, "rendered PNG should not be a flat fill");
        let _ = std::fs::remove_file(&output);
        let _ = std::fs::remove_file(&runtime);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn render_output_path(root: &std::path::Path, label: &str) -> PathBuf {
        root.parent().unwrap().join(format!(
            "cubes-{label}-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn render_scene_camera_override_changes_the_picture() {
        let (root, runtime) = temp_project("render-scene-camera");
        let default_output = render_output_path(&root, "render-scene-default");
        render_scene_project(
            &root,
            &default_output,
            64,
            36,
            Some(1),
            Some(0),
            &RenderSceneOverrides::default(),
        )
        .unwrap();
        let default_pixels = image::open(&default_output).unwrap().to_rgba8().into_raw();

        // A camera on the far side of the starter scene looking back at
        // the cube must produce a different picture.
        let override_output = render_output_path(&root, "render-scene-override");
        let overrides = RenderSceneOverrides {
            camera_position: Some([-25.0, 18.0, 30.0]),
            camera_target: Some([0.0, 1.0, 0.0]),
            fov_degrees: Some(38.0),
            bounce_samples: Some(0),
            gi_samples: None,
        };
        render_scene_project(
            &root,
            &override_output,
            64,
            36,
            Some(1),
            Some(0),
            &overrides,
        )
        .unwrap();
        let override_pixels = image::open(&override_output).unwrap().to_rgba8().into_raw();
        assert_ne!(
            default_pixels, override_pixels,
            "camera override must change the rendered pixels"
        );

        // An unpaired position is rejected rather than silently ignored.
        let unpaired = RenderSceneOverrides {
            camera_position: Some([1.0, 2.0, 3.0]),
            ..RenderSceneOverrides::default()
        };
        assert!(
            render_scene_project(&root, &override_output, 64, 36, Some(1), Some(0), &unpaired)
                .is_err(),
            "position without target must be an error"
        );

        let _ = std::fs::remove_file(&default_output);
        let _ = std::fs::remove_file(&override_output);
        let _ = std::fs::remove_file(&runtime);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn render_scene_samples_the_village_textures() {
        // End-to-end smoke over the Dark Fantasy Village showcase: its
        // authored stone/timber/plaster/shingle PNG sets must decode and
        // sample (textured_materials_sampled > 0) at proof size with one
        // bounce ray, inside a modest CPU budget.
        let village =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../projects/Dark Fantasy Village");
        assert!(
            village.join("project.vela.json").exists(),
            "village showcase missing at {village:?}"
        );
        let output = std::env::temp_dir().join(format!(
            "cubes-village-smoke-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let started = std::time::Instant::now();
        let stats = render_scene_project(
            &village,
            &output,
            160,
            90,
            Some(1),
            Some(0),
            &RenderSceneOverrides {
                bounce_samples: Some(1),
                ..RenderSceneOverrides::default()
            },
        )
        .unwrap();
        let elapsed = started.elapsed();
        let bytes = std::fs::read(&output).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "output must be a PNG");
        eprintln!(
            "village smoke: {} triangles, {} textured materials sampled, {} ignored, \
             {} triangles without UVs, {:?}",
            stats.triangles,
            stats.textured_materials_sampled,
            stats.textured_materials_ignored,
            stats.triangles_without_uvs,
            elapsed
        );
        assert!(
            stats.triangles > 0,
            "village geometry must reach the snapshot"
        );
        assert!(
            stats.textured_materials_sampled > 0,
            "village textures must actually sample, got {stats:?}"
        );
        let _ = std::fs::remove_file(&output);
    }
}
