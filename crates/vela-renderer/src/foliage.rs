//! Shared math for alpha-cutout foliage billboards.
//!
//! Keeping the atlas-cell and billboard calculations here gives the generator and the renderer one
//! source of truth and makes the coordinate conventions testable without a GPU.

/// Cell inset in UV units. The conifer atlas is 1024x1024 with 256x512 cells, so 0.006 is about 1.5
/// pixels horizontally and 3 pixels vertically — safely inside the transparent padding.
pub const ATLAS_INSET: f32 = 0.006;

/// UV bounds of one cell in a column-major atlas, in glTF convention (`v = 0` is the image top).
pub fn atlas_cell_uv(
    index: usize,
    columns: usize,
    rows: usize,
    inset: f32,
) -> (f32, f32, f32, f32) {
    let column = index % columns;
    let row = index / columns;
    let cell_width = 1.0 / columns as f32;
    let cell_height = 1.0 / rows as f32;
    let u0 = column as f32 * cell_width + inset;
    let u1 = (column + 1) as f32 * cell_width - inset;
    let v0 = row as f32 * cell_height + inset;
    let v1 = (row + 1) as f32 * cell_height - inset;
    (u0, v0, u1, v1)
}

/// UVs assigned to a vertical card's corners: bottom-left, bottom-right, top-right, top-left.
///
/// glTF UVs have a top-left origin, so the bottom corners use the cell's larger `v`.
pub fn card_uvs(uv_bounds: (f32, f32, f32, f32)) -> [[f32; 2]; 4] {
    let (u0, v0, u1, v1) = uv_bounds;
    [[u0, v1], [u1, v1], [u1, v0], [u0, v0]]
}

/// Four corners of a vertical billboard in CUBES' Y-up world space.
pub fn billboard_corners(height: f32, width: f32) -> [[f32; 3]; 4] {
    let half = width * 0.5;
    [
        [-half, 0.0, 0.0],
        [half, 0.0, 0.0],
        [half, height, 0.0],
        [-half, height, 0.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_cells_cover_the_4_by_2_grid_with_insets() {
        let first = atlas_cell_uv(0, 4, 2, ATLAS_INSET);
        assert!(first.0 > 0.0 && first.0 < 0.01);
        assert!(first.1 > 0.0 && first.1 < 0.01);
        assert!(first.2 < 0.25 && first.2 > 0.24);
        assert!(first.3 < 0.5 && first.3 > 0.49);

        let last = atlas_cell_uv(7, 4, 2, ATLAS_INSET);
        assert!(last.0 > 0.75 && last.0 < 0.76);
        assert!(last.1 > 0.5 && last.1 < 0.51);
        assert!(last.2 < 1.0 && last.2 > 0.99);
        assert!(last.3 < 1.0 && last.3 > 0.99);

        for index in 0..8 {
            let (u0, v0, u1, v1) = atlas_cell_uv(index, 4, 2, ATLAS_INSET);
            assert!(u1 > u0, "cell {index} has no horizontal extent");
            assert!(v1 > v0, "cell {index} has no vertical extent");
            assert_eq!(index % 4, ((u0 / 0.25) as usize).min(3));
        }
    }

    #[test]
    fn card_uvs_put_bottoms_at_the_cell_bottom_and_tops_at_the_cell_top() {
        let uvs = card_uvs(atlas_cell_uv(0, 4, 2, ATLAS_INSET));
        assert!(uvs[0][1] > uvs[2][1], "bottom corner must use larger v");
        assert!(uvs[1][1] > uvs[3][1], "bottom corner must use larger v");
        assert!(uvs[0][0] < uvs[1][0]);
        assert!(uvs[3][0] < uvs[2][0]);
    }

    #[test]
    fn billboards_are_vertical_and_ground_seated() {
        let corners = billboard_corners(15.0, 8.0);
        assert_eq!(corners[0], [-4.0, 0.0, 0.0]);
        assert_eq!(corners[2], [4.0, 15.0, 0.0]);
        for corner in corners {
            assert_eq!(corner[2], 0.0, "billboard must lie in a vertical plane");
        }
        assert_eq!(corners[0][1], 0.0);
        assert_eq!(corners[1][1], 0.0);
        assert_eq!(corners[2][1], 15.0);
        assert_eq!(corners[3][1], 15.0);
    }
}
