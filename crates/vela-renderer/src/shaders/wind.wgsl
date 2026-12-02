// The wind that moves the vegetation.
//
// The displacement is applied in world space: the wind blows in one direction for the
// whole scene, and the vegetation is placed with a rotation around the vertical axis,
// so a local displacement would point in a different direction for every instance.
//
// The sway grows with the square of the height above the base of the instance, so the
// trunk of a tree stays planted and the crown moves the most. The grass of the forest
// moves as a whole, because it is only a metre high.
//
// This file is included by both the scene shader and the shadow shader: if the two
// disagreed, the shadow of a tree would not match the tree.

/// The wind displacement of one vertex, in world metres.
///
/// * `world_position` — the position of the vertex in world space.
/// * `base` — the position of the instance in world space; its height is the base of
///   the vegetation.
/// * `height` — the world height of the mesh, used to normalise the height.
/// * `wind` — the sway of the top of the mesh in world metres; zero disables the wind.
/// * `time` — the animation time in seconds.
fn wind_offset(
    world_position: vec3<f32>,
    base: vec3<f32>,
    height: f32,
    wind: f32,
    time: f32,
) -> vec3<f32> {
    if (wind <= 0.0 || height <= 0.0) {
        return vec3<f32>(0.0);
    }
    let height_fraction = clamp((world_position.y - base.y) / height, 0.0, 1.0);
    let bend = height_fraction * height_fraction;
    // Every instance has its own phase, so the forest does not move as one block.
    let phase = base.x * 0.37 + base.z * 0.29;
    let gust = sin(time * 1.15 + phase) * 0.6
        + sin(time * 2.37 + phase * 1.9) * 0.28
        + sin(time * 4.71 + phase * 3.3) * 0.12;
    // A slow swell of the whole forest on top of the individual movement.
    let swell = sin(time * 0.31 + base.x * 0.05 + base.z * 0.04) * 0.35;
    let amount = (gust + swell) * wind * bend;
    // The wind blows mostly along the x axis and a little along the z axis.
    return vec3<f32>(amount, 0.0, amount * 0.45);
}
