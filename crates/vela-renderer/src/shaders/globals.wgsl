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
    /// The matrices of the cascades of the shadow map.
    ///
    /// The scene is split into slices along the view and every slice has its own
    /// shadow map, so the near ground has a sharp shadow. The matrix of the
    /// cascade that the fragment belongs to is chosen with the distances in
    /// `shadow_params`.
    light_view_projection_0: mat4x4<f32>,
    light_view_projection_1: mat4x4<f32>,
    light_view_projection_2: mat4x4<f32>,
    camera_position: vec4<f32>,
    /// The direction the camera looks at.
    ///
    /// The cascades are split along the view, so the shader has to know how deep
    /// a fragment is in the view and not how far it is from the camera.
    camera_forward: vec4<f32>,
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
    /// The parameters of the cascades of the shadow map.
    ///
    /// x = the distance where the first cascade ends, y = the distance where the
    /// second one ends, z = the number of cascades, w = the distance where the
    /// shadows stop.
    shadow_params: vec4<f32>,
    /// The depth range of the cascades of the shadow map.
    ///
    /// The bias of a shadow is a part of the depth of the map, so it has to
    /// shrink when the depth range of the map grows. A bias that is right for
    /// the near cascade would lift the shadow off the ground by metres in the
    /// far one. The three values are the depth ranges of the three cascades, in
    /// world metres.
    cascade_params: vec4<f32>,
    /// The size of a texel of the cascades of the shadow map.
    ///
    /// A texel of the far cascade covers many metres, so the shadow needs a
    /// bigger margin there than in the near cascade. The three values are the
    /// sizes of a texel of the three cascades, in world metres.
    cascade_offsets: vec4<f32>,
    /// The parameters of the ambient occlusion and of the screen-space
    /// reflections.
    ///
    /// x = how far the occlusion search reaches, in metres, y = how much the
    /// occlusion darkens the ambient light, z = the number of points the
    /// search takes in the hemisphere above every pixel, w = screen-space
    /// reflections usable this frame (1.0 or 0.0). The w component is the
    /// successor of the old `ao_params.w`: it reports SSR readiness alone and
    /// does not follow the ambient occlusion toggle, so turning occlusion off
    /// no longer silently turns the water reflections off.
    ao_ssr_params: vec4<f32>,
    /// The size of the picture.
    ///
    /// x = the width in pixels, y = the height in pixels, z = one divided by
    /// the width, w = one divided by the height.
    screen_params: vec4<f32>,
    /// How many point lights are packed below (x) and how many spot lights
    /// are packed after them (y); the rest is padding. Points and spots
    /// share one combined budget of the twelve nearest lights to the
    /// camera, chosen by the renderer each frame, so a scene may hold
    /// more lights than this.
    point_light_params: vec4<f32>,
    /// The packed point lights, two vectors per light: position in metres
    /// with range in w, then colour with intensity in w. Unused slots are
    /// zero. The array holds 24 vectors for the renderer's cap of 12 lights.
    /// This block is unchanged by spot lights: point-only scenes pack and
    /// shade bit-identically to before.
    point_lights: array<vec4<f32>, 24>,
    /// The packed spot lights, four vectors per light: position in metres
    /// with range in w, colour with intensity in w, direction with the
    /// inner cone cosine in w, then the outer cone cosine in x. Unused
    /// slots are zero. A spot needs thirteen scalars (position, range,
    /// colour, intensity, direction, inner and outer cosines), one more
    /// than three vectors hold, so the fourth vector carries the outer
    /// cosine alone rather than bit-packing or octahedral-encoding the
    /// direction. The array holds 48 vectors for the renderer's cap of
    /// 12 spot slots (the combined twelve-light budget, worst case all
    /// spots).
    spot_lights: array<vec4<f32>, 48>,
    /// One entry per packed point light (the `point_lights` order): x = the
    /// cube layer of its shadow in `point_shadow_maps`, or -1 when it casts
    /// none; y = the far plane (the light's range) of that cube; z = the
    /// depth bias; w = unused.
    point_shadow_layers: array<vec4<f32>, 12>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
