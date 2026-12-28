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
    /// Terrain band normalisation for chunked terrain: (base height, height
    /// range). A zero range keeps the model-derived bands below.
    @location(15) terrain_bands: vec2<f32>,
    /// Joint indices of the skin (all zero on a static mesh).
    @location(16) joints: vec4<u32>,
    /// Joint weights, normalised (all zero on a static mesh).
    @location(17) weights: vec4<f32>,
    /// First matrix of this instance in the joint palette.
    @location(18) joint_offset: u32,
    /// Blend-shape weights (four supported targets).
    @location(19) morph_weights: vec4<f32>,
    /// 1.0 draws the mesh as a camera-facing billboard.
    @location(20) billboard: f32,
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
    /// The sheet-normalised height of the vertex (0 at the instance base,
    /// 1 at the top of the canonical terrain relief), from which the
    /// fragment stage reads the terrain height bands. Only meaningful on
    /// surfaces whose material carries the terrain-paint gate.
    @location(10) terrain_height: f32,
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
/// The cube shadows of the point lights, one cube per shadow slot.
@group(2) @binding(4) var point_shadow_maps: texture_depth_cube_array;
// The environment maps of the image based lighting.
@group(3) @binding(0) var irradiance_cube: texture_cube<f32>;
@group(3) @binding(1) var prefiltered_cube: texture_cube<f32>;
@group(3) @binding(2) var brdf_lut: texture_2d<f32>;
@group(3) @binding(3) var ibl_sampler: sampler;
// The joint palette of the skinned meshes, shared by every instance.
@group(5) @binding(0) var<storage, read> joint_matrices: array<mat4x4<f32>>;
// The blend-shape deltas of the mesh being drawn: per vertex, for each of
// the four supported targets, a position delta and a normal delta.
@group(6) @binding(0) var<storage, read> morph_deltas: array<vec4<f32>>;
// The ambient occlusion of the screen.
@group(4) @binding(0) var occlusion_map: texture_2d<f32>;
@group(4) @binding(1) var occlusion_sampler: sampler;
// The prepass depth and the previous frame's colour, for the screen-space
// reflections of the water. The depth is current-frame and holds the same
// non-water geometry the scene pass depth wrote (same vertex shader, same
// viewport, cleared to 1.0); it is sampled from the prepass texture rather
// than the scene pass's own depth attachment, which a fragment may not read
// in the pass that is writing it. The colour is one frame old, because a
// fragment cannot read the target it is writing.
@group(4) @binding(2) var ssr_scene_depth: texture_depth_2d;
@group(4) @binding(3) var ssr_history_color: texture_2d<f32>;
@group(4) @binding(4) var ssr_sampler: sampler;

/// How much of the sun passes through a leaf, from nothing to one.
///
/// A real leaf lets a part of the light through and colours it with its own
/// pigment. The card of a tree is one surface, so without this term the back
/// of a tree against the sun is as dark as the front.
const LEAF_TRANSLUCENCY: f32 = 0.55;

/// How tightly the light through a leaf hugs the direction of the sun.
///
/// The bigger the number, the narrower the cone of the light that comes
/// through: at four, a leaf glows while it stands against the sun and is dark
/// a few degrees to the side.
const LEAF_TRANSLUCENCY_SHARPNESS: f32 = 1.8;

// ---------------------------------------------------------------------------
// Terrain painting
//
// The realtime mirror of the offline landscape path's height/slope albedo
// (`terrain_albedo` in offline.rs): valley grass on low ground, rock on
// steep slopes and near the peak, snow only at the very top where the
// surface still faces up. The band edges are the offline ones exactly
// (valley 0.10..0.55 and snowline 0.90..1.0 in sheet-normalised height,
// rock slope 0.35..0.75 in `1 - normal.y`, peak rock 0.72..0.95 at 70%,
// snow facing 0.25..0.55 inverted — WGSL forbids the offline path's
// descending smoothstep edges, so the facing factor is written as one
// minus an ascending band).
//
// One deliberate divergence: the offline path replaces the albedo with
// absolute colours, but the authored base colour is the scene's palette
// (and, at night, its grade), so here the authored colour is the meadow
// reference and every band is a fixed multiplier of it, derived from the
// offline colours: valley grass/meadow, rock/meadow with the blue ratio
// damped 1.88 -> 1.50, snow/meadow flattened to (2.60, 2.30, 2.20) so
// snow brightens the authored hue instead of clipping blue. The CPU
// mirror is `terrain_paint_color` in terrain_paint.rs; keep the two in
// step.
// ---------------------------------------------------------------------------

/// The valley darkening at the bottom of the height band: the offline
/// grass colour as a multiplier of its meadow colour.
const TERRAIN_GRASS_MULT: vec3<f32> = vec3<f32>(0.53, 0.81, 0.75);

