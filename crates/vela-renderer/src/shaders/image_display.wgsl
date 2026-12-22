// The resolved path-traced image, drawn over the HDR target as linear
// radiance: the post pass tone-maps it exactly like the rasterized scene.

@group(0) @binding(0) var traced_texture: texture_2d<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    // One fullscreen triangle.
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let position = positions[index];
    var output: VertexOutput;
    output.position = vec4<f32>(position, 0.0, 1.0);
    // Texture coordinates: v grows downwards in the image.
    output.uv = vec2<f32>((position.x + 1.0) * 0.5, 1.0 - (position.y + 1.0) * 0.5);
    return output;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(traced_texture));
    let texel = vec2<i32>(input.uv * vec2<f32>(size));
    let clamped = clamp(texel, vec2<i32>(0), size - vec2<i32>(1));
    let color = textureLoad(traced_texture, clamped, 0);
    return vec4<f32>(color.rgb, 1.0);
}
