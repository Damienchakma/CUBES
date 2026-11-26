//! Hardware discovery and thermal safety policy.

use serde::{Deserialize, Serialize};
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GraphicsApi {
    #[default]
    Unknown,
    Vulkan,
    OpenGlEs,
    OpenGl,
    Direct3D12,
    Metal,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum QualityPreset {
    #[default]
    Balanced,
    Performance,
    Quality,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuInfo {
    pub architecture: String,
    pub model: String,
    pub logical_cores: usize,
    pub features: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphicsInfo {
    pub model: String,
    pub driver: String,
    #[serde(default)]
    pub vendor: String,
    pub preferred_api: GraphicsApi,
    pub available_apis: Vec<GraphicsApi>,
    pub vulkan_icd_present: bool,
    pub drm_render_node: Option<PathBuf>,
    pub vram_bytes: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThermalInfo {
    pub temperature_celsius: Option<f32>,
    pub throttling_detected: bool,
    pub warning: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    pub name: String,
    pub mount_point: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareReport {
    pub board: String,
    pub os: String,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub graphics: GraphicsInfo,
    pub storage: Vec<StorageInfo>,
    pub thermal: ThermalInfo,
    pub recommended_quality: QualityPreset,
}

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("required system file is missing: {0}")]
    MissingFile(PathBuf),
    #[error("system information probe failed: {0}")]
    Other(String),
}

pub fn probe() -> Result<HardwareReport, ProbeError> {
    let board = probe_board();
    let cpu = probe_cpu()?;
    let memory = probe_memory()?;
    let graphics = probe_graphics();
    let storage = probe_storage();
    let thermal = probe_thermal()?;
    let recommended_quality = recommend_quality(&board, &memory);

    Ok(HardwareReport {
        board,
        os: probe_os(),
        cpu,
        memory,
        graphics,
        storage,
        thermal,
        recommended_quality,
    })
}

#[cfg(target_os = "linux")]
fn probe_cpu() -> Result<CpuInfo, ProbeError> {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").map_err(|source| ProbeError::Io {
        path: PathBuf::from("/proc/cpuinfo"),
        source,
    })?;
    let mut model = "Unknown ARM CPU".to_owned();
    let mut features = Vec::new();
    let mut logical_cores = 0;
    for line in cpuinfo.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key == "processor" {
            logical_cores += 1;
        } else if key == "model name" && model == "Unknown ARM CPU" {
            model = value.to_owned();
        } else if key == "Features" && features.is_empty() {
            features = value
                .split_whitespace()
                .filter(|feature| {
                    matches!(
                        *feature,
                        "asimd"
                            | "asimdhp"
                            | "aes"
                            | "sha2"
                            | "crc32"
                            | "atomics"
                            | "fphp"
                            | "fp16"
                    )
                })
                .map(str::to_owned)
                .collect();
        }
    }
    Ok(CpuInfo {
        architecture: std::env::consts::ARCH.to_owned(),
        model,
        logical_cores,
        features,
    })
}

#[cfg(target_os = "linux")]
fn probe_memory() -> Result<MemoryInfo, ProbeError> {
    let meminfo = fs::read_to_string("/proc/meminfo").map_err(|source| ProbeError::Io {
        path: PathBuf::from("/proc/meminfo"),
        source,
    })?;
    let mut total_bytes = 0;
    let mut available_bytes = 0;
    for line in meminfo.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let Some(kib) = value
            .trim()
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<u64>().ok())
        else {
            continue;
        };
        match key {
            "MemTotal" => total_bytes = kib * 1024,
            "MemAvailable" => available_bytes = kib * 1024,
            _ => {}
        }
    }
    Ok(MemoryInfo {
        total_bytes,
        available_bytes,
    })
}

#[cfg(target_os = "linux")]
fn probe_graphics() -> GraphicsInfo {
    let model = read_trimmed(Path::new("/proc/device-tree/gpu/companion_name"))
        .or_else(|| read_trimmed(Path::new("/sys/class/drm/card0/device/product_name")))
        .unwrap_or_else(|| "Integrated GPU".to_owned());
    let vendor = sysinfo::Gpus::new_with_refreshed_list()
        .ok()
        .and_then(|gpus| gpus.iter().find_map(|gpu| gpu.vendor().map(str::to_owned)))
        .unwrap_or_else(|| "unknown".to_owned());
    let driver = if Path::new("/sys/module/v3d").exists() {
        "vc4/v3d"
    } else if Path::new("/sys/module/panfrost").exists() {
        "panfrost"
    } else if Path::new("/sys/module/amdgpu").exists() {
        "amdgpu"
    } else if Path::new("/sys/module/i915").exists() {
        "i915"
    } else {
        "unknown"
    };
    let vulkan_icd_present = Path::new("/usr/share/vulkan/icd.d/broadcom_icd.json").exists()
        || fs::read_dir("/usr/share/vulkan/icd.d")
            .ok()
            .into_iter()
            .flatten()
            .any(|entry| {
                entry.is_ok_and(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            });
    let (preferred_api, available_apis) = linux_graphics_apis(vulkan_icd_present);
    let drm_render_node = fs::read_dir("/dev/dri")
        .ok()
        .into_iter()
        .flatten()
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.to_string_lossy().contains("renderD"));
    GraphicsInfo {
        model,
        driver: driver.to_owned(),
        vendor,
        preferred_api,
        available_apis,
        vulkan_icd_present,
        drm_render_node,
        vram_bytes: None,
    }
}

