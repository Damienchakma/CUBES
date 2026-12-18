//! Mesh level of detail by vertex clustering.
//!
//! A mesh is decimated by snapping every vertex to a grid of clusters and
//! merging the vertices of one cluster into one: the position, normal and
//! UV are averaged (the skin influences come from the cluster's first
//! vertex) and the triangles that collapse are dropped. The result keeps the
//! silhouette at the scale of the grid and costs a fraction of the
//! triangles, which is what a distant object needs.
//!
//! The grid is sized relative to the mesh: [`lod_mesh`] halves the detail
//! every level, so a level is meaningful whatever the asset's units are.
//! Meshes with blend shapes keep their base mesh - their per-target deltas
//! are not remapped by the clustering.

use crate::mesh::{MeshData, Vertex};

/// The vertices of a mesh clustered into `clusters` cells across its
/// longest extent. A non-positive or non-finite size returns the mesh
/// unchanged.
pub fn decimate(mesh: &MeshData, clusters: u32) -> MeshData {
    if clusters == 0 || mesh.vertices.is_empty() {
        return mesh.clone();
    }
    let mut minimum = [f32::INFINITY; 3];
    let mut maximum = [f32::NEG_INFINITY; 3];
    for vertex in &mesh.vertices {
        for axis in 0..3 {
            minimum[axis] = minimum[axis].min(vertex.position[axis]);
            maximum[axis] = maximum[axis].max(vertex.position[axis]);
        }
    }
    let extent = (0..3)
        .map(|axis| maximum[axis] - minimum[axis])
        .fold(0.0, f32::max);
    if !extent.is_finite() || extent <= 0.0 {
        return mesh.clone();
    }
    let cell = extent / clusters as f32;
    let key_of = |position: [f32; 3]| -> (i64, i64, i64) {
        (
            ((position[0] - minimum[0]) / cell).floor() as i64,
            ((position[1] - minimum[1]) / cell).floor() as i64,
            ((position[2] - minimum[2]) / cell).floor() as i64,
        )
    };

    let mut clusters_of: std::collections::HashMap<(i64, i64, i64), u32> =
        std::collections::HashMap::new();
    let mut remap: Vec<u32> = Vec::with_capacity(mesh.vertices.len());
    let mut sums: Vec<(Vertex, f32)> = Vec::new();
    for vertex in &mesh.vertices {
        let key = key_of(vertex.position);
        if let Some(index) = clusters_of.get(&key).copied() {
            let entry = &mut sums[index as usize];
            entry.1 += 1.0;
            let weight = 1.0 / entry.1;
            for axis in 0..3 {
                entry.0.position[axis] += (vertex.position[axis] - entry.0.position[axis]) * weight;
                entry.0.normal[axis] += (vertex.normal[axis] - entry.0.normal[axis]) * weight;
            }
            entry.0.uv[0] += (vertex.uv[0] - entry.0.uv[0]) * weight;
            entry.0.uv[1] += (vertex.uv[1] - entry.0.uv[1]) * weight;
            remap.push(index);
            continue;
        }
        let index = sums.len() as u32;
        clusters_of.insert(key, index);
        // The first vertex of a cluster seeds it (its skin influences are
        // the cluster's).
        sums.push((*vertex, 1.0));
        remap.push(index);
    }
    let vertices: Vec<Vertex> = sums.into_iter().map(|(vertex, _)| vertex).collect();
    let mut indices = Vec::with_capacity(mesh.indices.len());
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let mapped = triangle.map(|index| remap.get(index as usize).copied().unwrap_or(index));
        // A triangle whose corners fell into one or two clusters has no area.
        if mapped[0] == mapped[1] || mapped[1] == mapped[2] || mapped[0] == mapped[2] {
            continue;
        }
        indices.extend_from_slice(&mapped);
    }
    MeshData {
        vertices,
        indices,
        ..MeshData::default()
    }
}

/// One LOD of a mesh: level 0 is the original, every level halves the
/// cluster resolution (so a level-1 mesh has roughly a quarter of the
/// vertices of level 0). A mesh with blend shapes is returned unchanged.
pub fn lod_mesh(mesh: &MeshData, level: u32) -> MeshData {
    if level == 0 || !mesh.morph_targets.is_empty() {
        return mesh.clone();
    }
    let clusters = (64_u32 >> level.min(5)).max(4);
    decimate(mesh, clusters)
}

/// The number of triangles in a mesh.
pub fn triangle_count(mesh: &MeshData) -> usize {
    mesh.indices.len() / 3
}

