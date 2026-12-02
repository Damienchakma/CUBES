// The sky cube map.
//
// The sky of the scene is rendered into the six faces of a cube map. That cube map is
// the environment of the scene: the irradiance map and the prefiltered specular map
// are both convolutions of it.
//
// The pass draws a full screen triangle into one face of the cube. The direction of
// the texel is built from the face and the position inside the face.

struct FaceParams {
    /// x = the face of the cube (0 to 5), y = the size of the face in pixels.
    face: vec4<u32>,
    padding: vec4<f32>,
};

@group(1) @binding(0) var<uniform> face_params: FaceParams;

@vertex
fn fullscreen_vertex(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(positions[vertex_index], 1.0, 1.0);
}

@fragment
fn sky_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = f32(face_params.face.y);
    let uv = position.xy / size;
    let direction = cube_direction(
        face_params.face.x,
        uv.x * 2.0 - 1.0,
        uv.y * 2.0 - 1.0,
    );
    // The sun itself is not part of the environment: the direct light of the sun is
    // already in the scene, and the disc of the sun would make the reflections of a
    // rough surface burn out.
    return vec4<f32>(sky_dome(direction), 1.0);
}
