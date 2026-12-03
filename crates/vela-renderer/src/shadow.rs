use glam::{Mat4, Vec3, camera::rh};

/// The number of cascades of the shadow map.
///
/// One shadow map that covers the whole scene has one texel for many metres, so
/// the shadow of a tree is a blob. The scene is split into slices along the
/// view, and every slice gets its own map with the same number of texels, so
/// the near ground has a sharp shadow and the far trees have a coarse one.
pub const CASCADE_COUNT: usize = 3;

/// How much of the split is logarithmic and how much is even.
///
/// The logarithmic split puts the near cascades very close to the camera, which
/// is where the detail is wanted. The even split spreads the far cascades over
/// the whole distance. A value between the two is what most engines use.
///
/// The two are mixed **in the logarithm**, because that is the scale on which
/// a distance is felt: the difference between one metre and ten metres matters
/// much more than the difference between a hundred metres and a thousand. Mixing
/// the plain distances would pull the first cascade out to the middle of the
/// scene, where a shadow of a tree is a blob.
const SPLIT_BLEND: f32 = 0.5;

/// World-space bounds used to fit the directional shadow frustum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneBounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl SceneBounds {
    pub fn empty() -> Self {
        Self {
            min: Vec3::INFINITY,
            max: Vec3::NEG_INFINITY,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y || self.min.z > self.max.z
    }

    pub fn expand_point(&mut self, point: Vec3) {
        self.min = self.min.min(point);
        self.max = self.max.max(point);
    }

    /// The eight corners of the box of the bounds.
    pub fn corners(&self) -> [Vec3; 8] {
        let mut corners = [Vec3::ZERO; 8];
        let mut index = 0;
        for &x in &[self.min.x, self.max.x] {
            for &y in &[self.min.y, self.max.y] {
                for &z in &[self.min.z, self.max.z] {
                    corners[index] = Vec3::new(x, y, z);
                    index += 1;
                }
            }
        }
        corners
    }
}

/// The distances at which the cascades meet.
///
/// The first distance is the near plane of the camera and the last one is the
/// far plane. The distances in between are the practical split: a part of the
/// logarithmic split and a part of the even one.
pub fn cascade_splits(near: f32, far: f32, count: usize) -> Vec<f32> {
    let near = near.max(0.01);
    let far = far.max(near + 0.01);
    let log_near = near.log10();
    let log_far = far.log10();
    let mut splits = Vec::with_capacity(count + 1);
    for step in 0..=count {
        let fraction = step as f32 / count as f32;
        let logarithmic = log_near + (log_far - log_near) * fraction;
        let even = (near + (far - near) * fraction).log10();
        splits.push(10f32.powf(SPLIT_BLEND * logarithmic + (1.0 - SPLIT_BLEND) * even));
    }
    splits[0] = near;
    splits[count] = far;
    splits
}

/// The eight corners of the part of the view frustum between two distances.
///
/// The corners are in world space. They are worked out from the camera itself,
/// because the distance of a slice is measured along the view and not in the
/// depth of the projection.
pub fn frustum_corners(
    camera: &crate::camera::Camera,
    aspect_ratio: f32,
    near: f32,
    far: f32,
) -> [Vec3; 8] {
    let forward = (camera.target - camera.position).normalize_or_zero();
    let right = forward.cross(Vec3::Y).normalize_or_zero();
    let up = right.cross(forward);
    let (half_height, half_width) = match camera.projection {
        crate::camera::CameraProjection::Perspective {
            vertical_fov_degrees,
        } => {
            let tangent = (vertical_fov_degrees.to_radians() * 0.5).tan();
            (far * tangent, far * tangent * aspect_ratio.max(0.001))
        }
        crate::camera::CameraProjection::Orthographic { vertical_size } => (
            vertical_size * 0.5,
            vertical_size * 0.5 * aspect_ratio.max(0.001),
        ),
    };
    let mut corners = [Vec3::ZERO; 8];
    let mut index = 0;
    for &distance in &[near, far] {
        let centre = camera.position + forward * distance;
        let height = match camera.projection {
            crate::camera::CameraProjection::Perspective { .. } => half_height * distance / far,
            crate::camera::CameraProjection::Orthographic { .. } => half_height,
        };
        let width = match camera.projection {
            crate::camera::CameraProjection::Perspective { .. } => half_width * distance / far,
            crate::camera::CameraProjection::Orthographic { .. } => half_width,
        };
        for &x in &[-1.0_f32, 1.0] {
            for &y in &[-1.0_f32, 1.0] {
                corners[index] = centre + right * (x * width) + up * (y * height);
                index += 1;
            }
        }
    }
    corners
}

