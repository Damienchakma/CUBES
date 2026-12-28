//! Shader validation.
//!
//! The shaders are compiled by the graphics driver when the renderer starts, so a
//! mistake in a WGSL file only shows up as a blank screen on a machine with a working
//! GPU. Validating them with `naga` in a unit test catches the mistake on any machine,
//! which matters when the renderer cannot be run.

/// Every shader the renderer loads, with the name used in the failure message.
///
/// The wind and the sky are shared includes: the scene pass and the shadow pass have to
/// move the vegetation the same way, and the water has to reflect the same sky as the
/// background pass draws.
const SHADERS: &[(&str, &str)] = &[
    (
        "scene.wgsl",
        concat!(
            include_str!("shaders/globals.wgsl"),
            include_str!("shaders/wind.wgsl"),
            include_str!("shaders/sky.wgsl"),
            include_str!("shaders/octahedral.wgsl"),
            include_str!("shaders/scene.wgsl")
        ),
    ),
    (
        "ao.wgsl",
        concat!(
            include_str!("shaders/globals.wgsl"),
            include_str!("shaders/octahedral.wgsl"),
            include_str!("shaders/ao_common.wgsl"),
            include_str!("shaders/ao.wgsl")
        ),
    ),
    (
        "ao_blur.wgsl",
        concat!(
            include_str!("shaders/globals.wgsl"),
            include_str!("shaders/ao_common.wgsl"),
            include_str!("shaders/ao_blur.wgsl")
        ),
    ),
    (
        "environment.wgsl",
        concat!(
            include_str!("shaders/globals.wgsl"),
            include_str!("shaders/sky.wgsl"),
            include_str!("shaders/environment.wgsl")
        ),
    ),
    (
        "shadow.wgsl",
        concat!(
            include_str!("shaders/globals.wgsl"),
            include_str!("shaders/wind.wgsl"),
            include_str!("shaders/shadow.wgsl")
        ),
    ),
    (
        "overlay.wgsl",
        concat!(
            include_str!("shaders/globals.wgsl"),
            include_str!("shaders/overlay.wgsl")
        ),
    ),
    (
        "ibl_sky.wgsl",
        concat!(
            include_str!("shaders/globals.wgsl"),
            include_str!("shaders/sky.wgsl"),
            include_str!("shaders/cube.wgsl"),
            include_str!("shaders/ibl_sky.wgsl")
        ),
    ),
    (
        "ibl_convolve.wgsl",
        concat!(
            include_str!("shaders/cube.wgsl"),
            include_str!("shaders/ibl_convolve.wgsl")
        ),
    ),
    (
        "ibl_brdf.wgsl",
        concat!(
            include_str!("shaders/cube.wgsl"),
            include_str!("shaders/ibl_brdf.wgsl")
        ),
    ),
    ("post.wgsl", include_str!("shaders/post.wgsl")),
    (
        "image_display.wgsl",
        include_str!("shaders/image_display.wgsl"),
    ),
];

#[test]
fn every_shader_compiles() {
    for (name, source) in SHADERS {
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|error| {
            panic!("{name} does not parse:\n{}", error.emit_to_string(source))
        });
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .unwrap_or_else(|error| panic!("{name} is not valid:\n{error:?}"));
    }
}

#[test]
fn the_scene_shader_keeps_the_water_path() {
    // The water surface is shaded on its own path. Losing it would turn the pond into a
    // flat blue rectangle, so the test pins the entry point down.
    let source = include_str!("shaders/scene.wgsl");
    assert!(
        source.contains("fn shade_water("),
        "the scene shader lost its water shading path"
    );
    assert!(
        source.contains("input.uv.y"),
        "the water shader no longer reads the baked depth"
    );
    assert!(
        source.contains("discard;"),
        "the water shader no longer discards the fragments outside the pond"
    );
}

#[test]
fn the_scene_shader_paints_flagged_terrain_by_slope_and_height() {
    // Terrain painting is gated on the material flag in material.z, reads
    // the sheet-normalised height varying and the geometric-normal slope,
    // and mirrors the offline band edges. Losing any of these would
    // silently unpaint (or wrongly paint) the terrain sheets.
    let scene = include_str!("shaders/scene.wgsl");
    assert!(
        scene.contains("fn terrain_paint_color("),
        "the scene shader lost its terrain painting"
    );
    assert!(
        scene.contains("input.material.z > 0.5"),
        "terrain painting is no longer gated on the material flag"
    );
    assert!(
        scene.contains("@location(10) terrain_height: f32"),
        "the scene shader no longer carries the sheet-normalised height"
    );
    assert!(
        scene.contains("terrain_paint_color(base_color, input.terrain_height, slope)"),
        "the terrain paint is no longer applied to the base colour"
    );
    for band in [
        "smoothstep(0.10, 0.55, local_height)",
        "smoothstep(0.35, 0.75, slope)",
        "smoothstep(0.72, 0.95, local_height)",
        "smoothstep(0.90, 1.0, local_height)",
        "smoothstep(0.25, 0.55, slope)",
    ] {
        assert!(
            scene.contains(band),
            "the scene shader lost the offline band {band}"
        );
    }
}

