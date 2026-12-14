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
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha_threshold: f32,
}

/// The matrix of the cascade that is being drawn.
///
/// Every cascade has a map of its own, so the shadow pass reads the matrix of
/// the cascade from its own slot of the buffer.
struct Cascade {
    light_view_projection: mat4x4<f32>,
};

@group(1) @binding(0) var<uniform> cascade: Cascade;
// The material textures, bound as group 2 in the shadow pipeline. The shadow
// of a foliage card must be the leaf shape, not the whole quad: without this
// alpha test every grass card and tree billboard cast a solid rectangle.
@group(2) @binding(0) var base_color_texture: texture_2d<f32>;
@group(2) @binding(1) var base_color_sampler: sampler;

@vertex
fn vertex_main(input: VertexInput) -> VertexOutput {
    let model = mat4x4<f32>(
        input.model_0,
        input.model_1,
        input.model_2,
        input.model_3,
    );
    var world_position = (model * vec4<f32>(input.position, 1.0)).xyz;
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
    return output;
}

@fragment
fn fragment_main(input: VertexOutput) {
    if (input.alpha_threshold > 0.0) {
        // The same derivative-softened cutout as the scene pass, so the
        // shadow edge and the visible leaf edge move together instead of the
        // shadow boiling around a harder silhouette.
        let texel = textureSample(base_color_texture, base_color_sampler, input.uv);
        let threshold = clamp(input.alpha_threshold, 0.01, 0.99);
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
}
