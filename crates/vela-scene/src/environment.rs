use serde::{Deserialize, Serialize};

/// How the renderer fills pixels that do not contain scene geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SkyMode {
    Solid,
    Gradient,
    #[default]
    Procedural,
}

/// HDR response applied before the final display transform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToneMappingMode {
    Linear,
    Reinhard,
    #[default]
    Aces,
}

/// Sky colours and atmospheric controls used by both the editor and game runtime.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SkySettings {
    pub mode: SkyMode,
    pub solid_color: [f32; 3],
    pub top_color: [f32; 3],
    pub horizon_color: [f32; 3],
    pub bottom_color: [f32; 3],
    pub sun_disc_intensity: f32,
}

impl Default for SkySettings {
    fn default() -> Self {
        Self {
            mode: SkyMode::Procedural,
            solid_color: [0.035, 0.047, 0.065],
            top_color: [0.16, 0.34, 0.64],
            horizon_color: [0.62, 0.78, 0.95],
            bottom_color: [0.08, 0.12, 0.18],
            sun_disc_intensity: 8.0,
        }
    }
}

/// Scene-owned world environment. This is persisted with the scene so the editor preview and
/// standalone runtime consume the same authored lighting.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorldEnvironment {
    pub sky: SkySettings,
    pub ambient_color: [f32; 3],
    pub ambient_intensity: f32,
    pub exposure: f32,
    pub tone_mapping: ToneMappingMode,
    pub fog_color: [f32; 3],
    pub fog_density: f32,
}

impl Default for WorldEnvironment {
    fn default() -> Self {
        Self {
            sky: SkySettings::default(),
            ambient_color: [0.55, 0.65, 0.82],
            ambient_intensity: 0.38,
            exposure: 1.0,
            tone_mapping: ToneMappingMode::Aces,
            fog_color: [0.62, 0.78, 0.95],
            fog_density: 0.0,
        }
    }
}

impl WorldEnvironment {
    /// Environment used by legacy scenes that predate explicit world environments.
    pub fn legacy(background_color: [f32; 4]) -> Self {
        Self {
            sky: SkySettings {
                mode: SkyMode::Solid,
                solid_color: [
                    background_color[0],
                    background_color[1],
                    background_color[2],
                ],
                ..SkySettings::default()
            },
            ambient_color: [1.0; 3],
            ambient_intensity: 0.16,
            exposure: 1.0,
            tone_mapping: ToneMappingMode::Linear,
            fog_color: [
                background_color[0],
                background_color[1],
                background_color[2],
            ],
            fog_density: 0.0,
        }
    }

    pub fn background_color(&self) -> [f32; 3] {
        match self.sky.mode {
            SkyMode::Solid => self.sky.solid_color,
            SkyMode::Gradient | SkyMode::Procedural => self.sky.horizon_color,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_environment_is_an_attractive_procedural_daylight() {
        let environment = WorldEnvironment::default();
        assert_eq!(environment.sky.mode, SkyMode::Procedural);
        assert_eq!(environment.tone_mapping, ToneMappingMode::Aces);
        assert!(environment.ambient_intensity > 0.0);
    }

    #[test]
    fn legacy_environment_preserves_camera_background() {
        let environment = WorldEnvironment::legacy([0.1, 0.2, 0.3, 0.5]);
        assert_eq!(environment.sky.mode, SkyMode::Solid);
        assert_eq!(environment.sky.solid_color, [0.1, 0.2, 0.3]);
        assert_eq!(environment.ambient_intensity, 0.16);
    }
}
