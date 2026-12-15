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
    // First, before anything can fail silently: with panic="abort" an
    // unhooked panic is a silent 0xc0000409 (docs/evidence/crash-0xc0000409-investigation.md).
    install_panic_log("vela-editor");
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

// --- Panic diagnostics -------------------------------------------------------
// With the workspace release profile's `panic = "abort"`, an unhooked panic
// in these GUI binaries aborts as a silent `0xc0000409` fastfail (sub-code 7)
// with no diagnostics: stderr is invisible and nothing is written to disk
// (see docs/evidence/crash-0xc0000409-investigation.md). This hook persists
// the panic payload, location and a forced backtrace to
// `<log_dir>/<app>-panic.log` before chaining to the previous hook, so the
// usual stderr reporting still happens. It never suppresses the panic:
// `panic = "abort"` semantics are unchanged. All IO is best-effort
// (`let _ =`): the hook must not panic or change how the process dies.
// Duplicated verbatim in vela-editor and vela-runtime rather than adding a
// new shared crate for one small hook.

/// Installs the panic-to-file hook; call as the first statement in `main`.
/// Only the first call registers a hook (later calls are no-ops); the hook
/// chains to whatever hook was installed before it.
fn install_panic_log(app_name: &'static str) {
    static PANIC_LOG_INSTALLED: std::sync::Once = std::sync::Once::new();
    PANIC_LOG_INSTALLED.call_once(|| {
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let thread = std::thread::current();
            let thread_name = thread.name().unwrap_or("<unnamed>");
            let thread_id = format!("{:?}", thread.id());
            let timestamp = {
                let now = std::time::SystemTime::now();
                let unix_seconds = match now.duration_since(std::time::UNIX_EPOCH) {
                    Ok(duration) => i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
                    Err(error) => i64::try_from(error.duration().as_secs())
                        .map(|secs| -secs)
                        .unwrap_or(i64::MIN),
                };
                format!(
                    "{} ({now:?}, unix {unix_seconds})",
                    format_unix_timestamp_utc(unix_seconds)
                )
            };
            let location = info
                .location()
                .map(|location| (location.file(), location.line(), location.column()));
            let backtrace = std::backtrace::Backtrace::force_capture().to_string();
            let report = format_panic_report(
                app_name,
                &timestamp,
                thread_name,
                &thread_id,
                panic_message(info.payload()),
                location,
                &backtrace,
            );
            let log_dir = resolve_panic_log_dir();
            let _ = std::fs::create_dir_all(&log_dir);
            let path = log_dir.join(format!("{app_name}-panic.log"));
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                use std::io::Write as _;
                let _ = file.write_all(report.as_bytes());
                let _ = file.write_all(b"\n");
            }
            previous_hook(info);
        }));
    });
}

/// Extracts a human-readable panic payload (`&str`/`String`), falling back
/// to a marker for payloads that carry no message.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.as_str()
    } else {
        "Box<dyn Any>"
    }
}

/// Formats one panic report for the panic log file. Pure: every input is a
/// plain value, so the formatting is unit-testable without a real panic.
fn format_panic_report(
    app_name: &str,
    timestamp: &str,
    thread_name: &str,
    thread_id: &str,
    payload: &str,
    location: Option<(&str, u32, u32)>,
    backtrace: &str,
) -> String {
    let location = match location {
        Some((file, line, column)) => format!("{file}:{line}:{column}"),
        None => "unknown".to_owned(),
    };
    format!(
        "--- CUBES panic: {app_name} ---\n\
         timestamp: {timestamp}\n\
         thread: {thread_name} ({thread_id})\n\
         payload: {payload}\n\
         location: {location}\n\
         backtrace:\n\
         {backtrace}"
    )
}

/// Resolves the panic log directory from the real environment: a non-empty
/// `CUBES_LOG_DIR` wins, then (Windows) `%LOCALAPPDATA%\CUBES\logs`, then
/// `<temp>/cubes/logs`.
fn resolve_panic_log_dir() -> PathBuf {
    resolve_panic_log_dir_with(
        |key: &str| std::env::var_os(key),
        cfg!(target_os = "windows"),
        &std::env::temp_dir(),
    )
}

/// Pure core of [`resolve_panic_log_dir`] with the environment, platform
/// choice and temp dir injected for tests. The Windows branch mirrors the
/// per-user base `EditorPreferences::path` in vela-core already uses
/// (`%LOCALAPPDATA%\cubes\...`); it is reimplemented here (rather than
/// calling into editor preferences) because the runtime has no editor
/// preferences and the fallback deliberately differs.
fn resolve_panic_log_dir_with(
    get_env: impl Fn(&str) -> Option<std::ffi::OsString>,
    use_local_app_data: bool,
    temp_dir: &std::path::Path,
) -> PathBuf {
    let env_dir = |key: &str| -> Option<PathBuf> {
        let value = get_env(key)?;
        if value.to_string_lossy().trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(value))
        }
    };
    if let Some(override_dir) = env_dir("CUBES_LOG_DIR") {
        return override_dir;
    }
    if use_local_app_data && let Some(local_app_data) = env_dir("LOCALAPPDATA") {
        return local_app_data.join("CUBES").join("logs");
    }
    temp_dir.join("cubes").join("logs")
}