#[cfg(any(target_os = "linux", test))]
fn linux_graphics_apis(vulkan_icd_present: bool) -> (GraphicsApi, Vec<GraphicsApi>) {
    let available_apis = if vulkan_icd_present {
        vec![GraphicsApi::Vulkan, GraphicsApi::OpenGlEs]
    } else {
        vec![GraphicsApi::OpenGlEs]
    };
    let preferred_api = available_apis[0];
    (preferred_api, available_apis)
}

#[cfg(target_os = "linux")]
fn probe_thermal() -> Result<ThermalInfo, ProbeError> {
    let mut temperature_celsius = None;
    let mut throttling_detected = false;
    let mut warning = None;

    for zone in fs::read_dir("/sys/class/thermal")
        .map_err(|source| ProbeError::Io {
            path: PathBuf::from("/sys/class/thermal"),
            source,
        })?
        .flatten()
    {
        let path = zone.path();
        if !path.is_dir() {
            continue;
        }
        if let Some(millicelsius) =
            read_trimmed(&path.join("temp")).and_then(|value| value.parse::<i64>().ok())
        {
            let celsius = millicelsius as f32 / 1000.0;
            temperature_celsius =
                Some(temperature_celsius.map_or(celsius, |old: f32| old.max(celsius)));
        }
        if let Some(millicelsius) =
            read_trimmed(&path.join("temp")).and_then(|value| value.parse::<i64>().ok())
        {
            for entry in fs::read_dir(&path).into_iter().flatten().flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with("trip_point_") {
                    continue;
                }
                let trip_type = read_trimmed(&entry.path().join("type")).unwrap_or_default();
                if !(trip_type.eq_ignore_ascii_case("critical")
                    || trip_type.eq_ignore_ascii_case("hot"))
                {
                    continue;
                }
                let trip_millicelsius = read_trimmed(&entry.path().join("temp"))
                    .and_then(|value| value.parse::<i64>().ok());
                if trip_millicelsius.is_some_and(|limit| millicelsius >= limit) {
                    throttling_detected = true;
                    warning = Some(format!(
                        "CPU reached the {trip_type} thermal limit of {:.1}°C",
                        trip_millicelsius.unwrap_or(millicelsius) as f32 / 1000.0
                    ));
                }
            }
        }
    }

    for cooling in fs::read_dir("/sys/class/thermal")
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("cooling_device")
        })
    {
        let state = read_trimmed(&cooling.path().join("cur_state"))
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(0);
        let kind = read_trimmed(&cooling.path().join("type")).unwrap_or_default();
        if state > 0 && kind.to_ascii_lowercase().contains("cpu") {
            throttling_detected = true;
            warning = Some(format!(
                "CPU thermal throttling is active at cooling state {state}"
            ));
        }
    }

    if let Some(temperature) = temperature_celsius
        && temperature >= 80.0
    {
        warning = Some(format!(
            "CPU temperature is {temperature:.1}°C; sustained rendering should reduce quality"
        ));
        throttling_detected = true;
    }

    Ok(ThermalInfo {
        temperature_celsius,
        throttling_detected,
        warning,
    })
}

#[cfg(not(target_os = "linux"))]
fn probe_board() -> String {
    let platform = match std::env::consts::OS {
        "windows" => "Windows desktop",
        "macos" => "macOS desktop",
        other => other,
    };
    sysinfo::System::host_name()
        .map(|name| format!("{platform} ({name})"))
        .unwrap_or_else(|_| platform.to_owned())
}

#[cfg(target_os = "linux")]
fn probe_board() -> String {
    read_trimmed(Path::new("/proc/device-tree/model"))
        .unwrap_or_else(|| "Unknown Linux system".to_owned())
}

#[cfg(not(target_os = "linux"))]
fn probe_os() -> String {
    let name = sysinfo::System::name().unwrap_or_else(|_| "Unknown OS".to_owned());
    let version = sysinfo::System::os_version().unwrap_or_else(|_| "unknown version".to_owned());
    format!("{name} {version}")
}

#[cfg(target_os = "linux")]
fn probe_os() -> String {
    read_trimmed(Path::new("/etc/os-release"))
        .unwrap_or_else(|| "Unknown Linux distribution".to_owned())
}

