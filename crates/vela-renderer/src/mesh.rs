use crate::backend::RendererError;
use std::path::Path;
use vela_scene::PrimitiveKind;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// Joint indices into the instance's skinning palette. All zero for a
    /// static mesh, whose zero weights skip the skinning.
    pub joints: [u16; 4],
    /// Joint weights, normalised to 0..=255 by the shader (`Unorm8x4`).
    pub weights: [u8; 4],
}

impl Vertex {
    /// A static vertex: no skinning influences.
    pub fn new(position: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> Self {
        Self {
            position,
            normal,
            uv,
            joints: [0; 4],
            weights: [0; 4],
        }
    }
}

/// One blend shape: per-vertex position and normal deltas relative to the
/// base mesh, applied with a weight.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MorphTarget {
    /// Position delta per vertex (empty when the target only moves normals).
    pub positions: Vec<[f32; 3]>,
    /// Normal delta per vertex.
    pub normals: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Blend shapes of the mesh, in the asset's order.
    pub morph_targets: Vec<MorphTarget>,
    /// The asset's default weight per target.
    pub morph_weights: Vec<f32>,
}

impl MeshData {
    /// One terrain chunk (already in world metres) as uploadable geometry.
    pub fn from_terrain_chunk(chunk: &vela_scene::TerrainChunkMesh) -> Self {
        let vertices = chunk
            .positions
            .iter()
            .zip(&chunk.normals)
            .zip(&chunk.uvs)
            .map(|((position, normal), uv)| Vertex::new(*position, *normal, *uv))
            .collect();
        Self {
            vertices,
            indices: chunk.indices.clone(),
            ..Self::default()
        }
    }

    /// A copy of the mesh with its blend shapes applied at `weights` (a
    /// missing weight counts as zero). Normals are renormalised afterwards.
    pub fn morphed(&self, weights: &[f32]) -> Self {
        let mut morphed = self.clone();
        morphed.apply_morph(weights);
        morphed
    }

