#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod commands;
mod cull;
mod design;
mod hierarchy;
mod properties;
mod state;
mod ui;

use anyhow::{Context, Result};
use app::EditorApplication;
use state::Workspace;
use std::path::PathBuf;
use winit::event_loop::EventLoop;

fn main() {
    // First, before anything can fail silently: with panic="abort" an
    // unhooked panic is a silent 0xc0000409 (docs/evidence/crash-0xc0000409-investigation.md).
    vela_core::panic_log::install_panic_log("vela-editor");
    if let Err(error) = run() {
        let message = format!("CUBES Editor could not start:\n\n{error:#}");
        log::error!("{message}");
        show_startup_error(&message);
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let event_loop = EventLoop::new().context("winit event loop could not be created")?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);

    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let options = app::EditorOptions {
        project_path: parse_project_argument(arguments.iter().cloned()),
        auto_play: arguments.iter().any(|value| value == "--play"),
        capture: parse_capture_argument(&arguments),
        // --software allows the software adapter on a machine without a GPU.
        software: arguments.iter().any(|value| value == "--software"),
        window_size: parse_window_size(&arguments),
        workspace: parse_workspace_argument(&arguments),
        bottom_tab: parse_bottom_tab_argument(&arguments),
        inspector_tab: parse_inspector_tab_argument(&arguments),
        fullscreen: arguments.iter().any(|value| value == "--fullscreen"),
        ui_scale: parse_ui_scale_argument(&arguments),
        use_scene_camera: arguments.iter().any(|value| value == "--use-scene-camera"),
        asset_dir: parse_asset_dir_argument(&arguments),
        ui_gesture: parse_ui_gesture_argument(&arguments),
    };
    let mut application = EditorApplication::new(options);
    event_loop.run_app(&mut application)?;
    if let Some(error) = application.take_error() {
        return Err(error);
    }
    Ok(())
}

fn show_startup_error(message: &str) {
    eprintln!("{message}");
    #[cfg(all(target_os = "windows", not(debug_assertions)))]
    show_windows_error_dialog(message);
}

#[cfg(all(target_os = "windows", not(debug_assertions)))]
fn show_windows_error_dialog(message: &str) {
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            window: *mut c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }

    let text = message
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let caption = "CUBES Editor"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let _ = unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10) };
}

fn parse_project_argument(arguments: impl Iterator<Item = String>) -> Option<PathBuf> {
    let arguments: Vec<String> = arguments.collect();
    let mut index = 0;
    while index < arguments.len() {
        let argument = &arguments[index];
        if argument == "--project" || argument == "-p" {
            // Windows splits unquoted paths with spaces into several argv entries. Rejoin all
            // following non-flag tokens so "Emerald Horizons" still opens reliably.
            let mut parts = Vec::new();
            index += 1;
            while index < arguments.len() && !arguments[index].starts_with("--") {
                parts.push(arguments[index].clone());
                index += 1;
            }
            if parts.is_empty() {
                return None;
            }
            return Some(PathBuf::from(parts.join(" ")));
        }
        if let Some(path) = argument.strip_prefix("--project=") {
            return Some(PathBuf::from(path));
        }
        index += 1;
    }
    None
}

/// Parses `--inspector-tab <object|world|history>`: the inspector tab
/// selected after the project opens.
fn parse_inspector_tab_argument(arguments: &[String]) -> Option<vela_core::InspectorDockTab> {
    use vela_core::InspectorDockTab;
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        if argument == "--inspector-tab" {
            return match iter.next()?.to_ascii_lowercase().as_str() {
                "object" => Some(InspectorDockTab::Object),
                "world" => Some(InspectorDockTab::World),
                "history" => Some(InspectorDockTab::History),
                _ => None,
            };
        }
    }
    None
}

/// Parses `--ui-scale <factor>`: overrides the editor's UI scale (DPI testing).
fn parse_ui_scale_argument(arguments: &[String]) -> Option<f32> {
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        if argument == "--ui-scale" {
            return iter.next().and_then(|value| value.parse::<f32>().ok());
        }
    }
    None
}

/// Parses `--bottom-tab <assets|console|profiler|animation|script|debugger|renders|terrain>`:
/// the bottom dock tab selected after the project opens.
fn parse_bottom_tab_argument(arguments: &[String]) -> Option<vela_core::BottomDockTab> {
    use vela_core::BottomDockTab;
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        if argument == "--bottom-tab" {
            return match iter.next()?.to_ascii_lowercase().as_str() {
                "assets" => Some(BottomDockTab::Assets),
                "console" => Some(BottomDockTab::Console),
                "profiler" => Some(BottomDockTab::Profiler),
                "animation" => Some(BottomDockTab::Animation),
                "script" => Some(BottomDockTab::Script),
                "debugger" => Some(BottomDockTab::Debugger),
                "renders" => Some(BottomDockTab::Renders),
                "terrain" => Some(BottomDockTab::Terrain),
                _ => None,
            };
        }
    }
    None
}

/// Parses `--workspace <studio|world-lab|render-lab|game-studio>`: the
/// workspace applied after the project opens (captures and tests).
fn parse_workspace_argument(arguments: &[String]) -> Option<Workspace> {
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        if argument == "--workspace" {
            return match iter.next()?.to_ascii_lowercase().replace('_', "-").as_str() {
                "studio" => Some(Workspace::Studio),
                "world-lab" | "worldlab" => Some(Workspace::WorldLab),
                "render-lab" | "renderlab" => Some(Workspace::RenderLab),
                "game-studio" | "gamestudio" => Some(Workspace::GameStudio),
                _ => None,
            };
        }
    }
    None
}

