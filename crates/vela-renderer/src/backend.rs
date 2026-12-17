use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use vela_core::GraphicsBackend;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackendPolicy {
    /// Use a native hardware adapter. Software adapters are reported but never selected silently.
    #[default]
    Auto,
    Vulkan,
    OpenGl,
    Direct3D12,
    Metal,
    /// Explicitly allow a CPU/software adapter such as WARP, llvmpipe, or lavapipe.
    Software,
    /// Backwards-compatible aliases retained for existing internal callers.
    PreferVulkan,
    PreferOpenGl,
    AllHardware,
}

impl BackendPolicy {
    pub fn backends(self) -> wgpu::Backends {
        match self {
            Self::Auto | Self::AllHardware => {
                wgpu::Backends::VULKAN
                    | wgpu::Backends::METAL
                    | wgpu::Backends::DX12
                    | wgpu::Backends::GL
            }
            Self::Vulkan | Self::PreferVulkan => wgpu::Backends::VULKAN,
            Self::OpenGl | Self::PreferOpenGl => wgpu::Backends::GL,
            Self::Direct3D12 => wgpu::Backends::DX12,
            Self::Metal => wgpu::Backends::METAL,
            Self::Software => {
                wgpu::Backends::VULKAN
                    | wgpu::Backends::METAL
                    | wgpu::Backends::DX12
                    | wgpu::Backends::GL
            }
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" | "all" => Some(Self::Auto),
            "vulkan" | "vk" => Some(Self::Vulkan),
            "gl" | "opengl" => Some(Self::OpenGl),
            "d3d12" | "dx12" => Some(Self::Direct3D12),
            "metal" | "mtl" => Some(Self::Metal),
            "software" | "cpu" => Some(Self::Software),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto | Self::AllHardware => "auto",
            Self::Vulkan | Self::PreferVulkan => "vulkan",
            Self::OpenGl | Self::PreferOpenGl => "opengl",
            Self::Direct3D12 => "d3d12",
            Self::Metal => "metal",
            Self::Software => "software",
        }
    }

    fn requests_software(self) -> bool {
        matches!(self, Self::Software)
    }

    fn rejects_software(self) -> bool {
        !matches!(self, Self::Software)
    }
}