#[test]
fn the_vegetation_moves_with_the_wind_in_both_passes() {
    // The shadow of a tree has to stay under the tree while it moves, so the scene pass
    // and the shadow pass have to apply the same displacement.
    let wind = include_str!("shaders/wind.wgsl");
    let scene = include_str!("shaders/scene.wgsl");
    let shadow = include_str!("shaders/shadow.wgsl");
    assert!(
        wind.contains("fn wind_offset("),
        "the shared wind function is missing"
    );
    for (name, source) in [("scene", scene), ("shadow", shadow)] {
        assert!(
            source.contains("wind_offset("),
            "the {name} pass does not apply the wind"
        );
        assert!(
            source.contains("@location(12) wind: f32"),
            "the {name} pass does not read the wind of the instance"
        );
    }
}

#[test]
fn the_water_reflects_the_same_sky_as_the_background() {
    // The sky is a shared include: if the water used its own copy of the sky, the
    // reflection would not match the sky behind the pond.
    let sky = include_str!("shaders/sky.wgsl");
    let scene = include_str!("shaders/scene.wgsl");
    let environment = include_str!("shaders/environment.wgsl");
    assert!(
        sky.contains("fn sky_color("),
        "the shared sky function is missing"
    );
    assert!(
        sky.contains("fn atmosphere_sky("),
        "the atmosphere sky is missing"
    );
    assert!(
        scene.contains("sky_color(direction)"),
        "the water does not reflect the shared sky"
    );
    assert!(
        environment.contains("sky_color(ray)"),
        "the background pass does not draw the shared sky"
    );
}

#[test]
fn no_smoothstep_has_descending_edges() {
    // WGSL leaves the result of `smoothstep` undefined when the first edge is not
    // smaller than the second one. It happens to work on the current drivers, which
    // is exactly why it has to be caught here.
    for (name, source) in SHADERS {
        for call in smoothstep_calls(source) {
            let (low, high) = match (call.low, call.high) {
                (Some(low), Some(high)) => (low, high),
                _ => continue,
            };
            assert!(
                low < high,
                "{name} has a smoothstep with descending edges ({low} then {high})"
            );
        }
    }
}

/// One call of `smoothstep` with its two edges.
struct SmoothstepCall {
    low: Option<f32>,
    high: Option<f32>,
}

/// Finds every call of `smoothstep` in a shader and reads its two edges.
///
/// Only literal numbers are read; an edge that is written as an expression is
/// skipped, because its order cannot be decided without running the shader.
fn smoothstep_calls(source: &str) -> Vec<SmoothstepCall> {
    let mut calls = Vec::new();
    let mut rest = source;
    while let Some(position) = rest.find("smoothstep(") {
        rest = &rest[position + "smoothstep(".len()..];
        let end = rest.find(')').unwrap_or(rest.len());
        let arguments = &rest[..end];
        let parts: Vec<&str> = arguments.split(',').map(str::trim).collect();
        calls.push(SmoothstepCall {
            low: parts.first().and_then(|part| part.parse::<f32>().ok()),
            high: parts.get(1).and_then(|part| part.parse::<f32>().ok()),
        });
    }
    calls
}

#[test]
fn the_light_shafts_are_bounded_and_gated() {
    // The shafts march from each pixel towards the sun over the HDR image.
    // The march has to stay bounded (a fixed sample count) and has to be off
    // when the sun is off screen or the strength is zero: an unbounded or
    // always-on march costs frames for nothing.
    let post = include_str!("shaders/post.wgsl");
    let rays = post
        .split("fn god_rays(")
        .nth(1)
        .and_then(|rest| rest.split("@fragment").next())
        .expect("the light-shaft march is missing");
    assert!(
        rays.contains("params.sun_visible <= 0.0 || params.godray_intensity <= 0.0"),
        "the shafts are not gated on the sun being on screen"
    );
    assert!(
        rays.contains("for (var sample = 0; sample < 24; sample++)"),
        "the shaft march is not the bounded 24-sample loop"
    );
    assert!(
        rays.contains("clamp(coord"),
        "the march samples outside the HDR image"
    );
    // The shafts are scaled by their strength and added before exposure and
    // tonemapping, like the rest of the HDR image.
    assert!(
        post.contains("let shafts = god_rays(uv) * params.godray_intensity;"),
        "the shafts are not scaled by their strength"
    );
}

