// HDR post-processing: exposure, threshold bloom and ACES filmic tonemapping.

struct PostParams {
    exposure: f32,
    bloom_threshold: f32,
    bloom_intensity: f32,
    texel_size: f32,
    // The sun's screen UV and the light-shaft strength (0 disables them).
    sun_uv: vec2<f32>,
    godray_intensity: f32,
    sun_visible: f32,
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

/// Interleaved gradient noise in [0, 1) — same definition as the sky/AO
/// passes, so the whole frame shares one dither hash.
fn pixel_hash(pixel: vec2<i32>) -> f32 {
    var hash = u32(max(pixel.x, 0)) * 374761393u + u32(max(pixel.y, 0)) * 668265263u;
    hash = (hash ^ (hash >> 13u)) * 1274126177u;
    hash = hash ^ (hash >> 16u);
    return f32(hash & 0x00FFFFFFu) * (1.0 / 16777216.0);
}

/// Screen-space light shafts: march from this pixel towards the sun,
/// keeping only the bright sky that can scatter along the way. Cheap,
/// bounded (24 fixed samples) and only drawn while the sun is on screen.
fn god_rays(uv: vec2<f32>) -> vec3<f32> {
    if (params.sun_visible <= 0.0 || params.godray_intensity <= 0.0) {
        return vec3<f32>(0.0);
    }
    let delta = (uv - params.sun_uv) / 24.0;
    var coord = uv;
    var accum = vec3<f32>(0.0);
    var decay = 1.0;
    for (var sample = 0; sample < 24; sample++) {
        coord -= delta;
        let texel = textureSampleLevel(
            hdr_texture, linear_sampler, clamp(coord, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
        accum += max(vec3<f32>(0.0), texel - vec3<f32>(params.bloom_threshold)) * decay;
        decay *= 0.96;
    }
    return accum / 24.0;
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

    let shafts = god_rays(uv) * params.godray_intensity;
    let color = (hdr + bloom * params.bloom_intensity + shafts) * params.exposure;
    let mapped = aces(color);
    // The swapchain is a plain UNORM format (`Bgra8Unorm`), which stores the value as-is and
    // does not perform an sRGB transfer function. The encoded value therefore has to be
    // written here, exactly as the direct-to-surface scene path does.
    let gamma = pow(mapped, vec3<f32>(1.0 / 2.2));
    // Display-space ordered dither, exposure-independent: this is where
    // smooth gradients (fog-tinted sky included) quantise to 8-bit bands.
    let dither = (pixel_hash(vec2<i32>(position.xy)) - 0.5) * (1.5 / 255.0);
    return vec4<f32>(clamp(gamma + vec3<f32>(dither), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
