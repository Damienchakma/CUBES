// The lookup table of the environment BRDF.
//
// The split sum approximation splits the reflection of a rough surface into two
// parts: the prefiltered environment map, which holds the light of the environment,
// and this table, which holds how much of that light the surface actually reflects
// for a given angle between the normal and the view and a given roughness.
//
// The table holds two numbers per texel:
//   x = the scale of the Fresnel term
//   y = the bias of the Fresnel term
//
// The x axis is the angle between the normal and the view, the y axis is the
// roughness.

struct BrdfParams {
    /// x = the size of the table in pixels.
    size: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: BrdfParams;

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
fn brdf_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = position.xy / params.size.x;
    let normal_dot_view = max(uv.x, 0.002);
    let roughness = max(uv.y, 0.002);

    // The normal points along z, the view direction lies in the plane of the normal.
    let normal = vec3<f32>(0.0, 0.0, 1.0);
    let view = vec3<f32>(sqrt(max(1.0 - normal_dot_view * normal_dot_view, 0.0)), 0.0, normal_dot_view);

    let count = 128u;
    var scale = 0.0;
    var bias = 0.0;
    for (var index = 0u; index < count; index = index + 1u) {
        let half_vector = importance_sample_ggx(normal, roughness, hammersley(index, count));
        let direction = reflect(-view, half_vector);
        let normal_dot_direction = max(direction.z, 0.0);
        if (normal_dot_direction > 0.0) {
            let normal_dot_half = max(half_vector.z, 0.0);
            let view_dot_half = max(dot(view, half_vector), 0.0);
            let geometry = geometry_schlick_ggx(normal_dot_view, roughness);
            let visibility = geometry * view_dot_half
                / max(normal_dot_half * normal_dot_view, 0.0001);
            let fresnel = pow(1.0 - view_dot_half, 5.0);
            scale += (1.0 - fresnel) * visibility;
            bias += fresnel * visibility;
        }
    }
    return vec4<f32>(scale / f32(count), bias / f32(count), 0.0, 1.0);
}