#[test]
fn the_ground_below_the_horizon_is_not_scattered_light() {
    // The ground is a surface: its colour is an albedo. Multiplying it with the
    // strength of the atmosphere turned it into a white sheet and polluted the lower
    // half of the environment with the light of the sun.
    let sky = include_str!("shaders/sky.wgsl");
    let ground = sky
        .split("let ground = ")
        .nth(1)
        .and_then(|rest| rest.split(';').next())
        .expect("the ground of the sky is missing");
    assert!(
        !ground.contains("strength"),
        "the ground of the sky is still scaled with the strength of the atmosphere"
    );
    assert!(
        ground.contains("sky_bottom_color"),
        "the ground of the sky does not use the colour of the scene"
    );
}

#[test]
fn the_scene_shader_lights_the_surfaces_with_the_environment() {
    // The image based lighting is the light of the sky. Without it the sky is only a
    // picture behind the scene and the surfaces are lit by a flat colour.
    let scene = include_str!("shaders/scene.wgsl");
    assert!(
        scene.contains("irradiance_cube"),
        "the scene shader does not read the irradiance map"
    );
    assert!(
        scene.contains("prefiltered_cube"),
        "the scene shader does not read the prefiltered map"
    );
    assert!(
        scene.contains("brdf_lut"),
        "the scene shader does not read the lookup table of the environment"
    );
    assert!(
        scene.contains("globals.ibl_params.x"),
        "the strength of the environment light is not read"
    );
    // HDRI water reflections must read the specular prefiltered cube, not the
    // diffuse irradiance cube, or water collapses to a flat grey wash.
    let sky_ref_start = scene
        .find("fn sky_reflection(")
        .expect("sky_reflection function exists");
    let sky_ref_body = &scene[sky_ref_start..sky_ref_start + 500];
    assert!(
        sky_ref_body.contains("prefiltered_cube"),
        "HDRI sky_reflection must sample prefiltered_cube"
    );
    // The IBL sky cube pass must restore the broad solar glow (no sharp disc)
    // in HDRI mode so LDR HDRIs stay consistent with environment.wgsl.
    let ibl_sky = include_str!("shaders/ibl_sky.wgsl");
    assert!(
        ibl_sky.contains("pow(cos_sun, 3.0)"),
        "ibl_sky.wgsl must include broad HDRI solar halo"
    );
    // The background HDRI pass restores the visible white-gold solar glow
    // independently of the irradiance map's tuned halo.
    let environment = include_str!("shaders/environment.wgsl");
    assert!(
        environment.contains("pow(cos_sun, 3.0) * 0.9"),
        "environment.wgsl must include the broad HDRI background solar glow"
    );
}

#[test]
fn the_water_sky_fallback_respects_canopy_occlusion() {
    // Where SSR misses, the HDRI sky is the fallback. In a forest the canopy
    // hides most of that sky above the stream, so the sun's shadow visibility
    // at the water point has to attenuate the fallback rather than reflecting
    // an unoccluded sky over shaded water.
    let scene = include_str!("shaders/scene.wgsl");
    let start = scene
        .find("fn shade_water(")
        .expect("shade_water function exists");
    let end = scene[start..]
        .find("/// The haze between the camera and a point in the world.")
        .expect("shade_water ends at apply_fog");
    let body = &scene[start..start + end];
    assert!(
        body.contains("mix(0.42, 1.0, shadow)"),
        "water sky fallback must be attenuated by canopy shadow"
    );
    assert!(
        body.contains("sky_reflection(reflection_direction, roughness)"),
        "water must still reflect the shared sky"
    );
    // Submerged bed darkening preserves the water surface radiance while
    // attenuating the dry bed term of the alpha blend.
    assert!(
        body.contains("let wet_opacity = clamp(1.0 - (1.0 - opacity) * wet")
            && body.contains("color *= opacity / max(wet_opacity, 0.01)"),
        "water must darken the submerged bed without dimming the surface"
    );
}

