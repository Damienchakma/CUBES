// The parts that the two passes of the ambient occlusion share.
//
// The search and the smoothing both draw a triangle over the whole picture and
// both have to turn a number of the depth buffer into a place in the world.
// The functions are therefore shared, so that the two passes cannot drift
// apart.
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

/// Draws a triangle that covers the whole picture.
///
/// The three corners of the triangle are outside the picture, so it covers it
/// with one triangle instead of two.
@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let corner = corners[index];
    var output: VertexOutput;
    output.position = vec4<f32>(corner, 0.0, 1.0);
    // The place on the picture, with the origin in the top left corner.
    output.uv = corner * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    return output;
}

/// The place in the world that the depth of the picture holds.
fn world_position(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec3<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth);
    let world = globals.inverse_view_projection * vec4<f32>(ndc, 1.0);
    return world.xyz / world.w;
}

/// A number between zero and one that is different for every pixel.
///
/// The search turns the direction of every slice by this number, so that the
/// noise of one pixel is not repeated in its neighbours and the smoothing has
/// something to average away.
fn pixel_noise(pixel: vec2<i32>) -> f32 {
    var hash = u32(max(pixel.x, 0)) * 374761393u + u32(max(pixel.y, 0)) * 668265263u;
    hash = (hash ^ (hash >> 13u)) * 1274126177u;
    hash = hash ^ (hash >> 16u);
    return f32(hash & 0x00FFFFFFu) * (1.0 / 16777216.0);
}

/// The pixel of the picture that a place belongs to.
fn pixel_of(uv: vec2<f32>) -> vec2<i32> {
    return clamp(
        vec2<i32>(uv * globals.screen_params.xy),
        vec2<i32>(0, 0),
        vec2<i32>(globals.screen_params.xy) - vec2<i32>(1, 1),
    );
}
