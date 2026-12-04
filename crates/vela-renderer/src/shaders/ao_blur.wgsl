// The smoothing of the occlusion.
//
// The search walks a number of directions in every pixel, and the direction of
// every slice is turned by a number that is different for every pixel. The
// result therefore has noise in it. The noise is averaged away, but only with
// the neighbours that belong to the same surface: a neighbour behind an edge
// belongs to another surface and has nothing to do with this one.
//
// The weight of a neighbour therefore falls with the distance between the two
// surfaces. The depth of the picture is not linear, so the places of the two
// surfaces are turned back into the world and their distance along the line of
// sight is compared. That distance is in metres, and the weight falls away
// over the first half metre.

@group(1) @binding(0) var occlusion: texture_2d<f32>;
@group(1) @binding(1) var scene_depth: texture_depth_2d;

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(input.position.xy);
    let center_depth = textureLoad(scene_depth, pixel, 0);
    let forward = normalize(globals.camera_forward.xyz);
    let center_world = world_position(input.uv, center_depth);
    let center_distance = dot(center_world - globals.camera_position.xyz, forward);

    var sum = 0.0;
    var weights = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let neighbour = clamp(
                pixel + vec2<i32>(x, y),
                vec2<i32>(0, 0),
                vec2<i32>(globals.screen_params.xy) - vec2<i32>(1, 1),
            );
            let depth = textureLoad(scene_depth, neighbour, 0);
            let neighbour_uv = (vec2<f32>(neighbour) + vec2<f32>(0.5)) * globals.screen_params.zw;
            let neighbour_world = world_position(neighbour_uv, depth);
            let neighbour_distance = dot(neighbour_world - globals.camera_position.xyz, forward);
            // The difference between the two surfaces, in metres.
            let difference = abs(neighbour_distance - center_distance);
            // A neighbour on the same surface has the full weight. A neighbour
            // that is more than half a metre away belongs to another surface and
            // is left out.
            let weight = 1.0 - smoothstep(0.05, 0.5, difference);
            sum = sum + textureLoad(occlusion, neighbour, 0).r * weight;
            weights = weights + weight;
        }
    }
    return vec4<f32>(sum / max(weights, 0.0001));
}
