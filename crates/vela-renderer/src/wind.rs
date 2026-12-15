//! The wind that moves the vegetation.
//!
//! The classification lives here so the editor and the runtime agree on it.
//! The material's `sway` flag is the primary signal: a flagged material
//! sways with the full tree strength whatever its mesh is, so primitive
//! scatter canopies (which have no asset path at all) move and glow with
//! transmitted sunlight like imported foliage. Unflagged materials keep the
//! legacy asset-filename heuristic, so existing imported vegetation — the
//! forest's grass and trees — moves exactly as it did before the flag
//! existed, and unflagged primitives stay still.

use vela_scene::PrimitiveKind;

/// The sway of the top of a tree or bush, in world metres.
const TREE_WIND: f32 = 0.35;
/// The sway of the top of a grass mesh, in world metres. The grass is a
/// metre high and the trees are twenty, so its top moves less.
const GRASS_WIND: f32 = 0.09;

/// The sway of a vegetation mesh, in world metres, from its asset path.
///
/// This is the legacy filename heuristic, kept as the fallback for
/// materials that do not set `sway`. The forest's grass and trees move with
/// the wind; the rocks and the terrain do not. The value is the movement of
/// the top of the mesh: the shader bends the mesh with the square of the
/// height above its base, so the trunk of a tree stays planted.
pub fn vegetation_wind(asset: &str) -> f32 {
    let name = asset
        .rsplit('/')
        .next()
        .unwrap_or(asset)
        .to_ascii_lowercase();
    if name.contains("grass") {
        GRASS_WIND
    } else if name.contains("tree") || name.contains("bush") || name.contains("fern") {
        TREE_WIND
    } else {
        0.0
    }
}

/// The sway of a mesh in world metres, from its material's `sway` flag and
/// its asset path.
///
/// `sway = true` always gets the full tree strength, whatever the asset is
/// called — including no asset at all (a primitive canopy sphere). That is
/// also what makes the fragment shader treat the surface as a leaf: leaf
/// translucency is gated on the wind reaching the shader being above zero.
/// `sway = false` keeps today's behaviour exactly: the filename heuristic
/// for imported vegetation, and zero for primitives.
pub fn vegetation_wind_for(sway: bool, asset: Option<&str>) -> f32 {
    if sway {
        TREE_WIND
    } else {
        asset.map(vegetation_wind).unwrap_or(0.0)
    }
}

/// The world height of a mesh, used to normalise the wind bend.
///
/// An uploaded asset reports its own local height. A primitive has no
/// uploaded asset to ask, so its local height comes from the unit shapes
/// in `mesh.rs` (cube, sphere and cylinder all span -1..=1; the plane is
/// flat; the canonical terrain sheet peaks at its 0.42 m mountain height).
/// An asset that is present but not uploaded yet reports zero, as before,
/// until the hosts rebuild with the real bounds in hand — falling back to
/// a primitive height there would bake a wrong bend into the runtime's
/// instance cache.
pub fn wind_height_for(
    asset: Option<&str>,
    asset_height: Option<f32>,
    primitive: PrimitiveKind,
    scale_y: f32,
) -> f32 {
    let local_height = match asset_height {
        Some(height) => height,
        None if asset.is_none() => primitive_local_height(primitive),
        None => return 0.0,
    };
    local_height * scale_y
}

/// The local-space height of a primitive shape, mirroring `mesh.rs`.
fn primitive_local_height(kind: PrimitiveKind) -> f32 {
    match kind {
        PrimitiveKind::Cube | PrimitiveKind::Sphere | PrimitiveKind::Cylinder => 2.0,
        PrimitiveKind::Plane => 0.0,
        PrimitiveKind::Terrain => 0.42,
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

    #[test]
    fn the_sway_flag_overrides_the_filename_in_either_direction() {
        // Flagged: full tree wind whatever the asset is called, and with no
        // asset at all (the primitive scatter canopy).
        assert_eq!(vegetation_wind_for(true, None), TREE_WIND);
        assert_eq!(
            vegetation_wind_for(true, Some("assets/models/rock1.glb")),
            TREE_WIND
        );
        assert_eq!(
            vegetation_wind_for(true, Some("assets/models/terrain.glb")),
            TREE_WIND
        );
        // Even a grass asset gets the full strength when flagged: the flag
        // means "this surface is vegetation", not "this surface is a tree".
        assert_eq!(
            vegetation_wind_for(true, Some("assets/models/grass.glb")),
            TREE_WIND
        );
        assert_eq!(
            vegetation_wind_for(true, Some("assets/models/tree_tall_4.glb")),
            TREE_WIND
        );
    }

    #[test]
    fn unflagged_materials_keep_the_filename_heuristic_exactly() {
        assert_eq!(
            vegetation_wind_for(false, Some("assets/models/grass.glb")),
            GRASS_WIND
        );
        assert_eq!(
            vegetation_wind_for(false, Some("assets/models/tree_tall_4.glb")),
            TREE_WIND
        );
        assert_eq!(
            vegetation_wind_for(false, Some("assets/models/bush.glb")),
            TREE_WIND
        );
        assert_eq!(
            vegetation_wind_for(false, Some("assets/models/rock1.glb")),
            0.0
        );
        // Primitive scatter with the flag off stays still, as today.
        assert_eq!(vegetation_wind_for(false, None), 0.0);
    }

    #[test]
    fn wind_height_uses_the_asset_height_when_one_is_uploaded() {
        assert_eq!(
            wind_height_for(
                Some("assets/models/tree.glb"),
                Some(20.0),
                PrimitiveKind::Cube,
                2.0
            ),
            40.0
        );
    }

    #[test]
    fn wind_height_falls_back_to_the_primitive_shape_without_an_asset() {
        // The scatter canopy sphere: local height 2, scaled by the
        // instance's world Y scale, so its top can bend at full strength.
        assert_eq!(wind_height_for(None, None, PrimitiveKind::Sphere, 3.0), 6.0);
        assert_eq!(wind_height_for(None, None, PrimitiveKind::Cube, 0.5), 1.0);
        assert_eq!(
            wind_height_for(None, None, PrimitiveKind::Cylinder, 1.5),
            3.0
        );
        assert_eq!(wind_height_for(None, None, PrimitiveKind::Plane, 4.0), 0.0);
        assert_eq!(
            wind_height_for(None, None, PrimitiveKind::Terrain, 20.0),
            8.4
        );
    }

    #[test]
    fn wind_height_stays_zero_for_an_asset_that_is_not_uploaded_yet() {
        // Not the primitive shape's height: the hosts rebuild once the real
        // bounds are known, and a guessed height would be cached instead.
        assert_eq!(
            wind_height_for(
                Some("assets/models/tree.glb"),
                None,
                PrimitiveKind::Cube,
                2.0
            ),
            0.0
        );
    }
}
