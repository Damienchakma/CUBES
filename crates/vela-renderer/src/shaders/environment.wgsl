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

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let sky_mode = globals.environment_params.y;
    if (sky_mode < -0.5) {
        return vec4<f32>(globals.sky_solid_color.rgb, 1.0);
    }

    let near_point = globals.inverse_view_projection * vec4<f32>(input.ndc, 0.0, 1.0);
    let far_point = globals.inverse_view_projection * vec4<f32>(input.ndc, 1.0, 1.0);
    let ray = normalize(far_point.xyz / far_point.w - near_point.xyz / near_point.w);

    let color = sky_color(ray);

    let mapped = apply_tone_mapping(color);
    if (globals.render_params.x < -0.5) {
        return vec4<f32>(mapped, 1.0);
    }
    let gamma = pow(mapped, vec3<f32>(1.0 / 2.2));
    return vec4<f32>(gamma, 1.0);
}