/// Parses `--window-size WxH` (logical points), overriding the default
/// 1280x720 window - how the layout is tested at other resolutions.
fn parse_window_size(arguments: &[String]) -> Option<(f32, f32)> {
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        if argument == "--window-size" {
            let (width, height) = iter.next()?.split_once('x')?;
            let width: f32 = width.parse().ok()?;
            let height: f32 = height.parse().ok()?;
            if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
                return Some((width, height));
            }
            return None;
        }
    }
    None
}

/// Parses `--asset-dir <res:// folder>`: opens the asset browser in a specific
/// project folder (without the `res://` prefix) for automated captures.
fn parse_asset_dir_argument(arguments: &[String]) -> Option<String> {
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        if argument == "--asset-dir" {
            let path = iter.next()?.trim_start_matches("res://");
            if !path.is_empty() {
                return Some(path.to_owned());
            }
            return None;
        }
    }
    None
}

/// Parses `--ui-gesture <double-click|drag>:<res path>`: an in-process pointer
/// gesture injected into the live editor after the named asset card is on
/// screen, for focus-independent capture verification.
fn parse_ui_gesture_argument(arguments: &[String]) -> Option<app::UiGesture> {
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        if argument == "--ui-gesture" {
            let spec = iter.next()?;
            let (kind, path) = spec.split_once(':')?;
            let path = path.trim_start_matches("res://").trim();
            if path.is_empty() {
                return None;
            }
            return match kind.to_ascii_lowercase().replace('_', "-").as_str() {
                "double-click" => Some(app::UiGesture::DoubleClick(path.to_owned())),
                "drag" | "drag-viewport" => Some(app::UiGesture::DragToViewport(path.to_owned())),
                _ => None,
            };
        }
    }
    None
}

/// Parses `--capture <path> [--capture-frames N]`: an offscreen capture run
/// that renders N frames (default 3), writes the PNG and exits.
fn parse_capture_argument(arguments: &[String]) -> Option<(PathBuf, u32)> {
    let mut path = None;
    let mut frames = 3_u32;
    let mut index = 0;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--capture" => {
                path = arguments.get(index + 1).map(PathBuf::from);
                index += 1;
            }
            "--capture-frames" => {
                if let Some(value) = arguments
                    .get(index + 1)
                    .and_then(|value| value.parse().ok())
                {
                    frames = value;
                }
                index += 1;
            }
            _ => {}
        }
        index += 1;
    }
    path.map(|path| (path, frames.max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn the_asset_dir_argument_parses() {
        assert_eq!(
            parse_asset_dir_argument(&arguments(&[
                "--asset-dir",
                "assets/imported/polyhaven/models"
            ])),
            Some("assets/imported/polyhaven/models".to_owned())
        );
        assert_eq!(
            parse_asset_dir_argument(&arguments(&["--asset-dir", "res://assets"])),
            Some("assets".to_owned())
        );
        assert_eq!(parse_asset_dir_argument(&arguments(&["--asset-dir"])), None);
        assert_eq!(parse_asset_dir_argument(&arguments(&[])), None);
    }

    #[test]
    fn the_ui_gesture_argument_parses() {
        assert_eq!(
            parse_ui_gesture_argument(&arguments(&[
                "--ui-gesture",
                "double-click:res://assets/models"
            ])),
            Some(app::UiGesture::DoubleClick("assets/models".to_owned()))
        );
        assert_eq!(
            parse_ui_gesture_argument(&arguments(&["--ui-gesture", "drag:assets/hero.glb"])),
            Some(app::UiGesture::DragToViewport("assets/hero.glb".to_owned()))
        );
        assert_eq!(
            parse_ui_gesture_argument(&arguments(&["--ui-gesture", "drag-viewport:assets/a.glb"])),
            Some(app::UiGesture::DragToViewport("assets/a.glb".to_owned()))
        );
        assert_eq!(
            parse_ui_gesture_argument(&arguments(&["--ui-gesture", "tap:assets"])),
            None
        );
        assert_eq!(
            parse_ui_gesture_argument(&arguments(&["--ui-gesture", "drag:"])),
            None
        );
        assert_eq!(
            parse_ui_gesture_argument(&arguments(&["--ui-gesture"])),
            None
        );
        assert_eq!(parse_ui_gesture_argument(&arguments(&[])), None);
    }

    #[test]
    fn the_capture_arguments_parse() {
        assert_eq!(
            parse_capture_argument(&arguments(&[
                "--capture",
                "shot.png",
                "--capture-frames",
                "5"
            ])),
            Some((PathBuf::from("shot.png"), 5))
        );
        // The frame count defaults to three and clamps to one.
        assert_eq!(
            parse_capture_argument(&arguments(&["--capture", "shot.png"])),
            Some((PathBuf::from("shot.png"), 3))
        );
        assert_eq!(
            parse_capture_argument(&arguments(&[
                "--capture",
                "shot.png",
                "--capture-frames",
                "0"
            ])),
            Some((PathBuf::from("shot.png"), 1))
        );
        // No path, no capture.
        assert_eq!(
            parse_capture_argument(&arguments(&["--capture-frames", "5"])),
            None
        );
    }
}
