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
    /// The sway of the top of the mesh in world metres; zero disables the wind.
    @location(12) wind: f32,
    /// The world height of the mesh, used to normalise the height of the vertex.
    @location(13) wind_height: f32,
    /// The colour of the light that the surface gives off by itself.
    @location(14) emissive_color: vec4<f32>,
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
    @location(8) emissive_color: vec3<f32>,
    /// The sway of the instance. Only the vegetation sways, so this is also
    /// the mark of a leaf.
    @location(9) wind: f32,
};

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
@group(2) @binding(0) var shadow_map_0: texture_depth_2d;
@group(2) @binding(1) var shadow_map_1: texture_depth_2d;
@group(2) @binding(2) var shadow_map_2: texture_depth_2d;
@group(2) @binding(3) var shadow_sampler: sampler_comparison;
// The environment maps of the image based lighting.
@group(3) @binding(0) var irradiance_cube: texture_cube<f32>;
@group(3) @binding(1) var prefiltered_cube: texture_cube<f32>;
@group(3) @binding(2) var brdf_lut: texture_2d<f32>;
@group(3) @binding(3) var ibl_sampler: sampler;
// The ambient occlusion of the screen.
@group(4) @binding(0) var occlusion_map: texture_2d<f32>;
@group(4) @binding(1) var occlusion_sampler: sampler;

/// How much of the sun passes through a leaf, from nothing to one.
///
/// A real leaf lets a part of the light through and colours it with its own
/// pigment. The card of a tree is one surface, so without this term the back
/// of a tree against the sun is as dark as the front.
const LEAF_TRANSLUCENCY: f32 = 0.35;

/// How tightly the light through a leaf hugs the direction of the sun.
///
/// The bigger the number, the narrower the cone of the light that comes
/// through: at four, a leaf glows while it stands against the sun and is dark
/// a few degrees to the side.
const LEAF_TRANSLUCENCY_SHARPNESS: f32 = 4.0;

