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

// ---------------------------------------------------------------------------
// Water
//
// The water surface is a flat mesh whose second texture coordinate carries the
// depth of the water in metres above the terrain it covers. Everything below
// works from that depth: it drives the body colour, the transparency, the
// shoreline foam and the fragments that are discarded outside the pond.
// ---------------------------------------------------------------------------

/// The gradient of the animated wave height, used to build the surface normal.
fn wave_gradient(position: vec2<f32>, time: f32, amplitude: f32) -> vec2<f32> {
    var gradient = vec2<f32>(0.0);
    // Direction, wave number and angular speed of each travelling wave.
    let direction_0 = vec2<f32>(0.82, 0.57);
    let direction_1 = vec2<f32>(-0.42, 0.91);
    let direction_2 = vec2<f32>(0.97, -0.24);
    let direction_3 = vec2<f32>(0.15, 0.99);
    let number_0 = 0.35;
    let number_1 = 0.63;
    let number_2 = 1.21;
    let number_3 = 2.40;
    let height_0 = 0.055 * amplitude;
    let height_1 = 0.030 * amplitude;
    let height_2 = 0.014 * amplitude;
    let height_3 = 0.006 * amplitude;
    gradient += direction_0 * (height_0 * number_0 * cos(dot(position, direction_0) * number_0 + time * 1.15));
    gradient += direction_1 * (height_1 * number_1 * cos(dot(position, direction_1) * number_1 - time * 1.55));
    gradient += direction_2 * (height_2 * number_2 * cos(dot(position, direction_2) * number_2 + time * 2.05));
    gradient += direction_3 * (height_3 * number_3 * cos(dot(position, direction_3) * number_3 - time * 2.70));
    return gradient;
}

/// The sky colour in a direction, matching the background pass.
fn sky_gradient(direction: vec3<f32>) -> vec3<f32> {
    let height = direction.y;
    if (height >= 0.0) {
        let blend = pow(clamp(height, 0.0, 1.0), 0.55);
        return mix(globals.sky_horizon_color.rgb, globals.sky_top_color.rgb, blend);
    }
    let blend = pow(clamp(-height, 0.0, 1.0), 0.7);
    return mix(globals.sky_horizon_color.rgb, globals.sky_bottom_color.rgb, blend);
}