#[test]
fn the_ambient_occlusion_darkens_the_ambient_light_and_not_the_sun() {
    // The occlusion says where the sky cannot reach. It has to darken the
    // ambient light and the reflection of the sky, and it must leave the light
    // of the sun alone: the shadow map already says where the sun cannot reach.
    let scene = include_str!("shaders/scene.wgsl");
    assert!(
        scene.contains("occlusion_map"),
        "the scene shader does not read the occlusion"
    );
    assert!(
        scene.contains("specular_occlusion"),
        "the reflection of the sky is not blocked where the sky is blocked"
    );
    assert!(
        scene.contains("let occlusion = clamp(ao * screen_ao, 0.0, 1.0);"),
        "the occlusion is not mixed with the occlusion of the material"
    );
    // The sun is shaded before the occlusion is read, and the occlusion is
    // never multiplied into the direct light.
    let direct = scene
        .split("var direct = vec3<f32>(0.0);")
        .nth(1)
        .and_then(|rest| rest.split("let ao =").next())
        .expect("the direct light of the sun is missing");
    assert!(
        !direct.contains("screen_ao"),
        "the occlusion darkens the light of the sun"
    );
}

#[test]
fn the_depth_of_the_occlusion_is_the_depth_of_the_picture() {
    // The occlusion pass draws the depth and the normals of the scene. It has
    // to use the same vertex shader as the picture, so that the wind moves the
    // vegetation the same way in both, and it has to cut out the foliage, so
    // that the depth of the picture and the depth of the occlusion agree.
    let scene = include_str!("shaders/scene.wgsl");
    assert!(
        scene.contains("fn prepass_fragment("),
        "the scene shader lost the pass of the occlusion"
    );
    let prepass = scene
        .split("fn prepass_fragment(")
        .nth(1)
        .expect("the pass of the occlusion is missing");
    assert!(
        prepass.contains("discard;"),
        "the pass of the occlusion does not cut out the foliage"
    );
    assert!(
        prepass.contains("octahedral_encode("),
        "the pass of the occlusion does not write the normal"
    );
}

#[test]
fn the_scene_shader_lights_the_surfaces_with_the_point_lights() {
    // The renderer packs up to twelve point lights into the globals; the
    // shader must read them, attenuate them by range, and add their term.
    // Losing the loop would silently put the lanterns back to emissive-only.
    let scene = include_str!("shaders/scene.wgsl");
    let globals = include_str!("shaders/globals.wgsl");
    assert!(
        globals.contains("array<vec4<f32>, 24>"),
        "the globals no longer pack twelve point lights (two vectors each)"
    );
    assert!(
        scene.contains("fn point_light_attenuation("),
        "the point-light attenuation is missing"
    );
    assert!(
        scene.contains("globals.point_lights["),
        "the scene shader does not read the packed point lights"
    );
    assert!(
        scene.contains("point_direct"),
        "the point-light term is not added to the lit colour"
    );
}

#[test]
fn the_point_light_loop_does_not_overwrite_the_surface_albedo() {
    // `base_color` feeds the ambient and IBL terms after the point light loop.
    // A leftover debug assignment of the cube-shadow factor to `base_color`
    // turned the ambient of every surface near a lantern into un-albedoed grey
    // (and black inside a point shadow).
    let scene = include_str!("shaders/scene.wgsl");
    let start = scene
        .find("for (var point_index = 0u;")
        .expect("the point light loop is missing");
    let end = scene[start..]
        .find("let spot_count")
        .expect("the point light loop has no end")
        + start;
    let body = &scene[start..end];
    assert!(
        body.contains("let shadow = point_shadow_factor(")
            && body.contains(
                "point_direct += terms * radiance * attenuation * point_normal_dot_light * shadow;"
            ),
        "the point light term must be scaled by its cube shadow exactly once"
    );
    assert!(
        !body.contains("base_color ="),
        "the point light loop must not overwrite the surface albedo used by ambient and IBL"
    );
}

#[test]
fn the_environment_maps_are_built_from_the_same_sky_as_the_background() {
    // The sky cube map is the environment of the scene, so it has to be the same sky
    // that the background pass draws.
    let sky = include_str!("shaders/sky.wgsl");
    let ibl_sky = include_str!("shaders/ibl_sky.wgsl");
    assert!(
        sky.contains("fn sky_dome("),
        "the shared sky function is missing"
    );
    assert!(
        ibl_sky.contains("sky_dome(direction)"),
        "the sky cube map is not built from the shared sky"
    );
    // The sun itself is not part of the environment: the direct light of the sun is
    // already in the scene, and the disc of the sun would burn out every reflection.
    assert!(
        !ibl_sky.contains("sky_color("),
        "the sun disc ended up in the environment map"
    );
}