/// The asset key of one LOD variant: the base key plus `@lodN` (never a
/// path that is loaded from disk; it is only a renderer cache key).
pub fn lod_asset_key(asset: &str, level: u32) -> String {
    format!("{asset}@lod{level}")
}

/// The LOD level a mesh should draw at: its apparent size (bounding radius
/// over distance) picks the level, so two objects of the same size at the
/// same distance always agree whatever the units.
pub fn lod_level_for_distance(distance: f32, radius: f32) -> u32 {
    if !(distance.is_finite() && radius.is_finite()) {
        return 0;
    }
    let apparent = radius.max(0.0) / distance.max(1e-3);
    if apparent < 0.01 {
        2
    } else if apparent < 0.03 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Mesh, MorphTarget};
    use vela_scene::PrimitiveKind;

    #[test]
    fn clustering_reduces_the_triangles_and_keeps_the_bounds() {
        let sphere = Mesh::primitive(PrimitiveKind::Sphere).data;
        let original = triangle_count(&sphere);
        let coarse = decimate(&sphere, 4);
        assert!(
            triangle_count(&coarse) < original / 2,
            "{} vs {original}",
            triangle_count(&coarse)
        );
        assert!(!coarse.indices.is_empty());
        // Every index is in range and no triangle is degenerate.
        for triangle in coarse.indices.as_chunks::<3>().0 {
            assert!(
                triangle
                    .iter()
                    .all(|index| (*index as usize) < coarse.vertices.len())
            );
            assert!(
                triangle[0] != triangle[1]
                    && triangle[1] != triangle[2]
                    && triangle[0] != triangle[2]
            );
        }
        // The clustered mesh stays inside the original bounds (plus the
        // half cell the averaging can add).
        let bounds = |mesh: &MeshData| {
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for vertex in &mesh.vertices {
                for axis in 0..3 {
                    min[axis] = min[axis].min(vertex.position[axis]);
                    max[axis] = max[axis].max(vertex.position[axis]);
                }
            }
            (min, max)
        };
        let (min, max) = bounds(&sphere);
        let (coarse_min, coarse_max) = bounds(&coarse);
        let extent = (0..3).map(|axis| max[axis] - min[axis]).fold(0.0, f32::max);
        let tolerance = extent / 4.0 + 1e-3;
        for axis in 0..3 {
            assert!(coarse_min[axis] >= min[axis] - tolerance);
            assert!(coarse_max[axis] <= max[axis] + tolerance);
        }
    }

    #[test]
    fn finer_grids_keep_more_detail() {
        let sphere = Mesh::primitive(PrimitiveKind::Sphere).data;
        let fine = decimate(&sphere, 32);
        let coarse = decimate(&sphere, 8);
        assert!(triangle_count(&fine) > triangle_count(&coarse));
        assert!(triangle_count(&fine) <= triangle_count(&sphere));
        // Garbage in, unchanged out.
        assert_eq!(decimate(&sphere, 0).vertices.len(), sphere.vertices.len());
        let empty = MeshData::default();
        assert!(decimate(&empty, 8).vertices.is_empty());
    }

    #[test]
    fn the_lod_level_falls_with_the_apparent_size() {
        // A 1 m object: full detail up close, coarser as it shrinks.
        assert_eq!(lod_level_for_distance(5.0, 1.0), 0);
        assert_eq!(lod_level_for_distance(50.0, 1.0), 1);
        assert_eq!(lod_level_for_distance(200.0, 1.0), 2);
        // A big object keeps its detail far away.
        assert_eq!(lod_level_for_distance(200.0, 50.0), 0);
        // Garbage is the full-detail level.
        assert_eq!(lod_level_for_distance(f32::NAN, 1.0), 0);
        assert_eq!(lod_level_for_distance(10.0, f32::INFINITY), 0);
        assert_eq!(
            lod_asset_key("assets/tree.glb#0", 2),
            "assets/tree.glb#0@lod2"
        );
    }

    #[test]
    fn morphing_meshes_keep_their_base_mesh() {
        let mut mesh = Mesh::primitive(PrimitiveKind::Cube).data;
        mesh.morph_targets.push(MorphTarget::default());
        let lod = lod_mesh(&mesh, 2);
        assert_eq!(lod.vertices.len(), mesh.vertices.len());
        assert_eq!(triangle_count(&lod), triangle_count(&mesh));
        // Level 0 is always the original.
        let flat = Mesh::primitive(PrimitiveKind::Cube).data;
        assert_eq!(lod_mesh(&flat, 0).vertices.len(), flat.vertices.len());
    }
}
