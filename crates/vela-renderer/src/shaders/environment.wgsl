struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vertex_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let position = positions[vertex_index];
    var output: VertexOutput;
    output.clip_position = vec4<f32>(position, 1.0, 1.0);
    output.ndc = position;
    return output;
}

fn apply_tone_mapping(color: vec3<f32>) -> vec3<f32> {
    let exposed = max(color * globals.environment_params.x, vec3<f32>(0.0));
    let mode = globals.render_params.x;
    if (mode < -0.5) {
        return max(color, vec3<f32>(0.0));
    }
    if (mode < 0.5) {
        return clamp(exposed, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if (mode < 1.5) {
        return exposed / (vec3<f32>(1.0) + exposed);
    }
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp(
        (exposed * (a * exposed + vec3<f32>(b)))
            / (exposed * (c * exposed + vec3<f32>(d)) + vec3<f32>(e)),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
}

/// Interleaved gradient noise in [0, 1): the same hash the AO search uses
/// for its per-pixel rotation, shared here so the sky dither and the
/// occlusion noise are one definition.
fn pixel_hash(pixel: vec2<i32>) -> f32 {
    var hash = u32(max(pixel.x, 0)) * 374761393u + u32(max(pixel.y, 0)) * 668265263u;
    hash = (hash ^ (hash >> 13u)) * 1274126177u;
    hash = hash ^ (hash >> 16u);
    return f32(hash & 0x00FFFFFFu) * (1.0 / 16777216.0);
}

@group(1) @binding(0) var hdri_texture: texture_2d<f32>;
@group(1) @binding(1) var hdri_sampler: sampler;

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let sky_mode = globals.environment_params.y;
    if (sky_mode < -0.5) {
        return vec4<f32>(globals.sky_solid_color.rgb, 1.0);
    }

    let near_point = globals.inverse_view_projection * vec4<f32>(input.ndc, 0.0, 1.0);
    let far_point = globals.inverse_view_projection * vec4<f32>(input.ndc, 1.0, 1.0);
    let ray = normalize(far_point.xyz / far_point.w - near_point.xyz / near_point.w);

    var color: vec3<f32>;
    if (sky_mode > 3.5) {
        // An equirectangular HDRI (mode 4): the direction becomes longitude
        // and latitude. The image is tone-mapped when it is imported, so it
        // is sampled as ordinary sRGB colour.
        let direction = normalize(ray);
        let uv = vec2<f32>(
            atan2(direction.z, direction.x) / (2.0 * 3.14159265) + 0.5,
            acos(clamp(direction.y, -1.0, 1.0)) / 3.14159265,
        );
        color = textureSample(hdri_texture, hdri_sampler, uv).rgb;
        // An LDR HDRI cannot hold the sun's real dynamic range, so its solar
        // halo is restored from the scene's directional sun. The sky and the
        // water/fog reflections then agree on where the light comes from.
        let light_length = length(globals.light_direction.xyz);
        let has_light = step(0.0001, light_length)
            * step(0.0001, max(globals.light_color.r, max(globals.light_color.g, globals.light_color.b)));
        if (has_light > 0.5) {
            let sun_dir = -globals.light_direction.xyz / light_length;
            let cos_sun = max(dot(direction, sun_dir), 0.0);
            // The imported LDR HDRI has no solar dynamic range; restore the
            // broad white-gold glow of the reference sky without touching the
            // irradiance or prefiltered maps that light the scene and water.
            let glow = pow(cos_sun, 3.0) * 0.9
                + pow(cos_sun, 24.0) * 1.2
                + smoothstep(0.9995, 0.9999, cos_sun) * 4.0;
            color += globals.light_color.rgb * glow
                * (globals.environment_params.z / 8.0);
        }
    } else {
        color = sky_color(ray);
    }

    let mapped = apply_tone_mapping(color);
    // Ordered dither breaks the visible banding of smooth gradients (the
    // banded purple sky in captures) at 8-bit output. Exposure-independent
    // amplitude: dark night skies are exactly where banding bites hardest,
    // so scaling by exposure (previous version) nearly removed it there.
    // The runtime path also dithers in display space in post.wgsl; this
    // pass covers the editor/direct-to-surface path.
    let dither = (pixel_hash(vec2<i32>(input.clip_position.xy)) - 0.5)
        * (1.5 / 255.0);
    var output = mapped + vec3<f32>(dither);
    if (globals.render_params.x < -0.5) {
        return vec4<f32>(max(output, vec3<f32>(0.0)), 1.0);
    }
    output = pow(max(output, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(output, 1.0);
}
