// The sky cube map.
//
// The sky of the scene is rendered into the six faces of a cube map. That cube map is
// the environment of the scene: the irradiance map and the prefiltered specular map
// are both convolutions of it.
//
// The pass draws a full screen triangle into one face of the cube. The direction of
// the texel is built from the face and the position inside the face.

struct FaceParams {
    /// x = the face of the cube (0 to 5), y = the size of the face in pixels.
    face: vec4<u32>,
    padding: vec4<f32>,
};

@group(1) @binding(0) var<uniform> face_params: FaceParams;
// The equirectangular HDRI of the sky (group 2 of this pass only).
@group(2) @binding(0) var hdri_texture: texture_2d<f32>;
@group(2) @binding(1) var hdri_sampler: sampler;

@vertex
fn fullscreen_vertex(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(positions[vertex_index], 1.0, 1.0);
}

@fragment
fn sky_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = f32(face_params.face.y);
    let uv = position.xy / size;
    let direction = cube_direction(
        face_params.face.x,
        uv.x * 2.0 - 1.0,
        uv.y * 2.0 - 1.0,
    );
    // The sun itself is not part of the environment: the direct light of the sun is
    // already in the scene, and the disc of the sun would make the reflections of a
    // rough surface burn out.
    if (globals.environment_params.y > 3.5) {
        // An HDRI sky: the image is the environment, so the lighting maps are
        // built from it instead of the gradient.
        let uv = vec2<f32>(
            atan2(direction.z, direction.x) / (2.0 * 3.14159265) + 0.5,
            acos(clamp(direction.y, -1.0, 1.0)) / 3.14159265,
        );
        var color = textureSample(hdri_texture, hdri_sampler, uv).rgb;
        // Restore the broad Mie-like solar glow (no sharp disc) so LDR HDRIs
        // still give warm directional skylight and consistent sky/water IBL.
        let light_length = length(globals.light_direction.xyz);
        let has_light = step(0.0001, light_length)
            * step(0.0001, max(globals.light_color.r, max(globals.light_color.g, globals.light_color.b)));
        if (has_light > 0.5) {
            let sun_dir = -globals.light_direction.xyz / light_length;
            let cos_sun = max(dot(direction, sun_dir), 0.0);
            let glow = pow(cos_sun, 3.0) * 0.35 + pow(cos_sun, 24.0) * 0.45;
            color += globals.light_color.rgb * glow * (globals.environment_params.z / 8.0);
        }
        return vec4<f32>(color, 1.0);
    }
    return vec4<f32>(sky_dome(direction), 1.0);
}
