// The impostor bake pass: draws one mesh front-on into an offscreen texture.
//
// The vertices arrive already in clip space (the renderer fits the mesh's
// bounding sphere into the unit square on the CPU), so this pass is just a
// shaded copy: a fixed key light over the mesh normal. The background is
// transparent, so an alpha-cutout material shows only the silhouette.

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vertex_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = vec4<f32>(input.position, 1.0);
    output.normal = input.normal;
    output.uv = input.uv;
    return output;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let normal = normalize(input.normal);
    // A key light from the front upper left, plus a soft fill.
    let key = normalize(vec3<f32>(-0.4, 0.7, 0.6));
    let lambert = max(dot(normal, key), 0.0);
    let fill = max(dot(normal, vec3<f32>(0.0, 0.0, 1.0)), 0.0) * 0.25;
    let shade = 0.30 + 0.55 * lambert + fill;
    return vec4<f32>(vec3<f32>(shade), 1.0);
}
