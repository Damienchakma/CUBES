//! The culling of the scene.
//!
//! The editor and the runtime both walk a list of instances and decide which of them
//! are worth drawing. The rules live here so that both of them cull the same way and
//! so that the rules can be tested without a GPU.

use glam::Vec3;

/// How far to the side of the view direction an instance may be and still be drawn.
///
/// The value is the cosine of the half angle of the cone: 0.16 is about 81 degrees,
/// so the cone is wide and only the instances behind the camera are dropped.
pub const VIEW_CONE_COSINE: f32 = 0.16;

/// The distance under which an instance is drawn even when it is behind the camera.
///
/// Close to the camera an instance is worth drawing whatever its direction is: it
/// fills a large part of the screen.
pub const NEAR_DISTANCE: f32 = 14.0;

/// How far the cards of the grass may be drawn, in metres: the historical
/// default cap.
///
/// The grass is not deleted at this distance as a single ring. Inside it the
/// population is thinned by [`vegetation_density`] and [`keep_vegetation`], so
/// distant grass remains visible as a sparse field rather than ending at a
/// hard circular boundary. Both hosts now read the cap from the project's
/// `RenderSettings::foliage_distance` (which defaults to this value, clamped
/// in `vela-core`) and pass it to their culling calls; this constant remains
/// as the documented default they share. It has nothing to do with how far
/// opaque objects are drawn (`view_distance`).
pub const GRASS_DISTANCE: f32 = 420.0;

/// The distance inside which every grass card is kept.
///
/// Beyond it, cards are kept with a probability that falls continuously with
/// distance. A 24 m full-density radius keeps nearby detail intact while the
/// stable per-entity threshold makes each card fade from the population at a
/// different distance.
pub const VEGETATION_FULL_DISTANCE: f32 = 24.0;

/// The fraction of grass that remains visible at the far end of the thinning
/// range. The floor prevents the far field becoming mathematically empty
/// while still keeping the submitted instance count bounded.
pub const VEGETATION_MIN_DENSITY: f32 = 0.05;

/// The fraction of vegetation kept at `distance` metres from the camera.
///
/// The curve is deliberate rather than a set of coarse bands: full density to
/// 24 m, then `(24 / distance)^0.85`, with a 5% floor. For the forest's
/// roughly 0.104 cards/m² this keeps about 30% at 100 m and 9% at 420 m,
/// enough to read as vegetation from a distance without submitting all
/// 103,701 cards.
pub fn vegetation_density(distance: f32) -> f32 {
    if !distance.is_finite() || distance <= VEGETATION_FULL_DISTANCE {
        return 1.0;
    }
    (VEGETATION_FULL_DISTANCE / distance)
        .powf(0.85)
        .clamp(VEGETATION_MIN_DENSITY, 1.0)
}

/// A stable pseudo-random value in `[0, 1)` derived from an entity id.
///
/// SplitMix64's finalizer is used only as a deterministic hash. Entity ids in
/// the forest are sequential, so hashing is essential: sequential ids must not
/// produce sequential thresholds or the thinning would remove spatial bands.
fn vegetation_threshold(entity_id: u64) -> f32 {
    let mut value = entity_id.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    ((value >> 11) as f32) * (1.0 / (1_u64 << 53) as f32)
}

/// Whether one vegetation card belongs to the population at this distance.
///
/// The comparison is threshold-stable: if a card is kept at 300 m it is also
/// kept at every nearer distance, and as the camera moves individual cards
/// leave the population gradually instead of a whole ring disappearing at one
/// radius.
pub fn keep_vegetation(entity_id: u64, distance: f32) -> bool {
    distance <= VEGETATION_FULL_DISTANCE
        || vegetation_threshold(entity_id) < vegetation_density(distance)
}

/// Whether an instance is outside the cone around the view direction.
///
/// The direction has to be a unit vector. The editor's orbit camera sits at a
/// distance from its target, so the raw difference of the camera's position and its
/// target is as long as the orbit distance, and a cone test with that vector keeps
/// almost everything.
pub fn is_outside_view_cone(to_instance: Vec3, forward: Vec3, radius: f32) -> bool {
    let distance = to_instance.length();
    to_instance.dot(forward) < distance * VIEW_CONE_COSINE - radius
}