/// The rock tint as a multiplier of the authored (meadow) colour.
const TERRAIN_ROCK_MULT: vec3<f32> = vec3<f32>(1.20, 0.79, 1.50);

/// The snow tint as a multiplier of the authored (meadow) colour.
const TERRAIN_SNOW_MULT: vec3<f32> = vec3<f32>(2.60, 2.30, 2.20);

/// Paints one authored terrain base colour by its sheet-normalised height
/// and its slope (`1 - normal.y` of the geometric normal).
fn terrain_paint_color(base_color: vec3<f32>, local_height: f32, slope: f32) -> vec3<f32> {
    let valley = smoothstep(0.10, 0.55, local_height);
    var color = base_color * mix(TERRAIN_GRASS_MULT, vec3<f32>(1.0), valley);
    let rock = base_color * TERRAIN_ROCK_MULT;
    color = mix(color, rock, smoothstep(0.35, 0.75, slope));
    color = mix(color, rock, smoothstep(0.72, 0.95, local_height) * 0.7);
    let snow = base_color * TERRAIN_SNOW_MULT;
    let facing_up = 1.0 - smoothstep(0.25, 0.55, slope);
    return mix(color, snow, smoothstep(0.90, 1.0, local_height) * facing_up);
}

@vertex
fn vertex_main(input: VertexInput, @builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let model = mat4x4<f32>(
        input.model_0,
        input.model_1,
        input.model_2,
        input.model_3,
    );
    // Blend shapes first (the glTF order: morph, then skin, then model).
    var morph_position = vec3<f32>(0.0);
    var morph_normal = vec3<f32>(0.0);
    let morph_total = input.morph_weights.x + input.morph_weights.y
        + input.morph_weights.z + input.morph_weights.w;
    if (morph_total != 0.0) {
        let base = vertex_index * 8u;
        for (var blend = 0u; blend < 4u; blend = blend + 1u) {
            let weight = input.morph_weights[blend];
            if (weight != 0.0) {
                morph_position += morph_deltas[base + blend * 2u].xyz * weight;
                morph_normal += morph_deltas[base + blend * 2u + 1u].xyz * weight;
            }
        }
    }
    // Skinning: blend this instance's joint matrices by the vertex weights.
    // A static mesh has zero weights, so it skips the whole thing and keeps
    // its authored geometry.
    var local_position = vec4<f32>(input.position + morph_position, 1.0);
    var local_normal = vec4<f32>(input.normal + morph_normal, 0.0);
    let total_weight = input.weights.x + input.weights.y + input.weights.z + input.weights.w;
    if (total_weight > 0.0) {
        var skin = mat4x4<f32>(
            vec4<f32>(0.0),
            vec4<f32>(0.0),
            vec4<f32>(0.0),
            vec4<f32>(0.0),
        );
        for (var influence = 0u; influence < 4u; influence = influence + 1u) {
            let weight = input.weights[influence];
            if (weight > 0.0) {
                skin = skin + joint_matrices[input.joint_offset + input.joints[influence]] * weight;
            }
        }
        local_position = skin * local_position;
        local_normal = skin * local_normal;
    }
    var world_position = (model * local_position).xyz;
    // The sheet-normalised height the terrain bands read, mirroring the
    // offline path's `local`: (world height above the instance base) over
    // the instance's Y scale times the canonical sheet relief (0.42 m).
    // Chunked terrain is already in world metres with an identity model, so
    // its host supplies the real (base, range) instead. The wind
    // displacement below never moves a vertex in Y, so this reads the same
    // before and after it.
    var terrain_base = model[3].y;
    var sheet_height_range = max(length(model[1].xyz) * 0.42, 0.001);
    if (input.terrain_bands.y > 0.0) {
        terrain_base = input.terrain_bands.x;
        sheet_height_range = input.terrain_bands.y;
    }
    let terrain_height = (world_position.y - terrain_base) / sheet_height_range;
    // A billboard (impostor quad) faces the camera and never sways: the
    // plane's x/z become the camera's right and up, at the instance's
    // centre and scale.
    if (input.billboard > 0.5) {
        let forward = normalize(globals.camera_forward.xyz);
        let right = normalize(cross(forward, vec3<f32>(0.0, 1.0, 0.0)));
        let up = cross(right, forward);
        let centre = model[3].xyz;
        world_position = centre
            + right * (input.position.x * length(model[0].xyz))
            + up * (input.position.z * length(model[2].xyz));
    } else {
        // The vegetation moves with the wind. The shadow pass applies the
        // same displacement, so the shadow of a tree stays under the tree.
        world_position += wind_offset(
            world_position,
            input.model_3.xyz,
            input.wind_height,
            input.wind,
            globals.time_seconds.x,
        );
    }
    var output: VertexOutput;
    output.clip_position = globals.view_projection * vec4<f32>(world_position, 1.0);
    output.world_position = world_position;
    output.normal = normalize((model * local_normal).xyz);
    output.uv = input.uv;
    output.base_color = input.base_color;
    output.material = input.material;
    output.emissive_factor = input.emissive_factor;
    output.splat_mode = input.splat_mode;
    output.water_mode = input.water_mode;
    output.emissive_color = input.emissive_color.rgb;
    output.wind = input.wind;
    output.terrain_height = terrain_height;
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

/// How much of a point light reaches a fragment `distance` metres away.
///
/// A smooth window reaches exactly zero at the light's range, so a light
/// never ends in a hard ring, and inside the range the falloff is
/// inverse-square softened below one metre (`1 / (1 + d^2)`), which stays
/// finite at the light itself instead of blowing up. The CPU mirror is
/// `point_light_attenuation` in `scene_adapter.rs`; keep the two in step.
fn point_light_attenuation(distance: f32, range: f32) -> f32 {
    if (range <= 0.0 || distance >= range) {
        return 0.0;
    }
    let x = clamp(distance / range, 0.0, 1.0);
    let window = 1.0 - x * x * x * x;
    return window * window / (1.0 + distance * distance);
}

/// How much of a spot's cone reaches a fragment whose direction from the
/// light has cosine `cos_theta` with the spot direction: 1 inside the
/// inner cone, 0 outside the outer cone, smoothstep penumbra between.
/// WGSL `smoothstep` is undefined for equal or reversed edges, so equal
/// (or reversed, which the CPU validation prevents) edges take the hard
/// step instead. The CPU mirrors are `spot_cone_factor` in
/// `scene_adapter.rs` and `snapshot_spot_cone_factor` in the snapshot;
/// keep the three in step.
fn spot_cone_factor(cos_theta: f32, inner_cos: f32, outer_cos: f32) -> f32 {
    if (inner_cos <= outer_cos) {
        return select(0.0, 1.0, cos_theta >= inner_cos);
    }
    return smoothstep(outer_cos, inner_cos, cos_theta);
}

/// The diffuse and specular terms of one light, without its colour, its
/// attenuation or the cosine of the surface, which the caller multiplies.
///
/// The directional sun and every point light share this Cook-Torrance
/// evaluation, so the two agree on how rough and metallic surfaces answer.
fn cook_torrance_terms(
    normal: vec3<f32>,
    view_direction: vec3<f32>,
    light_direction: vec3<f32>,
    roughness: f32,
    metallic: f32,
    base_color: vec3<f32>,
    f0: vec3<f32>,
) -> vec3<f32> {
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
    return diffuse + specular;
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

/// The sky of the scene for reflections and fog.
///
/// In HDRI mode the environment maps are built from the image, so its
/// irradiance cube is the sky itself - blurred, which is honest for fog and a
/// soft reflection - instead of the authored gradient. The analytic sky is
/// the fallback for every other mode.
fn scene_sky(direction: vec3<f32>) -> vec3<f32> {
    if (globals.environment_params.y > 3.5) {
        return textureSampleLevel(irradiance_cube, ibl_sampler, direction, 0.0).rgb;
    }
    return sky_dome(direction);
}

/// The sky the water reflects: the same sky the background pass draws.
///
/// A reflection of a featureless gradient leaves the water without any detail — the
/// ripples cannot be seen because there is nothing in the reflection to distort. When
/// the scene uses the procedural sky, the water reflects its clouds as well, and when
/// the scene uses the atmosphere, it reflects the sun.
fn sky_reflection(direction: vec3<f32>, roughness: f32) -> vec3<f32> {
    if (globals.environment_params.y > 3.5) {
        // Sample the prefiltered specular environment instead of the diffuse
        // irradiance cube so HDRI water reflections stay crisp rather than
        // collapsing to a flat grey wash.
        let level = clamp(roughness, 0.0, 1.0) * globals.ibl_params.y;
        return textureSampleLevel(prefiltered_cube, ibl_sampler, direction, level).rgb;
    }
    return sky_color(direction);
}

/// The world position that a depth sample belongs to.
///
/// The same unprojection the ambient occlusion uses, written here because the
/// scene shader does not include the occlusion passes' common file.
fn ssr_world_from_depth(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec3<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth);
    let world = globals.inverse_view_projection * vec4<f32>(ndc, 1.0);
    return world.xyz / world.w;
}

/// Projects a world point to normalised device coordinates.
///
/// Points behind the camera come back with a negative w so the march can
/// stop instead of wrapping them onto the screen.
fn ssr_project(world_position: vec3<f32>) -> vec3<f32> {
    let clip = globals.view_projection * vec4<f32>(world_position, 1.0);
    if (clip.w <= 0.0) {
        return vec3<f32>(-2.0, -2.0, -2.0);
    }
    return clip.xyz / clip.w;
}

/// How far a point is in front of the camera, along the view direction.
///
/// Hit validation compares this for the ray point and the surface the depth
/// buffer holds, which is the comparison screen-space reflection is built on.
fn ssr_view_distance(world_position: vec3<f32>) -> f32 {
    return dot(
        world_position - globals.camera_position.xyz,
        globals.camera_forward.xyz,
    );
}

/// Marches a reflection ray across the depth buffer.
///
/// Returns the screen position of the hit, or a negative x when the ray
/// leaves the screen or finds nothing. Off-screen geometry cannot be
/// reflected by this method; the caller falls back to the sky for those
/// rays, which is the honest limit of screen-space reflection.
fn ssr_march(origin: vec3<f32>, direction: vec3<f32>, roughness: f32) -> vec2<f32> {
    let screen_size = vec2<i32>(globals.screen_params.xy);
    let rough = clamp(roughness, 0.0, 1.0);
    // A rough surface reflects a blurred neighbourhood, so it needs fewer,
    // longer steps and never reaches as far. A smooth one marches fine.
    let max_distance = mix(75.0, 30.0, rough);
    let stride_scale = mix(0.07, 0.24, rough);
    var distance = 0.10;
    var previous = distance;
    for (var step_index = 0u; step_index < 64u; step_index = step_index + 1u) {
        let step = max(0.05, distance * stride_scale);
        distance += step;
        if (distance > max_distance) {
            break;
        }
        let point = origin + direction * distance;
        let ndc = ssr_project(point);
        if (ndc.x < -1.5) {
            break;
        }
        let uv = ndc.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
        if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
            break;
        }
        let pixel = clamp(
            vec2<i32>(uv * globals.screen_params.xy),
            vec2<i32>(0, 0),
            screen_size - vec2<i32>(1, 1),
        );
        let depth = textureLoad(ssr_scene_depth, pixel, 0);
        if (depth >= 0.9999) {
            previous = distance;
            continue;
        }
        let exact_uv = (vec2<f32>(pixel) + vec2<f32>(0.5)) * globals.screen_params.zw;
        let surface = ssr_world_from_depth(exact_uv, depth);
        let thickness = max(0.12, step * 1.15);
        let delta = ssr_view_distance(point) - ssr_view_distance(surface);
        if (delta >= -0.03 && delta <= thickness) {
            // Binary refinement inside the bracketing step, so the hit sits
            // on the surface rather than somewhere along the last stride.
            var low = previous;
            var high = distance;
            var hit_uv = uv;
            for (var refine = 0u; refine < 4u; refine = refine + 1u) {
                let middle = (low + high) * 0.5;
                let middle_point = origin + direction * middle;
                let middle_ndc = ssr_project(middle_point);
                if (middle_ndc.x < -1.5) {
                    break;
                }
                let middle_uv = middle_ndc.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
                let middle_pixel = clamp(
                    vec2<i32>(middle_uv * globals.screen_params.xy),
                    vec2<i32>(0, 0),
                    screen_size - vec2<i32>(1, 1),
                );
                let middle_depth = textureLoad(ssr_scene_depth, middle_pixel, 0);
                if (middle_depth >= 0.9999) {
                    low = middle;
                    continue;
                }
                let middle_exact = (vec2<f32>(middle_pixel) + vec2<f32>(0.5))
                    * globals.screen_params.zw;
                let middle_surface = ssr_world_from_depth(middle_exact, middle_depth);
                let middle_delta = ssr_view_distance(middle_point)
                    - ssr_view_distance(middle_surface);
                if (middle_delta >= -0.03) {
                    high = middle;
                    hit_uv = middle_uv;
                } else {
                    low = middle;
                }
            }
            return hit_uv;
        }
        previous = distance;
    }
    return vec2<f32>(-1.0, -1.0);
}

