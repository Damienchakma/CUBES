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
use std::path::PathBuf;
use winit::event_loop::EventLoop;

fn main() {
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
    let project_path = parse_project_argument(arguments.iter().cloned());
    let auto_play = arguments.iter().any(|value| value == "--play");
    let mut application = EditorApplication::new(project_path, auto_play);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_argument_joins_paths_with_spaces() {
        let args = vec![
            "--project".to_owned(),
            "C:\\Users\\damie\\CUBES\\projects\\Emerald".to_owned(),
            "Horizons".to_owned(),
            "--play".to_owned(),
        ];
        let path = parse_project_argument(args.into_iter()).expect("project argument");
        assert!(path.to_string_lossy().ends_with("Emerald Horizons"));
    }

    #[test]
    fn project_argument_accepts_equals_form() {
        let path =
            parse_project_argument(vec!["--project=C:\\Projects\\My Game".to_owned()].into_iter())
                .expect("project argument");
        assert_eq!(path.to_string_lossy(), "C:\\Projects\\My Game");
    }
}
