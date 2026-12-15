//! Terrain material painting for the realtime scene shader.
//!
//! The offline CPU landscape path already paints height/slope bands over a
//! terrain sheet (`terrain_albedo` in `vela-scene`'s `offline.rs`): valley
//! grass darkens low ground, rock takes the steep slopes and the high
//! ground, and snow caps the very top where the surface still faces up.
//! This module is the realtime mirror of that band logic, with one
//! deliberate change of anchoring (see below), so the editor viewport, the
//! runtime and the offline landscape proofer band a mountain the same way.
//!
//! The band edges are the offline ones exactly:
//!
//! | band | offline `smoothstep` | realtime |
//! |---|---|---|
//! | valley → meadow (height) | `(0.10, 0.55, local)` | same |
//! | rock on steeps (slope) | `(0.35, 0.75, slope)` | same |
//! | rock near the peak (height) | `(0.72, 0.95, local) × 0.7` | same |
//! | snowline (height) | `(0.9, 1.0, local)` | same |
//! | snow keeps off steeps (slope) | descending `(0.55, 0.25, slope)` | `1 − smoothstep(0.25, 0.55, slope)` (WGSL forbids descending edges) |
//!
//! `local` is the sheet-normalised height (0 at the sheet base, 1 at the
//! top of its possible relief) and `slope = 1 − normal.y`, exactly as the
//! offline path computes them from the finite-difference normal. In the
//! realtime shader the vertex stage derives `local` from the instance
//! model matrix (translation Y and Y scale against the canonical 0.42 m
//! sheet height) and the fragment stage takes the slope from the geometric
//! vertex normal, before any normal-map perturbation.
//!
//! The one deliberate divergence is colour anchoring. The offline path
//! replaces the albedo with absolute grass/meadow/rock/snow colours; the
//! realtime path must not, because the authored base colour is the scene's
//! palette (the Emerald Horizons greens, the Dark Fantasy moor under its
//! night grade) and an absolute snow white would fight that grade. So the
//! authored colour is treated as the offline *meadow* reference and every
//! band is a fixed multiplier of it, derived from the offline colours:
//!
//! * valley: `grass / meadow` = `[0.16/0.30, 0.34/0.42, 0.12/0.16]` =
//!   `[0.53, 0.81, 0.75]`, applied at the bottom of the height band and
//!   fading to 1.0 (the authored colour unchanged) at its top — lowlands
//!   darken towards grass without double-brightening the authored look;
//! * rock: `rock / meadow` = `[1.20, 0.79, 1.88]`, with the blue ratio
//!   damped to 1.50 because the offline meadow's blue channel is so small
//!   that the raw ratio would turn every authored green violet-grey;
//! * snow: `snow / meadow` = `[3.07, 2.24, 6.06]`, flattened to
//!   `[2.60, 2.30, 2.20]` for the same reason — snow brightens the authored
//!   hue instead of replacing it, so a bright authored mountain still
//!   reaches near-white while a dark moor only gains a muted frost light.
//!
//! `terrain_paint_color` below is the CPU mirror of `terrain_paint_color`
//! in `scene.wgsl`; keep the two in step (the pattern `point_light_attenuation`
//! in `scene_adapter.rs` already follows).

/// The valley darkening at the bottom of the height band: the offline
/// grass colour as a multiplier of its meadow colour.
const GRASS_MULT: [f32; 3] = [0.53, 0.81, 0.75];
/// The rock tint as a multiplier of the authored (meadow) colour. The blue
/// channel is the offline `rock / meadow` ratio damped from 1.88 to 1.50.
const ROCK_MULT: [f32; 3] = [1.20, 0.79, 1.50];
/// The snow tint as a multiplier of the authored (meadow) colour. The
/// offline `snow / meadow` ratios `[3.07, 2.24, 6.06]` flattened so snow
/// brightens the authored hue under any grade instead of clipping blue.
const SNOW_MULT: [f32; 3] = [2.60, 2.30, 2.20];

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn mul3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