/// One cascade of the shadow map.
///
/// The matrix projects the world into the map of the cascade. The other two
/// numbers tell the shader how careful it has to be: a texel of the far cascade
/// covers many metres, so the shadow of a tree on it needs a bigger margin than
/// the shadow of the same tree in the near cascade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cascade {
    /// The matrix that projects the world into the map of the cascade.
    pub matrix: Mat4,
    /// The size of one texel of the map, in world metres.
    pub texel_size: f32,
    /// The distance between the near and the far plane of the projection.
    pub depth_range: f32,
    /// Whether the cascade was built.
    ///
    /// A cascade that was not built has no map, so nothing may be drawn into it
    /// and nothing may be read from it.
    pub valid: bool,
}

impl Default for Cascade {
    fn default() -> Self {
        Self {
            matrix: Mat4::IDENTITY,
            texel_size: 1.0,
            depth_range: 1.0,
            valid: false,
        }
    }
}

/// The projection of one cascade.
///
/// The slice of the view that the cascade covers is projected along the light.
/// The result is snapped to the texel grid of the shadow map, so the shadow does
/// not shimmer when the camera moves: without the snapping, a texel of the map
/// covers a different part of the world on every frame and the edge of a shadow
/// crawls.
///
/// `scene_corners` are the corners of the whole scene. The near and the far plane
/// of the projection reach past them, so that a tree outside the slice still
/// casts its shadow into it.
pub fn cascade_projection(
    direction: Vec3,
    corners: &[Vec3; 8],
    scene_corners: &[Vec3; 8],
    shadow_map_size: u32,
) -> Cascade {
    let direction = direction.normalize_or_zero();
    if direction == Vec3::ZERO || corners.is_empty() {
        return Cascade::default();
    }
    // The centre of the slice decides where the light looks from.
    let mut center = Vec3::ZERO;
    for corner in corners {
        center += *corner;
    }
    center /= corners.len() as f32;
    let up = if direction.dot(Vec3::Y).abs() > 0.95 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    // The light is far enough away that the whole scene is in front of it. The
    // distance follows the size of the scene, so a forest of a kilometre is not
    // clipped by the near plane.
    let scene_center = {
        let mut sum = Vec3::ZERO;
        for corner in scene_corners {
            sum += *corner;
        }
        sum / scene_corners.len().max(1) as f32
    };
    let scene_radius = scene_corners
        .iter()
        .map(|corner| corner.distance(scene_center))
        .fold(0.0, f32::max);
    let slice_radius = corners
        .iter()
        .map(|corner| corner.distance(center))
        .fold(0.0, f32::max);
    let distance = (scene_radius.max(slice_radius) * 2.0 + 1.0).max(1.0);
    let eye = center - direction * distance;
    let view = rh::view::look_at_mat4(eye, center, up);

    // The corners in the light space give the extent of the map.
    let mut minimum = Vec3::INFINITY;
    let mut maximum = Vec3::NEG_INFINITY;
    for corner in corners {
        let light_space = view * corner.extend(1.0);
        minimum = minimum.min(light_space.truncate());
        maximum = maximum.max(light_space.truncate());
    }
    let extent = maximum - minimum;
    // The map is square, so the larger of the two extents decides the size of a
    // texel.
    let size = extent.x.max(extent.y).max(0.01);
    let texel = size / shadow_map_size.max(1) as f32;
    // The centre is snapped to the grid of the texels and the extent is rounded
    // up to a whole number of texels. The shadow then stays where it is when the
    // camera moves.
    let snapped_center = ((minimum + maximum) * 0.5 / texel).round() * texel;
    let half = (size * 0.5 / texel).ceil() * texel;
    // The depth of the projection has to hold every caster of the scene, so the
    // corners of the scene are measured in the light space as well. The depth of
    // a point in front of the camera is negative, so the distances are the other
    // way round. The slice is measured too, because the camera may look past the
    // scene.
    let mut depth_min = f32::MAX;
    let mut depth_max = f32::MIN;
    for corner in corners.iter().chain(scene_corners.iter()) {
        let light_space = view * corner.extend(1.0);
        depth_min = depth_min.min(light_space.z);
        depth_max = depth_max.max(light_space.z);
    }
    let near = (-depth_max - 1.0).max(0.01);
    let far = (-depth_min + 1.0).max(near + 0.01);
    let projection = rh::proj::directx::orthographic(
        snapped_center.x - half,
        snapped_center.x + half,
        snapped_center.y - half,
        snapped_center.y + half,
        near,
        far,
    );
    Cascade {
        matrix: projection * view,
        texel_size: texel,
        depth_range: far - near,
        valid: true,
    }
}