    /// Applies the blend shapes in place. Weights beyond the targets are
    /// ignored; non-finite weights count as zero.
    pub fn apply_morph(&mut self, weights: &[f32]) {
        for (target, weight) in self.morph_targets.iter().zip(weights) {
            let weight = if weight.is_finite() { *weight } else { 0.0 };
            if weight == 0.0 {
                continue;
            }
            for (index, vertex) in self.vertices.iter_mut().enumerate() {
                if let Some(delta) = target.positions.get(index) {
                    for axis in 0..3 {
                        vertex.position[axis] += delta[axis] * weight;
                    }
                }
                if let Some(delta) = target.normals.get(index) {
                    for axis in 0..3 {
                        vertex.normal[axis] += delta[axis] * weight;
                    }
                }
            }
        }
        for vertex in &mut self.vertices {
            let normal = glam::Vec3::from_array(vertex.normal);
            if normal.length_squared() > 1e-12 {
                vertex.normal = normal.normalize().to_array();
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Mesh {
    pub data: MeshData,
}

impl Mesh {
    pub fn primitive(kind: PrimitiveKind) -> Self {
        let data = match kind {
            PrimitiveKind::Cube => cube(),
            PrimitiveKind::Sphere => sphere(16, 10),
            PrimitiveKind::Plane => plane(),
            PrimitiveKind::Cylinder => cylinder(16),
            PrimitiveKind::Terrain => {
                terrain_mesh(&vela_scene::MeshComponent::default().terrain_params())
            }
        };
        Self { data }
    }
}

/// The most morph targets the GPU path blends (the shader unrolls four).
/// Further targets are imported and applied by the CPU paths only.
pub const MORPH_GPU_TARGETS: usize = 4;

/// The GPU layout of a mesh's blend shapes: per vertex, for each of the four
/// supported targets, the position delta and then the normal delta as one
/// vec4 each (unused targets and axes are zero).
pub fn morph_delta_data(data: &MeshData) -> Vec<[f32; 4]> {
    let mut packed = vec![[0.0; 4]; data.vertices.len() * MORPH_GPU_TARGETS * 2];
    for (target_index, target) in data
        .morph_targets
        .iter()
        .take(MORPH_GPU_TARGETS)
        .enumerate()
    {
        for vertex in 0..data.vertices.len() {
            let base = vertex * MORPH_GPU_TARGETS * 2 + target_index * 2;
            if let Some(delta) = target.positions.get(vertex) {
                packed[base] = [delta[0], delta[1], delta[2], 0.0];
            }
            if let Some(delta) = target.normals.get(vertex) {
                packed[base + 1] = [delta[0], delta[1], delta[2], 0.0];
            }
        }
    }
    packed
}

fn push_vertex(data: &mut MeshData, position: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> u32 {
    let index = data.vertices.len() as u32;
    data.vertices.push(Vertex::new(position, normal, uv));
    index
}

fn quad(data: &mut MeshData, corners: [[f32; 3]; 4], normal: [f32; 3]) {
    let base = data.vertices.len() as u32;
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for (corner, uv) in corners.into_iter().zip(uvs) {
        push_vertex(data, corner, normal, uv);
    }
    data.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn cube() -> MeshData {
    let mut data = MeshData::default();
    quad(
        &mut data,
        [
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ],
        [0.0, 0.0, 1.0],
    );
    quad(
        &mut data,
        [
            [1.0, -1.0, -1.0],
            [-1.0, -1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [1.0, 1.0, -1.0],
        ],
        [0.0, 0.0, -1.0],
    );
    quad(
        &mut data,
        [
            [1.0, -1.0, 1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [1.0, 1.0, 1.0],
        ],
        [1.0, 0.0, 0.0],
    );
    quad(
        &mut data,
        [
            [-1.0, -1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [-1.0, 1.0, 1.0],
            [-1.0, 1.0, -1.0],
        ],
        [-1.0, 0.0, 0.0],
    );
    quad(
        &mut data,
        [
            [-1.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
        ],
        [0.0, 1.0, 0.0],
    );
    quad(
        &mut data,
        [
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, -1.0, 1.0],
            [-1.0, -1.0, 1.0],
        ],
        [0.0, -1.0, 0.0],
    );
    data
}

fn plane() -> MeshData {
    let mut data = MeshData::default();
    quad(
        &mut data,
        [
            [-1.0, 0.0, -1.0],
            [-1.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 0.0, -1.0],
        ],
        [0.0, 1.0, 0.0],
    );
    data
}

/// A generated terrain sheet for the given parameters, `size_m` across in
/// local space — 2 m for the canonical primitive, the same footprint the
/// plane primitive occupies, so an entity's scale means the same thing for
/// both. Heights and shape come from `vela_scene::generate_heightfield`,
/// the one deterministic generator the editor's World Lab also reports.
pub fn terrain_mesh(params_in: &vela_scene::TerrainParams) -> MeshData {
    terrain_mesh_with_deltas(params_in, &[])
}

/// As [`terrain_mesh`], with sculpted height deltas added to the generated
/// surface (ignored when the grid size does not match the resolution).
/// How many metres one repeat of a terrain material's textures covers.
///
/// Terrain UVs are in units of this, so a ground texture's detail stays the
/// same size on a 40 m island and a 400 m landscape.
pub const GROUND_TEXTURE_TILE_M: f32 = 2.0;
pub fn terrain_mesh_with_deltas(params_in: &vela_scene::TerrainParams, deltas: &[f32]) -> MeshData {
    let params = params_in.validated();
    let heights = vela_scene::effective_heightfield(&params, deltas);
    let resolution = params.resolution as usize;
    let side = resolution + 1;
    // The texture coordinates tile in metres rather than stretching the
    // material's maps across the whole sheet: one 0..1 repeat over 200 m
    // left every ground texture as a single invisible smear. Two metres per
    // tile keeps a texel's world size constant whatever the terrain's size.
    let tiles = (params.size_m / GROUND_TEXTURE_TILE_M).max(1.0);
    let at =
        |column: usize, row: usize| heights[row.min(resolution) * side + column.min(resolution)];
    let mut data = MeshData::default();
    data.vertices.reserve(side * side);
    for row in 0..side {
        let v = row as f32 / resolution as f32;
        let z = (v - 0.5) * params.size_m;
        for column in 0..side {
            let u = column as f32 / resolution as f32;
            let x = (u - 0.5) * params.size_m;
            let height = at(column, row);
            // Central differences over the sheet (cell = size/resolution).
            let cell = params.size_m / resolution as f32;
            let slope_x = (at(column + 1, row) - at(column.saturating_sub(1), row))
                / (cell
                    * if column == 0 || column == resolution {
                        1.0
                    } else {
                        2.0
                    });
            let slope_z = (at(column, row + 1) - at(column, row.saturating_sub(1)))
                / (cell
                    * if row == 0 || row == resolution {
                        1.0
                    } else {
                        2.0
                    });
            let normal = {
                let n = [-slope_x, 1.0, -slope_z];
                let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
                [n[0] / length, n[1] / length, n[2] / length]
            };
            push_vertex(&mut data, [x, height, z], normal, [u * tiles, v * tiles]);
        }
    }
    for row in 0..resolution {
        for column in 0..resolution {
            let a = (row * side + column) as u32;
            let b = a + side as u32;
            let c = b + 1;
            let d = a + 1;
            // Same winding as the plane primitive (counter-clockwise from above).
            data.indices.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
    data
}

/// A flat ribbon following a spline: `samples` cross-sections `width` metres
/// across, normals up. UVs run across (u 0..1) and along the curve in
/// metres over the width, so a square texture tiles square.
///
/// The tessellation lives in `vela_scene::Spline::ribbon` (the snapshot
/// flattens the same ribbon for the offline renderer); this adapts it to the
/// renderer's vertex layout.
pub fn spline_ribbon(spline: &vela_scene::Spline, width: f32, samples: usize) -> MeshData {
    let ribbon = spline.ribbon(width, samples);
    let mut data = MeshData::default();
    for index in 0..ribbon.positions.len() {
        push_vertex(
            &mut data,
            ribbon.positions[index],
            ribbon.normals[index],
            ribbon.uvs[index],
        );
    }
    data.indices = ribbon.indices;
    data
}

/// A stable asset key for one spline ribbon: the curve's content, its width
/// and the sample count. Two identical splines share one uploaded mesh.
pub fn spline_ribbon_key(spline: &vela_scene::Spline, width: f32, samples: usize) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    spline.points.len().hash(&mut hasher);
    for point in &spline.points {
        point.x.to_bits().hash(&mut hasher);
        point.y.to_bits().hash(&mut hasher);
        point.z.to_bits().hash(&mut hasher);
    }
    spline.closed.hash(&mut hasher);
    (spline.interpolation as u8).hash(&mut hasher);
    width.to_bits().hash(&mut hasher);
    samples.hash(&mut hasher);
    format!("spline-ribbon/{:016x}", hasher.finish())
}

/// Writes a mesh as Wavefront OBJ (`v`/`vt`/`vn` pools and one `f` per
/// triangle, 1-based like the format).
pub fn write_obj(path: &Path, mesh: &MeshData) -> Result<(), RendererError> {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(mesh.vertices.len() * 48 + mesh.indices.len() * 12);
    text.push_str("# CUBES OBJ export\n");
    for vertex in &mesh.vertices {
        let _ = writeln!(
            text,
            "v {} {} {}",
            vertex.position[0], vertex.position[1], vertex.position[2]
        );
    }
    for vertex in &mesh.vertices {
        let _ = writeln!(text, "vt {} {}", vertex.uv[0], vertex.uv[1]);
    }
    for vertex in &mesh.vertices {
        let _ = writeln!(
            text,
            "vn {} {} {}",
            vertex.normal[0], vertex.normal[1], vertex.normal[2]
        );
    }
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|index| index + 1);
        let _ = writeln!(text, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
    }
    std::fs::write(path, text).map_err(|error| {
        RendererError::Model(format!("{} could not be written: {error}", path.display()))
    })
}

/// Writes a mesh as a glTF 2.0 file, with its buffer as a `.bin` sidecar.
///
/// One primitive with POSITION, NORMAL, TEXCOORD_0 and indices, and one
/// neutral material; [`crate::gltf::load_gltf_mesh`] reads it back.
pub fn write_gltf(path: &Path, mesh: &MeshData) -> Result<(), RendererError> {
    if mesh.vertices.is_empty() {
        return Err(RendererError::Model(format!(
            "{}: an empty mesh cannot be written as glTF",
            path.display()
        )));
    }
    let mut positions = Vec::with_capacity(mesh.vertices.len() * 12);
    let mut normals = Vec::with_capacity(mesh.vertices.len() * 12);
    let mut uvs = Vec::with_capacity(mesh.vertices.len() * 8);
    let mut minimum = [f32::INFINITY; 3];
    let mut maximum = [f32::NEG_INFINITY; 3];
    for vertex in &mesh.vertices {
        for (axis, value) in vertex.position.iter().enumerate() {
            minimum[axis] = minimum[axis].min(*value);
            maximum[axis] = maximum[axis].max(*value);
        }
        for value in vertex.position {
            positions.extend_from_slice(&value.to_le_bytes());
        }
        for value in vertex.normal {
            normals.extend_from_slice(&value.to_le_bytes());
        }
        for value in vertex.uv {
            uvs.extend_from_slice(&value.to_le_bytes());
        }
    }
    let mut indices = Vec::with_capacity(mesh.indices.len() * 4);
    for index in &mesh.indices {
        indices.extend_from_slice(&index.to_le_bytes());
    }
    // Every view starts on a 4-byte boundary (the strides are 12, 12, 8, 4).
    let normal_offset = positions.len();
    let uv_offset = normal_offset + normals.len();
    let index_offset = uv_offset + uvs.len();
    let mut buffer = Vec::with_capacity(index_offset + indices.len());
    buffer.extend_from_slice(&positions);
    buffer.extend_from_slice(&normals);
    buffer.extend_from_slice(&uvs);
    buffer.extend_from_slice(&indices);

    let buffer_name = path
        .file_name()
        .map(|name| {
            Path::new(name)
                .with_extension("bin")
                .to_string_lossy()
                .to_string()
        })
        .unwrap_or_else(|| "mesh.bin".to_owned());
    std::fs::write(path.with_file_name(&buffer_name), &buffer).map_err(|error| {
        RendererError::Model(format!(
            "{} could not be written: {error}",
            path.with_file_name(&buffer_name).display()
        ))
    })?;

    let vertex_count = mesh.vertices.len();
    let document = serde_json::json!({
        "asset": { "version": "2.0", "generator": "CUBES" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
            "indices": 3,
            "material": 0
        }] }],
        "materials": [{ "pbrMetallicRoughness": {
            "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
            "metallicFactor": 0.0,
            "roughnessFactor": 0.9
        } }],
        "buffers": [{ "uri": buffer_name, "byteLength": buffer.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": positions.len(), "target": 34962 },
            { "buffer": 0, "byteOffset": normal_offset, "byteLength": normals.len(), "target": 34962 },
            { "buffer": 0, "byteOffset": uv_offset, "byteLength": uvs.len(), "target": 34962 },
            { "buffer": 0, "byteOffset": index_offset, "byteLength": indices.len(), "target": 34963 }
        ],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": vertex_count, "type": "VEC3",
              "min": minimum, "max": maximum },
            { "bufferView": 1, "componentType": 5126, "count": vertex_count, "type": "VEC3" },
            { "bufferView": 2, "componentType": 5126, "count": vertex_count, "type": "VEC2" },
            { "bufferView": 3, "componentType": 5125, "count": mesh.indices.len(), "type": "SCALAR" }
        ]
    });
    let text = serde_json::to_string_pretty(&document)
        .map_err(|error| RendererError::Model(format!("glTF export: {error}")))?;
    std::fs::write(path, text).map_err(|error| {
        RendererError::Model(format!("{} could not be written: {error}", path.display()))
    })
}

fn sphere(segments: usize, rings: usize) -> MeshData {
    let mut data = MeshData::default();
    for ring in 0..=rings {
        let v = ring as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        for segment in 0..=segments {
            let u = segment as f32 / segments as f32;
            let theta = u * std::f32::consts::TAU;
            let normal = [phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()];
            push_vertex(&mut data, normal, normal, [u, v]);
        }
    }
    let stride = segments + 1;
    for ring in 0..rings {
        for segment in 0..segments {
            let current = (ring * stride + segment) as u32;
            let next = current + stride as u32;
            data.indices.extend_from_slice(&[
                current,
                next,
                current + 1,
                current + 1,
                next,
                next + 1,
            ]);
        }
    }
    data
}

fn cylinder(segments: usize) -> MeshData {
    let mut data = MeshData::default();
    for segment in 0..=segments {
        let angle = segment as f32 / segments as f32 * std::f32::consts::TAU;
        let (x, z) = (angle.cos(), angle.sin());
        let u = segment as f32 / segments as f32;
        push_vertex(&mut data, [x, -1.0, z], [x, 0.0, z], [u, 1.0]);
        push_vertex(&mut data, [x, 1.0, z], [x, 0.0, z], [u, 0.0]);
    }
    for segment in 0..segments {
        let base = (segment * 2) as u32;
        data.indices
            .extend_from_slice(&[base, base + 2, base + 1, base + 1, base + 2, base + 3]);
    }
    let top_center = push_vertex(&mut data, [0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5]);
    let top_start = data.vertices.len() as u32;
    for segment in 0..=segments {
        let angle = segment as f32 / segments as f32 * std::f32::consts::TAU;
        push_vertex(
            &mut data,
            [angle.cos(), 1.0, angle.sin()],
            [0.0, 1.0, 0.0],
            [0.5 + angle.cos() * 0.5, 0.5 + angle.sin() * 0.5],
        );
    }
    for segment in 0..segments {
        data.indices.extend_from_slice(&[
            top_center,
            top_start + segment as u32,
            top_start + segment as u32 + 1,
        ]);
    }
    let bottom_center = push_vertex(&mut data, [0.0, -1.0, 0.0], [0.0, -1.0, 0.0], [0.5, 0.5]);
    let bottom_start = data.vertices.len() as u32;
    for segment in 0..=segments {
        let angle = segment as f32 / segments as f32 * std::f32::consts::TAU;
        push_vertex(
            &mut data,
            [angle.cos(), -1.0, angle.sin()],
            [0.0, -1.0, 0.0],
            [0.5 + angle.cos() * 0.5, 0.5 + angle.sin() * 0.5],
        );
    }
    for segment in 0..segments {
        data.indices.extend_from_slice(&[
            bottom_center,
            bottom_start + segment as u32 + 1,
            bottom_start + segment as u32,
        ]);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morph_deltas_pack_into_the_gpu_layout() {
        let data = MeshData {
            vertices: vec![
                Vertex::new([0.0; 3], [0.0; 3], [0.0; 2]),
                Vertex::new([1.0, 0.0, 0.0], [0.0; 3], [0.0; 2]),
            ],
            morph_targets: vec![MorphTarget {
                positions: vec![[0.0, 2.0, 0.0], [0.5, 0.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            }],
            ..MeshData::default()
        };
        let packed = morph_delta_data(&data);
        assert_eq!(packed.len(), 2 * MORPH_GPU_TARGETS * 2);
        // Vertex 0, target 0: position then normal.
        assert_eq!(packed[0], [0.0, 2.0, 0.0, 0.0]);
        assert_eq!(packed[1], [0.0, 0.0, 1.0, 0.0]);
        // Vertex 1, target 0.
        let base = MORPH_GPU_TARGETS * 2;
        assert_eq!(packed[base], [0.5, 0.0, 0.0, 0.0]);
        assert_eq!(packed[base + 1], [1.0, 0.0, 0.0, 0.0]);
        // Unused targets are zero.
        assert_eq!(packed[2], [0.0; 4]);
    }

    #[test]
    fn morph_targets_move_vertices_by_their_weights() {
        let mut data = MeshData::default();
        data.vertices
            .push(Vertex::new([0.0; 3], [0.0, 0.0, 1.0], [0.0; 2]));
        data.morph_targets.push(MorphTarget {
            positions: vec![[1.0, 0.0, 0.0]],
            normals: vec![[0.0, 1.0, 0.0]],
        });
        let morphed = data.morphed(&[0.5]);
        assert_eq!(morphed.vertices[0].position, [0.5, 0.0, 0.0]);
        // The normal delta is applied and the result renormalised.
        let normal = glam::Vec3::from_array(morphed.vertices[0].normal);
        assert!((normal.length() - 1.0).abs() < 1e-5);
        // Zero, garbage and missing weights change nothing.
        assert_eq!(data.morphed(&[0.0]).vertices[0].position, [0.0, 0.0, 0.0]);
        assert_eq!(
            data.morphed(&[f32::NAN]).vertices[0].position,
            [0.0, 0.0, 0.0]
        );
        assert_eq!(data.morphed(&[]).vertices[0].position, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_spline_ribbon_follows_the_curve_with_upward_normals() {
        let spline = vela_scene::Spline {
            points: vec![glam::Vec3::ZERO, glam::Vec3::new(10.0, 0.0, 0.0)],
            interpolation: vela_scene::SplineInterpolation::Linear,
            ..vela_scene::Spline::default()
        };
        let ribbon = spline_ribbon(&spline, 2.0, 8);
        assert_eq!(ribbon.vertices.len(), 9 * 2);
        assert_eq!(ribbon.indices.len(), 8 * 6);
        for vertex in &ribbon.vertices {
            assert_eq!(vertex.normal, [0.0, 1.0, 0.0]);
            assert!(vertex.position[1].abs() < 1e-6);
        }
        // The first cross-section is centred on the start, 2 m wide (the
        // side of a +X tangent is -Z).
        assert!((ribbon.vertices[0].position[2] + 1.0).abs() < 1e-6);
        assert!((ribbon.vertices[1].position[2] - 1.0).abs() < 1e-6);
        // Degenerate splines make no ribbon.
        assert!(
            spline_ribbon(&vela_scene::Spline::default(), 1.0, 8)
                .vertices
                .is_empty()
        );
        let single = vela_scene::Spline {
            points: vec![glam::Vec3::ZERO],
            ..vela_scene::Spline::default()
        };
        assert!(spline_ribbon(&single, 1.0, 8).vertices.is_empty());
    }

    #[test]
    fn plane_winds_counter_clockwise_from_above() {
        let mesh = Mesh::primitive(PrimitiveKind::Plane);
        let indices = &mesh.data.indices[..3];
        let a = mesh.data.vertices[indices[0] as usize].position;
        let b = mesh.data.vertices[indices[1] as usize].position;
        let c = mesh.data.vertices[indices[2] as usize].position;
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let normal_y = ab[2] * ac[0] - ab[0] * ac[2];
        assert!(normal_y > 0.0);
    }

    #[test]
    fn terrain_texture_coordinates_tile_in_metres() {
        // One 0..1 repeat over the whole sheet stretched a material's maps
        // into a single invisible smear; the coordinates now advance one
        // unit per GROUND_TEXTURE_TILE_M, whatever the sheet's size.
        let params = vela_scene::TerrainParams {
            size_m: 80.0,
            resolution: 8,
            ..vela_scene::TerrainParams::default()
        };
        let mesh = terrain_mesh_with_deltas(&params, &[]);
        let max_u = mesh
            .vertices
            .iter()
            .map(|vertex| vertex.uv[0])
            .fold(f32::MIN, f32::max);
        let expected = 80.0 / GROUND_TEXTURE_TILE_M;
        assert!(
            (max_u - expected).abs() < 0.01,
            "uv spanned {max_u}, expected {expected}"
        );
    }

    #[test]
    fn terrain_is_an_island_sheet_with_upward_normals() {
        let mesh = Mesh::primitive(PrimitiveKind::Terrain);
        assert_eq!(mesh.data.vertices.len(), 49 * 49);
        assert_eq!(mesh.data.indices.len(), 48 * 48 * 6);
        let peak = mesh
            .data
            .vertices
            .iter()
            .map(|vertex| vertex.position[1])
            .fold(f32::MIN, f32::max);
        assert!(peak > 0.15, "terrain peak was {peak}");
        // Island rim: every border vertex sits at the base height.
        for vertex in &mesh.data.vertices {
            let on_border = vertex.position[0].abs() > 0.999 || vertex.position[2].abs() > 0.999;
            if on_border {
                assert!(
                    vertex.position[1].abs() < 0.01,
                    "border vertex rose to {}",
                    vertex.position[1]
                );
            }
            let length = (vertex.normal[0] * vertex.normal[0]
                + vertex.normal[1] * vertex.normal[1]
                + vertex.normal[2] * vertex.normal[2])
                .sqrt();
            assert!((length - 1.0).abs() < 1e-4, "normal length {length}");
            assert!(vertex.normal[1] > 0.0, "terrain normal pointed down");
        }
    }

    #[test]
    fn terrain_parameters_change_the_generated_sheet() {
        let base = vela_scene::TerrainParams {
            seed: 7,
            resolution: 16,
            size_m: 2.0,
            mountain_height_m: 0.42,
            island: true,
        };
        let first = terrain_mesh(&base);
        let other_seed = terrain_mesh(&vela_scene::TerrainParams { seed: 8, ..base });
        assert_eq!(first.vertices.len(), other_seed.vertices.len());
        let moved = first
            .vertices
            .iter()
            .zip(&other_seed.vertices)
            .filter(|(a, b)| (a.position[1] - b.position[1]).abs() > 0.001)
            .count();
        assert!(
            moved > first.vertices.len() / 4,
            "seed barely moved {moved}"
        );

        let coarse = terrain_mesh(&vela_scene::TerrainParams {
            resolution: 4,
            ..base
        });
        assert_eq!(coarse.vertices.len(), 25);
        assert_eq!(coarse.indices.len(), 96);
    }

    #[test]
    fn primitives_have_valid_indices() {
        for kind in [
            PrimitiveKind::Cube,
            PrimitiveKind::Sphere,
            PrimitiveKind::Plane,
            PrimitiveKind::Cylinder,
            PrimitiveKind::Terrain,
        ] {
            let mesh = Mesh::primitive(kind);
            assert!(!mesh.data.vertices.is_empty());
            assert!(!mesh.data.indices.is_empty());
            assert!(
                mesh.data
                    .indices
                    .iter()
                    .all(|index| { (*index as usize) < mesh.data.vertices.len() })
            );
        }
    }

    #[test]
    fn a_written_gltf_loads_back_with_the_same_mesh() {
        let mut mesh = MeshData::default();
        push_vertex(&mut mesh, [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0]);
        push_vertex(&mut mesh, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0]);
        push_vertex(&mut mesh, [1.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 1.0]);
        push_vertex(&mut mesh, [-1.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0, 1.0]);
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        let root = std::env::temp_dir().join(format!(
            "vela-gltf-export-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("mesh.gltf");
        write_gltf(&path, &mesh).unwrap();
        assert!(root.join("mesh.bin").exists(), "the buffer sidecar");
        // The engine's own importer reads what the exporter wrote.
        let imported = crate::gltf::load_gltf_mesh(&path).unwrap();
        assert_eq!(imported.data.vertices.len(), mesh.vertices.len());
        assert_eq!(imported.data.indices, mesh.indices);
        for (written, read) in mesh.vertices.iter().zip(&imported.data.vertices) {
            assert_eq!(written.position, read.position);
            assert_eq!(written.normal, read.normal);
            assert_eq!(written.uv, read.uv);
        }
        // An empty mesh is refused instead of writing an invalid file.
        assert!(write_gltf(&root.join("empty.gltf"), &MeshData::default()).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
