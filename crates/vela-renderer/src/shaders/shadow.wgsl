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
    /// The sway of the top of the mesh in world metres; zero disables the wind.
    @location(12) wind: f32,
    /// The world height of the mesh, used to normalise the height of the vertex.
    @location(13) wind_height: f32,
    /// Joint indices of the skin (all zero on a static mesh).
    @location(16) joints: vec4<u32>,
    /// Joint weights, normalised (all zero on a static mesh).
    @location(17) weights: vec4<f32>,
    /// First matrix of this instance in the joint palette.
    @location(18) joint_offset: u32,
    /// Blend-shape weights (four supported targets).
    @location(19) morph_weights: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha_threshold: f32,
    /// The world position, for the linear depth of a point shadow.
    @location(2) world_position: vec3<f32>,
}

/// The matrix of the cascade that is being drawn.
///
/// Every cascade has a map of its own, so the shadow pass reads the matrix of
/// the cascade from its own slot of the buffer. A point shadow face fills the
/// same slot with its face matrix and the light's position (xyz) and far
/// plane (w), which the linear depth needs.
struct Cascade {
    light_view_projection: mat4x4<f32>,
    light_position: vec4<f32>,
};

@group(1) @binding(0) var<uniform> cascade: Cascade;
// The material textures, bound as group 2 in the shadow pipeline. The shadow
// of a foliage card must be the leaf shape, not the whole quad: without this
// alpha test every grass card and tree billboard cast a solid rectangle.
@group(2) @binding(0) var base_color_texture: texture_2d<f32>;
@group(2) @binding(1) var base_color_sampler: sampler;
// The joint palette, bound as group 3: the shadow of a skinned mesh must be
// posed like the mesh, not cast from its bind pose.
@group(3) @binding(0) var<storage, read> joint_matrices: array<mat4x4<f32>>;
// The blend-shape deltas of the mesh being drawn (group 4).
@group(4) @binding(0) var<storage, read> morph_deltas: array<vec4<f32>>;

@vertex
fn vertex_main(input: VertexInput, @builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let model = mat4x4<f32>(
        input.model_0,
        input.model_1,
        input.model_2,
        input.model_3,
    );
    // Blend shapes first, like the scene pass, so the shadow follows them.
    var morph_position = vec3<f32>(0.0);
    let morph_total = input.morph_weights.x + input.morph_weights.y
        + input.morph_weights.z + input.morph_weights.w;
    if (morph_total != 0.0) {
        let base = vertex_index * 8u;
        for (var blend = 0u; blend < 4u; blend = blend + 1u) {
            let weight = input.morph_weights[blend];
            if (weight != 0.0) {
                morph_position += morph_deltas[base + blend * 2u].xyz * weight;
            }
        }
    }
    // The same skinning as the scene pass, so the shadow follows the pose.
    var local_position = vec4<f32>(input.position + morph_position, 1.0);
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
    }
    var world_position = (model * local_position).xyz;
    // The same displacement as the scene pass: the shadow of a tree has to stay under
    // the tree while it moves with the wind.
    world_position += wind_offset(
        world_position,
        input.model_3.xyz,
        input.wind_height,
        input.wind,
        globals.time_seconds.x,
    );
    var output: VertexOutput;
    output.clip_position = cascade.light_view_projection * vec4<f32>(world_position, 1.0);
    output.uv = input.uv;
    output.alpha_threshold = input.material.w;
    output.world_position = world_position;
    return output;
}

/// The alpha cutout shared by both fragment entries: false when the fragment
/// is fully transparent. The same derivative-softened threshold as the scene
/// pass, so the shadow edge and the visible leaf edge move together instead
/// of the shadow boiling around a harder silhouette.
fn cutout_visible(input: VertexOutput) -> bool {
    if (input.alpha_threshold <= 0.0) {
        return true;
    }
    let texel = textureSample(base_color_texture, base_color_sampler, input.uv);
    let threshold = clamp(input.alpha_threshold, 0.01, 0.99);
    let footprint = max(fwidth(texel.a), 0.02);
    let coverage = smoothstep(
        threshold - footprint,
        threshold + footprint,
        texel.a,
    );
    return coverage > 0.001;
}

@fragment
fn fragment_main(input: VertexOutput) {
    if (!cutout_visible(input)) {
        discard;
    }
}

struct PointOutput {
    /// The distance to the light over its far plane: linear, so the scene
    /// shader compares it with the fragment's own radial distance.
    @builtin(frag_depth) depth: f32,
};

/// Writes the linear depth of a point shadow face. The pipeline that uses it
/// has no colour target.
@fragment
fn point_fragment_main(input: VertexOutput) -> PointOutput {
    if (!cutout_visible(input)) {
        discard;
    }
    var output: PointOutput;
    let far = max(cascade.light_position.w, 0.001);
    output.depth = clamp(
        length(input.world_position - cascade.light_position.xyz) / far,
        0.0,
        1.0,
    );
    return output;
}
