// The helpers of the environment maps.
//
// A cube map has six faces. The direction of a texel is built from the face and the
// position inside the face, following the convention of the graphics APIs: the face is
// chosen by the largest component of the direction, and the other two components are the
// coordinates of the texel. The same convention is used when the cube map is sampled
// with a direction, so the maps can be written and read with the same table.

const PI: f32 = 3.14159265359;

/// The direction of the texel at `(sc, tc)` of the given face of a cube map.
///
/// `sc` and `tc` are in the range -1 to 1.
///
/// The result is a unit vector. The table below gives a vector whose length is only
/// one at the centre of a face: the corners of a face are the length square root of
/// three. Every use of a direction in the shaders expects a unit vector — the tangent
/// basis of the sampling needs a unit normal, and the sky needs the real angle of the
/// texel — so the direction is normalised here, once, instead of at every call.
fn cube_direction(face: u32, sc: f32, tc: f32) -> vec3<f32> {
    if (face == 0u) {
        return normalize(vec3<f32>(1.0, -tc, -sc));
    }
    if (face == 1u) {
        return normalize(vec3<f32>(-1.0, -tc, sc));
    }
    if (face == 2u) {
        return normalize(vec3<f32>(sc, 1.0, tc));
    }
    if (face == 3u) {
        return normalize(vec3<f32>(sc, -1.0, -tc));
    }
    if (face == 4u) {
        return normalize(vec3<f32>(sc, -tc, 1.0));
    }
    return normalize(vec3<f32>(-sc, -tc, -1.0));
}

/// The radical inverse in base two: the bits of the index in reverse order.
fn radical_inverse(bits: u32) -> f32 {
    var value = bits;
    value = (value << 16u) | (value >> 16u);
    value = ((value & 0x55555555u) << 1u) | ((value & 0xAAAAAAAAu) >> 1u);
    value = ((value & 0x33333333u) << 2u) | ((value & 0xCCCCCCCCu) >> 2u);
    value = ((value & 0x0F0F0F0Fu) << 4u) | ((value & 0xF0F0F0F0u) >> 4u);
    value = ((value & 0x00FF00FFu) << 8u) | ((value & 0xFF00FF00u) >> 8u);
    return f32(value) * 2.3283064365386963e-10;
}

/// The Hammersley sequence: the sample points of a Monte Carlo integration.
fn hammersley(index: u32, count: u32) -> vec2<f32> {
    return vec2<f32>(f32(index) / f32(max(count, 1u)), radical_inverse(index));
}

/// A basis of the tangent plane of the normal.
fn tangent_basis(normal: vec3<f32>) -> mat3x3<f32> {
    let up = select(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 1.0, 0.0), abs(normal.y) < 0.999);
    let tangent = normalize(cross(up, normal));
    let bitangent = cross(normal, tangent);
    return mat3x3<f32>(tangent, bitangent, normal);
}

/// A direction of the hemisphere around the normal, drawn from the cosine distribution.
///
/// The cosine distribution is the right one for the diffuse light: it cancels the cosine
/// of the integration, so the average of the environment over these directions is already
/// the irradiance divided by pi.
fn cosine_direction(normal: vec3<f32>, xi: vec2<f32>) -> vec3<f32> {
    let radius = sqrt(xi.x);
    let phi = 2.0 * PI * xi.y;
    let local = vec3<f32>(radius * cos(phi), radius * sin(phi), sqrt(max(1.0 - xi.x, 0.0)));
    return normalize(tangent_basis(normal) * local);
}

/// A half vector of the GGX distribution around the normal.
///
/// The GGX distribution is the distribution of the microfacets of a rough surface, so
/// drawing the half vectors from it and weighting them by the cosine gives the
/// reflection of the environment.
fn importance_sample_ggx(normal: vec3<f32>, roughness: f32, xi: vec2<f32>) -> vec3<f32> {
    let alpha = roughness * roughness;
    let phi = 2.0 * PI * xi.x;
    let cos_theta = sqrt((1.0 - xi.y) / (1.0 + (alpha * alpha - 1.0) * xi.y));
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
    let local = vec3<f32>(sin_theta * cos(phi), sin_theta * sin(phi), cos_theta);
    return normalize(tangent_basis(normal) * local);
}

/// The geometry term of the image based lighting.
///
/// The split sum integrates the light of the environment over the half vector. The
/// geometry of the microfacets only depends on the direction of the view, so the
/// usual Schlick approximation of the Smith term is used: the term of the light is
/// folded into the integration itself.
fn geometry_schlick_ggx(normal_dot_view: f32, roughness: f32) -> f32 {
    let k = roughness * roughness / 2.0;
    return normal_dot_view / (normal_dot_view * (1.0 - k) + k);
}
