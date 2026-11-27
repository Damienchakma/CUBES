//! MCP development interface for CUBES projects.

pub mod client;
pub mod server;

pub use client::{McpCapabilities, McpEvent, McpSession, McpStatus};
pub use server::VelaMcpServer;