/// Shades the water surface.
fn shade_water(input: VertexOutput, view_direction: vec3<f32>) -> vec4<f32> {
    // The second texture coordinate carries the depth of the water in metres.
    let depth = input.uv.y;
    if (depth <= 0.0) {
        // The water mesh extends past the shoreline; those fragments are dry ground.
        discard;
    }

    let time = globals.time_seconds.x;
    let distance_to_camera = length(globals.camera_position.xyz - input.world_position);
    let roughness = clamp(input.material.y, 0.02, 1.0);
    // Small ripples close to the eye, long swells further away.
    let detail = clamp(1.0 - distance_to_camera / 60.0, 0.25, 1.0);
    let gradient = wave_gradient(input.world_position.xz, time, 0.55 + 0.45 * detail);
    let surface_normal = normalize(vec3<f32>(-gradient.x, 1.0, -gradient.y));

    // Schlick fresnel for water: the index of refraction of water gives a very low
    // reflectance at normal incidence and a mirror at grazing angles.
    let f0 = vec3<f32>(0.02);
    let normal_dot_view = max(dot(surface_normal, view_direction), 0.0);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - normal_dot_view, 5.0);

    // The environment reflection: the sky in the reflected direction, plus the sun.
    let reflection_direction = reflect(-view_direction, surface_normal);
    var reflected = sky_gradient(reflection_direction);
    let light_length = length(globals.light_direction.xyz);
    let has_light = step(0.0001, light_length)
        * step(0.0001, max(globals.light_color.r, max(globals.light_color.g, globals.light_color.b)));
    if (has_light > 0.5) {
        let sun_direction = normalize(-globals.light_direction.xyz);
        let alignment = max(dot(reflection_direction, sun_direction), 0.0);
        let sun_glow = pow(alignment, 180.0) * 0.6;
        reflected += globals.light_color.rgb * sun_glow;
    }
    // The forest around the pond darkens the reflection near the horizon.
    reflected = mix(reflected, globals.ambient_color.rgb * 1.6, clamp(-reflection_direction.y * 2.0, 0.0, 0.55));

    // The body of the water: shallow water shows the ground through it, deep water
    // becomes the colour of the water itself.
    let deep_color = input.base_color.rgb;
    let shallow_color = mix(deep_color, globals.fog_color.rgb * 0.6 + vec3<f32>(0.18, 0.22, 0.16), 0.55);
    let depth_blend = clamp(depth / 2.2, 0.0, 1.0);
    let body_color = mix(shallow_color, deep_color, depth_blend);

    // The sun's specular highlight, using the same GGX distribution as the rest of the
    // scene so the water and the terrain agree on roughness.
    var specular = vec3<f32>(0.0);
    if (has_light > 0.5) {
        let light_direction = normalize(-globals.light_direction.xyz);
        let halfway = normalize(view_direction + light_direction);
        let distribution = distribution_ggx(surface_normal, halfway, roughness);
        let geometry = geometry_schlick(normal_dot_view, roughness)
            * geometry_schlick(max(dot(surface_normal, light_direction), 0.0), roughness);
        let sun_fresnel = f0 + (vec3<f32>(1.0) - f0)
            * pow(1.0 - max(dot(halfway, view_direction), 0.0), 5.0);
        let visibility = shadow_visibility(input.world_position, surface_normal);
        specular = distribution * geometry * sun_fresnel
            / max(4.0 * normal_dot_view * max(dot(surface_normal, light_direction), 0.0), 0.001)
            * globals.light_color.rgb
            * max(dot(surface_normal, light_direction), 0.0)
            * visibility;
    }

    // The shadow of the trees falls on the water as well.
    let shadow = shadow_visibility(input.world_position, surface_normal);

    var color = mix(
        body_color * (globals.ambient_color.rgb * 1.2 + 0.12),
        reflected,
        clamp(fresnel, vec3<f32>(0.0), vec3<f32>(1.0)),
    );
    color += specular;

    // Foam where the water meets the shore.
    let foam = 1.0 - smoothstep(0.0, 0.28, depth);
    let foam_noise = 0.5 + 0.5 * sin(
        input.world_position.x * 5.3 + time * 1.4 + sin(input.world_position.z * 4.1 - time * 0.9) * 1.7
    );
    color = mix(color, vec3<f32>(0.82, 0.86, 0.84), foam * foam_noise * 0.75 * shadow);

    // Depth drives the transparency: shallow water shows the bottom, deep water does not.
    let transparency = clamp(0.36 + depth * 0.30, 0.0, 0.94);
    var alpha = transparency;

    // The same distance fog as the rest of the scene.
    let fog_amount = 1.0 - exp(-max(globals.environment_params.w, 0.0) * distance_to_camera);
    color = mix(color, globals.fog_color.rgb, clamp(fog_amount, 0.0, 1.0));

    let tone_mapped = apply_tone_mapping(color);
    if (globals.render_params.x < -0.5) {
        return vec4<f32>(tone_mapped, alpha);
    }
    let gamma = pow(max(tone_mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(gamma, alpha);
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
    if (input.water_mode > 0.5) {
        // The water surface is shaded on its own path: it needs the depth carried by the
        // second texture coordinate, not the material textures of the terrain.
        return shade_water(input, view_direction);
    }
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

    let tone_mapped = apply_tone_mapping(mapped);
    if (globals.render_params.x < -0.5) {
        return vec4<f32>(tone_mapped, alpha);
    }
    let gamma = pow(max(tone_mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(gamma, alpha);
}
