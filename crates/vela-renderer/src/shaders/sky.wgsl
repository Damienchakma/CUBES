// The sky.
//
// This file is included by the background pass and by the scene pass, so the water
// reflects exactly the sky that is drawn behind it.
//
// Four modes are supported, selected by `globals.environment_params.y`:
//
//   -1  the legacy flat background
//    0  a solid colour
//    1  a gradient between the horizon and the zenith
//    2  the gradient with a layer of clouds
//    3  an atmosphere: the colour of the sky is computed from the direction of the
//       sun, so the sky, the light and the water stay consistent with each other
//
// The atmosphere is an analytic single scattering model: the Rayleigh scattering of the
// air and the Mie scattering of the aerosols, with the optical depth of the
// atmosphere estimated from the air mass of the ray (the Kasten-Young formula). It is
// not a full simulation of the atmosphere — there is no multiple scattering and no
// ozone — but it gives a blue sky at noon, a red sky at sunset, a bright halo around
// the sun and a horizon that is brighter than the zenith.

/// The Rayleigh coefficient of the air, per unit of zenith optical depth.
///
/// The blue of the sky is the blue channel of this vector: the short wavelengths are
/// scattered much more strongly than the long ones.
const RAYLEIGH = vec3<f32>(0.0464, 0.108, 0.265);

/// The Mie coefficient of the aerosols, per unit of zenith optical depth.
///
/// The aerosols scatter every wavelength the same way, so they make the sky white
/// around the sun and add the haze at the horizon.
const MIE = vec3<f32>(0.018);

/// The turn of every octave of the noise, so the grids do not line up.
const ROTATION = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);

fn hash_2d(value: vec2<f32>) -> f32 {
    // A hash without a sine: it has no visible pattern, not even on the axes.
    var p = fract(value * vec2<f32>(0.1031, 0.1030));
    p += dot(p, p.yx + 33.33);
    return fract((p.x + p.y) * p.x);
}

fn value_noise(value: vec2<f32>) -> f32 {
    let cell = floor(value);
    let fraction = fract(value);
    // The quintic interpolation: the first and the second derivative vanish at the
    // edges of a cell, so the noise has no visible grid.
    let interpolation = fraction * fraction * fraction
        * (fraction * (fraction * 6.0 - 15.0) + 10.0);
    let bottom = mix(hash_2d(cell), hash_2d(cell + vec2<f32>(1.0, 0.0)), interpolation.x);
    let top = mix(hash_2d(cell + vec2<f32>(0.0, 1.0)), hash_2d(cell + vec2<f32>(1.0, 1.0)), interpolation.x);
    return mix(bottom, top, interpolation.y);
}

/// Four octaves of value noise: the structure of the clouds.
///
/// Every octave is turned, so the grid of the noise does not line up with the grid of
/// the octave below it.
fn sky_noise(value: vec2<f32>) -> f32 {
    var amplitude = 0.5;
    var total = 0.0;
    var coordinate = value;
    for (var octave = 0; octave < 4; octave = octave + 1) {
        total = total + value_noise(coordinate) * amplitude;
        coordinate = ROTATION * coordinate * 2.03 + vec2<f32>(17.1, 9.2);
        amplitude = amplitude * 0.5;
    }
    return total;
}

/// The gradient between the horizon and the zenith, from the colours of the scene.
fn sky_gradient(direction: vec3<f32>) -> vec3<f32> {
    let height = direction.y;
    if (height >= 0.0) {
        let blend = pow(clamp(height, 0.0, 1.0), 0.55);
        return mix(globals.sky_horizon_color.rgb, globals.sky_top_color.rgb, blend);
    }
    let blend = pow(clamp(-height, 0.0, 1.0), 0.7);
    return mix(globals.sky_horizon_color.rgb, globals.sky_bottom_color.rgb, blend);
}

