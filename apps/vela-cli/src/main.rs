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
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Hardware { backend } => hardware(&backend),
        Command::NewProject { path, name } => new_project(&path, &name),
        Command::InspectProject { path } => inspect_project(&path),
        Command::Export { path, output } => export(&path, &output),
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
}
