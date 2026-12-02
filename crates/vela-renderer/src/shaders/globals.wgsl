// The uniforms of the renderer.
//
// Every pass of the renderer reads the same uniform block, so the struct is shared: a
// change here changes the layout of the buffer for the scene pass, the shadow pass, the
// background pass, the overlay pass and the passes that build the environment maps.
//
// The layout has to match the `Globals` struct of `crates/vela-renderer/src/renderer.rs`
// exactly. Every member is four floats wide, so the struct has no padding.

struct Globals {
    view_projection: mat4x4<f32>,
    inverse_view_projection: mat4x4<f32>,
    light_view_projection: mat4x4<f32>,
    camera_position: vec4<f32>,
    light_direction: vec4<f32>,
    light_color: vec4<f32>,
    ambient_color: vec4<f32>,
    sky_solid_color: vec4<f32>,
    sky_top_color: vec4<f32>,
    sky_horizon_color: vec4<f32>,
    sky_bottom_color: vec4<f32>,
    environment_params: vec4<f32>,
    render_params: vec4<f32>,
    fog_color: vec4<f32>,
    time_seconds: vec4<f32>,
    atmosphere_params: vec4<f32>,
    fog_params: vec4<f32>,
    /// The parameters of the image based lighting.
    ///
    /// x = how much of the environment light is used, y = the number of mip levels of
    /// the prefiltered map minus one, z = the roughness that the last mip level holds.
    ibl_params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