/// The layer of clouds, as a number between 0 and 1.
///
/// The clouds are projected on a plane above the camera, so they stretch towards the
/// horizon the way real clouds do. The stretch is limited, otherwise the noise becomes
/// too fine to see near the horizon.
fn cloud_coverage(direction: vec3<f32>) -> f32 {
    if (direction.y <= 0.0) {
        return 0.0;
    }
    // The clouds are on a plane above the camera. The projection is smooth in every
    // direction, so the clouds stretch towards the horizon without a seam.
    let coordinate = direction.xz / (direction.y + 0.25) * 1.1 + vec2<f32>(4.7, 8.3);
    let noise = sky_noise(coordinate);
    return smoothstep(0.52, 0.78, noise);
}

/// The sky of the scene, with the clouds of the procedural mode.
fn procedural_sky(direction: vec3<f32>) -> vec3<f32> {
    var color = sky_gradient(direction);
    let horizon = 1.0 - smoothstep(0.0, 0.34, abs(direction.y));
    let cloud = cloud_coverage(direction) * horizon;
    color = mix(color, vec3<f32>(0.9, 0.94, 1.0), cloud * 0.42);
    return color;
}

/// How much atmosphere a ray crosses, relative to a ray straight up.
///
/// This is the Kasten-Young formula: the air mass is 1 at the zenith and about 36 at
/// the horizon, which is what makes the horizon bright and the sun red at sunset.
fn air_mass(cosine: f32) -> f32 {
    let zenith = degrees(acos(clamp(cosine, -1.0, 1.0)));
    let denominator = max(cosine, 0.0) + 0.15 * pow(max(93.885 - zenith, 0.05), -1.253);
    return clamp(1.0 / denominator, 1.0, 40.0);
}

/// The colour of the sky, computed from the direction of the sun.
///
/// The light of the sun crosses the whole atmosphere before it reaches the air that
/// scatters it, so the direct sunlight is red at sunset. The air that scatters it is
/// lit by that same light, and the amount of it that reaches the eye grows towards the
/// horizon, where the ray crosses more air.
fn atmosphere_sky(direction: vec3<f32>, sun_direction: vec3<f32>) -> vec3<f32> {
    let optical = RAYLEIGH + MIE;
    let sun_mass = air_mass(sun_direction.y);
    let view_mass = air_mass(direction.y);

    // The light that lights the sky has travelled a shorter way than the light that
    // reaches the ground, because it is scattered on the way. The factor is the
    // approximation of that shorter path: without it, the whole sky turns as red as
    // the sun itself at sunset.
    let sky_mass = min(sun_mass * 0.4, 20.0);
    let sun_transmittance = exp(-optical * sky_mass);

    // The light that reaches the eye is the light that was scattered on the way, so the
    // horizon is brighter than the zenith.
    let view_transmittance = exp(-optical * view_mass);
    let depth = (vec3<f32>(1.0) - view_transmittance) / optical;

    let cos_gamma = clamp(dot(direction, sun_direction), -1.0, 1.0);
    // The Rayleigh phase function: the scattering is strongest at a right angle.
    let phase_rayleigh = 0.0596831 * (1.0 + cos_gamma * cos_gamma);
    // The Mie phase function: the aerosols scatter strongly towards the sun.
    let g = clamp(globals.atmosphere_params.z, 0.0, 0.95);
    let denominator = max(1.0 + g * g - 2.0 * g * cos_gamma, 0.0001);
    let phase_mie = (1.0 - g * g) / (4.0 * 3.14159265 * pow(denominator, 1.5));

    // The colour of the sun, without its strength: the strength of the light belongs to
    // the surfaces, not to the sky. The tint of the sun warms the sky a little, but the
    // blue of the Rayleigh scattering has to survive it.
    let light = globals.light_color.rgb;
    let brightest = max(max(light.r, light.g), max(light.b, 0.0001));
    let sun_tint = light / brightest;
    let sky_tint = mix(vec3<f32>(1.0), sun_tint, 0.5);

    let strength = globals.atmosphere_params.y;
    var color = (RAYLEIGH * phase_rayleigh + MIE * phase_mie)
        * sun_transmittance
        * depth
        * sky_tint
        * strength;

    // Below the horizon there is no sky, only the ground and the haze over it.
    // The edges of the smoothstep have to be in order: a descending pair leaves the
    // result undefined in WGSL.
    let below = 1.0 - smoothstep(-0.06, 0.02, direction.y);
    // The ground is a surface, not scattered light: its colour is an albedo and it
    // must not be scaled by the strength of the atmosphere. Scaling it turned the
    // ground into a white sheet and polluted the lower half of the environment.
    let ground = globals.sky_bottom_color.rgb * sky_tint * 0.25;
    color = mix(color, ground, below);

    // The clouds are lit by the sun, so they are brighter on the side of the sun.
    let cloud = cloud_coverage(direction);
    let towards_sun = pow(max(cos_gamma, 0.0), 3.0);
    let cloud_color = mix(
        vec3<f32>(globals.atmosphere_params.w),
        vec3<f32>(1.35, 1.24, 1.08),
        towards_sun,
    ) * sky_tint;
    color = mix(color, cloud_color, cloud * globals.atmosphere_params.x);
    return color;
}

