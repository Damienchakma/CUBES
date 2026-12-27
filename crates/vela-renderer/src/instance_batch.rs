//! Pre-posed instance batches for scenes with huge scatter densities.
//!
//! A Blender forest can hold over a million instances of a few dozen
//! prototypes. Turning each into an entity costs more memory than the
//! geometry itself, so the scene stores one entity per prototype plus a
//! binary sidecar file with the instance transforms. The renderer expands
//! the batch at draw time: instances whose bounding sphere falls outside
//! the view frustum (or inside a shadow cascade that cannot see them) are
//! dropped, and the rest are written into the usual per-frame instance
//! buffer.
//!
//! ## Sidecar layout (little-endian)
//!
//! | offset | size        | contents                              |
//! |--------|-------------|---------------------------------------|
//! | 0      | 8           | magic, `VEINST01`                     |
//! | 8      | 4           | format version (`1`)                  |
//! | 12     | 4           | flags (reserved, `0`)                 |
//! | 16     | 8           | instance count (u64)                  |
//! | 24     | 16          | local bounding sphere: centre (3×f32) and radius (f32) |
//! | 40     | 48 × count  | per instance: rotation/scale columns `x_axis` (3×f32), `y_axis` (3×f32), `z_axis` (3×f32), translation (3×f32) |
//!
//! The matrices are in the scene's coordinate system (the glTF/Y-up space
//! the renderer uses), in any order. The in-memory grid below is rebuilt
//! from them at load time, so the file stays a flat matrix list.

use std::io;
use std::path::Path;

use glam::{Mat4, Vec2, Vec3, Vec4};

pub const SIDECAR_MAGIC: &[u8; 8] = b"VEINST01";
pub const SIDECAR_VERSION: u32 = 1;

/// Cell size of the XZ grid used to prune the per-frame scan.
const GRID_CELL: f32 = 32.0;

/// A loaded instance sidecar.
#[derive(Debug)]
pub struct InstanceBatch {
    /// Column-major 3×4 transforms, local to the entity transform.
    matrices: Vec<Mat4>,
    /// Radius of one instance in prototype space.
    local_radius: f32,
    /// Centre of the prototype's local bounding sphere.
    local_center: Vec3,
    /// Per-instance sphere radius: `local_radius` scaled by the largest
    /// column length of the instance matrix.
    radii: Vec<f32>,
    /// Largest value in `radii` (0 for an empty batch).
    max_radius: f32,
    /// Bounds of every instance sphere in entity space.
    bounds_min: Vec3,
    bounds_max: Vec3,
    /// XZ grid over the batch AABB for fast frustum queries.
    grid_origin: [f32; 2],
    grid_cols: u32,
    grid_rows: u32,
    /// `starts[i]..starts[i + 1]` indexes `grid_entries` for cell `i`.
    starts: Vec<u32>,
    grid_entries: Vec<u32>,
}

impl InstanceBatch {
    /// Builds a batch from sidecar-decoded parts. Used by [`load`](Self::load)
    /// and by tests.
    pub fn from_matrices(matrices: Vec<Mat4>, local_center: Vec3, local_radius: f32) -> Self {
        let radii: Vec<f32> = matrices
            .iter()
            .map(|matrix| {
                let scale = matrix
                    .x_axis
                    .length()
                    .max(matrix.y_axis.length())
                    .max(matrix.z_axis.length());
                local_radius * scale
            })
            .collect();
        let mut bounds_min = Vec3::splat(f32::INFINITY);
        let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);
        for (matrix, radius) in matrices.iter().zip(&radii) {
            let center = matrix.transform_point3(local_center);
            bounds_min = bounds_min.min(center - Vec3::splat(*radius));
            bounds_max = bounds_max.max(center + Vec3::splat(*radius));
        }
        let max_radius = radii.iter().copied().fold(0.0_f32, f32::max);
        if matrices.is_empty() {
            bounds_min = Vec3::ZERO;
            bounds_max = Vec3::ZERO;
        }

