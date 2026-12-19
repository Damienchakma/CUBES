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
    /// An equirectangular HDR image lights the sky (the path is the scene's
    /// `skyHdri`). The colours above are the fallback while it loads.
    Hdri,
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
            Self::Hdri => 4,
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

/// One named artistic environment preset: a complete, real configuration of
/// sky, fog, ambient light and exposure, in the spirit of the classic
/// landscape renderers without copying any of them.
#[allow(clippy::too_many_arguments)]
fn preset_sky(
    mode: SkyMode,
    top: [f32; 3],
    horizon: [f32; 3],
    bottom: [f32; 3],
    sun: f32,
    clouds: f32,
    strength: f32,
    mie: f32,
    cloud_brightness: f32,
    ibl: f32,
) -> SkySettings {
    SkySettings {
        mode,
        solid_color: top,
        top_color: top,
        horizon_color: horizon,
        bottom_color: bottom,
        sun_disc_intensity: sun,
        cloud_coverage: clouds,
        atmosphere_strength: strength,
        mie_asymmetry: mie,
        cloud_brightness,
        ibl_intensity: ibl,
    }
}

#[allow(clippy::too_many_arguments)]
fn preset_env(
    sky: SkySettings,
    ambient: [f32; 3],
    ambient_intensity: f32,
    exposure: f32,
    fog_color: [f32; 3],
    fog_density: f32,
    fog_sky_blend: f32,
    fog_height_falloff: f32,
    fog_base_height: f32,
) -> WorldEnvironment {
    WorldEnvironment {
        sky,
        ambient_color: ambient,
        ambient_intensity,
        exposure,
        tone_mapping: ToneMappingMode::Aces,
        fog_color,
        fog_density,
        fog_sky_blend,
        fog_height_falloff,
        fog_base_height,
    }
}

/// The artistic presets offered by the World inspector, in display order.
pub fn artistic_presets() -> Vec<(&'static str, WorldEnvironment)> {
    vec![
        (
            "Emerald Horizons",
            preset_env(
                preset_sky(
                    SkyMode::Atmosphere,
                    [0.25, 0.55, 0.65],
                    [0.75, 0.88, 0.72],
                    [0.16, 0.26, 0.18],
                    8.0,
                    0.3,
                    24.0,
                    0.7,
                    1.05,
                    1.0,
                ),
                [0.55, 0.68, 0.55],
                0.42,
                1.1,
                [0.62, 0.74, 0.70],
                0.0006,
                0.35,
                0.05,
                0.0,
            ),
        ),
        (
            "Misty Mountains",
            preset_env(
                preset_sky(
                    SkyMode::Atmosphere,
                    [0.45, 0.55, 0.68],
                    [0.72, 0.78, 0.84],
                    [0.30, 0.36, 0.40],
                    6.0,
                    0.75,
                    16.0,
                    0.85,
                    0.8,
                    0.85,
                ),
                [0.60, 0.66, 0.72],
                0.5,
                1.0,
                [0.66, 0.72, 0.78],
                0.0022,
                0.6,
                0.03,
                0.0,
            ),
        ),
        (
            "Oceanic World",
            preset_env(
                preset_sky(
                    SkyMode::Atmosphere,
                    [0.12, 0.42, 0.68],
                    [0.70, 0.90, 0.95],
                    [0.05, 0.20, 0.30],
                    9.0,
                    0.25,
                    22.0,
                    0.65,
                    1.1,
                    1.0,
                ),
                [0.50, 0.68, 0.80],
                0.45,
                1.15,
                [0.60, 0.78, 0.85],
                0.0009,
                0.5,
                0.04,
                0.0,
            ),
        ),
        (
            "Classic CGI",
            preset_env(
                preset_sky(
                    SkyMode::Gradient,
                    [0.18, 0.38, 0.72],
                    [0.98, 0.82, 0.60],
                    [0.35, 0.28, 0.20],
                    10.0,
                    0.0,
                    20.0,
                    0.76,
                    1.0,
                    0.7,
                ),
                [0.70, 0.62, 0.50],
                0.4,
                1.25,
                [0.85, 0.78, 0.66],
                0.0012,
                0.4,
                0.02,
                0.0,
            ),
        ),
        (
            "Dreamscape",
            preset_env(
                preset_sky(
                    SkyMode::Procedural,
                    [0.35, 0.22, 0.55],
                    [0.95, 0.62, 0.55],
                    [0.18, 0.14, 0.30],
                    12.0,
                    0.5,
                    18.0,
                    0.8,
                    1.15,
                    0.9,
                ),
                [0.62, 0.55, 0.72],
                0.45,
                1.2,
                [0.80, 0.66, 0.72],
                0.0016,
                0.45,
                0.04,
                0.0,
            ),
        ),
        (
            "Alien Planet",
            preset_env(
                preset_sky(
                    SkyMode::Atmosphere,
                    [0.30, 0.18, 0.45],
                    [0.85, 0.55, 0.35],
                    [0.20, 0.12, 0.20],
                    14.0,
                    0.2,
                    30.0,
                    0.9,
                    0.9,
                    0.8,
                ),
                [0.65, 0.50, 0.55],
                0.4,
                1.1,
                [0.75, 0.60, 0.52],
                0.0018,
                0.5,
                0.06,
                0.0,
            ),
        ),
        (
            "Retro Dark Fantasy",
            preset_env(
                preset_sky(
                    SkyMode::Gradient,
                    [0.015, 0.020, 0.070],
                    [0.160, 0.100, 0.280],
                    [0.020, 0.015, 0.040],
                    2.5,
                    0.65,
                    8.0,
                    0.85,
                    0.35,
                    0.25,
                ),
                [0.18, 0.16, 0.32],
                0.35,
                0.90,
                [0.130, 0.100, 0.240],
                0.005,
                0.55,
                0.08,
                2.0,
            ),
        ),
    ]
}

