//! Shader validation.
//!
//! The shaders are compiled by the graphics driver when the renderer starts, so a
//! mistake in a WGSL file only shows up as a blank screen on a machine with a working
//! GPU. Validating them with `naga` in a unit test catches the mistake on any machine,
//! which matters when the renderer cannot be run.

/// Every shader the renderer loads, with the name used in the failure message.
const SHADERS: &[(&str, &str)] = &[
    ("scene.wgsl", include_str!("shaders/scene.wgsl")),
    ("environment.wgsl", include_str!("shaders/environment.wgsl")),
    ("shadow.wgsl", include_str!("shaders/shadow.wgsl")),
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
