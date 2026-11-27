use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};
use vela_core::McpServerConfig;
use vela_mcp::{McpEvent, McpSession, McpStatus};

fn temp_workspace(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "cubes-mcp-client-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

fn wait_for(session: &McpSession, predicate: impl Fn(&McpEvent) -> bool) -> Option<McpEvent> {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut last = None;
    while Instant::now() < deadline {
        for event in session.poll() {
            if predicate(&event) {
                return Some(event);
            }
            last = Some(event);
        }
        sleep(Duration::from_millis(25));
    }
    last
}

#[test]
fn stdio_client_connects_inspects_capabilities_and_disconnects() {
    let workspace = temp_workspace("lifecycle");
    std::fs::create_dir_all(&workspace).unwrap();
    let config = McpServerConfig {
        name: "CUBES test server".to_owned(),
        command: env!("CARGO_BIN_EXE_vela-mcp").to_owned(),
        arguments: vec![workspace.to_string_lossy().into_owned()],
        trusted: true,
        enabled: true,
        ..McpServerConfig::default()
    };

    let session = McpSession::connect(&config).unwrap();
    let connected = wait_for(&session, |event| matches!(event, McpEvent::Connected(_)))
        .expect("server did not finish MCP initialize");
    let McpEvent::Connected(capabilities) = connected else {
        unreachable!()
    };
    assert!(
        capabilities
            .tools
            .iter()
            .any(|tool| tool == "vela_project_info")
    );
    assert!(
        capabilities
            .resources
            .iter()
            .any(|resource| resource == "vela://status")
    );
    assert!(
        capabilities
            .prompts
            .iter()
            .any(|prompt| prompt == "build-scene")
    );

    session.disconnect();
    let disconnected = wait_for(&session, |event| {
        matches!(event, McpEvent::Disconnected | McpEvent::Error(_))
    })
    .expect("server did not disconnect");
    assert!(!matches!(disconnected, McpEvent::Error(_)));

    session.shutdown();
    std::fs::remove_dir_all(workspace).unwrap();
}

#[test]
fn missing_server_reports_error_instead_of_connecting() {
    let config = McpServerConfig {
        name: "Missing server".to_owned(),
        command: "cubes-mcp-that-does-not-exist".to_owned(),
        trusted: true,
        enabled: true,
        ..McpServerConfig::default()
    };
    let session = McpSession::connect(&config).unwrap();
    let error = wait_for(&session, |event| matches!(event, McpEvent::Error(_)))
        .expect("spawn failure was not reported");
    assert!(matches!(error, McpEvent::Error(message) if message.contains("could not start")));
    session.shutdown();
}

#[test]
fn status_defaults_to_disconnected() {
    assert_eq!(McpStatus::default(), McpStatus::Disconnected);
}
