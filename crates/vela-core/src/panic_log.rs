//! Panic-to-file diagnostics shared by every CUBES binary.
//!
//! With the workspace release profile's `panic = "abort"`, an unhooked panic
//! aborts as a silent `0xc0000409` fastfail (sub-code 7) with no diagnostics:
//! stderr is invisible and nothing is written to disk (see
//! `docs/evidence/crash-0xc0000409-investigation.md`). [`install_panic_log`]
//! persists the panic payload, location and a forced backtrace to
//! `<log_dir>/<app>-panic.log` before chaining to the previous hook, so the
//! usual stderr reporting still happens. It never suppresses the panic:
//! `panic = "abort"` semantics are unchanged. All IO is best-effort
//! (`let _ =`): the hook must not panic or change how the process dies.

use std::path::PathBuf;

/// Installs the panic-to-file hook; call as the first statement in `main`.
///
/// Only the first call registers a hook (later calls are no-ops); the hook
/// chains to whatever hook was installed before it.
pub fn install_panic_log(app_name: &'static str) {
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
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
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
pub fn format_panic_report(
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
pub fn resolve_panic_log_dir() -> PathBuf {
    resolve_panic_log_dir_with(
        |key: &str| std::env::var_os(key),
        cfg!(target_os = "windows"),
        &std::env::temp_dir(),
    )
}

/// Pure core of [`resolve_panic_log_dir`] with the environment, platform
/// choice and temp dir injected for tests.
pub fn resolve_panic_log_dir_with(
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
/// Small civil-date conversion (Howard Hinnant's algorithm) so no date crate
/// is needed just for a log line.
pub fn format_unix_timestamp_utc(unix_seconds: i64) -> String {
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
    fn panic_report_includes_payload_location_thread_and_backtrace() {
        let report = format_panic_report(
            "vela-runtime",
            "2023-11-14T22:13:20Z (unix 1700000000)",
            "main",
            "ThreadId(1)",
            "index out of bounds",
            Some(("src/main.rs", 42, 7)),
            "   0: fake frame",
        );
        assert!(report.contains("CUBES panic: vela-runtime"), "{report}");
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
            "vela-runtime",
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