/// Looks up one artistic preset by name, ignoring case and surrounding
/// whitespace. Unknown names return `None` rather than a silent default.
pub fn artistic_preset(name: &str) -> Option<WorldEnvironment> {
    let wanted = name.trim().to_lowercase();
    artistic_presets()
        .into_iter()
        .find(|(preset_name, _)| preset_name.to_lowercase() == wanted)
        .map(|(_, environment)| environment)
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
            // The HDRI's own colour is a texture; the horizon is the
            // fallback while it loads or in the CPU paths.
            SkyMode::Gradient | SkyMode::Procedural | SkyMode::Atmosphere | SkyMode::Hdri => {
                self.sky.horizon_color
            }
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
    fn artistic_presets_are_real_distinct_configurations() {
        let presets = artistic_presets();
        assert!(presets.len() >= 6);
        for (name, environment) in &presets {
            assert!(
                environment.fog_density.is_finite() && environment.fog_density >= 0.0,
                "{name}"
            );
            assert!(
                environment.exposure.is_finite() && environment.exposure > 0.0,
                "{name}"
            );
            assert!(environment.sky.atmosphere_strength.is_finite(), "{name}");
            assert!(environment.fog_sky_blend.is_finite(), "{name}");
            for component in environment
                .sky
                .horizon_color
                .iter()
                .chain(environment.fog_color.iter())
            {
                assert!(component.is_finite() && *component >= 0.0, "{name}");
            }
        }
        for (index, (name, environment)) in presets.iter().enumerate() {
            for (other_name, other) in presets.iter().skip(index + 1) {
                assert_ne!(environment, other, "{name} duplicates {other_name}");
            }
            // Round-trip through the scene format: a preset that cannot be
            // saved and reloaded is not a preset.
            let json = serde_json::to_string(environment).unwrap();
            let loaded: WorldEnvironment = serde_json::from_str(&json).unwrap();
            assert_eq!(&loaded, environment, "preset {name} did not round-trip");
        }
        assert_eq!(
            artistic_preset(" misty mountains ").unwrap().fog_density,
            artistic_preset("Misty Mountains").unwrap().fog_density
        );
        assert!(artistic_preset("No Such Place").is_none());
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