/// Whether an instance has to be drawn.
///
/// The instance is dropped when it is too far away or when it is behind the camera
/// and far enough away that the cone test may throw it away.
pub fn is_visible(to_instance: Vec3, forward: Vec3, radius: f32, max_distance: f32) -> bool {
    let distance = to_instance.length();
    if distance > max_distance + radius {
        return false;
    }
    if distance > NEAR_DISTANCE + radius && is_outside_view_cone(to_instance, forward, radius) {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_in_front_is_drawn() {
        let forward = Vec3::NEG_Z;
        assert!(is_visible(Vec3::new(0.0, 0.0, -50.0), forward, 1.0, 420.0));
    }

    #[test]
    fn an_instance_behind_is_dropped() {
        let forward = Vec3::NEG_Z;
        assert!(!is_visible(Vec3::new(0.0, 0.0, 50.0), forward, 1.0, 420.0));
    }

    #[test]
    fn an_instance_close_by_is_always_drawn() {
        // It fills a large part of the screen, so it is worth the draw call even when
        // it is behind the camera.
        let forward = Vec3::NEG_Z;
        assert!(is_visible(Vec3::new(0.0, 0.0, 5.0), forward, 1.0, 420.0));
    }

    #[test]
    fn an_instance_too_far_away_is_dropped() {
        let forward = Vec3::NEG_Z;
        assert!(!is_visible(
            Vec3::new(0.0, 0.0, -500.0),
            forward,
            1.0,
            420.0
        ));
    }

    #[test]
    fn the_cone_does_not_depend_on_the_length_of_the_direction() {
        // The editor's orbit camera is at a distance from its target, so the raw
        // difference of the position and the target is a long vector. The culling has
        // to give the same answer for every length of that vector.
        let to_instance = Vec3::new(0.0, 0.0, 50.0);
        let direction = Vec3::NEG_Z;
        let reference = is_visible(to_instance, direction, 1.0, 420.0);
        for length in [0.5, 2.0, 10.0, 100.0] {
            assert_eq!(
                is_visible(to_instance, direction * length, 1.0, 420.0),
                reference,
                "the culling changed with a direction of the length {length}"
            );
        }
    }

    #[test]
    fn a_long_direction_does_not_keep_the_instances_behind_the_camera() {
        // The failure this guards against: an unnormalised direction made the dot
        // product so large that nothing behind the camera was ever culled.
        let to_instance = Vec3::new(0.0, 0.0, 80.0);
        let forward = Vec3::NEG_Z * 100.0;
        assert!(!is_visible(
            to_instance,
            forward.normalize_or_zero(),
            1.0,
            420.0
        ));
    }

    #[test]
    fn vegetation_density_is_full_nearby_and_thins_continuously() {
        assert_eq!(vegetation_density(0.0), 1.0);
        assert_eq!(
            vegetation_density(VEGETATION_FULL_DISTANCE),
            1.0,
            "the full-density boundary itself must keep every card"
        );
        let mut previous = 1.0;
        for distance in [25.0, 40.0, 75.0, 100.0, 200.0, 420.0, 800.0] {
            let density = vegetation_density(distance);
            assert!(
                density < previous,
                "density did not fall at {distance} m: {density} after {previous}"
            );
            assert!(density >= VEGETATION_MIN_DENSITY);
            previous = density;
        }
        assert!(
            (vegetation_density(100.0) - 0.30).abs() < 0.02,
            "100 m density was {}",
            vegetation_density(100.0)
        );
        assert!(
            vegetation_density(420.0) > 0.07,
            "the far forest must still contain grass, got {}",
            vegetation_density(420.0)
        );
    }

    #[test]
    fn vegetation_keeps_are_stable_and_match_the_density_curve() {
        // A card kept far away must also be kept nearby; otherwise moving the
        // camera would make the population blink instead of thinning.
        for id in 0..2_000_u64 {
            if keep_vegetation(id, 300.0) {
                assert!(keep_vegetation(id, 100.0), "id {id} vanished when closer");
                assert!(
                    keep_vegetation(id, 25.0),
                    "id {id} vanished near the camera"
                );
            }
        }
        for distance in [50.0, 100.0, 200.0, 420.0] {
            let kept = (0..20_000_u64)
                .filter(|&id| keep_vegetation(id, distance))
                .count() as f32
                / 20_000.0;
            let expected = vegetation_density(distance);
            assert!(
                (kept - expected).abs() < 0.02,
                "at {distance} m kept {kept:.3}, expected about {expected:.3}"
            );
        }
    }

    #[test]
    fn sequential_entity_ids_do_not_form_spatial_bands() {
        // Forest ids are sequential. If their hash thresholds were sequential,
        // thinning could remove whole streets of cards; the kept ids at one
        // distance must be spread through the whole id range.
        let kept: Vec<u64> = (0..500_u64)
            .filter(|&id| keep_vegetation(id, 120.0))
            .collect();
        assert!(!kept.is_empty());
        assert!(
            kept.iter().any(|&id| id < 100) && kept.iter().any(|&id| id > 400),
            "kept ids were concentrated at one end of the range: {kept:?}"
        );
    }
}