/// The colour of the reflection at a water surface, with its confidence.
///
/// The confidence is the product of an edge fade (reflections near the screen
/// border are the least trustworthy), a roughness fade, and a grazing fade.
/// Zero means the sky fallback should be used unchanged.
fn screen_space_reflection(
    origin: vec3<f32>,
    direction: vec3<f32>,
    roughness: f32,
) -> vec4<f32> {
    // ao_ssr_params.w is SSR readiness alone: previous-frame colour at the
    // picture size plus a current prepass depth at the picture size. It is
    // set independently of the ambient occlusion toggle (see prepare in
    // renderer.rs), so reflections survive occlusion being switched off.
    if (globals.ao_ssr_params.w < 0.5 || direction.y <= -0.02) {
        return vec4<f32>(0.0);
    }
    let hit_uv = ssr_march(origin, direction, roughness);
    if (hit_uv.x < 0.0) {
        return vec4<f32>(0.0);
    }
    let edge_distance = min(
        min(hit_uv.x, 1.0 - hit_uv.x),
        min(hit_uv.y, 1.0 - hit_uv.y),
    );
    let edge_fade = smoothstep(0.0, 0.10, edge_distance);
    let rough = clamp(roughness, 0.0, 1.0);
    // Grazing rays are the strongest reflections on water; fading them out
    // below direction.y = 0.12 dropped most forest stream canopy reflections.
    let confidence = edge_fade * mix(0.95, 0.42, rough)
        * smoothstep(-0.02, 0.03, direction.y);
    if (confidence <= 0.001) {
        return vec4<f32>(0.0);
    }
    let colour = textureSampleLevel(
        ssr_history_color,
        ssr_sampler,
        hit_uv,
        0.0,
    ).rgb;
    // The history holds the previous frame. Where the colour is black the
    // previous frame had nothing there either, so there is no reflection to
    // trust.
    if (max(max(colour.r, colour.g), colour.b) <= 0.0001) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(colour, confidence);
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
    // Small ripples close to the eye, long swells further away. Shallow
    // streams stay calmer than open deep water so grazing canopy reflections
    // remain coherent instead of tilting below the horizon.
    let detail = clamp(1.0 - distance_to_camera / 60.0, 0.25, 1.0);
    let depth_calm = mix(0.28, 1.0, smoothstep(0.3, 2.2, depth));
    let waves = wave_state(input.world_position.xz, time, (0.55 + 0.45 * detail) * depth_calm);
    let gradient = waves.xy;
    let wave_height = waves.z;
    // A fine ripple on top of the swells. It uses the world position, so the surface
    // keeps its detail at any distance.
    let ripple_phase = input.world_position.x * 5.3 + input.world_position.z * 2.1;
    let ripple = vec2<f32>(
        sin(ripple_phase + time * 2.3) + 0.6 * sin(ripple_phase * 2.7 - time * 1.7),
        cos(ripple_phase * 0.9 - time * 1.9) + 0.6 * cos(ripple_phase * 2.3 + time * 2.9),
    ) * (0.012 + 0.02 * detail) * mix(0.55, 1.0, depth_calm);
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

    // The reflection. Where the reflected ray meets geometry that is on the
    // screen, the colour comes from the scene itself (screen-space
    // reflection against this frame's depth, coloured by last frame's
    // picture). Where it leaves the screen there is nothing to reflect, and
    // the sky environment is the fallback — the honest limit of SSR, which
    // cannot know about off-screen trees.
    // Canopy occlusion of the sky fallback: the sun's shadow visibility at
    // the water point measures how open the canopy is overhead. Shaded forest
    // streams reflect the dark understory rather than an unoccluded HDRI sky,
    // while sunlit reaches keep the full sky reflection.
    let shadow = shadow_visibility(input.world_position, surface_normal);
    let reflection_direction = reflect(-view_direction, surface_normal);
    // The LDR-converted HDRI is brighter than the sky radiance of a shaded
    // forest clearing, so scale the unoccluded fallback down before applying
    // Fresnel; the sun's shadow visibility darkens the reaches under canopy,
    // where the reflection is mostly understory rather than open sky.
    var reflected = sky_reflection(reflection_direction, roughness)
        * 0.45
        * mix(0.42, 1.0, shadow);
    let ssr = screen_space_reflection(
        input.world_position + surface_normal * 0.05,
        reflection_direction,
        roughness,
    );
    if (ssr.a > 0.001) {
        reflected = mix(reflected, ssr.rgb, ssr.a);
    }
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
    // Keep the shallow tint close to the authored water colour so clear forest
    // streams stay dark and wet rather than turning into a milky beige sheet.
    let shallow_color = mix(deep_color, deep_color * 1.6 + vec3<f32>(0.02, 0.022, 0.015), 0.45);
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
        specular = distribution * geometry * sun_fresnel
            / max(4.0 * normal_dot_view * max(dot(surface_normal, light_direction), 0.0), 0.001)
            * globals.light_color.rgb
            * max(dot(surface_normal, light_direction), 0.0)
            * shadow;
        // A mirror surface produces an almost infinite highlight at the exact mirror
        // angle. The highlight is kept, but it is not allowed to wash out the pond.
        specular = min(specular, vec3<f32>(6.0));
    }

    // Modulate the body tint by scene ambient without an unshadowed bright
    // floor (+0.12 lifted dark forest streams into pale grey), and boost
    // fresnel reflection slightly at grazing angles so silhouettes read clearly.
    let water_ambient = max(globals.ambient_color.rgb * 1.1, vec3<f32>(0.015));
    let reflection_weight = clamp(fresnel * 1.15, vec3<f32>(0.0), vec3<f32>(0.96));
    var color = mix(
        body_color * water_ambient * (0.55 + 0.45 * shadow),
        reflected,
        reflection_weight,
    );
    color += specular;

    // Foam where the water meets the shore.
    let foam = 1.0 - smoothstep(0.0, 0.12, depth);
    let foam_noise = 0.5 + 0.5 * sin(
        input.world_position.x * 5.3 + time * 1.4 + sin(input.world_position.z * 4.1 - time * 0.9) * 1.7
    );
    color = mix(color, vec3<f32>(0.72, 0.75, 0.72), foam * foam_noise * 0.45 * shadow);

    // Depth and grazing Fresnel drive opacity: shallow steep views show the
    // bed, while grazing mirror reflections replace it instead of washing over
    // dry rocks underneath.
    let opacity = clamp(max(0.36 + depth * 0.30, reflection_weight.x * 0.90), 0.0, 0.96);
    // Wet-surface darkening of the submerged bed: rocks and soil underneath
    // the water fill their pores and keep ~72% of their dry albedo. With
    // standard alpha blending the bed term is `dst * (1 - alpha)`, so scaling
    // the remaining bed transmittance `(1 - opacity)` by `wet` attenuates only
    // the bed while rescaling `color` by `opacity / wet_opacity` preserves the
    // water surface radiance (body, reflection, foam and fog). The shoreline
    // stays dry and bright.
    let wet = mix(0.72, 1.0, 1.0 - smoothstep(0.0, 0.18, depth));
    let wet_opacity = clamp(1.0 - (1.0 - opacity) * wet, 0.0, 0.98);
    color *= opacity / max(wet_opacity, 0.01);

    // The same distance fog as the rest of the scene.
    color = apply_fog(color, input.world_position);
    let alpha = wet_opacity;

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
    let view_vector = world_position - globals.camera_position.xyz;
    let distance = length(view_vector);
    let falloff = max(globals.fog_params.x, 0.0);
    let base_height = globals.fog_params.y;

    // Integrate the exponential height density along the view ray instead of
    // sampling it at the average height. For a linear ray the mean density is
    // (exp(-k*h0) - exp(-k*h1)) / (k*(h1-h0)); the small-denominator case is
    // the trapezoidal mean. This keeps a high camera from acquiring the same
    // ground fog as a camera standing in it merely because the destination is
    // at ground level.
    let camera_height = max(clamp(globals.camera_position.y - base_height, -50.0, 1000.0), 0.0);
    let fragment_height = max(clamp(world_position.y - base_height, -50.0, 1000.0), 0.0);
    let camera_density = exp(-camera_height * falloff);
    let fragment_density = exp(-fragment_height * falloff);
    var height_factor = (camera_density + fragment_density) * 0.5;
    let height_delta = falloff * (fragment_height - camera_height);
    if (abs(height_delta) > 0.0001) {
        height_factor = clamp(
            (camera_density - fragment_density) / height_delta,
            0.0,
            1.0,
        );
    }
    let amount = clamp(1.0 - exp(-density * distance * height_factor), 0.0, 1.0);

    // The haze colour belongs to the horizon in the direction being viewed.
    // The previous code sampled the sky towards the camera, so looking down
    // at distant ground blended it towards bright zenith sky and washed the
    // forest out. Clamp the sample to the horizon band for steep views.
    var fog_direction = view_vector / max(distance, 0.0001);
    fog_direction.y = clamp(fog_direction.y, -0.02, 0.18);
    if (length(fog_direction.xz) < 0.01) {
        fog_direction = vec3<f32>(
            globals.camera_forward.x,
            clamp(globals.camera_forward.y, -0.02, 0.18),
            globals.camera_forward.z,
        );
    }
    fog_direction = normalize(fog_direction);
    let haze_color = mix(
        globals.fog_color.rgb,
        scene_sky(fog_direction),
        clamp(globals.fog_params.z, 0.0, 1.0),
    );
    return mix(color, haze_color, amount);
}