        let cell_of =
            |x: f32, z: f32, origin_x: f32, origin_z: f32, cols: u32, rows: u32| -> usize {
                let cx = (((x - origin_x) / GRID_CELL).floor() as i64).clamp(0, cols as i64 - 1)
                    as usize;
                let cz = (((z - origin_z) / GRID_CELL).floor() as i64).clamp(0, rows as i64 - 1)
                    as usize;
                cz * cols as usize + cx
            };
        let extent_x = bounds_max.x - bounds_min.x;
        let extent_z = bounds_max.z - bounds_min.z;
        let grid_cols = ((extent_x / GRID_CELL).floor() as u32 + 1).clamp(1, 4096);
        let grid_rows = ((extent_z / GRID_CELL).floor() as u32 + 1).clamp(1, 4096);
        let cell_count = grid_cols as usize * grid_rows as usize;
        let mut starts = vec![0u32; cell_count + 1];
        for matrix in &matrices {
            let cell = cell_of(
                matrix.w_axis.x,
                matrix.w_axis.z,
                bounds_min.x,
                bounds_min.z,
                grid_cols,
                grid_rows,
            );
            starts[cell + 1] += 1;
        }
        for i in 1..starts.len() {
            starts[i] += starts[i - 1];
        }
        let mut grid_entries = vec![0u32; matrices.len()];
        let mut cursor = starts.clone();
        for (index, matrix) in matrices.iter().enumerate() {
            let cell = cell_of(
                matrix.w_axis.x,
                matrix.w_axis.z,
                bounds_min.x,
                bounds_min.z,
                grid_cols,
                grid_rows,
            );
            let slot = cursor[cell];
            grid_entries[slot as usize] = index as u32;
            cursor[cell] += 1;
        }