#[cfg(not(target_os = "linux"))]
fn probe_cpu() -> Result<CpuInfo, ProbeError> {
    let system =
        sysinfo::System::new_all().map_err(|error| ProbeError::Other(error.to_string()))?;
    let processors = system.cpus();
    let model = processors
        .first()
        .map(|cpu| cpu.brand().to_owned())
        .filter(|model| !model.trim().is_empty())
        .unwrap_or_else(|| "Unknown CPU".to_owned());
    Ok(CpuInfo {
        architecture: sysinfo::System::cpu_arch(),
        model,
        logical_cores: processors.len(),
        features: Vec::new(),
    })
}

#[cfg(not(target_os = "linux"))]
fn probe_memory() -> Result<MemoryInfo, ProbeError> {
    let system =
        sysinfo::System::new_all().map_err(|error| ProbeError::Other(error.to_string()))?;
    Ok(MemoryInfo {
        total_bytes: system.total_memory(),
        available_bytes: system.available_memory(),
    })
}

#[cfg(not(target_os = "linux"))]
fn probe_graphics() -> GraphicsInfo {
    let gpus = sysinfo::Gpus::new_with_refreshed_list()
        .unwrap_or_else(|_| sysinfo::Gpus::new().expect("empty GPU list"));
    let gpu = gpus
        .iter()
        .max_by_key(|gpu| gpu.total_memory().unwrap_or_default());
    let model = gpu
        .and_then(|gpu| gpu.model())
        .unwrap_or("Unknown GPU")
        .to_owned();
    let vendor = gpu
        .and_then(|gpu| gpu.vendor())
        .unwrap_or("unknown")
        .to_owned();
    let vram_bytes = gpu.and_then(|gpu| gpu.total_memory());

    let mut available_apis = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if windows_library_exists("vulkan-1.dll") {
            available_apis.push(GraphicsApi::Vulkan);
        }
        if windows_library_exists("d3d12.dll") {
            available_apis.push(GraphicsApi::Direct3D12);
        }
        if windows_library_exists("opengl32.dll") {
            available_apis.push(GraphicsApi::OpenGl);
        }
    }
    #[cfg(target_os = "macos")]
    {
        available_apis.push(GraphicsApi::Metal);
        available_apis.push(GraphicsApi::OpenGl);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        available_apis.push(GraphicsApi::OpenGl);
    }

    let preferred_api = available_apis
        .iter()
        .copied()
        .find(|api| {
            matches!(
                api,
                GraphicsApi::Vulkan | GraphicsApi::Direct3D12 | GraphicsApi::Metal
            )
        })
        .unwrap_or(GraphicsApi::OpenGl);
    GraphicsInfo {
        model,
        driver: "unknown".to_owned(),
        vendor,
        preferred_api,
        available_apis,
        vulkan_icd_present: false,
        drm_render_node: None,
        vram_bytes,
    }
}

#[cfg(target_os = "windows")]
fn windows_library_exists(name: &str) -> bool {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .map(|root| root.join("System32").join(name).is_file())
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn probe_thermal() -> Result<ThermalInfo, ProbeError> {
    Ok(ThermalInfo {
        temperature_celsius: None,
        throttling_detected: false,
        warning: None,
    })
}

fn probe_storage() -> Vec<StorageInfo> {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return Vec::new();
    };
    disks
        .iter()
        .filter(|disk| disk.total_space() > 0)
        .map(|disk| StorageInfo {
            name: disk.name().to_string_lossy().into_owned(),
            mount_point: disk.mount_point().to_string_lossy().into_owned(),
            total_bytes: disk.total_space(),
            available_bytes: disk.available_space(),
        })
        .collect()
}

fn recommend_quality(board: &str, memory: &MemoryInfo) -> QualityPreset {
    let board = board.to_ascii_lowercase();
    if board.contains("raspberry pi 5") || board.contains("compute module 5") {
        QualityPreset::Balanced
    } else if memory.total_bytes >= 12 * 1024 * 1024 * 1024 {
        QualityPreset::Quality
    } else {
        QualityPreset::Performance
    }
}

#[cfg(target_os = "linux")]
fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|value| value.trim_end_matches('\0').trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_graphics_apis_match_vulkan_availability() {
        let (preferred_api, available_apis) = linux_graphics_apis(false);
        assert_eq!(preferred_api, GraphicsApi::OpenGlEs);
        assert_eq!(available_apis, vec![GraphicsApi::OpenGlEs]);

        let (preferred_api, available_apis) = linux_graphics_apis(true);
        assert_eq!(preferred_api, GraphicsApi::Vulkan);
        assert_eq!(
            available_apis,
            vec![GraphicsApi::Vulkan, GraphicsApi::OpenGlEs]
        );
    }

    #[test]
    fn quality_policy_distinguishes_pi5() {
        let memory = MemoryInfo {
            total_bytes: 8 * 1024 * 1024 * 1024,
            available_bytes: 4 * 1024 * 1024 * 1024,
        };
        assert_eq!(
            recommend_quality("Raspberry Pi 5 Model B Rev 1.0", &memory),
            QualityPreset::Balanced
        );
    }
}