/// The sky in a direction, without the sun.
///
/// The fog and the water use this, because the disc of the sun must not appear in
/// every fragment that is covered by haze.
fn sky_dome(direction: vec3<f32>) -> vec3<f32> {
    let mode = globals.environment_params.y;
    if (mode < -0.5) {
        return globals.sky_solid_color.rgb;
    }

    let light_length = length(globals.light_direction.xyz);
    let has_light = step(0.0001, light_length)
        * step(0.0001, max(globals.light_color.r, max(globals.light_color.g, globals.light_color.b)));
    let sun_direction = -globals.light_direction.xyz / max(light_length, 0.0001);

    var color = globals.sky_solid_color.rgb;
    if (mode > 0.5 && mode < 1.5) {
        color = sky_gradient(direction);
    } else if (mode > 1.5 && mode < 2.5) {
        color = procedural_sky(direction);
    } else if (mode > 2.5 && mode < 3.5) {
        color = atmosphere_sky(direction, sun_direction);
    } else if (mode > 3.5) {
        // An HDRI sky lights the scene through its imported image; the shared
        // path (water, fog, environment cube) uses the authored gradient plus
        // the same solar halo the background pass adds.
        color = sky_gradient(direction);
        if (has_light > 0.5) {
            let glow = pow(max(dot(direction, sun_direction), 0.0), 3.0) * 0.7
                + pow(max(dot(direction, sun_direction), 0.0), 24.0) * 0.9;
            color += globals.light_color.rgb * glow * (globals.environment_params.z / 8.0);
        }
    }
    return color;
}

/// The sky in a direction, with the sun and its halo.
///
/// The sun is part of the sky and not of the background pass, so the water reflects
/// it as well.
fn sky_color(direction: vec3<f32>) -> vec3<f32> {
    var color = sky_dome(direction);

    let light_length = length(globals.light_direction.xyz);
    let has_light = step(0.0001, light_length)
        * step(0.0001, max(globals.light_color.r, max(globals.light_color.g, globals.light_color.b)));
    let sun_direction = -globals.light_direction.xyz / max(light_length, 0.0001);

    // The disc of the sun and the halo around it.
    let sun_alignment = max(dot(direction, sun_direction), 0.0);
    let sun_disc = smoothstep(0.99935, 0.99982, sun_alignment) * has_light;
    let sun_glow = pow(sun_alignment, 256.0) * 0.22 * has_light;
    let sun_intensity = globals.environment_params.z * has_light;
    color = color + vec3<f32>(1.0, 0.92, 0.76) * (sun_disc * sun_intensity + sun_glow);
    return color;
}
