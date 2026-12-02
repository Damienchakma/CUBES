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
            include_str!("shaders/wind.wgsl"),
            include_str!("shaders/sky.wgsl"),
            include_str!("shaders/scene.wgsl")
        ),
    ),
    (
        "environment.wgsl",
        concat!(
            include_str!("shaders/sky.wgsl"),
            include_str!("shaders/environment.wgsl")
        ),
    ),
    (
        "shadow.wgsl",
        concat!(
            include_str!("shaders/wind.wgsl"),
            include_str!("shaders/shadow.wgsl")
        ),
    ),
    ("overlay.wgsl", include_str!("shaders/overlay.wgsl")),
    ("post.wgsl", include_str!("shaders/post.wgsl")),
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
