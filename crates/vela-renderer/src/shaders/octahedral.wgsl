// The packing of a direction into two numbers.
//
// A normal has to be written into a texture of eight bits per channel and read
// back exactly. The octahedral mapping folds the sphere onto a square: the
// upper hemisphere is mapped onto the square and the lower one is folded onto
// it from the other side. Two numbers are enough for the whole sphere, and the
// mapping keeps the directions that are near each other near each other, so a
// normal that is stored and read again stays close to the one that was stored.
//
// The scene pass writes the normals and the occlusion pass reads them, so both
// sides have to use the same functions. They are therefore shared.

/// Packs a direction into the two numbers of a texture.
fn octahedral_encode(direction: vec3<f32>) -> vec2<f32> {
    let p = direction.xy / max(abs(direction.x) + abs(direction.y) + abs(direction.z), 0.00001);
    var folded = p;
    if (direction.z < 0.0) {
        // The lower hemisphere is folded onto the upper one.
        folded = (1.0 - abs(p.yx))
            * vec2<f32>(
                select(-1.0, 1.0, p.x >= 0.0),
                select(-1.0, 1.0, p.y >= 0.0),
            );
    }
    return folded * 0.5 + vec2<f32>(0.5);
}

/// Unpacks a direction from the two numbers of a texture.
fn octahedral_decode(encoded: vec2<f32>) -> vec3<f32> {
    let p = encoded * 2.0 - 1.0;
    var direction = vec3<f32>(p.x, p.y, 1.0 - abs(p.x) - abs(p.y));
    let fold = max(-direction.z, 0.0);
    // The part that hangs below the horizon is folded back onto the upper
    // hemisphere. The fold moves the part away from the axis of the sign.
    direction = vec3<f32>(
        direction.x + select(fold, -fold, direction.x >= 0.0),
        direction.y + select(fold, -fold, direction.y >= 0.0),
        direction.z,
    );
    return normalize(direction);
}
