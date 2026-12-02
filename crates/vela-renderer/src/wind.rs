//! The wind that moves the vegetation.
//!
//! The wind is a property of the asset, not of the scene: the forest's grass and trees
//! move, the rocks and the terrain do not. The classification lives here so the editor
//! and the runtime agree on it.

/// The sway of a vegetation mesh, in world metres.
///
/// The forest's grass and trees move with the wind; the rocks and the terrain do not.
/// The value is the movement of the top of the mesh: the shader bends the mesh with the
/// square of the height above its base, so the trunk of a tree stays planted.
pub fn vegetation_wind(asset: &str) -> f32 {
    let name = asset
        .rsplit('/')
        .next()
        .unwrap_or(asset)
        .to_ascii_lowercase();
    if name.contains("grass") {
        0.09
    } else if name.contains("tree") || name.contains("bush") || name.contains("fern") {
        0.35
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vegetation_moves_and_the_rest_stays_still() {
        assert!(vegetation_wind("assets/models/grass.glb") > 0.0);
        assert!(vegetation_wind("assets/models/tree_tall_4.glb") > 0.0);
        assert!(vegetation_wind("assets/models/tree_medium_5.glb") > 0.0);
        assert_eq!(vegetation_wind("assets/models/rock1.glb"), 0.0);
        assert_eq!(vegetation_wind("assets/models/terrain.glb"), 0.0);
        assert_eq!(vegetation_wind("assets/models/pond_water.glb"), 0.0);
    }

    #[test]
    fn the_name_is_matched_case_insensitively() {
        assert!(vegetation_wind("assets/models/Grass.glb") > 0.0);
        assert!(vegetation_wind("assets/models/TREE_tall_0.glb") > 0.0);
        assert_eq!(vegetation_wind("assets/models/Rock3.glb"), 0.0);
    }

    #[test]
    fn the_trees_sway_more_than_the_grass() {
        // The grass is a metre high and the trees are twenty, so the sway of the top of
        // the mesh is larger for the trees.
        assert!(
            vegetation_wind("assets/models/tree_tall_4.glb")
                > vegetation_wind("assets/models/grass.glb")
        );
    }
}