/// The slope measure the bands read: 0 on a surface facing straight up,
/// rising towards 1 as the normal tips over. Mirrors `1.0 - normal[1]`
/// in `offline.rs` `shade_terrain`.
pub fn terrain_slope(normal_y: f32) -> f32 {
    1.0 - normal_y.clamp(0.0, 1.0)
}

/// Paints one authored terrain base colour by its sheet-normalised height
/// (`local_height`, 0 at the sheet base and 1 at the top of its relief)
/// and its `slope` (see [`terrain_slope`]).
///
/// This is the CPU mirror of `terrain_paint_color` in `scene.wgsl`; keep
/// the two in step. The mix order follows `offline.rs` exactly: valley
/// darkening first, then rock on steeps, then rock near the peak, then
/// snow where the height and the facing-up softening agree.
pub fn terrain_paint_color(base_color: [f32; 3], local_height: f32, slope: f32) -> [f32; 3] {
    let valley = smoothstep(0.10, 0.55, local_height);
    let mut color = mul3(base_color, mix3(GRASS_MULT, [1.0, 1.0, 1.0], valley));
    let rock = mul3(base_color, ROCK_MULT);
    color = mix3(color, rock, smoothstep(0.35, 0.75, slope));
    color = mix3(color, rock, smoothstep(0.72, 0.95, local_height) * 0.7);
    let snow = mul3(base_color, SNOW_MULT);
    let facing_up = 1.0 - smoothstep(0.25, 0.55, slope);
    mix3(color, snow, smoothstep(0.90, 1.0, local_height) * facing_up)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: [f32; 3] = [0.30, 0.42, 0.22];

    fn assert_color(actual: [f32; 3], expected: [f32; 3]) {
        for (channel, (got, want)) in actual.iter().zip(expected.iter()).enumerate() {
            assert!(
                (got - want).abs() < 0.001,
                "channel {channel}: got {got}, want {want} (actual {actual:?})"
            );
        }
    }

    #[test]
    fn slope_is_zero_facing_up_and_one_tipped_over() {
        assert_eq!(terrain_slope(1.0), 0.0);
        assert_eq!(terrain_slope(0.0), 1.0);
        assert!((terrain_slope(0.65) - 0.35).abs() < 0.000001);
        // A downward normal clamps to the flat case's opposite band edge.
        assert_eq!(terrain_slope(-0.5), 1.0);
        assert_eq!(terrain_slope(1.5), 0.0);
    }

    #[test]
    fn low_flat_ground_darkens_towards_the_offline_grass() {
        // Bottom of the valley band: authored (meadow) × grass/meadow.
        assert_color(
            terrain_paint_color(BASE, 0.0, 0.0),
            [0.30 * 0.53, 0.42 * 0.81, 0.22 * 0.75],
        );
    }

    #[test]
    fn mid_height_flat_ground_keeps_the_authored_colour() {
        // At and above the top of the valley band nothing has happened yet:
        // the authored colour is the meadow reference.
        assert_color(terrain_paint_color(BASE, 0.55, 0.0), BASE);
        assert_color(terrain_paint_color(BASE, 0.70, 0.10), BASE);
    }

    #[test]
    fn steep_slopes_take_the_rock_multiplier() {
        // Top of the slope band (slope 0.75) at a mid height: pure rock.
        assert_color(
            terrain_paint_color(BASE, 0.55, 0.75),
            [0.30 * 1.20, 0.42 * 0.79, 0.22 * 1.50],
        );
        // Middle of the slope band is the halfway mix to rock.
        let rock = [0.30 * 1.20, 0.42 * 0.79, 0.22 * 1.50];
        assert_color(terrain_paint_color(BASE, 0.55, 0.55), mix3(BASE, rock, 0.5));
    }

    #[test]
    fn high_ground_gains_rock_even_when_flat() {
        // Top of the peak-rock band (local 0.95), flat: 70% of the way to
        // rock from the authored colour, before any snow.
        let rock = [0.30 * 1.20, 0.42 * 0.79, 0.22 * 1.50];
        let peaked = mix3(BASE, rock, 0.7);
        // At local 0.95 the snow band is halfway (smoothstep 0.9..1.0 at
        // 0.95) and a flat surface faces fully up, so snow takes half of
        // what is left.
        let snow = [0.30 * 2.60, 0.42 * 2.30, 0.22 * 2.20];
        assert_color(
            terrain_paint_color(BASE, 0.95, 0.0),
            mix3(peaked, snow, 0.5),
        );
        // Just below the peak-rock band nothing has happened yet.
        assert_color(terrain_paint_color(BASE, 0.72, 0.0), BASE);
    }

    #[test]
    fn the_snowline_caps_flat_top_ground_with_the_snow_multiplier() {
        assert_color(
            terrain_paint_color(BASE, 1.0, 0.0),
            [0.30 * 2.60, 0.42 * 2.30, 0.22 * 2.20],
        );
    }

    #[test]
    fn steep_top_ground_stays_rock_no_snow() {
        // Slope 0.75 is past the snow facing band (gone by slope 0.55) and
        // at the top of the rock slope band, so the summit keeps its rock.
        assert_color(
            terrain_paint_color(BASE, 1.0, 0.75),
            [0.30 * 1.20, 0.42 * 0.79, 0.22 * 1.50],
        );
    }

    #[test]
    fn snow_facing_softens_halfway_through_its_slope_band() {
        // Slope 0.40 is the middle of the facing band (0.25..0.55), so the
        // snow amount at the very top is halved. Expected colour computed
        // by hand through the same mix order as the offline path.
        let rock = [0.30 * 1.20, 0.42 * 0.79, 0.22 * 1.50];
        let snow_t = 1.0 * (1.0 - 0.5);
        // smoothstep(0.35, 0.75, 0.40): t = 0.125, so t²(3 − 2t) ≈ 0.043.
        let after_slope_rock = mix3(BASE, rock, 0.042_968_75);
        let after_peak_rock = mix3(after_slope_rock, rock, 0.7);
        let snow = [0.30 * 2.60, 0.42 * 2.30, 0.22 * 2.20];
        assert_color(
            terrain_paint_color(BASE, 1.0, 0.40),
            mix3(after_peak_rock, snow, snow_t),
        );
    }

    #[test]
    fn bands_are_smooth_no_hard_steps() {
        // Walking the height and the slope in fine steps must never jump:
        // every band is a smoothstep, so neighbouring samples stay close.
        // The narrowest band (the 0.90..1.0 snowline) has the steepest
        // smoothstep slope, so the walk uses 400 steps and the bound is
        // sized to that band's steepest legitimate change, well under the
        // step a hard quantised band would make.
        for slope in [0.0, 0.3, 0.5, 0.8] {
            let mut previous = terrain_paint_color(BASE, 0.0, slope);
            for step in 1..=400 {
                let current = terrain_paint_color(BASE, step as f32 / 400.0, slope);
                for channel in 0..3 {
                    let jump = (current[channel] - previous[channel]).abs();
                    assert!(
                        jump < 0.04,
                        "height step {step} (slope {slope}) jumped {jump} on channel {channel}"
                    );
                }
                previous = current;
            }
        }
        for local in [0.0, 0.5, 0.85, 1.0] {
            let mut previous = terrain_paint_color(BASE, local, 0.0);
            for step in 1..=400 {
                let current = terrain_paint_color(BASE, local, step as f32 / 400.0);
                for channel in 0..3 {
                    let jump = (current[channel] - previous[channel]).abs();
                    assert!(
                        jump < 0.04,
                        "slope step {step} (local {local}) jumped {jump} on channel {channel}"
                    );
                }
                previous = current;
            }
        }
    }

    #[test]
    fn a_dark_night_palette_stays_dark_under_the_paint() {
        // The Dark Fantasy moor authored colour: even its snow cap is a
        // muted brightening of the authored colour, not the offline
        // absolute snow white, so the night grade survives the paint.
        let moor = [0.09, 0.19, 0.14];
        let capped = terrain_paint_color(moor, 1.0, 0.0);
        assert_color(capped, [0.09 * 2.60, 0.19 * 2.30, 0.14 * 2.20]);
        assert!(capped[0] < 0.30 && capped[1] < 0.50 && capped[2] < 0.40);
    }
}