@vertex
fn vertex_main(input: VertexInput) -> VertexOutput {
    let model = mat4x4<f32>(
        input.model_0,
        input.model_1,
        input.model_2,
        input.model_3,
    );
    var world_position = (model * vec4<f32>(input.position, 1.0)).xyz;
    // The vegetation moves with the wind. The shadow pass applies the same
    // displacement, so the shadow of a tree stays under the tree.
    world_position += wind_offset(
        world_position,
        input.model_3.xyz,
        input.wind_height,
        input.wind,
        globals.time_seconds.x,
    );
    var output: VertexOutput;
    output.clip_position = globals.view_projection * vec4<f32>(world_position, 1.0);
    output.world_position = world_position;
    output.normal = normalize((model * vec4<f32>(input.normal, 0.0)).xyz);
    output.uv = input.uv;
    output.base_color = input.base_color;
    output.material = input.material;
    output.emissive_factor = input.emissive_factor;
    output.splat_mode = input.splat_mode;
    output.water_mode = input.water_mode;
    output.emissive_color = input.emissive_color.rgb;
    output.wind = input.wind;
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

/// The visibility of one cascade at one point of the screen.
///
/// The five taps are the corners and the middle of a square that is one texel
/// wide. The comparison sampler takes the average of them, so the shadow has a
/// soft edge.
///
/// `depth_range` is how deep the map of the cascade reaches and `texel_size` is
/// the size of one texel of it in world metres. Both grow towards the far
/// cascade, so the margin of the shadow grows with them.
fn cascade_visibility(
    map: texture_depth_2d,
    matrix: mat4x4<f32>,
    world_position: vec3<f32>,
    normal: vec3<f32>,
    depth_range: f32,
    texel_size: f32,
) -> f32 {
    // The shadow of a surface that is nearly parallel to the light needs a
    // bigger margin, because the depth of the map changes quickly over one
    // texel. A surface that faces the light does not shadow itself at all.
    let towards_light = normalize(-globals.light_direction.xyz);
    let cosine = max(abs(dot(normal, towards_light)), 0.15);
    let slope = sqrt(max(1.0 - cosine * cosine, 0.0)) / cosine;
    let biased_position = world_position + normal * (texel_size * min(slope, 8.0));
    let light_clip = matrix * vec4<f32>(biased_position, 1.0);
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
    // The bias is a margin in world metres, but the depth of the map is a
    // fraction, so it has to be turned into one.
    let bias = clamp(
        globals.render_params.w / max(depth_range * 0.5, 0.001),
        0.00001,
        0.05,
    );
    let reference_depth = light_ndc.z - bias;
    let texel = globals.render_params.z;
    var visibility = textureSampleCompareLevel(map, shadow_sampler, uv, reference_depth);
    visibility = visibility + textureSampleCompareLevel(
        map,
        shadow_sampler,
        uv + vec2<f32>(-texel, -texel),
        reference_depth,
    );
    visibility = visibility + textureSampleCompareLevel(
        map,
        shadow_sampler,
        uv + vec2<f32>(texel, texel),
        reference_depth,
    );
    visibility = visibility + textureSampleCompareLevel(
        map,
        shadow_sampler,
        uv + vec2<f32>(-texel, texel),
        reference_depth,
    );
    visibility = visibility + textureSampleCompareLevel(
        map,
        shadow_sampler,
        uv + vec2<f32>(texel, -texel),
        reference_depth,
    );
    return visibility / 5.0;
}

/// The visibility of the shadow of the sun.
///
/// The scene is split into cascades along the view and every cascade has its own
/// shadow map. The fragment picks the cascade it belongs to by its depth in the
/// view. Near the edge of a cascade the two are mixed, so that there is no
/// hard line where one map ends and the other begins.
fn shadow_visibility(world_position: vec3<f32>, normal: vec3<f32>) -> f32 {
    if (globals.render_params.y < 0.5) {
        return 1.0;
    }
    // The cascades are split along the view, so the depth of the fragment in the
    // view decides the cascade and not the distance to the camera.
    let depth = dot(world_position - globals.camera_position.xyz, globals.camera_forward.xyz);
    let first_end = globals.shadow_params.x;
    let second_end = globals.shadow_params.y;
    // The width of the band where two cascades are mixed.
    let blend = max((second_end - first_end) * 0.1, 0.05);

    var visibility = 1.0;
    if (depth < first_end - blend) {
        visibility = cascade_visibility(
            shadow_map_0,
            globals.light_view_projection_0,
            world_position,
            normal,
            globals.cascade_params.x,
            globals.cascade_offsets.x,
        );
    } else if (depth < first_end + blend) {
        let near = cascade_visibility(
            shadow_map_0,
            globals.light_view_projection_0,
            world_position,
            normal,
            globals.cascade_params.x,
            globals.cascade_offsets.x,
        );
        let far = cascade_visibility(
            shadow_map_1,
            globals.light_view_projection_1,
            world_position,
            normal,
            globals.cascade_params.y,
            globals.cascade_offsets.y,
        );
        let weight = smoothstep(first_end - blend, first_end + blend, depth);
        visibility = mix(near, far, weight);
    } else if (depth < second_end - blend) {
        visibility = cascade_visibility(
            shadow_map_1,
            globals.light_view_projection_1,
            world_position,
            normal,
            globals.cascade_params.y,
            globals.cascade_offsets.y,
        );
    } else if (depth < second_end + blend) {
        let near = cascade_visibility(
            shadow_map_1,
            globals.light_view_projection_1,
            world_position,
            normal,
            globals.cascade_params.y,
            globals.cascade_offsets.y,
        );
        let far = cascade_visibility(
            shadow_map_2,
            globals.light_view_projection_2,
            world_position,
            normal,
            globals.cascade_params.z,
            globals.cascade_offsets.z,
        );
        let weight = smoothstep(second_end - blend, second_end + blend, depth);
        visibility = mix(near, far, weight);
    } else {
        visibility = cascade_visibility(
            shadow_map_2,
            globals.light_view_projection_2,
            world_position,
            normal,
            globals.cascade_params.z,
            globals.cascade_offsets.z,
        );
    }

    // The shadows stop at the distance where they are still worth drawing. They
    // fade away over the last fifth of it, so there is no line where they end.
    let shadow_far = globals.shadow_params.w;
    if (shadow_far > 0.0) {
        let fade = 1.0 - smoothstep(shadow_far * 0.8, shadow_far, depth);
        visibility = mix(1.0, visibility, fade);
    }
    return visibility;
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

/// The state of the animated wave height.
///
/// Returns the gradient of the height in the x and y directions, the height itself and
/// the crest factor. The gradient builds the surface normal, the height tells the
/// shading which side of a wave the fragment sits on.
fn wave_state(position: vec2<f32>, time: f32, amplitude: f32) -> vec4<f32> {
    var gradient = vec2<f32>(0.0);
    var height = 0.0;
    // Direction, wave number and angular speed of each travelling wave. The waves are
    // deliberately spread over several directions: a single dominant wave reads as a
    // corduroy pattern instead of water.
    let direction_0 = vec2<f32>(0.82, 0.57);
    let direction_1 = vec2<f32>(-0.42, 0.91);
    let direction_2 = vec2<f32>(0.97, -0.24);
    let direction_3 = vec2<f32>(0.15, 0.99);
    let direction_4 = vec2<f32>(-0.88, -0.47);
    let direction_5 = vec2<f32>(0.63, 0.78);
    let number_0 = 0.35;
    let number_1 = 0.63;
    let number_2 = 1.21;
    let number_3 = 2.40;
    let number_4 = 0.47;
    let number_5 = 1.77;
    let height_0 = 0.075 * amplitude;
    let height_1 = 0.055 * amplitude;
    let height_2 = 0.040 * amplitude;
    let height_3 = 0.022 * amplitude;
    let height_4 = 0.050 * amplitude;
    let height_5 = 0.028 * amplitude;
    let phase_0 = dot(position, direction_0) * number_0 + time * 1.15;
    let phase_1 = dot(position, direction_1) * number_1 - time * 1.55;
    let phase_2 = dot(position, direction_2) * number_2 + time * 2.05;
    let phase_3 = dot(position, direction_3) * number_3 - time * 2.70;
    let phase_4 = dot(position, direction_4) * number_4 + time * 1.35;
    let phase_5 = dot(position, direction_5) * number_5 - time * 2.35;
    gradient += direction_0 * (height_0 * number_0 * cos(phase_0));
    gradient += direction_1 * (height_1 * number_1 * cos(phase_1));
    gradient += direction_2 * (height_2 * number_2 * cos(phase_2));
    gradient += direction_3 * (height_3 * number_3 * cos(phase_3));
    gradient += direction_4 * (height_4 * number_4 * cos(phase_4));
    gradient += direction_5 * (height_5 * number_5 * cos(phase_5));
    height += height_0 * sin(phase_0);
    height += height_1 * sin(phase_1);
    height += height_2 * sin(phase_2);
    height += height_3 * sin(phase_3);
    height += height_4 * sin(phase_4);
    height += height_5 * sin(phase_5);
    return vec4<f32>(gradient, height, 0.0);
}

/// The sky the water reflects: the same sky the background pass draws.
///
/// A reflection of a featureless gradient leaves the water without any detail — the
/// ripples cannot be seen because there is nothing in the reflection to distort. When
/// the scene uses the procedural sky, the water reflects its clouds as well, and when
/// the scene uses the atmosphere, it reflects the sun.
fn sky_reflection(direction: vec3<f32>) -> vec3<f32> {
    return sky_color(direction);
}

/// The tree line around the pond.
///
/// The reflection of the canopy is not a flat colour: the trees have gaps and the
/// crowns are at different heights. The pattern is built from the angle around the
/// horizon, so the ripples distort it — which is what makes the water look alive.
fn canopy_reflection(direction: vec3<f32>, water_color: vec3<f32>) -> vec3<f32> {
    let angle = atan2(direction.z, direction.x);
    let height = max(direction.y, 0.0);
    let noise = sky_noise(vec2<f32>(angle * 2.6, height * 7.0) + vec2<f32>(11.3, 4.7));
    let base = mix(water_color, vec3<f32>(0.05, 0.13, 0.07), 0.55) * 1.8;
    // Higher up the reflection sees darker crowns, and the gaps between the trees let
    // a little of the sky through.
    let shade = mix(1.6, 0.45, clamp(height * 1.8, 0.0, 1.0));
    return base * mix(0.45, 1.0, noise) * shade;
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
    let roughness = clamp(input.material.y, 0.04, 1.0);
    // Small ripples close to the eye, long swells further away.
    let detail = clamp(1.0 - distance_to_camera / 60.0, 0.25, 1.0);
    let waves = wave_state(input.world_position.xz, time, 0.55 + 0.45 * detail);
    let gradient = waves.xy;
    let wave_height = waves.z;
    // A fine ripple on top of the swells. It uses the world position, so the surface
    // keeps its detail at any distance.
    let ripple_phase = input.world_position.x * 5.3 + input.world_position.z * 2.1;
    let ripple = vec2<f32>(
        sin(ripple_phase + time * 2.3) + 0.6 * sin(ripple_phase * 2.7 - time * 1.7),
        cos(ripple_phase * 0.9 - time * 1.9) + 0.6 * cos(ripple_phase * 2.3 + time * 2.9),
    ) * (0.012 + 0.02 * detail);
    let surface_normal = normalize(vec3<f32>(
        -gradient.x - ripple.x,
        1.0,
        -gradient.y - ripple.y,
    ));

    // Schlick fresnel for water: the index of refraction of water gives a very low
    // reflectance at normal incidence and a mirror at grazing angles.
    let f0 = vec3<f32>(0.02);
    let normal_dot_view = max(dot(surface_normal, view_direction), 0.0);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - normal_dot_view, 5.0);

    // The environment reflection. A pond in a forest mirrors the canopy as well as the
    // sky: directions that only just clear the surface see trees, not sky. Without that
    // dark band a bright sunset horizon turns the whole pond into a flat white sheet.
    let reflection_direction = reflect(-view_direction, surface_normal);
    // A pond in a forest is surrounded by trees: every reflection that does not point
    // almost straight up sees the canopy, not the sky. This dark band is what keeps a
    // bright sunset horizon from turning the pond into a flat white sheet.
    let canopy = 1.0 - smoothstep(0.12, 0.55, max(reflection_direction.y, 0.0));
    let canopy_color = canopy_reflection(reflection_direction, input.base_color.rgb);
    var reflected = mix(sky_reflection(reflection_direction), canopy_color, canopy * 0.92);
    // Water absorbs the red end of the spectrum, so even the sky reflection is teal.
    reflected *= mix(vec3<f32>(1.0), vec3<f32>(0.52, 0.82, 0.86), 0.75);
    // The reflection of a rough surface is dimmer than the source.
    reflected *= 0.5;
    // The crests of the waves catch more light than the troughs. This is what makes the
    // ripples readable on an otherwise smooth surface.
    reflected *= 1.0 + clamp(wave_height, -0.25, 0.25) * 0.7;
    let light_length = length(globals.light_direction.xyz);
    let has_light = step(0.0001, light_length)
        * step(0.0001, max(globals.light_color.r, max(globals.light_color.g, globals.light_color.b)));
    if (has_light > 0.5) {
        let sun_direction = normalize(-globals.light_direction.xyz);
        let alignment = max(dot(reflection_direction, sun_direction), 0.0);
        // A broad glow plus a tight glitter, both modulated by the wave slope so the
        // ripples break the highlight into moving sparkles.
        let sun_glow = pow(alignment, 90.0) * 0.35 + pow(alignment, 900.0) * 1.2;
        reflected += globals.light_color.rgb * sun_glow * 0.10;
    }

    // The body of the water: shallow water shows the ground through it, deep water
    // becomes the colour of the water itself.
    let deep_color = input.base_color.rgb;
    // The shallow tint is the colour of the pond bed seen through the water, not the
    // fog colour: a bright shallow colour turns the whole shore into a pale sheet.
    let shallow_color = mix(deep_color, vec3<f32>(0.14, 0.13, 0.08), 0.55);
    let depth_blend = clamp(depth / 2.2, 0.0, 1.0);
    let body_color = mix(shallow_color, deep_color, depth_blend)
        * (1.0 + clamp(wave_height, -0.25, 0.25) * 0.8);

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
        // A mirror surface produces an almost infinite highlight at the exact mirror
        // angle. The highlight is kept, but it is not allowed to wash out the pond.
        specular = min(specular, vec3<f32>(6.0));
    }

    // The shadow of the trees falls on the water as well.
    let shadow = shadow_visibility(input.world_position, surface_normal);

    var color = mix(
        body_color * (globals.ambient_color.rgb * 1.2 + 0.12),
        reflected,
        clamp(fresnel, vec3<f32>(0.0), vec3<f32>(1.0)) * 0.85,
    );
    color += specular;

    // Foam where the water meets the shore.
    let foam = 1.0 - smoothstep(0.0, 0.12, depth);
    let foam_noise = 0.5 + 0.5 * sin(
        input.world_position.x * 5.3 + time * 1.4 + sin(input.world_position.z * 4.1 - time * 0.9) * 1.7
    );
    color = mix(color, vec3<f32>(0.72, 0.75, 0.72), foam * foam_noise * 0.45 * shadow);

    // Depth drives the transparency: shallow water shows the bottom, deep water does not.
    let transparency = clamp(0.36 + depth * 0.30, 0.0, 0.94);
    var alpha = transparency;

    // The same distance fog as the rest of the scene.
    color = apply_fog(color, input.world_position);

    let tone_mapped = apply_tone_mapping(color);
    if (globals.render_params.x < -0.5) {
        return vec4<f32>(tone_mapped, alpha);
    }
    let gamma = pow(max(tone_mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(gamma, alpha);
}

/// The haze between the camera and a point in the world.
///
/// The fog follows the sky in the direction of the view, so the distance reads as the
/// air of the world and not as a grey sheet. The height falloff keeps the haze near
/// the ground, where the air is damp, and thins it out towards the treetops.
fn apply_fog(color: vec3<f32>, world_position: vec3<f32>) -> vec3<f32> {
    let density = max(globals.environment_params.w, 0.0);
    if (density <= 0.0) {
        return color;
    }
    let to_camera = globals.camera_position.xyz - world_position;
    let distance = length(to_camera);
    let direction = to_camera / max(distance, 0.0001);
    let falloff = max(globals.fog_params.x, 0.0);
    let base_height = globals.fog_params.y;
    let average_height = (world_position.y + globals.camera_position.y) * 0.5;
    let height_factor = exp(-max(average_height - base_height, 0.0) * falloff);
    let amount = clamp(1.0 - exp(-density * distance * height_factor), 0.0, 1.0);
    let haze_color = mix(
        globals.fog_color.rgb,
        sky_dome(direction),
        clamp(globals.fog_params.z, 0.0, 1.0),
    );
    return mix(color, haze_color, amount);
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {    let uv = input.uv;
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
    // The sun that passes through a leaf. A card of foliage is one surface,
    // so the light that comes out of its back has to be added by hand.
    var transmitted = vec3<f32>(0.0);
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
        // A leaf that stands between the camera and the sun glows with the
        // light that passes through it. The face of the leaf points away from
        // the sun, so the direct term above is zero there and the transmitted
        // light is added on its own. The colour of the leaf tints the light,
        // and a shadowed leaf passes nothing. Only the vegetation sways, so
        // the sway is the mark of a leaf.
        if (input.wind > 0.0) {
            let through = pow(
                max(dot(-view_direction, light_direction), 0.0),
                LEAF_TRANSLUCENCY_SHARPNESS,
            );
            transmitted = base_color
                * globals.light_color.rgb
                * (LEAF_TRANSLUCENCY * through)
                * visibility;
        }
    }

    let ao = textureSample(occlusion_texture, base_color_sampler, uv).r;
    // The ambient occlusion of the screen. The occlusion pass looked for the
    // horizon of the sky around every pixel, and the strength decides how much
    // of that finding is used.
    // The place of this pixel in the texture of the occlusion. The half pixel
    // is added because the place of a pixel is the middle of its texel.
    let screen_uv = (input.clip_position.xy + vec2<f32>(0.5)) * globals.screen_params.zw;
    let screen_occlusion = textureSampleLevel(occlusion_map, occlusion_sampler, screen_uv, 0.0).r;
    let screen_ao = mix(1.0, screen_occlusion, clamp(globals.ao_params.y, 0.0, 1.0));
    let occlusion = clamp(ao * screen_ao, 0.0, 1.0);
    // The image based lighting: the sky lights the surface, and the ambient colour is
    // the light that bounces off the ground. The stronger the environment light is,
    // the less of the flat ambient is left, so the two can be mixed without doubling
    // the light of the scene.
    let ibl_strength = clamp(globals.ibl_params.x, 0.0, 1.0);
    var ambient = base_color * globals.ambient_color.rgb * occlusion;
    var environment_specular = vec3<f32>(0.0);
    let normal_dot_view = max(dot(normal, view_direction), 0.0);
    if (ibl_strength > 0.0) {
        let irradiance = textureSampleLevel(irradiance_cube, ibl_sampler, normal, 0.0).rgb;
        let reflection = reflect(-view_direction, normal);
        let roughness_level = roughness * globals.ibl_params.y;
        let prefiltered = textureSampleLevel(
            prefiltered_cube,
            ibl_sampler,
            reflection,
            roughness_level,
        ).rgb;
        let environment_brdf = textureSampleLevel(
            brdf_lut,
            ibl_sampler,
            vec2<f32>(normal_dot_view, roughness),
            0.0,
        ).rg;
        let sky_light = base_color * irradiance * occlusion;
        ambient = mix(ambient, sky_light, ibl_strength)
            + base_color * globals.ambient_color.rgb * occlusion * ibl_strength * 0.5;
        // The reflection of the sky is blocked where the sky is blocked. A rough
        // surface sees more of the sky than a smooth one, so the blocking grows
        // with the roughness.
        let specular_occlusion = clamp(
            pow(
                max(normal_dot_view + screen_ao, 0.0),
                exp2(-16.0 * roughness - 1.0),
            ) - 1.0 + screen_ao,
            0.0,
            1.0,
        );
        environment_specular = prefiltered * (f0 * environment_brdf.x + environment_brdf.y)
            * ibl_strength * specular_occlusion;
    }
    let emissive_map = textureSample(emissive_texture, base_color_sampler, uv).rgb;
    // The light of a surface without a map. The colour reaches the shader in
    // full, so a scene can light itself green or blue; the old form carried
    // only the red channel of the colour, which made the picker of the editor
    // wrong for the other two.
    let emissive = input.emissive_factor.rgb * emissive_map
        + base_color * max(input.emissive_color, vec3<f32>(0.0));
    var mapped = ambient + direct + environment_specular + transmitted + emissive;

    mapped = apply_fog(mapped, input.world_position);

    var alpha = input.base_color.a * texel.a;

    let tone_mapped = apply_tone_mapping(mapped);
    if (globals.render_params.x < -0.5) {
        return vec4<f32>(tone_mapped, alpha);
    }
    let gamma = pow(max(tone_mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(gamma, alpha);
}

/// The depth and the normals of the scene, for the ambient occlusion.
///
/// The pass writes the normal of the surface, packed into two numbers, and
/// leaves the depth to the depth buffer. The cutout of the foliage is applied
/// here as well, so that the depth of this pass is the depth of the picture.
@fragment
fn prepass_fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let texel = textureSample(base_color_texture, base_color_sampler, input.uv);
    if (input.material.w > 0.0 && texel.a < input.material.w) {
        discard;
    }
    return vec4<f32>(octahedral_encode(normalize(input.normal)), 0.0, 1.0);
}
