//! Real stdio MCP client lifecycle for the editor.
//!
//! Connections run on a dedicated thread with a current-thread Tokio runtime so the winit UI never
//! blocks. Only explicitly allowed environment variable names are forwarded to a server; values are
//! read from the editor process and never persisted.

use rmcp::{ServiceExt, transport::TokioChildProcess};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use vela_core::McpServerConfig;

const BASE_ENVIRONMENT: &[&str] = &[
    "PATH",
    "SystemRoot",
    "PATHEXT",
    "TEMP",
    "TMP",
    "HOME",
    "USERPROFILE",
    "XDG_CONFIG_HOME",
    "XDG_RUNTIME_DIR",
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum McpStatus {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Error,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct McpCapabilities {
    pub tools: Vec<String>,
    pub resources: Vec<String>,
    pub prompts: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum McpEvent {
    Connecting,
    Connected(McpCapabilities),
    Disconnected,
    Error(String),
}

enum McpCommand {
    Shutdown,
}

/// A background stdio MCP session. Dropping it requests a bounded graceful shutdown.
pub struct McpSession {
    commands: UnboundedSender<McpCommand>,
    events: Receiver<McpEvent>,
    thread: Option<JoinHandle<()>>,
}

impl McpSession {
    pub fn connect(config: &McpServerConfig) -> Result<Self, String> {
        if !config.trusted || !config.enabled {
            return Err("Only trusted, enabled MCP servers can be connected".to_owned());
        }
        config.validate()?;

        let (event_tx, events) = channel();
        let (commands, command_rx) = unbounded_channel();
        let config = config.clone();
        let thread = std::thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = event_tx.send(McpEvent::Error(format!(
                        "MCP runtime could not start: {error}"
                    )));
                    return;
                }
            };
            runtime.block_on(run_session(config, event_tx, command_rx));
        });
        Ok(Self {
            commands,
            events,
            thread: Some(thread),
        })
    }

    pub fn poll(&self) -> Vec<McpEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }

    pub fn disconnect(&self) {
        let _ = self.commands.send(McpCommand::Shutdown);
    }

    pub fn shutdown(mut self) {
        self.disconnect();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for McpSession {
    fn drop(&mut self) {
        self.disconnect();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn run_session(
    config: McpServerConfig,
    events: Sender<McpEvent>,
    mut commands: UnboundedReceiver<McpCommand>,
) {
    if events.send(McpEvent::Connecting).is_err() {
        return;
    }

    let mut command = tokio::process::Command::new(&config.command);
    command.kill_on_drop(true);
    command.env_clear();
    let mut allowed = BASE_ENVIRONMENT.to_vec();
    allowed.extend(config.environment_keys.iter().map(String::as_str));
    for key in allowed {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command.args(&config.arguments);
    if !config.working_directory.is_empty() {
        command.current_dir(&config.working_directory);
    }

    let transport = match TokioChildProcess::new(command) {
        Ok(transport) => transport,
        Err(error) => {
            send_error(&events, format!("MCP server could not start: {error}"));
            return;
        }
    };
    let mut client = match ().serve(transport).await {
        Ok(client) => client,
        Err(error) => {
            send_error(&events, format!("MCP initialize failed: {error}"));
            return;
        }
    };

    let capabilities = match inspect_capabilities(&client).await {
        Ok(capabilities) => capabilities,
        Err(error) => {
            send_error(&events, error);
            return;
        }
    };
    if events.send(McpEvent::Connected(capabilities)).is_err() {
        return;
    }

    let mut poll = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            command = commands.recv() => {
                if matches!(command, Some(McpCommand::Shutdown) | None) {
                    break;
                }
            }
            _ = poll.tick() => {
                if client.is_closed() {
                    break;
                }
            }
        }
    }
    let _ = client.close_with_timeout(Duration::from_secs(3)).await;
    let _ = events.send(McpEvent::Disconnected);
}

async fn inspect_capabilities(
    client: &rmcp::service::RunningService<rmcp::RoleClient, ()>,
) -> Result<McpCapabilities, String> {
    let tools = client
        .list_all_tools()
        .await
        .map_err(|error| format!("MCP tool discovery failed: {error}"))?;
    let resources = client
        .list_all_resources()
        .await
        .map_err(|error| format!("MCP resource discovery failed: {error}"))?;
    let prompts = client
        .list_all_prompts()
        .await
        .map_err(|error| format!("MCP prompt discovery failed: {error}"))?;
    Ok(McpCapabilities {
        tools: tools
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect(),
        resources: resources
            .into_iter()
            .map(|resource| resource.uri.to_string())
            .collect(),
        prompts: prompts
            .into_iter()
            .map(|prompt| prompt.name.to_string())
            .collect(),
    })
}

fn send_error(events: &Sender<McpEvent>, message: String) {
    let _ = events.send(McpEvent::Error(message));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untrusted_servers_cannot_connect() {
        let config = McpServerConfig {
            name: "Blocked".to_owned(),
            command: "cubes-mcp".to_owned(),
            enabled: true,
            ..McpServerConfig::default()
        };
        assert!(McpSession::connect(&config).is_err());
    }
}
