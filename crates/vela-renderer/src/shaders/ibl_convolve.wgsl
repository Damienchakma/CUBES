// The convolutions of the environment.
//
// Two maps are built from the sky cube map:
//
//   - the irradiance map: the light that falls on a surface from the whole hemisphere
//     around its normal. It is the cosine convolution of the sky.
//   - the prefiltered specular map: the reflection of the environment for a given
//     roughness. Every mip level of the map holds one roughness, and the reflection
//     is the GGX distribution of the microfacets of a rough surface.
//
// Both passes sample the sky cube map, so they need the cube as a texture and a
// sampler that clamps to the edge of the face.

struct ConvolutionParams {
    /// x = the face of the cube, y = the number of samples, z = the size of the face.
    face: vec4<u32>,
    /// x = the roughness of this pass, y = the number of mip levels of the map.
    settings: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: ConvolutionParams;
@group(0) @binding(1) var env_cube: texture_cube<f32>;
@group(0) @binding(2) var env_sampler: sampler;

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
fn irradiance_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = f32(params.face.z);
    let uv = position.xy / size;
    let normal = cube_direction(
        params.face.x,
        uv.x * 2.0 - 1.0,
        uv.y * 2.0 - 1.0,
    );
    let count = max(params.face.y, 1u);
    // The cosine distribution is the distribution of the light of a diffuse surface:
    // the cosine of the integration cancels against the probability of the sample, so
    // the average of the environment over these directions is already the irradiance
    // divided by pi.
    var total = vec3<f32>(0.0);
    for (var index = 0u; index < count; index = index + 1u) {
        let direction = cosine_direction(normal, hammersley(index, count));
        total += textureSampleLevel(env_cube, env_sampler, direction, 0.0).rgb;
    }
    return vec4<f32>(total / f32(count), 1.0);
}

@fragment
fn prefilter_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = f32(params.face.z);
    let uv = position.xy / size;
    let normal = cube_direction(
        params.face.x,
        uv.x * 2.0 - 1.0,
        uv.y * 2.0 - 1.0,
    );
    let roughness = clamp(params.settings.x, 0.0, 1.0);
    let count = max(params.face.y, 1u);
    // The view direction is taken to be the normal, so the reflection is the mirror
    // direction around the normal. That is the usual approximation for a prefiltered
    // map: it makes the reflection independent of the view, which is what lets the
    // map be a function of the roughness alone.
    var total = vec3<f32>(0.0);
    var weight = 0.0;
    for (var index = 0u; index < count; index = index + 1u) {
        let half_vector = importance_sample_ggx(normal, roughness, hammersley(index, count));
        let direction = reflect(-normal, half_vector);
        let normal_dot_direction = dot(normal, direction);
        if (normal_dot_direction > 0.0) {
            total += textureSampleLevel(env_cube, env_sampler, direction, 0.0).rgb
                * normal_dot_direction;
            weight += normal_dot_direction;
        }
    }
    if (weight <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    return vec4<f32>(total / weight, 1.0);
}