impl From<GraphicsBackend> for BackendPolicy {
    fn from(value: GraphicsBackend) -> Self {
        match value {
            GraphicsBackend::Auto => Self::Auto,
            GraphicsBackend::Vulkan => Self::Vulkan,
            GraphicsBackend::OpenGl => Self::OpenGl,
            GraphicsBackend::Direct3D12 => Self::Direct3D12,
            GraphicsBackend::Metal => Self::Metal,
            GraphicsBackend::Software => Self::Software,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterReport {
    pub name: String,
    pub vendor: String,
    pub architecture: String,
    pub device: String,
    pub driver: String,
    pub driver_info: String,
    pub backend: String,
    pub device_type: String,
    pub is_software: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphicsCapabilities {
    pub max_texture_dimension_2d: u32,
    pub max_buffer_size: u64,
    pub max_uniform_buffer_binding_size: u64,
    pub max_storage_buffer_binding_size: u64,
    pub max_vertex_buffers: u32,
    /// Adapter capability; the current device does not enable optional timestamp queries.
    pub adapter_supports_timestamp_query: bool,
    /// Backends for which wgpu exposed at least one adapter during initialization.
    pub discovered_backends: Vec<String>,
    pub adapter_count: u32,
    pub features: String,
    pub downlevel_flags: String,
    /// Ray queries are available in WGSL on the created device.
    #[serde(default)]
    pub ray_query_supported: bool,
    /// Ray-tracing pipelines are available on the created device.
    #[serde(default)]
    pub ray_tracing_pipeline_supported: bool,
    /// Acceleration structures are available on the created device.
    #[serde(default)]
    pub acceleration_structure_supported: bool,
}

pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub report: AdapterReport,
    pub capabilities: GraphicsCapabilities,
    /// Whether the device was created with the timestamp query feature.
    pub timestamp_queries: bool,
    /// Whether the device was lost.
    ///
    /// A lost device cannot be used any more: every further submission is a lie that
    /// the driver will ignore. The applications check this before they draw and stop
    /// instead of hammering a dead device, which is what turns one timeout into a
    /// cascade of timeouts.
    pub device_lost: Arc<AtomicBool>,
    /// The reason the device was lost, if it was.
    pub device_lost_reason: Arc<Mutex<Option<String>>>,
}

#[derive(Debug, thiserror::Error)]
pub enum RendererError {
    #[error("no compatible adapter was found for {requested}; discovered backends: {discovered}")]
    NoAdapter {
        requested: String,
        discovered: String,
    },
    #[error("adapter request failed for {requested}; discovered backends: {discovered}: {source}")]
    Adapter {
        requested: String,
        discovered: String,
        #[source]
        source: wgpu::RequestAdapterError,
    },
    #[error(
        "the selected {selected} adapter is software-only; select the explicit software backend to allow it"
    )]
    SoftwareNotAllowed { selected: String },
    #[error("the selected {selected} backend is not allowed by the {requested} policy")]
    BackendMismatch { selected: String, requested: String },
    #[error("device request failed: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("surface creation failed: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("surface has no supported format")]
    NoSurfaceFormat,
    #[error("glTF import failed: {0}")]
    Gltf(#[from] gltf::Error),
    #[error("glTF asset has no usable mesh: {0}")]
    EmptyAsset(String),
    #[error("glTF asset is missing required vertex data: {0}")]
    MissingVertexData(String),
    #[error("glTF primitive {index} is out of range for {path} ({count} primitives)")]
    PrimitiveOutOfRange {
        path: String,
        index: usize,
        count: usize,
    },
    #[error("model import failed: {0}")]
    Model(String),
}

impl GpuContext {
    pub async fn create(policy: BackendPolicy) -> Result<Self, RendererError> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = policy.backends();
        let instance = wgpu::Instance::new(descriptor);
        Self::from_instance(instance, policy).await
    }

    pub async fn from_instance(
        instance: wgpu::Instance,
        policy: BackendPolicy,
    ) -> Result<Self, RendererError> {
        Self::from_instance_for_surface(instance, policy, None).await
    }

    pub async fn from_instance_for_surface(
        instance: wgpu::Instance,
        policy: BackendPolicy,
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RendererError> {
        let adapters = instance.enumerate_adapters(policy.backends()).await;
        let mut discovered_backends = adapters
            .iter()
            .map(|adapter| adapter.get_info().backend.to_str().to_owned())
            .collect::<Vec<_>>();
        discovered_backends.sort();
        discovered_backends.dedup();
        let adapter_count = adapters.len() as u32;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface,
                force_fallback_adapter: policy.requests_software(),
                apply_limit_buckets: true,
            })
            .await
            .map_err(|source| RendererError::Adapter {
                requested: policy.as_str().to_owned(),
                discovered: if discovered_backends.is_empty() {
                    "none".to_owned()
                } else {
                    discovered_backends.join(", ")
                },
                source,
            })?;

        let info = adapter.get_info();
        let selected_backend = info.backend.to_str().to_owned();
        if !policy
            .backends()
            .intersects(wgpu::Backends::from(info.backend))
        {
            return Err(RendererError::BackendMismatch {
                selected: selected_backend,
                requested: policy.as_str().to_owned(),
            });
        }
        let is_software = info.device_type == wgpu::DeviceType::Cpu;
        if policy.rejects_software() && is_software {
            return Err(RendererError::SoftwareNotAllowed {
                selected: info.name,
            });
        }

        // Ray-tracing APIs are experimental in wgpu and are not used by the renderer yet.
        // Requesting them destabilised the Vulkan driver during testing, so the device is created
        // with the stable feature set. Capabilities are still reported from the adapter below.
        // Timestamp queries are a stable feature and are used to measure the GPU frame time.
        let timestamp_queries = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let required_features = if timestamp_queries {
            wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("vela-device"),
                required_features,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                required_limits: adapter.limits(),
                memory_hints: if is_software {
                    wgpu::MemoryHints::MemoryUsage
                } else {
                    wgpu::MemoryHints::Performance
                },
                ..Default::default()
            })
            .await?;