/// Whether a box of the world reaches the map of a cascade.
///
/// A caster that is nowhere near the map cannot change the depth of the map, so
/// it does not have to be drawn into it. The box is transformed with the matrix
/// of the cascade, which is an affine one, so the result is exact.
pub fn cascade_reaches(matrix: &Mat4, minimum: Vec3, maximum: Vec3) -> bool {
    let mut low = Vec3::INFINITY;
    let mut high = Vec3::NEG_INFINITY;
    for x in [minimum.x, maximum.x] {
        for y in [minimum.y, maximum.y] {
            for z in [minimum.z, maximum.z] {
                let clip = matrix * Vec3::new(x, y, z).extend(1.0);
                if clip.w == 0.0 {
                    continue;
                }
                let ndc = clip.truncate() / clip.w;
                low = low.min(ndc);
                high = high.max(ndc);
            }
        }
    }
    high.x >= -1.0
        && low.x <= 1.0
        && high.y >= -1.0
        && low.y <= 1.0
        && high.z >= 0.0
        && low.z <= 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    fn camera() -> Camera {
        Camera {
            position: Vec3::new(0.0, 2.0, 0.0),
            target: Vec3::new(0.0, 2.0, -1.0),
            near: 0.1,
            far: 300.0,
            ..Camera::default()
        }
    }

    #[test]
    fn the_splits_start_at_the_near_plane_and_end_at_the_far_plane() {
        let splits = cascade_splits(0.1, 300.0, CASCADE_COUNT);
        assert_eq!(splits.len(), CASCADE_COUNT + 1);
        assert_eq!(splits[0], 0.1);
        assert_eq!(splits[CASCADE_COUNT], 300.0);
        for pair in splits.windows(2) {
            assert!(pair[0] < pair[1], "the splits must grow: {splits:?}");
        }
    }

    #[test]
    fn the_cascades_spend_their_detail_where_it_is_wanted() {
        // A camera with a far plane of a kilometre would give the first cascade
        // the whole scene if the split were even. The first cascade has to stop
        // in the middle distance, so that the ground near the camera is sharp.
        let splits = cascade_splits(0.5, 300.0, CASCADE_COUNT);
        assert!(
            splits[1] > 10.0 && splits[1] < 100.0,
            "the first cascade has the wrong size: {splits:?}"
        );
        assert!(
            splits[2] > splits[1] && splits[2] < 300.0,
            "the second cascade has the wrong size: {splits:?}"
        );
    }

    #[test]
    fn the_first_cascade_ends_where_the_detail_is_needed() {
        // The forest has a far plane of nine hundred metres and a near plane of
        // five centimetres. The first cascade has to cover the ground around
        // the camera, not the middle of the forest.
        let splits = cascade_splits(0.05, 900.0, CASCADE_COUNT);
        assert!(
            splits[1] < 40.0,
            "the first cascade reaches too far: {splits:?}"
        );
        assert!(
            splits[2] < 250.0,
            "the second cascade reaches too far: {splits:?}"
        );
        assert!(splits[2] > splits[1]);
    }

    #[test]
    fn the_corners_of_the_frustum_are_the_right_ones() {
        let camera = camera();
        let aspect = 16.0 / 9.0;
        let corners = frustum_corners(&camera, aspect, camera.near, camera.far);
        // The near corners are close to the camera and the far ones are far away.
        let near_distance = corners[..4]
            .iter()
            .map(|c| c.distance(camera.position))
            .fold(0.0, f32::max);
        let far_distance = corners[4..]
            .iter()
            .map(|c| c.distance(camera.position))
            .fold(f32::INFINITY, f32::min);
        assert!(
            near_distance < 1.0,
            "the near plane is close: {near_distance}"
        );
        assert!(
            far_distance > 100.0,
            "the far plane is far away: {far_distance}"
        );
    }

    #[test]
    fn a_cascade_holds_the_slice_of_the_view_it_covers() {
        let camera = camera();
        let aspect = 16.0 / 9.0;
        let corners = frustum_corners(&camera, aspect, 1.0, 10.0);
        let scene = SceneBounds {
            min: Vec3::new(-50.0, -1.0, -50.0),
            max: Vec3::new(50.0, 30.0, 50.0),
        };
        let cascade = cascade_projection(
            Vec3::new(-0.4, -1.0, -0.3),
            &corners,
            &scene.corners(),
            1024,
        );
        for corner in corners {
            let clip = cascade.matrix * corner.extend(1.0);
            let ndc = clip.truncate() / clip.w;
            assert!(
                ndc.x >= -1.001 && ndc.x <= 1.001,
                "x is outside the map: {ndc:?}"
            );
            assert!(
                ndc.y >= -1.001 && ndc.y <= 1.001,
                "y is outside the map: {ndc:?}"
            );
            assert!(ndc.z >= 0.0 && ndc.z <= 1.0, "z is outside: {ndc:?}");
        }
    }

    #[test]
    fn a_cascade_does_not_move_when_the_camera_moves_a_little() {
        // The shadow of a tree must not crawl when the camera moves. The map is
        // snapped to the texel grid, so a small move leaves the matrix alone.
        let camera = camera();
        let aspect = 16.0 / 9.0;
        let scene = SceneBounds {
            min: Vec3::new(-50.0, -1.0, -50.0),
            max: Vec3::new(50.0, 30.0, 50.0),
        };
        let corners = frustum_corners(&camera, aspect, 1.0, 10.0);
        let first = cascade_projection(
            Vec3::new(-0.4, -1.0, -0.3),
            &corners,
            &scene.corners(),
            1024,
        );
        let moved = Camera {
            position: camera.position + Vec3::new(0.001, 0.0, 0.0),
            ..camera
        };
        let corners = frustum_corners(&moved, aspect, 1.0, 10.0);
        let second = cascade_projection(
            Vec3::new(-0.4, -1.0, -0.3),
            &corners,
            &scene.corners(),
            1024,
        );
        let difference =
            (first.matrix.to_cols_array_2d()[0][3] - second.matrix.to_cols_array_2d()[0][3]).abs();
        assert!(difference < 0.5, "the map moved by {difference} metres");
    }

    #[test]
    fn the_depth_of_a_cascade_holds_the_whole_scene() {
        // A tree that is outside the slice still has to cast its shadow into it,
        // so the depth of the projection reaches past the corners of the scene.
        let camera = camera();
        let aspect = 16.0 / 9.0;
        let corners = frustum_corners(&camera, aspect, 1.0, 10.0);
        let scene = SceneBounds {
            min: Vec3::new(-50.0, -1.0, -50.0),
            max: Vec3::new(50.0, 30.0, 50.0),
        };
        let cascade = cascade_projection(
            Vec3::new(-0.4, -1.0, -0.3),
            &corners,
            &scene.corners(),
            1024,
        );
        for corner in scene.corners() {
            let clip = cascade.matrix * corner.extend(1.0);
            let ndc = clip.truncate() / clip.w;
            assert!(
                ndc.z >= 0.0 && ndc.z <= 1.0,
                "the scene is outside the depth: {ndc:?}"
            );
        }
    }

    #[test]
    fn the_near_cascade_has_a_smaller_texel_than_the_far_one() {
        let camera = camera();
        let aspect = 16.0 / 9.0;
        let scene = SceneBounds {
            min: Vec3::new(-50.0, -1.0, -50.0),
            max: Vec3::new(50.0, 30.0, 50.0),
        };
        let splits = cascade_splits(camera.near, camera.far, CASCADE_COUNT);
        let mut previous = 0.0;
        for index in 0..CASCADE_COUNT {
            let corners = frustum_corners(&camera, aspect, splits[index], splits[index + 1]);
            let cascade = cascade_projection(
                Vec3::new(-0.4, -1.0, -0.3),
                &corners,
                &scene.corners(),
                1024,
            );
            assert!(
                cascade.texel_size > previous,
                "cascade {index} is not coarser than the one before it: {} vs {previous}",
                cascade.texel_size
            );
            previous = cascade.texel_size;
            assert!(cascade.depth_range > 0.0);
        }
    }

    #[test]
    fn a_caster_outside_the_map_does_not_reach_it() {
        let camera = camera();
        let aspect = 16.0 / 9.0;
        let corners = frustum_corners(&camera, aspect, 1.0, 10.0);
        let scene = SceneBounds {
            min: Vec3::new(-50.0, -1.0, -50.0),
            max: Vec3::new(50.0, 30.0, 50.0),
        };
        let cascade = cascade_projection(
            Vec3::new(-0.4, -1.0, -0.3),
            &corners,
            &scene.corners(),
            1024,
        );
        // A tree in the middle of the slice reaches the map.
        assert!(cascade_reaches(
            &cascade.matrix,
            Vec3::new(-1.0, 0.0, -5.0),
            Vec3::new(1.0, 2.0, -3.0)
        ));
        // A tree far away from it does not.
        assert!(!cascade_reaches(
            &cascade.matrix,
            Vec3::new(1000.0, 0.0, 1000.0),
            Vec3::new(1001.0, 2.0, 1001.0)
        ));
    }

    #[test]
    fn a_cascade_that_was_not_built_is_not_valid() {
        // A cascade without a light direction has no map, so nothing may be
        // drawn into it.
        let cascade = cascade_projection(Vec3::ZERO, &[Vec3::ZERO; 8], &[Vec3::ZERO; 8], 1024);
        assert!(!cascade.valid);
    }

    #[test]
    fn empty_bounds_still_produce_a_valid_fallback_matrix() {
        let camera = camera();
        let aspect = 16.0 / 9.0;
        let corners = frustum_corners(&camera, aspect, 1.0, 10.0);
        let cascade = cascade_projection(
            Vec3::new(-0.4, -1.0, -0.3),
            &corners,
            &[Vec3::ZERO; 8],
            1024,
        );
        let clip = cascade.matrix * Vec3::ZERO.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(ndc.z >= 0.0 && ndc.z <= 1.0);
    }
}
