use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use vela_core::Project;
use vela_platform::probe;
use vela_renderer::{BackendPolicy, GpuContext};
use vela_scene::Scene;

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
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Hardware { backend } => hardware(&backend),
        Command::NewProject { path, name } => new_project(&path, &name),
        Command::InspectProject { path } => inspect_project(&path),
        Command::Export { path, output } => export(&path, &output),
        Command::RenderLand {
            path,
            output,
            width,
            height,
        } => render_land(&path, &output, width, height),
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
    }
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
    Ok(())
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
    let job = landscape_job(&scene, width, height)?;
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

    let output_absolute = normalize_absolute(output);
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
    let skipped = ["builds", "target", ".git"];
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
}
