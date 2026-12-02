use serde::{Deserialize, Serialize};

/// How the renderer fills pixels that do not contain scene geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SkyMode {
    Solid,
    Gradient,
    #[default]
    Procedural,
    /// The colour of the sky is computed from the direction of the sun.
    ///
    /// The sky, the light and the reflection in the water stay consistent with each
    /// other, because they all use the same direction.
    Atmosphere,
}

impl SkyMode {
    /// A stable number for the mode.
    ///
    /// The renderer hashes the sky to decide when the environment maps have to be
    /// rebuilt, so the mode needs a number that does not change.
    pub fn as_u32(self) -> u32 {
        match self {
            Self::Solid => 0,
            Self::Gradient => 1,
            Self::Procedural => 2,
            Self::Atmosphere => 3,
        }
    }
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
    /// How much of the sky is covered by clouds, used by the atmosphere sky.
    pub cloud_coverage: f32,
    /// The strength of the scattering of the atmosphere sky.
    pub atmosphere_strength: f32,
    /// How strongly the aerosols of the atmosphere scatter towards the sun.
    pub mie_asymmetry: f32,
    /// The brightness of the clouds away from the sun.
    pub cloud_brightness: f32,
    /// How much of the environment light of the sky reaches the surfaces.
    ///
    /// The sky is rendered into a cube map and convolved into the maps of the image
    /// based lighting. At zero the surfaces keep the flat ambient colour of the
    /// environment and the sky does not light them at all.
    pub ibl_intensity: f32,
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
            cloud_coverage: 0.35,
            atmosphere_strength: 20.0,
            mie_asymmetry: 0.76,
            cloud_brightness: 1.1,
            ibl_intensity: 1.0,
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
    /// How much of the fog takes the colour of the sky in the direction of the view.
    ///
    /// At 1 the haze is the sky itself, so the distance reads as air. At 0 the fog uses
    /// the fog colour alone.
    pub fog_sky_blend: f32,
    /// How quickly the fog thins out with the height, per metre. Zero is a uniform fog.
    pub fog_height_falloff: f32,
    /// The height in metres where the fog starts to thin out.
    pub fog_base_height: f32,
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
            fog_sky_blend: 1.0,
            fog_height_falloff: 0.0,
            fog_base_height: 0.0,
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
            fog_sky_blend: 1.0,
            fog_height_falloff: 0.0,
            fog_base_height: 0.0,
        }
    }

    pub fn background_color(&self) -> [f32; 3] {
        match self.sky.mode {
            SkyMode::Solid => self.sky.solid_color,
            SkyMode::Gradient | SkyMode::Procedural | SkyMode::Atmosphere => self.sky.horizon_color,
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
    fn a_scene_without_the_environment_light_still_loads() {
        // The scenes that were saved before the image based lighting existed have no
        // `iblIntensity`. They have to load with the default, otherwise opening an old
        // project would silently turn the environment light off.
        let json = r#"{
            "sky": {
                "mode": "atmosphere",
                "solidColor": [0.1, 0.1, 0.1],
                "topColor": [0.2, 0.3, 0.6],
                "horizonColor": [0.7, 0.8, 0.9],
                "bottomColor": [0.1, 0.1, 0.1],
                "sunDiscIntensity": 8.0,
                "cloudCoverage": 0.45,
                "atmosphereStrength": 26.0,
                "mieAsymmetry": 0.76,
                "cloudBrightness": 1.15
            }
        }"#;
        let environment: WorldEnvironment = serde_json::from_str(json).expect("the scene loads");
        assert_eq!(environment.sky.mode, SkyMode::Atmosphere);
        assert_eq!(environment.sky.atmosphere_strength, 26.0);
        assert_eq!(environment.sky.ibl_intensity, 1.0);
    }

    #[test]
    fn the_environment_light_is_written_and_read_back() {
        let mut environment = WorldEnvironment::default();
        environment.sky.ibl_intensity = 0.25;
        let json = serde_json::to_string(&environment).expect("the environment serialises");
        assert!(
            json.contains("\"iblIntensity\":0.25"),
            "the environment light is not part of the file: {json}"
        );
        let read: WorldEnvironment = serde_json::from_str(&json).expect("the environment loads");
        assert_eq!(read.sky.ibl_intensity, 0.25);
    }

    #[test]
    fn legacy_environment_preserves_camera_background() {
        let environment = WorldEnvironment::legacy([0.1, 0.2, 0.3, 0.5]);
        assert_eq!(environment.sky.mode, SkyMode::Solid);
        assert_eq!(environment.sky.solid_color, [0.1, 0.2, 0.3]);
        assert_eq!(environment.ambient_intensity, 0.16);
    }

    #[test]
    fn the_atmosphere_sky_loads_from_a_manifest() {
        let settings: SkySettings =
            serde_json::from_str(r#"{"mode":"atmosphere","cloudCoverage":0.5}"#)
                .expect("sky settings");
        assert_eq!(settings.mode, SkyMode::Atmosphere);
        assert_eq!(settings.cloud_coverage, 0.5);
        // The values that are not in the manifest keep their defaults.
        assert_eq!(
            settings.atmosphere_strength,
            SkySettings::default().atmosphere_strength
        );
        assert_eq!(settings.mie_asymmetry, SkySettings::default().mie_asymmetry);
    }

    #[test]
    fn an_old_manifest_without_the_atmosphere_still_loads() {
        let settings: SkySettings =
            serde_json::from_str(r#"{"mode":"procedural","topColor":[0.1,0.2,0.3]}"#)
                .expect("sky settings");
        assert_eq!(settings.mode, SkyMode::Procedural);
        assert_eq!(
            settings.cloud_coverage,
            SkySettings::default().cloud_coverage
        );
        assert_eq!(
            settings.cloud_brightness,
            SkySettings::default().cloud_brightness
        );
    }

    #[test]
    fn an_old_environment_without_the_new_fog_settings_still_loads() {
        let environment: WorldEnvironment =
            serde_json::from_str(r#"{"fogColor":[0.5,0.6,0.7],"fogDensity":0.01}"#)
                .expect("world environment");
        assert_eq!(environment.fog_density, 0.01);
        assert_eq!(
            environment.fog_sky_blend,
            WorldEnvironment::default().fog_sky_blend
        );
        assert_eq!(
            environment.fog_height_falloff,
            WorldEnvironment::default().fog_height_falloff
        );
        assert_eq!(
            environment.fog_base_height,
            WorldEnvironment::default().fog_base_height
        );
    }

    #[test]
    fn the_fog_can_follow_the_sky() {
        let environment = WorldEnvironment::default();
        assert_eq!(environment.fog_sky_blend, 1.0);
        assert_eq!(environment.fog_density, 0.0);
    }
}
