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
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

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

fn hash_2d(value: vec2<f32>) -> f32 {
    let dot_value = dot(value, vec2<f32>(127.1, 311.7));
    return fract(sin(dot_value) * 43758.5453123);
}

fn value_noise(value: vec2<f32>) -> f32 {
    let cell = floor(value);
    let fraction = fract(value);
    let interpolation = fraction * fraction * (3.0 - 2.0 * fraction);
    let bottom = mix(hash_2d(cell), hash_2d(cell + vec2<f32>(1.0, 0.0)), interpolation.x);
    let top = mix(hash_2d(cell + vec2<f32>(0.0, 1.0)), hash_2d(cell + vec2<f32>(1.0, 1.0)), interpolation.x);
    return mix(bottom, top, interpolation.y);
}

fn fbm(value: vec2<f32>) -> f32 {
    var amplitude = 0.5;
    var total = 0.0;
    var coordinate = value;
    for (var octave = 0; octave < 4; octave = octave + 1) {
        total = total + value_noise(coordinate) * amplitude;
        coordinate = coordinate * 2.03 + vec2<f32>(17.1, 9.2);
        amplitude = amplitude * 0.5;
    }
    return total;
}

fn sky_gradient(direction: vec3<f32>) -> vec3<f32> {
    let height = direction.y;
    if (height >= 0.0) {
        let blend = pow(clamp(height, 0.0, 1.0), 0.55);
        return mix(globals.sky_horizon_color.rgb, globals.sky_top_color.rgb, blend);
    }
    let blend = pow(clamp(-height, 0.0, 1.0), 0.7);
    return mix(globals.sky_horizon_color.rgb, globals.sky_bottom_color.rgb, blend);
}

fn procedural_sky(direction: vec3<f32>) -> vec3<f32> {
    var color = sky_gradient(direction);
    let horizon = 1.0 - smoothstep(0.0, 0.34, abs(direction.y));
    let cloud_coordinate = direction.xz / max(abs(direction.y) + 0.18, 0.18);
    let cloud_noise = fbm(cloud_coordinate * 2.1 + vec2<f32>(4.7, 8.3));
    let cloud = smoothstep(0.48, 0.76, cloud_noise) * horizon;
    color = mix(color, vec3<f32>(0.9, 0.94, 1.0), cloud * 0.42);
    return color;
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

    var color = globals.sky_solid_color.rgb;
    if (sky_mode > 0.5) {
        color = sky_gradient(ray);
    }
    if (sky_mode > 1.5) {
        color = procedural_sky(ray);
    }

    let light_length = length(globals.light_direction.xyz);
    let has_light = step(0.0001, light_length)
        * step(0.0001, max(globals.light_color.r, max(globals.light_color.g, globals.light_color.b)));
    let sun_direction = -globals.light_direction.xyz / max(light_length, 0.0001);
    let sun_alignment = max(dot(ray, sun_direction), 0.0);
    let sun_disc = smoothstep(0.99935, 0.99982, sun_alignment) * has_light;
    let sun_glow = pow(sun_alignment, 256.0) * 0.22 * has_light;
    let sun_intensity = globals.environment_params.z * has_light;
    color = color + vec3<f32>(1.0, 0.92, 0.76) * (sun_disc * sun_intensity + sun_glow);

    let mapped = apply_tone_mapping(color);
    if (globals.render_params.x < -0.5) {
        return vec4<f32>(mapped, 1.0);
    }
    let gamma = pow(mapped, vec3<f32>(1.0 / 2.2));
    return vec4<f32>(gamma, 1.0);
}

