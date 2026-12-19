use anyhow::{Context, Result};
use rmcp::ServiceExt;
use std::path::PathBuf;
use vela_mcp::VelaMcpServer;

#[tokio::main]
async fn main() -> Result<()> {
    // First, before anything can fail silently: with panic="abort" an
    // unhooked panic is a silent 0xc0000409.
    vela_core::panic_log::install_panic_log("vela-mcp");
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = root
        .canonicalize()
        .context("MCP workspace root does not exist")?;
    let server = VelaMcpServer::new(root);
    let service = server
        .serve(rmcp::transport::stdio())
        .await
        .context("MCP stdio service failed to start")?;
    service
        .waiting()
        .await
        .context("MCP stdio service failed")?;
    Ok(())
}