        Self {
            matrices,
            local_radius,
            local_center,
            radii,
            max_radius,
            bounds_min,
            bounds_max,
            grid_origin: [bounds_min.x, bounds_min.z],
            grid_cols,
            grid_rows,
            starts,
            grid_entries,
        }
    }

    /// Loads a `.veinst` sidecar written by the Blender exporter.
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = std::fs::read(path)?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
        if bytes.len() < 40 {
            return Err(invalid("sidecar is too small"));
        }
        if &bytes[..8] != SIDECAR_MAGIC {
            return Err(invalid("not a VEINST sidecar"));
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if version != SIDECAR_VERSION {
            return Err(invalid("unsupported sidecar version"));
        }
        let flags = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        if flags != 0 {
            return Err(invalid("unsupported sidecar flags"));
        }
        let count = u64::from_le_bytes(bytes[16..24].try_into().unwrap()) as usize;
        let read_f32 = |offset: usize| -> f32 {
            f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
        };
        let local_center = Vec3::new(read_f32(24), read_f32(28), read_f32(32));
        let local_radius = read_f32(36);
        let header = 40usize;
        let matrix_bytes = count
            .checked_mul(48)
            .and_then(|size| header.checked_add(size))
            .ok_or_else(|| invalid("sidecar matrix block overflows"))?;
        if bytes.len() != matrix_bytes {
            return Err(invalid("sidecar size does not match its header"));
        }
        let mut matrices = Vec::with_capacity(count);
        let mut at = header;
        for _ in 0..count {
            let mut data = [0.0f32; 12];
            for slot in &mut data {
                *slot = f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
                at += 4;
            }
            let x = Vec3::new(data[0], data[1], data[2]);
            let y = Vec3::new(data[3], data[4], data[5]);
            let z = Vec3::new(data[6], data[7], data[8]);
            let w = Vec3::new(data[9], data[10], data[11]);
            matrices.push(Mat4::from_cols(
                x.extend(0.0),
                y.extend(0.0),
                z.extend(0.0),
                w.extend(1.0),
            ));
        }
        if !local_center.is_finite()
            || !local_radius.is_finite()
            || local_radius < 0.0
            || matrices.iter().any(|matrix| !matrix.is_finite())
        {
            return Err(invalid("sidecar carries non-finite data"));
        }
        Ok(Self::from_matrices(matrices, local_center, local_radius))
    }

    pub fn len(&self) -> usize {
        self.matrices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.matrices.is_empty()
    }

    /// The bounds of every instance sphere, in entity space.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        (self.bounds_min, self.bounds_max)
    }

    /// Largest per-instance sphere radius in the batch.
    pub fn max_radius(&self) -> f32 {
        self.max_radius
    }

    /// The centre of an instance's local bounding sphere.
    pub fn local_center(&self) -> Vec3 {
        self.local_center
    }

    /// The radius of an instance in prototype space.
    pub fn local_radius(&self) -> f32 {
        self.local_radius
    }

    /// Visits every instance whose sphere might be visible.
    ///
    /// `planes` are the six inward-facing view-frustum planes (see
    /// [`frustum_planes`]); `xz_aabb` is the XZ projection of the frustum
    /// expanded by the batch's largest sphere radius — cells outside it
    /// cannot hold a visible instance. The callback receives the instance
    /// index, its entity-space matrix, the sphere centre and the radius.
    pub fn for_each_visible(
        &self,
        planes: &[Vec4; 6],
        xz_aabb: (Vec2, Vec2),
        camera: Vec3,
        max_distance: f32,
        mut visit: impl FnMut(u32, Mat4, Vec3, f32),
    ) {
        let reach = if max_distance.is_finite() && max_distance > 0.0 {
            let limit = max_distance;
            Some(move |center: Vec3, radius: f32| {
                center.distance_squared(camera) <= (limit + radius).powi(2)
            })
        } else {
            None
        };
        // Instances near the edge of a cell still need to be visited when
        // the frustum only clips the neighbour cell's corner.
        let pad = self.max_radius;
        let padded_min_x = xz_aabb.0.x - pad;
        let padded_max_x = xz_aabb.1.x + pad;
        let padded_min_z = xz_aabb.0.y - pad;
        let padded_max_z = xz_aabb.1.y + pad;
        // A query box disjoint from the grid can hold nothing visible.
        let grid_max_x = self.grid_origin[0] + self.grid_cols as f32 * GRID_CELL;
        let grid_max_z = self.grid_origin[1] + self.grid_rows as f32 * GRID_CELL;
        if padded_max_x < self.grid_origin[0]
            || padded_min_x > grid_max_x
            || padded_max_z < self.grid_origin[1]
            || padded_min_z > grid_max_z
        {
            return;
        }
        let cell_of = |value: f32, origin: f32, cells: u32| -> i64 {
            (((value - origin) / GRID_CELL).floor() as i64).clamp(0, cells as i64 - 1)
        };
        let first_x = cell_of(padded_min_x, self.grid_origin[0], self.grid_cols);
        let last_x = cell_of(padded_max_x, self.grid_origin[0], self.grid_cols);
        let first_z = cell_of(padded_min_z, self.grid_origin[1], self.grid_rows);
        let last_z = cell_of(padded_max_z, self.grid_origin[1], self.grid_rows);

        for cell_z in first_z..=last_z {
            for cell_x in first_x..=last_x {
                let cell = cell_z as usize * self.grid_cols as usize + cell_x as usize;
                let start = self.starts[cell] as usize;
                let end = self.starts[cell + 1] as usize;
                for &entry in &self.grid_entries[start..end] {
                    let index = entry as usize;
                    let matrix = self.matrices[index];
                    let center = matrix.transform_point3(self.local_center);
                    let radius = self.radii[index];
                    if let Some(within) = &reach
                        && !within(center, radius)
                    {
                        continue;
                    }
                    let mut inside = true;
                    for plane in planes {
                        if plane.truncate().dot(center) + plane.w < -radius {
                            inside = false;
                            break;
                        }
                    }
                    if inside {
                        visit(entry, matrix, center, radius);
                    }
                }
            }
        }
    }

    /// Visits every instance within `max_distance` of `camera` (`0` or
    /// non-finite = unlimited). Used by the shadow passes, which do not share
    /// the camera frustum.
    pub fn for_each(
        &self,
        camera: Vec3,
        max_distance: f32,
        mut visit: impl FnMut(u32, Mat4, Vec3, f32),
    ) {
        let limit = if max_distance.is_finite() && max_distance > 0.0 {
            Some(max_distance)
        } else {
            None
        };
        for (index, matrix) in self.matrices.iter().enumerate() {
            let center = matrix.transform_point3(self.local_center);
            let radius = self.radii[index];
            if let Some(limit) = limit
                && center.distance_squared(camera) > (limit + radius).powi(2)
            {
                continue;
            }
            visit(index as u32, *matrix, center, radius);
        }
    }
}