/// The shadow of one point light at a world position: 1 fully lit, 0 fully
/// in shadow.
///
/// The cube face stores the fragment's linear distance to the light over the
/// light's far plane (see `point_fragment_main` in shadow.wgsl), so the
/// comparison is the fragment's own radial distance, normalised the same way.
fn point_shadow_factor(
    light_index: u32,
    world_position: vec3<f32>,
    light_position: vec3<f32>,
) -> f32 {
    let info = globals.point_shadow_layers[light_index];
    if (info.x < 0.0) {
        return 1.0;
    }
    let far = max(info.y, 0.001);
    let to_fragment = world_position - light_position;
    let distance = length(to_fragment);
    if (distance <= 1e-4 || distance >= far) {
        return 1.0;
    }
    let direction = to_fragment / distance;
    let compare = distance / far - info.z;
    let layer = u32(info.x);
    // A small tangent offset on every side softens the edge.
    let reference = select(
        vec3<f32>(0.0, 1.0, 0.0),
        vec3<f32>(0.0, 0.0, 1.0),
        abs(direction.y) > 0.9,
    );
    let right = normalize(cross(reference, direction));
    let up = cross(direction, right);
    let step = 0.02;
    var lit = 0.0;
    for (var x = -1; x <= 1; x = x + 1) {
        for (var y = -1; y <= 1; y = y + 1) {
            let offset = right * (f32(x) * step) + up * (f32(y) * step);
            lit += textureSampleCompare(
                point_shadow_maps,
                shadow_sampler,
                normalize(direction + offset),
                layer,
                compare,
            );
        }
    }
    return lit / 9.0;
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
    if (input.material.w > 0.0) {
        // Derivative-softened cutout. Mip alpha is true coverage, so a hard
        // threshold makes whole texels appear and vanish as the sampled mip
        // changes — the classic foliage shimmer. Widening the threshold by
        // the texel footprint lets alpha-to-coverage (where present) turn
        // that coverage into screen coverage, and keeps at least the edge
        // transition stable when MSAA is unavailable.
        let threshold = clamp(input.material.w, 0.01, 0.99);
        let footprint = max(fwidth(texel.a), 0.02);
        let coverage = smoothstep(
            threshold - footprint,
            threshold + footprint,
            texel.a,
        );
        if (coverage <= 0.001) {
            discard;
        }
    }
    var albedo = texel.rgb;
    if (input.splat_mode > 0.5) {
        // Unity stores layers 1..3 in RGB; layer 0 occupies the remaining weight.
        // One splat repeat per 200 m: a kilometre put every camera view inside
    // a single region, so the blended layers could never vary on screen.
    let splat_uv = input.world_position.xz / 200.0 + vec2<f32>(0.5);
        let weights = textureSample(splat_texture, base_color_sampler, splat_uv).rgb;
        let w0 = clamp(1.0 - weights.r - weights.g - weights.b, 0.0, 1.0);
        let l1 = textureSample(layer1_texture, base_color_sampler, uv).rgb;
        let l2 = textureSample(layer2_texture, base_color_sampler, uv).rgb;
        let l3 = textureSample(layer3_texture, base_color_sampler, uv).rgb;
        albedo = texel.rgb * w0 + l1 * weights.r + l2 * weights.g + l3 * weights.b;
    }
    var base_color = input.base_color.rgb * albedo;
    if (input.material.z > 0.5) {
        // Terrain painting, gated on the material's terrain_paint flag
        // (carried in the previously unused material.z component): rock
        // on steep slopes and snow near the sheet top, over the authored
        // colour. The slope reads the geometric vertex normal, before the
        // normal map above perturbs it, exactly as the offline path reads
        // its finite-difference normal. Unflagged surfaces — everything
        // that shares this shader — keep their authored colour untouched.
        let slope = 1.0 - clamp(normalize(input.normal).y, 0.0, 1.0);
        base_color = terrain_paint_color(base_color, input.terrain_height, slope);
    }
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
        let normal_dot_light = max(dot(normal, light_direction), 0.0);
        let terms = cook_torrance_terms(
            normal,
            view_direction,
            light_direction,
            roughness,
            metallic,
            base_color,
            f0,
        );
        let visibility = shadow_visibility(input.world_position, normal);
        direct = terms * globals.light_color.rgb * normal_dot_light * visibility;
        // A leaf that stands between the camera and the sun glows with the
        // light that passes through it. The face of the leaf points away from
        // the sun, so the direct term above is zero there and the transmitted
        // light is added on its own. The colour of the leaf tints the light,
        // and a shadowed leaf passes nothing. Only the vegetation sways, so
        // the sway is the mark of a leaf; an alpha-cutout card is a thin leaf
        // or needle sheet too, even when the scene has no wind animation.
        if (input.wind > 0.0 || input.material.w > 0.0) {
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

    // The point lights nearest to the camera, packed by the renderer (see
    // `point_lights` in globals.wgsl). They share the sun's Cook-Torrance
    // terms and carry a cube shadow when the light casts one (the nearest
    // few do; `point_shadow_layers` says which). A light behind the surface
    // or past its range contributes nothing. The water path above is not lit
    // by points in v1 either.
    var point_direct = vec3<f32>(0.0);
    let point_count = u32(clamp(globals.point_light_params.x, 0.0, 12.0));
    for (var point_index = 0u; point_index < point_count; point_index = point_index + 1u) {
        let position_range = globals.point_lights[point_index * 2u];
        let color_intensity = globals.point_lights[point_index * 2u + 1u];
        let to_light = position_range.xyz - input.world_position;
        let distance = length(to_light);
        let attenuation = point_light_attenuation(distance, position_range.w);
        if (attenuation <= 0.0) {
            continue;
        }
        let point_light_direction = to_light / max(distance, 0.0001);
        let point_normal_dot_light = max(dot(normal, point_light_direction), 0.0);
        if (point_normal_dot_light <= 0.0) {
            continue;
        }
        let terms = cook_torrance_terms(
            normal,
            view_direction,
            point_light_direction,
            roughness,
            metallic,
            base_color,
            f0,
        );
        let radiance = color_intensity.rgb * color_intensity.w;
        // The cube shadow of this light, when it casts one.
        let shadow = point_shadow_factor(point_index, input.world_position, position_range.xyz);
        base_color = vec3<f32>(point_shadow_factor(point_index, input.world_position, position_range.xyz));
        point_direct += terms * radiance * attenuation * point_normal_dot_light * shadow;
    }

    // The spot lights nearest to the camera, packed by the renderer (see
    // `spot_lights` in globals.wgsl). Same Cook-Torrance terms and the
    // same attenuation as points, times the cone factor: smoothstep over
    // the penumbra between the outer and inner cosines, evaluated at the
    // cosine between the spot direction and the direction from this
    // fragment to the light (`-L`). No shadow term in v1, as for points.
    let spot_count = u32(clamp(globals.point_light_params.y, 0.0, 12.0));
    for (var spot_index = 0u; spot_index < spot_count; spot_index = spot_index + 1u) {
        let base = spot_index * 4u;
        let position_range = globals.spot_lights[base];
        let color_intensity = globals.spot_lights[base + 1u];
        let direction_inner = globals.spot_lights[base + 2u];
        let outer_cos = globals.spot_lights[base + 3u].x;
        let to_light = position_range.xyz - input.world_position;
        let distance = length(to_light);
        let attenuation = point_light_attenuation(distance, position_range.w);
        if (attenuation <= 0.0) {
            continue;
        }
        let spot_light_direction = to_light / max(distance, 0.0001);
        let spot_normal_dot_light = max(dot(normal, spot_light_direction), 0.0);
        if (spot_normal_dot_light <= 0.0) {
            continue;
        }
        let cone = spot_cone_factor(
            dot(-spot_light_direction, normalize(direction_inner.xyz)),
            direction_inner.w,
            outer_cos,
        );
        if (cone <= 0.0) {
            continue;
        }
        let terms = cook_torrance_terms(
            normal,
            view_direction,
            spot_light_direction,
            roughness,
            metallic,
            base_color,
            f0,
        );
        let radiance = color_intensity.rgb * color_intensity.w;
        point_direct += terms * radiance * attenuation * cone * spot_normal_dot_light;
    }

    let ao = textureSample(occlusion_texture, base_color_sampler, uv).r;
    // The ambient occlusion of the screen. The occlusion pass looked for the
    // horizon of the sky around every pixel, and the strength decides how much
    // of that finding is used.
    // The place of this pixel in the texture of the occlusion. The half pixel
    // is added because the place of a pixel is the middle of its texel.
    let screen_uv = (input.clip_position.xy + vec2<f32>(0.5)) * globals.screen_params.zw;
    let screen_occlusion = textureSampleLevel(occlusion_map, occlusion_sampler, screen_uv, 0.0).r;
    let screen_ao = mix(1.0, screen_occlusion, clamp(globals.ao_ssr_params.y, 0.0, 1.0));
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
    var mapped = ambient + direct + point_direct + environment_specular + transmitted + emissive;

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
    if (input.material.w > 0.0) {
        // The same derivative-softened cutout as the picture, so the depth
        // and normals behind the ambient occlusion belong to the foliage the
        // player sees instead of a harder-edged copy of it.
        let threshold = clamp(input.material.w, 0.01, 0.99);
        let footprint = max(fwidth(texel.a), 0.02);
        let coverage = smoothstep(
            threshold - footprint,
            threshold + footprint,
            texel.a,
        );
        if (coverage <= 0.001) {
            discard;
        }
    }
    return vec4<f32>(octahedral_encode(normalize(input.normal)), 0.0, 1.0);
}
