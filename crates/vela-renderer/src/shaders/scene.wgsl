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

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) model_0: vec4<f32>,
    @location(4) model_1: vec4<f32>,
    @location(5) model_2: vec4<f32>,
    @location(6) model_3: vec4<f32>,
    @location(7) base_color: vec4<f32>,
    @location(8) material: vec4<f32>,
    @location(9) emissive_factor: vec4<f32>,
    @location(10) splat_mode: f32,
    @location(11) water_mode: f32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) base_color: vec4<f32>,
    @location(4) material: vec4<f32>,
    @location(5) emissive_factor: vec4<f32>,
    @location(6) splat_mode: f32,
    @location(7) water_mode: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var base_color_texture: texture_2d<f32>;
@group(1) @binding(1) var base_color_sampler: sampler;
@group(1) @binding(2) var normal_texture: texture_2d<f32>;
@group(1) @binding(3) var metallic_roughness_texture: texture_2d<f32>;
@group(1) @binding(4) var occlusion_texture: texture_2d<f32>;
@group(1) @binding(5) var emissive_texture: texture_2d<f32>;
@group(1) @binding(6) var splat_texture: texture_2d<f32>;
@group(1) @binding(7) var layer1_texture: texture_2d<f32>;
@group(1) @binding(8) var layer2_texture: texture_2d<f32>;
@group(1) @binding(9) var layer3_texture: texture_2d<f32>;
@group(2) @binding(0) var shadow_map: texture_depth_2d;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;

@vertex
fn vertex_main(input: VertexInput) -> VertexOutput {
    let model = mat4x4<f32>(
        input.model_0,
        input.model_1,
        input.model_2,
        input.model_3,
    );
    let world_position = model * vec4<f32>(input.position, 1.0);
    var output: VertexOutput;
    output.clip_position = globals.view_projection * world_position;
    output.world_position = world_position.xyz;
    output.normal = normalize((model * vec4<f32>(input.normal, 0.0)).xyz);
    output.uv = input.uv;
    output.base_color = input.base_color;
    output.material = input.material;
    output.emissive_factor = input.emissive_factor;
    output.splat_mode = input.splat_mode;
    output.water_mode = input.water_mode;
    return output;
}

fn distribution_ggx(normal: vec3<f32>, halfway: vec3<f32>, roughness: f32) -> f32 {
    let alpha = roughness * roughness;
    let alpha_squared = alpha * alpha;
    let normal_dot_halfway = max(dot(normal, halfway), 0.0);
    let denominator = normal_dot_halfway * normal_dot_halfway * (alpha_squared - 1.0) + 1.0;
    return alpha_squared / max(3.14159265 * denominator * denominator, 0.0001);
}

fn geometry_schlick(normal_dot_view: f32, roughness: f32) -> f32 {
    let k = (roughness + 1.0) * (roughness + 1.0) / 8.0;
    return normal_dot_view / max(normal_dot_view * (1.0 - k) + k, 0.0001);
}