/// The six inward-facing planes of a view-projection matrix. The projection
/// uses the wgpu/D3D convention (clip-space z in `[0, w]`); each plane is
/// normalised so that `dot(normal, point) + constant >= 0` means "inside".
pub fn frustum_planes(view_projection: Mat4) -> [Vec4; 6] {
    let columns = view_projection.to_cols_array_2d();
    let row = |row: usize| {
        Vec4::new(
            columns[0][row],
            columns[1][row],
            columns[2][row],
            columns[3][row],
        )
    };
    let rows = [row(0), row(1), row(2), row(3)];
    let raw = [
        rows[3] + rows[0], // left
        rows[3] - rows[0], // right
        rows[3] + rows[1], // bottom
        rows[3] - rows[1], // top
        rows[2],           // near (z >= 0)
        rows[3] - rows[2], // far
    ];
    let mut planes = [Vec4::ZERO; 6];
    for (plane, raw_plane) in planes.iter_mut().zip(raw) {
        let length = raw_plane.truncate().length();
        *plane = if length > 0.0 {
            raw_plane / length
        } else {
            raw_plane
        };
    }
    planes
}

/// Conservative test for a sphere against an orthographic shadow cascade.
///
/// The cascade matrices are orthographic; a sphere maps to an ellipsoid in
/// clip space, so scaling the centre's clip coordinates by the projection
/// terms gives a box the ellipsoid sits inside. Anything whose box is
/// outside the clip cube cannot reach the shadow map.
pub fn sphere_reaches_ortho_cascade(cascade: &Mat4, centre: Vec3, radius: f32) -> bool {
    let clip = *cascade * centre.extend(1.0);
    if clip.w == 0.0 {
        return true;
    }
    let clip = clip.truncate() / clip.w;
    let scale_x = cascade.x_axis.truncate().length();
    let scale_y = cascade.y_axis.truncate().length();
    let scale_z = cascade.z_axis.truncate().length();
    clip.x.abs() <= 1.0 + radius * scale_x
        && clip.y.abs() <= 1.0 + radius * scale_y
        && clip.z >= -radius * scale_z
        && clip.z <= 1.0 + radius * scale_z
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(count: usize) -> InstanceBatch {
        let matrices = (0..count)
            .map(|index| {
                let x = (index % 16) as f32 * 4.0 - 30.0;
                let z = (index / 16) as f32 * 4.0 - 30.0;
                Mat4::from_translation(Vec3::new(x, 0.0, z))
            })
            .collect();
        InstanceBatch::from_matrices(matrices, Vec3::new(0.0, 1.0, 0.0), 1.5)
    }

    fn write_sidecar(batch: &InstanceBatch, local_center: Vec3, local_radius: f32) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SIDECAR_MAGIC);
        bytes.extend_from_slice(&SIDECAR_VERSION.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&(batch.matrices.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&local_center.x.to_le_bytes());
        bytes.extend_from_slice(&local_center.y.to_le_bytes());
        bytes.extend_from_slice(&local_center.z.to_le_bytes());
        bytes.extend_from_slice(&local_radius.to_le_bytes());
        for matrix in &batch.matrices {
            let cols = matrix.to_cols_array();
            // x, y, z axis (xyz each) then translation (xyz) = 12 floats.
            for value in [
                cols[0], cols[1], cols[2], cols[4], cols[5], cols[6], cols[8], cols[9], cols[10],
                cols[12], cols[13], cols[14],
            ] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        bytes
    }

    #[test]
    fn round_trips_through_bytes() {
        let original = batch(37);
        let bytes = write_sidecar(&original, Vec3::new(0.0, 1.0, 0.0), 1.5);
        let loaded = InstanceBatch::from_bytes(&bytes).expect("sidecar parses");
        assert_eq!(loaded.len(), 37);
        for (a, b) in original.matrices.iter().zip(loaded.matrices.iter()) {
            assert_eq!(a.to_cols_array(), b.to_cols_array());
        }
    }

    #[test]
    fn rejects_garbage() {
        assert!(InstanceBatch::from_bytes(b"nope").is_err());
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SIDECAR_MAGIC);
        bytes.extend_from_slice(&99u32.to_le_bytes());
        bytes.extend_from_slice(&[0; 8]);
        assert!(InstanceBatch::from_bytes(&bytes).is_err());
    }

    #[test]
    fn frustum_query_visits_only_visible_cells() {
        use glam::camera::rh;
        let batch = batch(256);
        let view = rh::view::look_at_mat4(Vec3::new(0.0, 0.0, 100.0), Vec3::ZERO, Vec3::Y);
        let proj = rh::proj::directx::perspective(60.0_f32.to_radians(), 1.0, 0.1, 500.0);
        let planes = frustum_planes(proj * view);
        let xz = (Vec2::new(-1000.0, -1000.0), Vec2::new(1000.0, 1000.0));
        let mut seen = 0usize;
        batch.for_each_visible(
            &planes,
            xz,
            Vec3::new(0.0, 0.0, 100.0),
            0.0,
            |_, _, _, _| seen += 1,
        );
        assert!(seen > 0);
        assert!(seen <= batch.len());
        // A box behind the camera yields nothing.
        let behind = (Vec2::new(-5.0, 200.0), Vec2::new(5.0, 300.0));
        let mut behind_seen = 0usize;
        batch.for_each_visible(
            &planes,
            behind,
            Vec3::new(0.0, 0.0, 100.0),
            0.0,
            |_, _, _, _| behind_seen += 1,
        );
        assert_eq!(behind_seen, 0);
        // A short instance distance culls far instances even when in view.
        let mut near_seen = 0usize;
        batch.for_each_visible(
            &planes,
            xz,
            Vec3::new(0.0, 0.0, 100.0),
            90.0,
            |_, _, _, _| near_seen += 1,
        );
        assert!(near_seen > 0, "instances within reach stay visible");
        assert!(
            near_seen < seen,
            "a bounded instance distance must cull far instances ({near_seen} vs {seen})"
        );
        let mut near_walk = 0usize;
        batch.for_each(Vec3::new(0.0, 0.0, 100.0), 90.0, |_, _, _, _| {
            near_walk += 1
        });
        assert!(
            near_walk >= near_seen && near_walk < batch.len(),
            "the shadow walk is distance-bounded but not frustum-culled ({near_walk} vs {near_seen})"
        );
    }

    #[test]
    fn bounds_cover_every_instance() {
        let batch = batch(64);
        let (min, max) = batch.bounds();
        for matrix in &batch.matrices {
            let center = matrix.transform_point3(batch.local_center);
            assert!(min.x <= center.x + batch.local_radius + 1e-4);
            assert!(max.x >= center.x - batch.local_radius - 1e-4);
        }
    }
}
