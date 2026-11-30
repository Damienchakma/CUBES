#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod commands;
mod design;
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
    let mut arguments = arguments.peekable();
    while let Some(argument) = arguments.next() {
        if argument == "--project" || argument == "-p" {
            return arguments.next().map(PathBuf::from);
        }
        if let Some(path) = argument.strip_prefix("--project=") {
            return Some(PathBuf::from(path));
        }
    }
    None
}
