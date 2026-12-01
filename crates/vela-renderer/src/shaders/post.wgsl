// HDR post-processing: exposure, threshold bloom and ACES filmic tonemapping.

struct PostParams {
    exposure: f32,
    bloom_threshold: f32,
    bloom_intensity: f32,
    texel_size: f32,
};

@group(0) @binding(0) var hdr_texture: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> params: PostParams;

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(positions[index], 0.0, 1.0);
}

fn bright(uv: vec2<f32>) -> vec3<f32> {
    let color = textureSampleLevel(hdr_texture, linear_sampler, uv, 0.0).rgb;
    let luminance = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    return color * max(0.0, luminance - params.bloom_threshold);
}

fn aces(color: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((color * (a * color + b)) / (color * (c * color + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let dimensions = textureDimensions(hdr_texture);
    let uv = position.xy / vec2<f32>(dimensions);
    let hdr = textureSampleLevel(hdr_texture, linear_sampler, uv, 0.0).rgb;

    // 12-tap approximate bloom; cheap enough for full resolution and smooth at distance.
    var bloom = vec3<f32>(0.0);
    let step = params.texel_size * 3.0;
    bloom += bright(uv + vec2<f32>(step, 0.0));
    bloom += bright(uv - vec2<f32>(step, 0.0));
    bloom += bright(uv + vec2<f32>(0.0, step));
    bloom += bright(uv - vec2<f32>(0.0, step));
    bloom += bright(uv + vec2<f32>(step, step) * 0.7);
    bloom += bright(uv - vec2<f32>(step, step) * 0.7);
    bloom += bright(uv + vec2<f32>(step, -step) * 0.7);
    bloom += bright(uv - vec2<f32>(step, -step) * 0.7);
    bloom /= 8.0;

    let color = (hdr + bloom * params.bloom_intensity) * params.exposure;
    let mapped = aces(color);
    // The swapchain is a plain UNORM format (`Bgra8Unorm`), which stores the value as-is and
    // does not perform an sRGB transfer function. The encoded value therefore has to be
    // written here, exactly as the direct-to-surface scene path does.
    let gamma = pow(mapped, vec3<f32>(1.0 / 2.2));
    return vec4<f32>(gamma, 1.0);
}
