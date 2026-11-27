# Dependencies

Pinned workspace versions. `Cargo.lock` records the exact resolved graph.

| Crate | Version | Used for |
|---|---:|---|
| `wgpu` | 30.0.2 | Cross-backend graphics through one API |
| `winit` | 0.30.12 (resolves to 0.30.13) | Cross-platform window and event loop |
| `egui`, `egui-wgpu`, `egui-winit` | 0.37.0 | Editor panels and overlay rendering |
| `glam` | 0.34.3 | SIMD-friendly math and serde support |
| `serde`, `serde_json` | 1.0 | Scene/project formats and MCP payloads |
| `rmcp` | 3.11.0 | Rust MCP SDK with stdio server, client, and child-process transport |
| `mlua` | 0.12.3 | Embedded Lua 5.4 with vendored source |
| `gilrs` | 0.11.2 | Standardized cross-platform gamepad events and axes |
| `sysinfo` | 0.40.4 | Portable CPU, memory, GPU/VRAM, and storage probing |
| `clap` | 4.6.9 | CLI argument parsing |
| `sha2` | 0.10.9 | Asset checksum |
| `pollster` | 1.0.3 | Blocking on async GPU initialization in desktop apps |
| `tokio` | 1.48+ | MCP stdio server/client async runtime and background sessions |
| `process-wrap`, `tokio-stream` | Transitive via `rmcp` | MCP child-process lifecycle and client streams |
| `winresource` | 0.1.34 | Windows editor icon and executable metadata |
| `anyhow`, `thiserror` | 1.0, 2.0 | Error handling |

`egui` enables `default_fonts`; without it the original Pi build showed tofu boxes for every label.
Windowed applications request all wgpu backends and use `compatible_surface` adapter selection so
the chosen device can actually present to the surface. The current Windows run selected Vulkan;
other backends were not individually benchmarked.

`gilrs` uses Windows Gaming Input by default on Windows and evdev on Linux/BSD. The Linux build
requires `pkg-config` and `libudev` development files. The current gamepad path has not been
hardware-verified with a physical controller.

The workspace release profile uses `opt-level = 3`, thin LTO, one codegen unit, panic abort, and
symbol stripping to keep release binaries small.
