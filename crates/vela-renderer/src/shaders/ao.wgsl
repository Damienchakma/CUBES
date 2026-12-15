// The search for the sky that a surface cannot see.
//
// The image based lighting lights a surface with the whole sky. That is wrong
// where the sky is hidden: in a corner, under a table, between two walls. The
// occlusion pass finds those places.
//
// The first pass of the occlusion drew the depth and the normals of the scene.
// This pass takes a number of points in the hemisphere above every pixel and
// looks at each of them: if the geometry in front of that point is nearer to
// the camera than the point itself, the point is hidden and the sky cannot
// reach the pixel through it.
//
// The points are spread over the hemisphere with the cosine weight, which is
// the weight of the light that comes from that direction, so the average of
// the finding is the fraction of the sky that the pixel can see. One means
// that nothing blocks the sky, zero means that the pixel is closed in.
//
// The direction of the spread is turned by a number that is different for
// every pixel, so that the noise of one pixel is not repeated in its
// neighbours. The smoothing takes that noise away.

@group(1) @binding(0) var scene_depth: texture_depth_2d;
@group(1) @binding(1) var scene_normal: texture_2d<f32>;

/// The margin of the depth comparison, in metres.
///
/// The geometry has to be a little nearer than the point of the sample before
/// it counts as a hiding. The margin is small enough to leave a real hiding
/// alone and large enough to keep the rounding of the depth from inventing
/// one.
const AO_DEPTH_MARGIN: f32 = 0.01;

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(input.position.xy);
    let depth = textureLoad(scene_depth, pixel, 0);
    if (depth >= 1.0) {
        // The sky itself. Nothing is in front of it, so nothing blocks it.
        return vec4<f32>(1.0);
    }

    let world = world_position(input.uv, depth);
    let normal = octahedral_decode(textureLoad(scene_normal, pixel, 0).xy);
    let radius = max(globals.ao_ssr_params.x, 0.01);
    let samples = i32(globals.ao_ssr_params.z);
    let forward = normalize(globals.camera_forward.xyz);

    // The basis of the surface. The normal is the third direction, and the
    // other two lie in the surface.
    var tangent = cross(normal, vec3<f32>(0.0, 1.0, 0.0));
    if (length(tangent) < 0.001) {
        // The surface faces straight up or straight down.
        tangent = cross(normal, vec3<f32>(1.0, 0.0, 0.0));
    }
    tangent = normalize(tangent);
    let bitangent = cross(normal, tangent);

    // The turn that is different for every pixel.
    let angle = pixel_noise(pixel) * 6.28318531;
    let turn = mat2x2<f32>(
        vec2<f32>(cos(angle), sin(angle)),
        vec2<f32>(-sin(angle), cos(angle)),
    );

    var hidden = 0.0;
    for (var index = 0; index < samples; index = index + 1) {
        // The points are spread over the hemisphere with the cosine weight.
        // The radius of the ring grows with the square root of the number of
        // the point, so that every part of the hemisphere holds the same
        // number of points.
        let share = (f32(index) + 0.5) / f32(samples);
        let ring = sqrt(share);
        // The angle of the golden spiral. Every point of the spiral is as far
        // from its neighbours as the others.
        let spiral = f32(index) * 2.39996323;
        let disk = turn * vec2<f32>(ring * cos(spiral), ring * sin(spiral));
        // The direction in the hemisphere above the surface.
        let direction = normalize(
            tangent * disk.x
            + bitangent * disk.y
            + normal * sqrt(max(1.0 - share, 0.0))
        );

        let point = world + direction * radius;
        let clip = globals.view_projection * vec4<f32>(point, 1.0);
        if (clip.w <= 0.0) {
            // The point is behind the camera.
            continue;
        }
        let ndc = clip.xyz / clip.w;
        let sample_uv = ndc.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
        if (sample_uv.x < 0.0 || sample_uv.x > 1.0 || sample_uv.y < 0.0 || sample_uv.y > 1.0) {
            // The point is outside the picture.
            continue;
        }
        // The depth belongs to the middle of a pixel, so the place in the world
        // has to be read with that middle as well. Reading the depth of one
        // pixel with the place of another moves the surface by half a pixel,
        // which at a grazing angle is worth metres: the floor then hides
        // itself and every open ground comes out darkened.
        let sample_pixel = pixel_of(sample_uv);
        let sample_depth = textureLoad(scene_depth, sample_pixel, 0);
        if (sample_depth >= 1.0) {
            // The sky is behind the point. The sky does not block the sky.
            continue;
        }
        let sample_uv_exact = (vec2<f32>(sample_pixel) + vec2<f32>(0.5))
            * globals.screen_params.zw;
        let surface = world_position(sample_uv_exact, sample_depth);
        // The geometry has to be in front of the point of the sample, or the
        // point is not hidden by it. The margin keeps the last bit of the
        // rounding of the depth from counting as a hiding.
        let surface_distance = dot(surface - globals.camera_position.xyz, forward);
        let point_distance = dot(point - globals.camera_position.xyz, forward);
        if (surface_distance >= point_distance - AO_DEPTH_MARGIN) {
            continue;
        }
        // The geometry also has to be within the reach of the search.
        if (length(surface - world) > radius) {
            continue;
        }
        hidden = hidden + 1.0;
    }

    let ao = 1.0 - hidden / f32(samples);
    return vec4<f32>(clamp(ao, 0.0, 1.0));
}
