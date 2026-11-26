use glam::{Mat4, Vec3, camera::rh};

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

    pub fn center(&self) -> Vec3 {
        if self.is_empty() {
            Vec3::ZERO
        } else {
            (self.min + self.max) * 0.5
        }
    }

    pub fn radius(&self) -> f32 {
        if self.is_empty() {
            return 1.0;
        }
        let center = self.center();
        (self.max - center)
            .length()
            .max((center - self.min).length())
            .max(1.0)
    }
}

/// Builds a DirectX-style orthographic light matrix around the complete scene bounds.
/// `direction` is the direction in which light travels, from the light towards the scene.
pub fn directional_light_matrix(direction: Vec3, bounds: SceneBounds) -> Mat4 {
    let direction = direction.normalize_or_zero();
    let center = bounds.center();
    let radius = bounds.radius();
    let up = if direction.dot(Vec3::Y).abs() > 0.95 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let distance = radius * 2.0 + 1.0;
    let eye = center - direction * distance;
    let view = rh::view::look_at_mat4(eye, center, up);
    let projection = rh::proj::directx::orthographic(
        -radius,
        radius,
        -radius,
        radius,
        0.01,
        distance + radius + 1.0,
    );
    projection * view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_matrix_contains_the_complete_scene_bounds() {
        let bounds = SceneBounds {
            min: Vec3::new(-2.0, -1.0, -3.0),
            max: Vec3::new(4.0, 3.0, 2.0),
        };
        let matrix = directional_light_matrix(Vec3::new(-0.4, -1.0, -0.3), bounds);

        for x in [bounds.min.x, bounds.max.x] {
            for y in [bounds.min.y, bounds.max.y] {
                for z in [bounds.min.z, bounds.max.z] {
                    let clip = matrix * Vec3::new(x, y, z).extend(1.0);
                    let ndc = clip.truncate() / clip.w;
                    assert!(ndc.x >= -1.001 && ndc.x <= 1.001, "x={ndc:?}");
                    assert!(ndc.y >= -1.001 && ndc.y <= 1.001, "y={ndc:?}");
                    assert!(ndc.z >= 0.0 && ndc.z <= 1.0, "z={ndc:?}");
                }
            }
        }
    }

    #[test]
    fn empty_bounds_still_produce_a_valid_fallback_matrix() {
        let matrix = directional_light_matrix(Vec3::NEG_Y, SceneBounds::empty());
        let clip = matrix * Vec3::ZERO.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(ndc.z >= 0.0 && ndc.z <= 1.0);
    }
}