/// Formats Unix seconds as UTC `YYYY-MM-DDTHH:MM:SSZ` for the panic log.
/// Small civil-date conversion (Howard Hinnant's algorithm, as used by the
/// editor's `proof_timestamp_name` in state.rs, which the runtime cannot
/// reach) so neither binary needs a date crate just for a log line.
fn format_unix_timestamp_utc(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let seconds_of_day = unix_seconds.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days (proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    if month <= 2 {
        year += 1;
    }
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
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

    #[test]
    fn panic_report_includes_payload_location_thread_and_backtrace() {
        let report = format_panic_report(
            "vela-editor",
            "2023-11-14T22:13:20Z (unix 1700000000)",
            "main",
            "ThreadId(1)",
            "index out of bounds",
            Some(("src/main.rs", 42, 7)),
            "   0: fake frame",
        );
        assert!(report.contains("CUBES panic: vela-editor"), "{report}");
        assert!(
            report.contains("timestamp: 2023-11-14T22:13:20Z"),
            "{report}"
        );
        assert!(report.contains("thread: main (ThreadId(1))"), "{report}");
        assert!(report.contains("payload: index out of bounds"), "{report}");
        assert!(report.contains("location: src/main.rs:42:7"), "{report}");
        assert!(report.contains("fake frame"), "{report}");
    }

    #[test]
    fn panic_report_without_location_says_unknown() {
        let report = format_panic_report(
            "vela-editor",
            "t",
            "<unnamed>",
            "ThreadId(2)",
            "boom",
            None,
            "bt",
        );
        assert!(report.contains("location: unknown"), "{report}");
        assert!(report.contains("payload: boom"), "{report}");
        assert!(report.contains("bt"), "{report}");
    }

    #[test]
    fn panic_message_extracts_str_and_string_payloads() {
        let str_payload: Box<dyn std::any::Any + Send> = Box::new("boom");
        assert_eq!(panic_message(&*str_payload), "boom");
        let string_payload: Box<dyn std::any::Any + Send> = Box::new(String::from("bang"));
        assert_eq!(panic_message(&*string_payload), "bang");
        let other_payload: Box<dyn std::any::Any + Send> = Box::new(42u32);
        assert_eq!(panic_message(&*other_payload), "Box<dyn Any>");
    }

    #[test]
    fn panic_log_timestamp_formats_unix_seconds_as_utc() {
        assert_eq!(format_unix_timestamp_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_unix_timestamp_utc(1_700_000_000),
            "2023-11-14T22:13:20Z"
        );
        assert_eq!(format_unix_timestamp_utc(-1), "1969-12-31T23:59:59Z");
    }

    #[test]
    fn panic_log_dir_prefers_cubes_log_dir_override() {
        let dir = resolve_panic_log_dir_with(
            |key| match key {
                "CUBES_LOG_DIR" => Some(std::ffi::OsString::from("D:/logs/cubes")),
                "LOCALAPPDATA" => Some(std::ffi::OsString::from("C:/Users/x/AppData/Local")),
                _ => None,
            },
            true,
            std::path::Path::new("fake-temp"),
        );
        assert_eq!(dir, PathBuf::from("D:/logs/cubes"));
    }

    #[test]
    fn panic_log_dir_falls_back_to_local_appdata_cubes_logs() {
        let dir = resolve_panic_log_dir_with(
            |key| match key {
                "CUBES_LOG_DIR" => Some(std::ffi::OsString::from("")),
                "LOCALAPPDATA" => Some(std::ffi::OsString::from("C:/Users/x/AppData/Local")),
                _ => None,
            },
            true,
            std::path::Path::new("fake-temp"),
        );
        assert_eq!(dir, PathBuf::from("C:/Users/x/AppData/Local/CUBES/logs"));
    }

    #[test]
    fn panic_log_dir_falls_back_to_temp_under_cubes_logs() {
        let no_env_dir =
            resolve_panic_log_dir_with(|_| None, true, std::path::Path::new("fake-temp"));
        assert_eq!(
            no_env_dir,
            PathBuf::from("fake-temp").join("cubes").join("logs")
        );

        // Without LOCALAPPDATA semantics (non-Windows), the temp fallback is
        // used even when LOCALAPPDATA happens to be set.
        let non_windows_dir = resolve_panic_log_dir_with(
            |key| match key {
                "LOCALAPPDATA" => Some(std::ffi::OsString::from("C:/Users/x/AppData/Local")),
                _ => None,
            },
            false,
            std::path::Path::new("fake-temp"),
        );
        assert_eq!(
            non_windows_dir,
            PathBuf::from("fake-temp").join("cubes").join("logs")
        );
    }
}