        // The device can be lost: a timeout of the video engine, a driver update or a
        // machine that runs out of memory. The callback records the loss so that the
        // applications stop drawing instead of submitting to a dead device, which is
        // what turns one timeout into a cascade of them.
        let device_lost = Arc::new(AtomicBool::new(false));
        let device_lost_reason = Arc::new(Mutex::new(None::<String>));
        {
            let lost = Arc::clone(&device_lost);
            let reason = Arc::clone(&device_lost_reason);
            device.set_device_lost_callback(move |kind, message| {
                let text = format!("{kind:?}: {message}");
                log::error!("the graphics device was lost: {text}");
                if let Ok(mut slot) = reason.lock() {
                    *slot = Some(text);
                }
                lost.store(true, Ordering::Relaxed);
            });
        }
        // The errors that are not handled by an error scope are the ones that are not
        // expected. They are written to the log, because a silent failure in a
        // render pass is impossible to find later.
        device.on_uncaptured_error(Arc::new(|error| {
            log::error!("uncaptured graphics error: {error}");
        }));

        let limits = adapter.limits();
        let report = AdapterReport {
            name: info.name,
            vendor: format!("0x{:04x}", info.vendor),
            architecture: std::env::consts::ARCH.to_owned(),
            device: if info.device == 0 {
                "unknown".to_owned()
            } else {
                format!("0x{:04x}", info.device)
            },
            driver: info.driver,
            driver_info: info.driver_info,
            backend: selected_backend,
            device_type: format!("{:?}", info.device_type),
            is_software,
        };
        let capabilities = GraphicsCapabilities {
            max_texture_dimension_2d: limits.max_texture_dimension_2d,
            max_buffer_size: limits.max_buffer_size,
            max_uniform_buffer_binding_size: limits.max_uniform_buffer_binding_size,
            max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size,
            max_vertex_buffers: limits.max_vertex_buffers,
            adapter_supports_timestamp_query: adapter
                .features()
                .contains(wgpu::Features::TIMESTAMP_QUERY),
            discovered_backends,
            adapter_count,
            features: format!("{:?}", adapter.features()),
            downlevel_flags: format!("{:?}", adapter.get_downlevel_capabilities()),
            // Adapter capabilities, not device flags: the device intentionally uses stable features.
            ray_query_supported: adapter
                .features()
                .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY),
            ray_tracing_pipeline_supported: adapter
                .features()
                .contains(wgpu::Features::EXPERIMENTAL_RAY_TRACING_PIPELINES),
            acceleration_structure_supported: adapter
                .features()
                .contains(wgpu::Features::ACCELERATION_STRUCTURE_BINDING_ARRAY),
        };

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            report,
            capabilities,
            timestamp_queries,
            device_lost,
            device_lost_reason,
        })
    }

    pub fn backend(&self) -> wgpu::Backend {
        self.adapter.get_info().backend
    }

    /// Whether the device is still usable.
    ///
    /// The applications have to check this before every frame: a device that was lost
    /// cannot be used any more, and submitting to it again is what turns a single
    /// timeout into a cascade of them.
    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Relaxed)
    }

    /// The reason the device was lost, if it was lost.
    pub fn device_lost_reason(&self) -> Option<String> {
        self.device_lost_reason
            .lock()
            .ok()
            .and_then(|reason| reason.clone())
    }
}

impl fmt::Display for AdapterReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} ({}, {})",
            self.name, self.backend, self.device_type
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_policy_parsing_and_project_mapping_are_explicit() {
        assert_eq!(BackendPolicy::parse("auto"), Some(BackendPolicy::Auto));
        assert_eq!(BackendPolicy::parse("gl"), Some(BackendPolicy::OpenGl));
        assert_eq!(
            BackendPolicy::parse("d3d12"),
            Some(BackendPolicy::Direct3D12)
        );
        assert_eq!(
            BackendPolicy::parse("software"),
            Some(BackendPolicy::Software)
        );
        assert_eq!(BackendPolicy::parse("unknown"), None);
        assert_eq!(
            BackendPolicy::from(GraphicsBackend::OpenGl),
            BackendPolicy::OpenGl
        );
    }

    #[test]
    fn auto_policy_excludes_browser_webgpu_and_explicit_software() {
        assert!(BackendPolicy::Auto.backends().contains(wgpu::Backends::GL));
        assert!(
            BackendPolicy::Auto
                .backends()
                .contains(wgpu::Backends::DX12)
        );
        assert!(
            !BackendPolicy::Auto
                .backends()
                .contains(wgpu::Backends::BROWSER_WEBGPU)
        );
        assert_eq!(BackendPolicy::OpenGl.backends(), wgpu::Backends::GL);
        assert!(BackendPolicy::Auto.rejects_software());
        assert!(BackendPolicy::Vulkan.rejects_software());
        assert!(!BackendPolicy::Software.rejects_software());
    }
}