fn shadow_visibility(world_position: vec3<f32>, normal: vec3<f32>) -> f32 {
    if (globals.render_params.y < 0.5) {
        return 1.0;
    }
    let biased_position = world_position + normal * 0.025;
    let light_clip = globals.light_view_projection * vec4<f32>(biased_position, 1.0);
    if (light_clip.w <= 0.0) {
        return 1.0;
    }
    let light_ndc = light_clip.xyz / light_clip.w;
    if (any(light_ndc.xy < vec2<f32>(-1.0)) || any(light_ndc.xy > vec2<f32>(1.0))) {
        return 1.0;
    }
    if (light_ndc.z <= 0.0 || light_ndc.z >= 1.0) {
        return 1.0;
    }

    let uv = light_ndc.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    let reference_depth = light_ndc.z - globals.render_params.w;
    let texel = globals.render_params.z;
    var visibility = textureSampleCompareLevel(shadow_map, shadow_sampler, uv, reference_depth);
    visibility = visibility + textureSampleCompareLevel(
        shadow_map,
        shadow_sampler,
        uv + vec2<f32>(-texel, -texel),
        reference_depth,
    );
    visibility = visibility + textureSampleCompareLevel(
        shadow_map,
        shadow_sampler,
        uv + vec2<f32>(texel, texel),
        reference_depth,
    );
    visibility = visibility + textureSampleCompareLevel(
        shadow_map,
        shadow_sampler,
        uv + vec2<f32>(-texel, texel),
        reference_depth,
    );
    visibility = visibility + textureSampleCompareLevel(
        shadow_map,
        shadow_sampler,
        uv + vec2<f32>(texel, -texel),
        reference_depth,
    );
    return visibility / 5.0;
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
        (exposed * (a * exposed + vec3<f32>(b))) / (exposed * (c * exposed + vec3<f32>(d)) + vec3<f32>(e)),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    var normal = normalize(input.normal);
    // Tangent-space normal mapping using screen-space derivatives; no vertex tangents needed.
    let dp1 = dpdx(input.world_position);
    let dp2 = dpdy(input.world_position);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let determinant = duv1.x * duv2.y - duv2.x * duv1.y;
    if (abs(determinant) > 0.00000001) {
        let tangent = normalize((dp1 * duv2.y - dp2 * duv1.y) / determinant);
        let bitangent = normalize((dp2 * duv1.x - dp1 * duv2.x) / determinant);
        let sampled = textureSample(normal_texture, base_color_sampler, uv).xyz * 2.0 - 1.0;
        normal = normalize(tangent * sampled.x + bitangent * sampled.y + normal * sampled.z);
    }
    let view_direction = normalize(globals.camera_position.xyz - input.world_position);
    let orm = textureSample(metallic_roughness_texture, base_color_sampler, uv);
    let metallic = clamp(input.material.x * orm.b, 0.0, 1.0);
    let roughness = clamp(input.material.y * orm.g, 0.04, 1.0);
    let texel = textureSample(base_color_texture, base_color_sampler, uv);
    if (input.material.w > 0.0 && texel.a < input.material.w) {
        discard;
    }
    var albedo = texel.rgb;
    if (input.splat_mode > 0.5) {
        // Unity stores layers 1..3 in RGB; layer 0 occupies the remaining weight.
        let splat_uv = input.world_position.xz / 1000.0 + vec2<f32>(0.5);
        let weights = textureSample(splat_texture, base_color_sampler, splat_uv).rgb;
        let w0 = clamp(1.0 - weights.r - weights.g - weights.b, 0.0, 1.0);
        let l1 = textureSample(layer1_texture, base_color_sampler, uv).rgb;
        let l2 = textureSample(layer2_texture, base_color_sampler, uv).rgb;
        let l3 = textureSample(layer3_texture, base_color_sampler, uv).rgb;
        albedo = texel.rgb * w0 + l1 * weights.r + l2 * weights.g + l3 * weights.b;
    }
    let base_color = input.base_color.rgb * albedo;
    let f0 = mix(vec3<f32>(0.04), base_color, metallic);

    let light_length = length(globals.light_direction.xyz);
    let has_light = step(0.0001, light_length)
        * step(0.0001, max(globals.light_color.r, max(globals.light_color.g, globals.light_color.b)));
    var direct = vec3<f32>(0.0);
    if (has_light > 0.5) {
        let light_direction = normalize(-globals.light_direction.xyz);
        let halfway = normalize(view_direction + light_direction);
        let normal_dot_light = max(dot(normal, light_direction), 0.0);
        let normal_dot_view = max(dot(normal, view_direction), 0.0);
        let distribution = distribution_ggx(normal, halfway, roughness);
        let geometry = geometry_schlick(normal_dot_view, roughness)
            * geometry_schlick(normal_dot_light, roughness);
        let fresnel = f0 + (vec3<f32>(1.0) - f0)
            * pow(1.0 - max(dot(halfway, view_direction), 0.0), 5.0);
        let specular = distribution * geometry * fresnel
            / max(4.0 * normal_dot_view * normal_dot_light, 0.001);
        let diffuse = (vec3<f32>(1.0) - fresnel)
            * (1.0 - metallic)
            * base_color
            / 3.14159265;
        let visibility = shadow_visibility(input.world_position, normal);
        direct = (diffuse + specular) * globals.light_color.rgb * normal_dot_light * visibility;
    }

    let ao = textureSample(occlusion_texture, base_color_sampler, uv).r;
    let ambient = base_color * globals.ambient_color.rgb * ao;
    let emissive_map = textureSample(emissive_texture, base_color_sampler, uv).rgb;
    let emissive = input.emissive_factor.rgb * emissive_map
        + base_color * max(input.emissive_factor.w, 0.0);
    var mapped = ambient + direct + emissive;

    let distance_to_camera = length(globals.camera_position.xyz - input.world_position);
    let fog_amount = 1.0 - exp(-max(globals.environment_params.w, 0.0) * distance_to_camera);
    mapped = mix(mapped, globals.fog_color.rgb, clamp(fog_amount, 0.0, 1.0));

    var alpha = input.base_color.a * texel.a;
    if (input.water_mode > 0.5) {
        // Animated normal from two traveling sine waves; no normal texture needed.
        let t = globals.time_seconds.x;
        let wave_a = sin(input.world_position.x * 0.45 + t * 1.1) * 0.5
            + sin(input.world_position.z * 0.31 - t * 0.8) * 0.5;
        let wave_b = cos(input.world_position.z * 0.42 + t * 0.9) * 0.5
            + sin(input.world_position.x * 0.27 + t * 0.6) * 0.5;
        let water_normal = normalize(vec3<f32>(wave_a * 0.28, 1.0, wave_b * 0.28));
        let view_dir = normalize(globals.camera_position.xyz - input.world_position);
        let fresnel = pow(1.0 - max(dot(water_normal, view_dir), 0.0), 4.0);
        // Environment reflection approximation: sky colour tinted by the horizon.
        let reflection = mix(globals.sky_top_color.rgb, globals.sky_horizon_color.rgb, 0.55);
        // Depth approximation: shallow edges brighten toward the reflected colour.
        let depth_tint = mix(base_color * 0.55, base_color, clamp(fresnel * 0.4 + 0.25, 0.0, 1.0));
        var water_color = mix(depth_tint, reflection, clamp(fresnel * 0.75 + 0.12, 0.0, 0.9));
        let sun_dir = normalize(-globals.light_direction.xyz);
        let spec = pow(max(dot(reflect(-sun_dir, water_normal), view_dir), 0.0), 96.0);
        water_color += globals.light_color.rgb * spec * 1.4;
        mapped = mix(mapped * 0.25, water_color, 0.85);
        alpha = 0.82;
    }

    let tone_mapped = apply_tone_mapping(mapped);
    if (globals.render_params.x < -0.5) {
        return vec4<f32>(tone_mapped, alpha);
    }
    let gamma = pow(max(tone_mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(gamma, alpha);
}
