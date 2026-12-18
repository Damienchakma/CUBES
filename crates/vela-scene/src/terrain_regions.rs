//! Sparse, chunked terrain storage (Terrain Maker foundation).
//!
//! The existing terrain sheet is one heightfield per entity: fine for a
//! showcase, but it keeps the whole world in memory and cannot stream.
//! This module is the storage layer the chunked/LOD renderer will read
//! from: a world is a sparse map of square regions, each holding 16-bit
//! normalised heights on a shared grid, persisted one file per region.
//!
//! Conventions match `terrain.rs`: heights are normalised `0..=1` and the
//! entity transform maps them to metres (`world = translation + height *
//! scale`). Sampling is bilinear over the GLOBAL vertex grid, so a sample
//! near a region edge reads the neighbour's shared vertices instead of
//! clamping - chunk boundaries are seamless by construction.
//!
//! Status: storage + persistence implemented and unit-tested. The
//! chunked/LOD renderer and the editor brushes consume it in later
//! slices; nothing in the renderer reads it yet.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::components::TerrainComponent;
use vela_core::ProjectPaths;

/// Cells per region edge. A region stores `CELLS + 1` vertices per edge
/// (the shared border with its neighbours).
pub const TERRAIN_REGION_CELLS: u32 = 64;
/// Vertices per region edge.
pub const TERRAIN_REGION_VERTICES: u32 = TERRAIN_REGION_CELLS + 1;

/// File magic + version for one region file.
const REGION_MAGIC: &[u8; 6] = b"CUBTR1";
/// Current region version: heights plus material layer weights.
const REGION_VERSION: u32 = 2;
/// First region version, still read: heights only, every vertex on the base
/// layer.
const REGION_VERSION_HEIGHTS_ONLY: u32 = 1;
/// Extension of a region file.
pub const TERRAIN_REGION_EXTENSION: &str = "velaterrain";
/// Name of the metadata file that stores the grid scale next to the
/// region files, so a directory round-trips into an equal storage.
const TERRAIN_META_FILE: &str = "terrain-meta.json";

/// Grid scale persisted beside the regions (the per-region files carry
/// heights only, like a texture carries texels).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct TerrainMeta {
    vertex_spacing_m: f32,
    height_scale_m: f32,
    translation_y: f32,
}

/// Region coordinates on the world grid (region `(0,0)` covers
/// `[0, cells * cell_size)` on both axes).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct TerrainRegionCoord {
    pub x: i32,
    pub z: i32,
}

impl TerrainRegionCoord {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// The region containing a global vertex coordinate.
    pub fn of_vertex(vertex_x: i64, vertex_z: i64) -> Self {
        Self {
            x: vertex_x.div_euclid(TERRAIN_REGION_CELLS as i64) as i32,
            z: vertex_z.div_euclid(TERRAIN_REGION_CELLS as i64) as i32,
        }
    }

    pub fn file_name(self) -> String {
        format!("{}_{}.{}", self.x, self.z, TERRAIN_REGION_EXTENSION)
    }
}

/// One square terrain region: `(CELLS + 1)^2` normalised heights and
/// material layer weights, row-major (`row * VERTICES + column`, row = z).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainRegion {
    pub heights: Vec<u16>,
    /// Material weights per vertex as `[layer0, layer1, layer2, layer3]`,
    /// each 0..=255 and summing to 255 (a vertex is always fully covered).
    pub weights: Vec<[u8; 4]>,
}

impl Default for TerrainRegion {
    fn default() -> Self {
        let vertices = (TERRAIN_REGION_VERTICES * TERRAIN_REGION_VERTICES) as usize;
        Self {
            heights: vec![0; vertices],
            weights: vec![[255, 0, 0, 0]; vertices],
        }
    }
}

impl TerrainRegion {
    fn index(column: u32, row: u32) -> usize {
        (row * TERRAIN_REGION_VERTICES + column) as usize
    }

    pub fn height(&self, column: u32, row: u32) -> f32 {
        u16_to_height(self.heights[Self::index(column, row)])
    }

    pub fn set_height(&mut self, column: u32, row: u32, height: f32) {
        let index = Self::index(column, row);
        self.heights[index] = height_to_u16(height);
    }

    /// The material layer weights of one vertex, normalised to 0..1.
    pub fn layer_weights(&self, column: u32, row: u32) -> [f32; 4] {
        self.weights[Self::index(column, row)].map(|weight| weight as f32 / 255.0)
    }

    pub fn set_layer_weights(&mut self, column: u32, row: u32, weights: [f32; 4]) {
        let index = Self::index(column, row);
        self.weights[index] = normalise_layer_weights(weights);
    }

    /// Exact serialized size of one region file (the current version).
    pub const fn byte_len() -> usize {
        HEADER_LEN + (TERRAIN_REGION_VERTICES * TERRAIN_REGION_VERTICES) as usize * 6
    }

    pub fn encode(&self, coord: TerrainRegionCoord) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::byte_len());
        bytes.extend_from_slice(REGION_MAGIC);
        bytes.extend_from_slice(&REGION_VERSION.to_le_bytes());
        bytes.extend_from_slice(&coord.x.to_le_bytes());
        bytes.extend_from_slice(&coord.z.to_le_bytes());
        bytes.extend_from_slice(&TERRAIN_REGION_CELLS.to_le_bytes());
        for height in &self.heights {
            bytes.extend_from_slice(&height.to_le_bytes());
        }
        for weight in &self.weights {
            bytes.extend_from_slice(weight);
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<(TerrainRegionCoord, Self), String> {
        if bytes.len() < HEADER_LEN || &bytes[0..6] != REGION_MAGIC {
            return Err("not a CUBES terrain region (bad magic or too short)".to_owned());
        }
        let mut cursor = 6;
        let read_u32 = |bytes: &[u8], cursor: &mut usize| -> u32 {
            let value = u32::from_le_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap());
            *cursor += 4;
            value
        };
        let version = read_u32(bytes, &mut cursor);
        let vertices = (TERRAIN_REGION_VERTICES * TERRAIN_REGION_VERTICES) as usize;
        let expected = match version {
            REGION_VERSION => HEADER_LEN + vertices * 6,
            REGION_VERSION_HEIGHTS_ONLY => HEADER_LEN + vertices * 2,
            0 => return Err("terrain region version 0 is invalid".to_owned()),
            other => return Err(format!("unsupported terrain region version {other}")),
        };
        if bytes.len() != expected {
            return Err(format!(
                "terrain region has {} bytes, expected {expected} for version {version}",
                bytes.len()
            ));
        }
        let x = read_u32(bytes, &mut cursor) as i32;
        let z = read_u32(bytes, &mut cursor) as i32;
        let cells = read_u32(bytes, &mut cursor);
        if cells != TERRAIN_REGION_CELLS {
            return Err(format!(
                "terrain region has {cells} cells, this build supports {TERRAIN_REGION_CELLS}"
            ));
        }
        let mut heights = Vec::with_capacity(vertices);
        for _ in 0..vertices {
            heights.push(u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]));
            cursor += 2;
        }
        let weights = if version >= REGION_VERSION {
            let mut weights = Vec::with_capacity(vertices);
            for _ in 0..vertices {
                weights.push([
                    bytes[cursor],
                    bytes[cursor + 1],
                    bytes[cursor + 2],
                    bytes[cursor + 3],
                ]);
                cursor += 4;
            }
            weights
        } else {
            // The first version knew no layers: everything is the base one.
            vec![[255, 0, 0, 0]; vertices]
        };
        Ok((TerrainRegionCoord::new(x, z), Self { heights, weights }))
    }
}

/// The header every region file starts with: magic, version, coord x/z and
/// cells.
const HEADER_LEN: usize = 6 + 4 + 4 + 4 + 4;

/// Normalises four material weights to bytes that sum to exactly 255.
/// Non-finite and negative values count as zero; a zero vector is the base
/// layer alone.
pub fn normalise_layer_weights(weights: [f32; 4]) -> [u8; 4] {
    let cleaned = weights.map(|weight| {
        if weight.is_finite() {
            weight.max(0.0)
        } else {
            0.0
        }
    });
    let total: f32 = cleaned.iter().sum();
    if total <= 0.0 {
        return [255, 0, 0, 0];
    }
    let mut bytes = cleaned.map(|weight| (weight / total * 255.0).round() as u8);
    // Rounding can leave the sum off 255: give the remainder to the largest.
    let sum: i32 = bytes.iter().map(|&byte| byte as i32).sum();
    let largest = (0..4).max_by(|&a, &b| bytes[a].cmp(&bytes[b])).unwrap_or(0);
    bytes[largest] = (bytes[largest] as i32 - sum + 255).clamp(0, 255) as u8;
    bytes
}

/// A whole terrain world: sparse regions plus the grid scale that maps
/// vertices to metres. Regions are created only when written, so an empty
/// storage costs nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainStorage {
    /// Metres between two neighbouring vertices.
    pub vertex_spacing_m: f32,
    /// The entity transform's Y scale: `world_y = translation_y +
    /// height * height_scale_m` (mirrors `TerrainSpec`).
    pub height_scale_m: f32,
    pub translation_y: f32,
    regions: BTreeMap<TerrainRegionCoord, TerrainRegion>,
}

impl Default for TerrainStorage {
    fn default() -> Self {
        Self {
            vertex_spacing_m: 2.0,
            height_scale_m: 1.0,
            translation_y: 0.0,
            regions: BTreeMap::new(),
        }
    }
}

impl TerrainStorage {
    pub fn new(vertex_spacing_m: f32, height_scale_m: f32, translation_y: f32) -> Self {
        Self {
            vertex_spacing_m: vertex_spacing_m.max(f32::EPSILON),
            height_scale_m: if height_scale_m > 0.0 {
                height_scale_m
            } else {
                1.0
            },
            translation_y,
            regions: BTreeMap::new(),
        }
    }

    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    pub fn regions(&self) -> &BTreeMap<TerrainRegionCoord, TerrainRegion> {
        &self.regions
    }

    /// Reads one vertex from the GLOBAL grid, crossing region borders.
    fn vertex(&self, vertex_x: i64, vertex_z: i64) -> Option<f32> {
        let coord = TerrainRegionCoord::of_vertex(vertex_x, vertex_z);
        let region = self.regions.get(&coord)?;
        let column = vertex_x.rem_euclid(TERRAIN_REGION_CELLS as i64) as u32;
        let row = vertex_z.rem_euclid(TERRAIN_REGION_CELLS as i64) as u32;
        Some(region.height(column, row))
    }

    /// The authored height at one global vertex, if its region exists.
    pub fn vertex_height(&self, vertex_x: i64, vertex_z: i64) -> Option<f32> {
        self.vertex(vertex_x, vertex_z)
    }

    /// The material layer weights at one global vertex (bytes), if authored.
    pub fn layer_weight_bytes(&self, vertex_x: i64, vertex_z: i64) -> Option<[u8; 4]> {
        self.weight_bytes(vertex_x, vertex_z)
    }

    /// Writes the material layer weights of one vertex.
    pub fn set_layer_weight_bytes(&mut self, vertex_x: i64, vertex_z: i64, weights: [u8; 4]) {
        self.set_weight_bytes(vertex_x, vertex_z, weights);
    }

    /// Writes one vertex, creating the region on first touch. Returns the
    /// previous height when a region already existed.
    pub fn set_vertex(&mut self, vertex_x: i64, vertex_z: i64, height: f32) -> Option<f32> {
        let coord = TerrainRegionCoord::of_vertex(vertex_x, vertex_z);
        let column = vertex_x.rem_euclid(TERRAIN_REGION_CELLS as i64) as u32;
        let row = vertex_z.rem_euclid(TERRAIN_REGION_CELLS as i64) as u32;
        let region = self.regions.entry(coord).or_default();
        let previous = region.height(column, row);
        region.set_height(column, row, height);
        Some(previous)
    }

    /// Bilinear sample of the normalised height at a world position.
    /// Vertices that have no region sample as 0.0 (an untouched cell is
    /// flat ground), so the query never fails.
    pub fn sample_height(&self, world_x: f32, world_z: f32) -> f32 {
        if !(world_x.is_finite() && world_z.is_finite()) {
            return 0.0;
        }
        let gx = world_x / self.vertex_spacing_m;
        let gz = world_z / self.vertex_spacing_m;
        let x0 = gx.floor() as i64;
        let z0 = gz.floor() as i64;
        let fx = gx - x0 as f32;
        let fz = gz - z0 as f32;
        let at = |x: i64, z: i64| self.vertex(x, z).unwrap_or(0.0);
        let top = at(x0, z0) * (1.0 - fx) + at(x0 + 1, z0) * fx;
        let bottom = at(x0, z0 + 1) * (1.0 - fx) + at(x0 + 1, z0 + 1) * fx;
        top * (1.0 - fz) + bottom * fz
    }

    /// The world-space height in metres at a position.
    pub fn world_height_at(&self, world_x: f32, world_z: f32) -> f32 {
        self.translation_y + self.sample_height(world_x, world_z) * self.height_scale_m
    }

    /// Whether any region covers a world position, so the ground there is
    /// authored rather than the implicit flat zero.
    pub fn covers(&self, world_x: f32, world_z: f32) -> bool {
        if !(world_x.is_finite() && world_z.is_finite()) {
            return false;
        }
        let vertex_x = (world_x / self.vertex_spacing_m).round() as i64;
        let vertex_z = (world_z / self.vertex_spacing_m).round() as i64;
        self.regions
            .contains_key(&TerrainRegionCoord::of_vertex(vertex_x, vertex_z))
    }

    /// Renders the material layers as an RGBA8 splat map over the fixed
    /// world texture domain the scene shader samples with
    /// `uv = world/1000 + 0.5`: R = layer 1, G = layer 2, B = layer 3 and
    /// the implicit base layer 0 is whatever is left. `None` with no
    /// regions. Texels outside every region stay on the base layer.
    pub fn layer_image(&self, resolution: u32) -> Option<(u32, u32, Vec<u8>)> {
        let resolution = resolution.clamp(16, 4096);
        if self.regions.is_empty() {
            return None;
        }
        // RGBA 0,0,0,255 = the base layer alone.
        let mut pixels = vec![0_u8; (resolution * resolution * 4) as usize];
        for texel in pixels.as_chunks_mut::<4>().0 {
            texel[3] = 255;
        }
        let spacing = self.vertex_spacing_m;
        let domain = 1000.0_f32;
        let cells = TERRAIN_REGION_CELLS as i64;
        for (coord, region) in &self.regions {
            let base_x = coord.x as i64 * cells;
            let base_z = coord.z as i64 * cells;
            // The texels whose world position falls inside this region.
            let to_texel = |world: f32| ((world / domain + 0.5) * resolution as f32).floor() as i64;
            let min_column = to_texel(base_x as f32 * spacing).max(0);
            let max_column = to_texel((base_x + cells) as f32 * spacing).min(resolution as i64);
            let min_row = to_texel(base_z as f32 * spacing).max(0);
            let max_row = to_texel((base_z + cells) as f32 * spacing).min(resolution as i64);
            for row in min_row..max_row {
                let v = (row as f32 + 0.5) / resolution as f32;
                let world_z = (v - 0.5) * domain;
                let vertex_z = (world_z / spacing).round() as i64;
                if vertex_z.div_euclid(cells) != coord.z as i64 {
                    continue;
                }
                let local_z = vertex_z.rem_euclid(cells) as usize;
                for column in min_column..max_column {
                    let u = (column as f32 + 0.5) / resolution as f32;
                    let world_x = (u - 0.5) * domain;
                    let vertex_x = (world_x / spacing).round() as i64;
                    if vertex_x.div_euclid(cells) != coord.x as i64 {
                        continue;
                    }
                    let local_x = vertex_x.rem_euclid(cells) as usize;
                    let weights = region.weights
                        [local_z * TERRAIN_REGION_VERTICES as usize + local_x]
                        .map(|weight| weight as f32 / 255.0);
                    let index = ((row * resolution as i64 + column) * 4) as usize;
                    pixels[index] = (weights[1] * 255.0).round() as u8;
                    pixels[index + 1] = (weights[2] * 255.0).round() as u8;
                    pixels[index + 2] = (weights[3] * 255.0).round() as u8;
                }
            }
        }
        Some((resolution, resolution, pixels))
    }

    /// The world-space bounds of the regions in metres: `(min, max)` on
    /// x/y/z. `None` when empty.
    pub fn bounds_m(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut minimum = [f32::INFINITY; 3];
        let mut maximum = [f32::NEG_INFINITY; 3];
        for coord in self.regions.keys() {
            let x0 = coord.x as f32 * self.chunk_size_m();
            let z0 = coord.z as f32 * self.chunk_size_m();
            minimum[0] = minimum[0].min(x0);
            minimum[2] = minimum[2].min(z0);
            maximum[0] = maximum[0].max(x0 + self.chunk_size_m());
            maximum[2] = maximum[2].max(z0 + self.chunk_size_m());
        }
        if minimum[0] == f32::INFINITY {
            return None;
        }
        minimum[1] = self.translation_y;
        maximum[1] = self.translation_y + self.height_scale_m;
        Some((minimum, maximum))
    }

    /// Writes every region as its own file under `directory`.
    pub fn write_all(&self, directory: &Path) -> std::io::Result<usize> {
        std::fs::create_dir_all(directory)?;
        // The per-region files carry heights only; the grid scale lives in
        // one metadata file so a directory round-trips into an equal
        // storage.
        let meta = TerrainMeta {
            vertex_spacing_m: self.vertex_spacing_m,
            height_scale_m: self.height_scale_m,
            translation_y: self.translation_y,
        };
        let meta_bytes = serde_json::to_vec(&meta)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        std::fs::write(directory.join(TERRAIN_META_FILE), meta_bytes)?;
        for (coord, region) in &self.regions {
            let path = directory.join(coord.file_name());
            let mut file = std::fs::File::create(path)?;
            file.write_all(&region.encode(*coord))?;
        }
        Ok(self.regions.len())
    }

    /// Loads every `*.velaterrain` file under `directory`. Unknown files
    /// are ignored; a malformed region file fails the load with its path.
    pub fn read_all(directory: &Path) -> std::io::Result<Self> {
        let mut storage = Self::default();
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(storage),
            Err(error) => return Err(error),
        };
        if let Ok(meta_bytes) = std::fs::read(directory.join(TERRAIN_META_FILE)) {
            let meta: TerrainMeta = serde_json::from_slice(&meta_bytes)
                .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
            storage.vertex_spacing_m = meta.vertex_spacing_m;
            storage.height_scale_m = meta.height_scale_m;
            storage.translation_y = meta.translation_y;
        }
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some(TERRAIN_REGION_EXTENSION) {
                continue;
            }
            let mut bytes = Vec::new();
            std::fs::File::open(&path)?.read_to_end(&mut bytes)?;
            let (coord, region) = TerrainRegion::decode(&bytes).map_err(|error| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("{}: {error}", path.display()),
                )
            })?;
            storage.regions.insert(coord, region);
        }
        Ok(storage)
    }

    /// Builds one LOD mesh of a region in world metres. `lod` is clamped to
    /// [`TERRAIN_MAX_LOD`]; `None` when the region has no data. Normals come
    /// from central differences of the sampled surface, UVs tile every 8 m.
    pub fn chunk_mesh(&self, coord: TerrainRegionCoord, lod: u32) -> Option<TerrainChunkMesh> {
        self.grid_chunk_mesh(coord, 1, lod)
    }

    /// Builds one LOD mesh over a square of `span` x `span` regions starting
    /// at `origin`, in world metres. `None` when none of the regions exist.
    /// A span of one is [`Self::chunk_mesh`]; a larger span is one node of the
    /// terrain quadtree, meshed at a coarser LOD with the same shared vertex
    /// grid, so its border still meets a finer neighbour and the skirt hides
    /// the T-junction.
    pub fn grid_chunk_mesh(
        &self,
        origin: TerrainRegionCoord,
        span: u32,
        lod: u32,
    ) -> Option<TerrainChunkMesh> {
        let span = span.max(1);
        let mut has_data = false;
        'search: for dz in 0..span as i32 {
            for dx in 0..span as i32 {
                if self
                    .regions
                    .contains_key(&TerrainRegionCoord::new(origin.x + dx, origin.z + dz))
                {
                    has_data = true;
                    break 'search;
                }
            }
        }
        if !has_data {
            return None;
        }
        let lod = lod.min(TERRAIN_MAX_LOD);
        let step = 1_i64 << lod;
        let total_cells = TERRAIN_REGION_CELLS as i64 * span as i64;
        let cells = (total_cells / step) as u32;
        let side = cells + 1;
        let base_x = origin.x as i64 * TERRAIN_REGION_CELLS as i64;
        let base_z = origin.z as i64 * TERRAIN_REGION_CELLS as i64;
        let spacing = self.vertex_spacing_m;
        // Inside the rect the global sample is seamless (neighbouring
        // regions share their border vertices). On the outer rim, where no
        // neighbour region exists, the sample clamps to the rect's own stored
        // vertices instead of the global 0.0 fallback, so a lone chunk ends at
        // its own height (the skirt drops it) instead of falling into a cliff.
        let sample = |vertex_x: i64, vertex_z: i64| -> f32 {
            if let Some(height) = self.vertex(vertex_x, vertex_z) {
                return height;
            }
            let last = total_cells - 1;
            let clamp_x = vertex_x.clamp(base_x, base_x + last);
            let clamp_z = vertex_z.clamp(base_z, base_z + last);
            self.vertex(clamp_x, clamp_z).unwrap_or(0.0)
        };
        let height_at = |vertex_x: i64, vertex_z: i64| -> f32 {
            self.translation_y + sample(vertex_x, vertex_z) * self.height_scale_m
        };

        let mut mesh = TerrainChunkMesh {
            lod,
            ..TerrainChunkMesh::default()
        };
        for row in 0..side {
            for column in 0..side {
                let vx = base_x + column as i64 * step;
                let vz = base_z + row as i64 * step;
                let x = vx as f32 * spacing;
                let z = vz as f32 * spacing;
                let y = height_at(vx, vz);
                let step_len = step as f32 * spacing;
                let dx = height_at(vx + step, vz) - height_at(vx - step, vz);
                let dz = height_at(vx, vz + step) - height_at(vx, vz - step);
                let normal = glam::Vec3::new(-dx, 2.0 * step_len, -dz).normalize_or_zero();
                mesh.positions.push([x, y, z]);
                mesh.normals.push(normal.to_array());
                mesh.uvs.push([x / 8.0, z / 8.0]);
            }
        }
        for row in 0..cells {
            for column in 0..cells {
                let a = row * side + column;
                let b = a + 1;
                let c = a + side;
                let d = c + 1;
                mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }

        // Skirt: the border ring duplicated below the surface, with one quad
        // per border edge. It hides the T-junction gap against a neighbour
        // rendered at another LOD.
        let skirt_depth = (step as f32 * spacing * 2.0).max(0.5);
        let mut ring: Vec<u32> = Vec::new();
        for column in 0..side {
            ring.push(column); // near edge, left to right
        }
        for row in 1..side {
            ring.push(row * side + side - 1); // right edge
        }
        for column in (0..side - 1).rev() {
            ring.push((side - 1) * side + column); // far edge
        }
        for row in (1..side - 1).rev() {
            ring.push(row * side); // left edge
        }
        let ring_start = mesh.positions.len() as u32;
        for &top in &ring {
            let [x, y, z] = mesh.positions[top as usize];
            mesh.positions.push([x, y - skirt_depth, z]);
            mesh.normals.push(mesh.normals[top as usize]);
            mesh.uvs.push(mesh.uvs[top as usize]);
        }
        for index in 0..ring.len() {
            let next = (index + 1) % ring.len();
            let top_a = ring[index];
            let top_b = ring[next];
            let bottom_a = ring_start + index as u32;
            let bottom_b = ring_start + next as u32;
            mesh.indices
                .extend_from_slice(&[top_a, bottom_a, bottom_b, top_a, bottom_b, top_b]);
        }
        Some(mesh)
    }
}

/// One undoable terrain stroke: every vertex it touched, with the height
/// and layer weights it had BEFORE the stroke (the earliest value, so
/// repeated dabs inside one stroke still undo to the original).
#[derive(Clone, Debug, Default)]
pub struct TerrainEdit {
    before: std::collections::BTreeMap<(i64, i64), f32>,
    before_weights: std::collections::BTreeMap<(i64, i64), [u8; 4]>,
}

impl TerrainEdit {
    pub fn touched(&self) -> usize {
        let mut vertices: std::collections::BTreeSet<(i64, i64)> =
            self.before.keys().copied().collect();
        vertices.extend(self.before_weights.keys().copied());
        vertices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.before.is_empty() && self.before_weights.is_empty()
    }

    /// The vertices this stroke touched, with the height each had before it.
    pub fn before_heights(&self) -> &std::collections::BTreeMap<(i64, i64), f32> {
        &self.before
    }

    /// The vertices this stroke touched, with the layer weights each had
    /// before it.
    pub fn before_layer_weights(&self) -> &std::collections::BTreeMap<(i64, i64), [u8; 4]> {
        &self.before_weights
    }
}

impl TerrainStorage {
    /// Raises (positive `strength_m`) or lowers the terrain around a world
    /// position with a smooth falloff, recording the touched vertices into
    /// `edit` for one-stroke undo. Returns the number of vertices changed.
    pub fn sculpt(
        &mut self,
        centre_x: f32,
        centre_z: f32,
        radius_m: f32,
        strength_m: f32,
        edit: &mut TerrainEdit,
    ) -> usize {
        if !(radius_m.is_finite() && radius_m > 0.0)
            || !(strength_m.is_finite() && strength_m != 0.0)
            || !(centre_x.is_finite() && centre_z.is_finite())
        {
            return 0;
        }
        let spacing = self.vertex_spacing_m;
        let min_x = ((centre_x - radius_m) / spacing).floor() as i64;
        let max_x = ((centre_x + radius_m) / spacing).ceil() as i64;
        let min_z = ((centre_z - radius_m) / spacing).floor() as i64;
        let max_z = ((centre_z + radius_m) / spacing).ceil() as i64;
        let mut changed = 0;
        for vertex_z in min_z..=max_z {
            for vertex_x in min_x..=max_x {
                let x = vertex_x as f32 * spacing;
                let z = vertex_z as f32 * spacing;
                let distance = ((x - centre_x).powi(2) + (z - centre_z).powi(2)).sqrt();
                if distance > radius_m {
                    continue;
                }
                let t = 1.0 - distance / radius_m;
                let falloff = t * t * (3.0 - 2.0 * t); // smoothstep
                let current = self.vertex(vertex_x, vertex_z).unwrap_or(0.0);
                let next = (current + strength_m / self.height_scale_m * falloff).clamp(0.0, 1.0);
                if (next - current).abs() > f32::EPSILON {
                    self.edit_before(edit, vertex_x, vertex_z, current);
                    self.set_vertex(vertex_x, vertex_z, next);
                    changed += 1;
                }
            }
        }
        changed
    }

    /// Restores every vertex recorded in `edit`. Returns the count.
    pub fn undo_edit(&mut self, edit: &TerrainEdit) -> usize {
        for (&(vertex_x, vertex_z), &height) in &edit.before {
            self.set_vertex(vertex_x, vertex_z, height);
        }
        for (&(vertex_x, vertex_z), &weights) in &edit.before_weights {
            self.set_weight_bytes(vertex_x, vertex_z, weights);
        }
        edit.touched()
    }

    /// Moves the terrain around a world position towards a target height,
    /// with a smooth falloff, recording the touched vertices into `edit` for
    /// one-stroke undo. The strength (0..1) is how much of the difference one
    /// dab removes. Returns the number of vertices changed.
    pub fn flatten(
        &mut self,
        centre_x: f32,
        centre_z: f32,
        radius_m: f32,
        target_height_m: f32,
        strength: f32,
        edit: &mut TerrainEdit,
    ) -> usize {
        if !(radius_m.is_finite() && radius_m > 0.0)
            || !(strength.is_finite() && strength > 0.0)
            || !target_height_m.is_finite()
            || !(centre_x.is_finite() && centre_z.is_finite())
        {
            return 0;
        }
        let target_local =
            ((target_height_m - self.translation_y) / self.height_scale_m).clamp(0.0, 1.0);
        let spacing = self.vertex_spacing_m;
        let min_x = ((centre_x - radius_m) / spacing).floor() as i64;
        let max_x = ((centre_x + radius_m) / spacing).ceil() as i64;
        let min_z = ((centre_z - radius_m) / spacing).floor() as i64;
        let max_z = ((centre_z + radius_m) / spacing).ceil() as i64;
        let mut changed = 0;
        for vertex_z in min_z..=max_z {
            for vertex_x in min_x..=max_x {
                let x = vertex_x as f32 * spacing;
                let z = vertex_z as f32 * spacing;
                let distance = ((x - centre_x).powi(2) + (z - centre_z).powi(2)).sqrt();
                if distance > radius_m {
                    continue;
                }
                let Some(current) = self.vertex(vertex_x, vertex_z) else {
                    continue;
                };
                let t = 1.0 - distance / radius_m;
                let falloff = t * t * (3.0 - 2.0 * t);
                let next = (current
                    + (target_local - current) * falloff * strength.clamp(0.0, 1.0))
                .clamp(0.0, 1.0);
                if (next - current).abs() > f32::EPSILON {
                    self.edit_before(edit, vertex_x, vertex_z, current);
                    self.set_vertex(vertex_x, vertex_z, next);
                    changed += 1;
                }
            }
        }
        changed
    }

    /// Smooths the terrain around a world position towards the average of
    /// each vertex's four neighbours, recording the touched vertices into
    /// `edit` for one-stroke undo. Returns the number of vertices changed.
    ///
    /// Only authored vertices move (empty regions stay empty), and the
    /// averages read the surface as it was before the dab - a vertex is
    /// never smoothed from half-smoothed neighbours.
    pub fn smooth(
        &mut self,
        centre_x: f32,
        centre_z: f32,
        radius_m: f32,
        strength: f32,
        edit: &mut TerrainEdit,
    ) -> usize {
        if !(radius_m.is_finite() && radius_m > 0.0)
            || !(strength.is_finite() && strength > 0.0)
            || !(centre_x.is_finite() && centre_z.is_finite())
        {
            return 0;
        }
        let spacing = self.vertex_spacing_m;
        let min_x = ((centre_x - radius_m) / spacing).floor() as i64;
        let max_x = ((centre_x + radius_m) / spacing).ceil() as i64;
        let min_z = ((centre_z - radius_m) / spacing).floor() as i64;
        let max_z = ((centre_z + radius_m) / spacing).ceil() as i64;
        let mut updates: Vec<(i64, i64, f32)> = Vec::new();
        for vertex_z in min_z..=max_z {
            for vertex_x in min_x..=max_x {
                let x = vertex_x as f32 * spacing;
                let z = vertex_z as f32 * spacing;
                let distance = ((x - centre_x).powi(2) + (z - centre_z).powi(2)).sqrt();
                if distance > radius_m {
                    continue;
                }
                let Some(current) = self.vertex(vertex_x, vertex_z) else {
                    continue;
                };
                let mut sum = 0.0;
                let mut count = 0.0;
                for (near_x, near_z) in [
                    (vertex_x - 1, vertex_z),
                    (vertex_x + 1, vertex_z),
                    (vertex_x, vertex_z - 1),
                    (vertex_x, vertex_z + 1),
                ] {
                    if let Some(height) = self.vertex(near_x, near_z) {
                        sum += height;
                        count += 1.0;
                    }
                }
                if count == 0.0 {
                    continue;
                }
                let t = 1.0 - distance / radius_m;
                let falloff = t * t * (3.0 - 2.0 * t);
                let target = sum / count;
                let next = (current + (target - current) * falloff * strength).clamp(0.0, 1.0);
                if (next - current).abs() > f32::EPSILON {
                    updates.push((vertex_x, vertex_z, next));
                }
            }
        }
        for (vertex_x, vertex_z, next) in &updates {
            let current = self.vertex(*vertex_x, *vertex_z).unwrap_or(0.0);
            self.edit_before(edit, *vertex_x, *vertex_z, current);
            self.set_vertex(*vertex_x, *vertex_z, *next);
        }
        updates.len()
    }

    fn edit_before(&self, edit: &mut TerrainEdit, vertex_x: i64, vertex_z: i64, height: f32) {
        edit.before.entry((vertex_x, vertex_z)).or_insert(height);
    }

    fn edit_before_weights(
        &self,
        edit: &mut TerrainEdit,
        vertex_x: i64,
        vertex_z: i64,
        weights: [u8; 4],
    ) {
        edit.before_weights
            .entry((vertex_x, vertex_z))
            .or_insert(weights);
    }

    /// Paints one material layer around a world position: raises the layer's
    /// share and renormalises the other layers, recording the touched
    /// vertices into `edit` for one-stroke undo. Only authored vertices
    /// move. Returns the number of vertices changed.
    pub fn paint_layer(
        &mut self,
        centre_x: f32,
        centre_z: f32,
        radius_m: f32,
        layer: usize,
        strength: f32,
        edit: &mut TerrainEdit,
    ) -> usize {
        if !(radius_m.is_finite() && radius_m > 0.0)
            || !(strength.is_finite() && strength > 0.0)
            || !(centre_x.is_finite() && centre_z.is_finite())
        {
            return 0;
        }
        let layer = layer.min(3);
        let spacing = self.vertex_spacing_m;
        let min_x = ((centre_x - radius_m) / spacing).floor() as i64;
        let max_x = ((centre_x + radius_m) / spacing).ceil() as i64;
        let min_z = ((centre_z - radius_m) / spacing).floor() as i64;
        let max_z = ((centre_z + radius_m) / spacing).ceil() as i64;
        let mut changed = 0;
        for vertex_z in min_z..=max_z {
            for vertex_x in min_x..=max_x {
                let x = vertex_x as f32 * spacing;
                let z = vertex_z as f32 * spacing;
                let distance = ((x - centre_x).powi(2) + (z - centre_z).powi(2)).sqrt();
                if distance > radius_m {
                    continue;
                }
                let Some(current) = self.weight_bytes(vertex_x, vertex_z) else {
                    continue;
                };
                let t = 1.0 - distance / radius_m;
                let falloff = t * t * (3.0 - 2.0 * t);
                let mut weights = current.map(|weight| weight as f32 / 255.0);
                weights[layer] += strength * falloff;
                let next = normalise_layer_weights(weights);
                if next == current {
                    continue;
                }
                self.edit_before_weights(edit, vertex_x, vertex_z, current);
                self.set_weight_bytes(vertex_x, vertex_z, next);
                changed += 1;
            }
        }
        changed
    }

    fn weight_bytes(&self, vertex_x: i64, vertex_z: i64) -> Option<[u8; 4]> {
        let coord = TerrainRegionCoord::of_vertex(vertex_x, vertex_z);
        let region = self.regions.get(&coord)?;
        let column = vertex_x.rem_euclid(TERRAIN_REGION_CELLS as i64) as u32;
        let row = vertex_z.rem_euclid(TERRAIN_REGION_CELLS as i64) as u32;
        Some(region.weights[TerrainRegion::index(column, row)])
    }

    fn set_weight_bytes(&mut self, vertex_x: i64, vertex_z: i64, weights: [u8; 4]) {
        let coord = TerrainRegionCoord::of_vertex(vertex_x, vertex_z);
        let column = vertex_x.rem_euclid(TERRAIN_REGION_CELLS as i64) as u32;
        let row = vertex_z.rem_euclid(TERRAIN_REGION_CELLS as i64) as u32;
        if let Some(region) = self.regions.get_mut(&coord) {
            region.weights[TerrainRegion::index(column, row)] = weights;
        }
    }

    /// The bilinear material layer weights at a world position, normalised
    /// (an untouched cell is the base layer).
    pub fn sample_layers(&self, world_x: f32, world_z: f32) -> [f32; 4] {
        if !(world_x.is_finite() && world_z.is_finite()) {
            return [1.0, 0.0, 0.0, 0.0];
        }
        let gx = world_x / self.vertex_spacing_m;
        let gz = world_z / self.vertex_spacing_m;
        let x0 = gx.floor() as i64;
        let z0 = gz.floor() as i64;
        let fx = gx - x0 as f32;
        let fz = gz - z0 as f32;
        let at = |x: i64, z: i64| {
            self.weight_bytes(x, z)
                .map(|weights| weights.map(|weight| weight as f32 / 255.0))
                .unwrap_or([1.0, 0.0, 0.0, 0.0])
        };
        let mut result = [0.0; 4];
        for (layer, value) in result.iter_mut().enumerate() {
            let top = at(x0, z0)[layer] * (1.0 - fx) + at(x0 + 1, z0)[layer] * fx;
            let bottom = at(x0, z0 + 1)[layer] * (1.0 - fx) + at(x0 + 1, z0 + 1)[layer] * fx;
            *value = top * (1.0 - fz) + bottom * fz;
        }
        let total: f32 = result.iter().sum();
        if total > 1e-6 {
            result.map(|weight| weight / total)
        } else {
            [1.0, 0.0, 0.0, 0.0]
        }
    }
}

/// One quadtree node selected for drawing: its lowest region, how many
/// regions per edge it covers (1 = a leaf region), the LOD level and the
/// distance from the camera to its nearest edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainChunkSelection {
    /// The lowest region of the node.
    pub coord: TerrainRegionCoord,
    /// Regions per edge: 1 for a leaf, 2 for a merged 2x2 node, ...
    pub span: u32,
    pub lod: u32,
    pub distance_m: f32,
}

/// The identity of one quadtree node across frames, for LOD hysteresis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TerrainLodKey {
    /// The lowest region of the node.
    pub origin: TerrainRegionCoord,
    /// Regions per edge.
    pub span: u32,
}

impl TerrainLodKey {
    pub const fn new(origin: TerrainRegionCoord, span: u32) -> Self {
        Self { origin, span }
    }
}

impl TerrainStorage {
    /// Exports every region as a 16-bit grayscale PNG heightmap (one pixel
    /// per global vertex, spanning the regions' bounding box). Returns the
    /// pixel size.
    pub fn export_heightmap(&self, path: &Path) -> std::io::Result<(u32, u32)> {
        let mut min_x = i64::MAX;
        let mut min_z = i64::MAX;
        let mut max_x = i64::MIN;
        let mut max_z = i64::MIN;
        for coord in self.regions.keys() {
            let x0 = coord.x as i64 * TERRAIN_REGION_CELLS as i64;
            let z0 = coord.z as i64 * TERRAIN_REGION_CELLS as i64;
            min_x = min_x.min(x0);
            min_z = min_z.min(z0);
            max_x = max_x.max(x0 + TERRAIN_REGION_CELLS as i64);
            max_z = max_z.max(z0 + TERRAIN_REGION_CELLS as i64);
        }
        if min_x == i64::MAX {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no terrain regions to export",
            ));
        }
        let width = (max_x - min_x + 1) as u32;
        let height = (max_z - min_z + 1) as u32;
        let map = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_fn(
            width,
            height,
            |column, row| {
                let value = height_to_u16(
                    self.vertex(min_x + column as i64, min_z + row as i64)
                        .unwrap_or(0.0),
                );
                image::Luma([value])
            },
        );
        map.save(path)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        Ok((width, height))
    }

    /// Imports a grayscale heightmap (8- or 16-bit PNG among others) into
    /// region storage: one pixel per global vertex starting at vertex
    /// (0,0), creating the regions it covers. Returns the pixel size.
    pub fn import_heightmap(&mut self, path: &Path) -> std::io::Result<(u32, u32)> {
        let decoded = image::open(path)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        let luma = decoded.to_luma16();
        let (width, height) = luma.dimensions();
        for row in 0..height {
            for column in 0..width {
                let value = luma.get_pixel(column, row)[0];
                self.set_vertex(column as i64, row as i64, u16_to_height(value));
            }
        }
        Ok((width, height))
    }

    /// The world size of one region, in metres.
    pub fn chunk_size_m(&self) -> f32 {
        TERRAIN_REGION_CELLS as f32 * self.vertex_spacing_m
    }

    /// Selects the quadtree nodes to draw for a camera: populated squares
    /// whose nearest edge is inside `view_distance_m`, refined from
    /// [`TERRAIN_MAX_QUAD_LEVEL`] down to single regions, with a per-node LOD
    /// (hysteresis carried through `previous` so levels and merges do not
    /// flicker). A node merges its 2x2 children once it is far enough that
    /// the merged mesh is at least as coarse as one vertex per region, and it
    /// only merges when all its regions exist (no mesh stretched across a
    /// hole). Returned nearest-first. Frustum culling stays in the renderer;
    /// this is the broad distance/LOD pass.
    pub fn select_chunks(
        &self,
        camera: [f32; 3],
        view_distance_m: f32,
        previous: &std::collections::HashMap<TerrainLodKey, u32>,
    ) -> Vec<TerrainChunkSelection> {
        let chunk = self.chunk_size_m();
        let view = if view_distance_m.is_finite() && view_distance_m > 0.0 {
            view_distance_m
        } else {
            chunk
        };
        let root_span = 1_i32 << TERRAIN_MAX_QUAD_LEVEL;
        let mut groups: BTreeMap<TerrainRegionCoord, Vec<TerrainRegionCoord>> = BTreeMap::new();
        for &coord in self.regions.keys() {
            let root = TerrainRegionCoord::new(
                coord.x.div_euclid(root_span) * root_span,
                coord.z.div_euclid(root_span) * root_span,
            );
            groups.entry(root).or_default().push(coord);
        }
        let mut selected = Vec::new();
        for (root, regions) in groups {
            self.select_node(
                root,
                TERRAIN_MAX_QUAD_LEVEL,
                &regions,
                camera,
                view,
                chunk,
                previous,
                &mut selected,
            );
        }
        selected.sort_by(|a, b| {
            a.distance_m
                .total_cmp(&b.distance_m)
                .then_with(|| a.coord.cmp(&b.coord))
                .then_with(|| a.span.cmp(&b.span))
        });
        selected
    }

    #[allow(clippy::too_many_arguments)]
    fn select_node(
        &self,
        origin: TerrainRegionCoord,
        level: u32,
        occupied: &[TerrainRegionCoord],
        camera: [f32; 3],
        view: f32,
        chunk: f32,
        previous: &std::collections::HashMap<TerrainLodKey, u32>,
        selected: &mut Vec<TerrainChunkSelection>,
    ) {
        if occupied.is_empty() {
            return;
        }
        let span = 1_u32 << level;
        let size = chunk * span as f32;
        let min_x = origin.x as f32 * chunk;
        let min_z = origin.z as f32 * chunk;
        let dx = (min_x - camera[0]).max(0.0).max(camera[0] - (min_x + size));
        let dz = (min_z - camera[2]).max(0.0).max(camera[2] - (min_z + size));
        let distance = (dx * dx + dz * dz).sqrt();
        // A child lies inside this node, so it can never be nearer: a node
        // beyond the view distance prunes its whole subtree.
        if distance > view {
            return;
        }
        let key = TerrainLodKey::new(origin, span);
        let previous_lod = previous.get(&key).copied();
        if level > 0 {
            let was_merged = previous_lod.is_some();
            // The distance at which the node's own target LOD reaches
            // level + 1 (one vertex per region edge or coarser).
            let boundary = size * 2f32.powi(level as i32 + 1);
            let merge = if was_merged {
                distance >= boundary * 0.9
            } else {
                distance >= boundary * 1.1
            };
            // Only a fully populated square merges: a mesh stretched over a
            // hole would sample the empty regions as a clamped plateau.
            if merge && occupied.len() as u32 == span * span {
                let target =
                    lod_for_distance(distance, size).clamp(level + 1, level + TERRAIN_MAX_LOD);
                let lod = lod_with_hysteresis(distance, size, previous_lod.unwrap_or(target), 0.1)
                    .clamp(level + 1, level + TERRAIN_MAX_LOD);
                selected.push(TerrainChunkSelection {
                    coord: origin,
                    span,
                    lod,
                    distance_m: distance,
                });
                return;
            }
            let half = 1_i32 << (level - 1);
            for dz in 0..2 {
                for dx in 0..2 {
                    let child = TerrainRegionCoord::new(origin.x + dx * half, origin.z + dz * half);
                    let child_occupied: Vec<TerrainRegionCoord> = occupied
                        .iter()
                        .copied()
                        .filter(|coord| {
                            coord.x >= child.x
                                && coord.x < child.x + half
                                && coord.z >= child.z
                                && coord.z < child.z + half
                        })
                        .collect();
                    self.select_node(
                        child,
                        level - 1,
                        &child_occupied,
                        camera,
                        view,
                        chunk,
                        previous,
                        selected,
                    );
                }
            }
            return;
        }
        let lod = lod_with_hysteresis(distance, chunk, previous_lod.unwrap_or(0), 0.1);
        selected.push(TerrainChunkSelection {
            coord: origin,
            span: 1,
            lod,
            distance_m: distance,
        });
    }
}

impl TerrainComponent {
    /// The `vela://` URI of one region file of this terrain.
    pub fn region_uri(&self, coord: TerrainRegionCoord) -> String {
        format!(
            "{}/{}",
            self.source.trim_end_matches('/'),
            coord.file_name()
        )
    }

    /// Resolves the source directory inside the project sandbox. A read must
    /// exist already; a write only needs its parent to exist.
    fn source_path(
        &self,
        paths: &ProjectPaths,
        for_write: bool,
    ) -> std::io::Result<std::path::PathBuf> {
        let resolved = if for_write {
            paths.resolve_uri_for_write(&self.source)
        } else {
            paths.resolve_uri(&self.source)
        };
        resolved.map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))
    }

    /// Loads every region file this component addresses, plus the grid scale
    /// from `terrain-meta.json`.
    pub fn load_storage(&self, paths: &ProjectPaths) -> std::io::Result<TerrainStorage> {
        TerrainStorage::read_all(&self.source_path(paths, false)?)
    }

    /// Writes every region as its own file under the source directory.
    /// Returns the number of region files written.
    pub fn save_storage(
        &self,
        paths: &ProjectPaths,
        storage: &TerrainStorage,
    ) -> std::io::Result<usize> {
        storage.write_all(&self.source_path(paths, true)?)
    }
}

/// Identifies the current state of a terrain directory cheaply: the number
/// of files, their total byte length and the newest modification time (in
/// nanoseconds since the epoch). Two different fingerprints mean at least
/// one region or the metadata was written, so a cached storage is stale.
pub fn terrain_directory_fingerprint(directory: &Path) -> std::io::Result<(usize, u64, u128)> {
    let mut files = 0;
    let mut bytes = 0_u64;
    let mut newest = 0_u128;
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if !metadata.is_file() {
            continue;
        }
        files += 1;
        bytes += metadata.len();
        if let Ok(modified) = metadata.modified()
            && let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH)
        {
            newest = newest.max(since.as_nanos());
        }
    }
    Ok((files, bytes, newest))
}

/// Encodes a normalised height as 16 bits (clamped, rounded).
pub fn height_to_u16(height: f32) -> u16 {
    let clamped = if height.is_finite() {
        height.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (clamped * u16::MAX as f32).round() as u16
}

/// Decodes a 16-bit height back to normalised `0..=1`.
pub fn u16_to_height(value: u16) -> f32 {
    value as f32 / u16::MAX as f32
}

/// Highest LOD level: the 64-cell chunk edge reduced to one cell.
pub const TERRAIN_MAX_LOD: u32 = 6;

/// Highest level of the terrain quadtree: 2^4 = 16 regions per edge
/// (2048 m at 2 m spacing). Selection starts at this level and refines down
/// to single regions.
pub const TERRAIN_MAX_QUAD_LEVEL: u32 = 4;

/// One LOD mesh of a terrain region in world metres, ready for the renderer
/// to upload. Triangles wind counter-clockwise seen from above; the border
/// carries a downward skirt that hides cracks against a neighbour at a
/// different LOD.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerrainChunkMesh {
    pub lod: u32,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

impl TerrainChunkMesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// The LOD level for a chunk at a distance: one level per doubling of the
/// distance/chunk-size ratio (level 0 up close, capped at
/// [`TERRAIN_MAX_LOD`]).
pub fn lod_for_distance(distance_m: f32, chunk_size_m: f32) -> u32 {
    if !(chunk_size_m.is_finite() && chunk_size_m > 0.0)
        || !(distance_m.is_finite() && distance_m > 0.0)
    {
        return 0;
    }
    ((distance_m / chunk_size_m).log2().floor().max(0.0) as u32).min(TERRAIN_MAX_LOD)
}

/// [`lod_for_distance`] with hysteresis: the previous level is kept until
/// the distance leaves its band by `margin` (0..1), which stops LOD
/// flickering when the camera hovers on a boundary.
pub fn lod_with_hysteresis(distance_m: f32, chunk_size_m: f32, previous: u32, margin: f32) -> u32 {
    let target = lod_for_distance(distance_m, chunk_size_m);
    if target == previous
        || !(chunk_size_m.is_finite() && chunk_size_m > 0.0)
        || !(distance_m.is_finite() && distance_m > 0.0)
    {
        return target;
    }
    let margin = margin.clamp(0.0, 0.5);
    if target < previous {
        // Finer only once clearly inside the near band.
        let boundary = chunk_size_m * 2f32.powi(previous as i32);
        if distance_m < boundary * (1.0 - margin) {
            target
        } else {
            previous
        }
    } else {
        // Coarser only once clearly past the far boundary.
        let boundary = chunk_size_m * 2f32.powi(previous as i32 + 1);
        if distance_m > boundary * (1.0 + margin) {
            target
        } else {
            previous
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cubes-terrain-regions-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sixteen_bit_heights_round_trip_within_one_step() {
        for height in [0.0, 0.25, 0.5, 0.9, 1.0] {
            let decoded = u16_to_height(height_to_u16(height));
            assert!((decoded - height).abs() <= 1.0 / u16::MAX as f32);
        }
        assert_eq!(height_to_u16(-3.0), 0);
        assert_eq!(height_to_u16(9.0), u16::MAX);
        assert_eq!(height_to_u16(f32::NAN), 0);
    }

    #[test]
    fn storage_is_sparse_until_a_vertex_is_touched() {
        let mut storage = TerrainStorage::default();
        assert_eq!(storage.region_count(), 0);
        storage.set_vertex(5, 5, 0.5);
        assert_eq!(storage.region_count(), 1);
        // Another vertex in the same region does not create a region.
        storage.set_vertex(6, 6, 0.6);
        assert_eq!(storage.region_count(), 1);
        // A vertex across the border creates the neighbour.
        storage.set_vertex(TERRAIN_REGION_CELLS as i64 + 1, 0, 0.7);
        assert_eq!(storage.region_count(), 2);
    }

    #[test]
    fn sampling_is_bilinear_and_seamless_across_region_borders() {
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        // A plane rising one unit per vertex along x, spanning two regions.
        for x in 0..(TERRAIN_REGION_CELLS as i64 * 2) {
            for z in 0..=2 {
                storage.set_vertex(x, z, x as f32 / 1000.0);
            }
        }
        // Interior interpolation.
        let mid = storage.sample_height(3.5, 1.0);
        assert!((mid - 0.0035).abs() < 1e-4, "{mid}");
        // Across the shared border at x = 64 the two regions agree exactly.
        let border = storage.sample_height(64.0, 1.0);
        assert!((border - 0.064).abs() < 1e-3, "{border}");
        assert_eq!(storage.region_count(), 2);
        // World height applies the entity transform.
        let world = TerrainStorage::new(1.0, 10.0, -5.0);
        assert_eq!(world.world_height_at(0.0, 0.0), -5.0);
    }

    #[test]
    fn lod_selection_doubles_with_distance_and_is_capped() {
        assert_eq!(lod_for_distance(0.0, 100.0), 0);
        assert_eq!(lod_for_distance(50.0, 100.0), 0);
        assert_eq!(lod_for_distance(100.0, 100.0), 0);
        assert_eq!(lod_for_distance(200.0, 100.0), 1);
        assert_eq!(lod_for_distance(400.0, 100.0), 2);
        assert_eq!(lod_for_distance(1e9, 100.0), TERRAIN_MAX_LOD);
    }

    #[test]
    fn lod_hysteresis_keeps_the_previous_level_near_a_boundary() {
        // The level 1/2 boundary is 400 m for a 100 m chunk.
        assert_eq!(
            lod_with_hysteresis(410.0, 100.0, 1, 0.1),
            1,
            "just past: keep"
        );
        assert_eq!(
            lod_with_hysteresis(450.0, 100.0, 1, 0.1),
            2,
            "clearly past: switch"
        );
        assert_eq!(
            lod_with_hysteresis(395.0, 100.0, 2, 0.1),
            2,
            "just below: keep"
        );
        assert_eq!(
            lod_with_hysteresis(350.0, 100.0, 2, 0.1),
            1,
            "clearly below: switch"
        );
    }

    #[test]
    fn chunk_mesh_topology_normals_and_lod_corners() {
        let mut storage = TerrainStorage::new(2.0, 100.0, -4.0);
        // Only region (0,0)'s own vertices: writing the shared border at 64
        // would create region (1,0) with a single set vertex and the rest of
        // its heights at the sparse 0.0 default.
        for x in 0..TERRAIN_REGION_CELLS as i64 {
            for z in 0..TERRAIN_REGION_CELLS as i64 {
                storage.set_vertex(x, z, 0.5);
            }
        }
        let coord = TerrainRegionCoord::new(0, 0);
        let fine = storage.chunk_mesh(coord, 0).unwrap();
        let side = (TERRAIN_REGION_CELLS + 1) as usize;
        let ring = 4 * TERRAIN_REGION_CELLS as usize;
        assert_eq!(fine.positions.len(), side * side + ring);
        assert_eq!(
            fine.triangle_count(),
            (TERRAIN_REGION_CELLS * TERRAIN_REGION_CELLS) as usize * 2 + ring * 2
        );
        // Flat ground: up normals everywhere, including the outer rim (a
        // missing neighbour clamps to the region's own border vertex instead
        // of the 0.0 fallback), and world height through the transform.
        for row in 1..side - 1 {
            for column in 1..side - 1 {
                let normal = fine.normals[row * side + column];
                assert!((normal[1] - 1.0).abs() < 1e-4, "{normal:?}");
            }
        }
        for index in [0, side - 1, side * (side - 1), side * side - 1] {
            let normal = fine.normals[index];
            assert!(
                (normal[1] - 1.0).abs() < 1e-4,
                "rim {index} tilted: {normal:?}"
            );
        }
        assert!((fine.positions[0][1] - 46.0).abs() < 1e-3);
        // Skirt vertices sit below the surface.
        for index in side * side..fine.positions.len() {
            assert!(fine.positions[index][1] < fine.positions[0][1]);
        }
        // Coarser LODs keep the same corner height (shared vertex grid).
        let coarse = storage.chunk_mesh(coord, 4).unwrap();
        assert_eq!(coarse.positions[0], fine.positions[0]);
        assert!(coarse.triangle_count() < fine.triangle_count());
        assert!(
            storage
                .chunk_mesh(TerrainRegionCoord::new(9, 9), 0)
                .is_none()
        );
    }

    #[test]
    fn sculpt_has_a_smooth_falloff_and_one_stroke_undo() {
        let mut storage = TerrainStorage::new(1.0, 10.0, 0.0);
        let mut edit = TerrainEdit::default();
        let changed = storage.sculpt(10.0, 10.0, 5.0, 2.0, &mut edit);
        assert!(changed > 0);
        assert_eq!(edit.touched(), changed);
        let centre = storage.sample_height(10.0, 10.0);
        assert!((centre - 0.2).abs() < 1e-3, "{centre}"); // 2 m / 10 m scale
        // Smooth falloff: inside the radius but off-centre is lower.
        let off = storage.sample_height(13.0, 10.0);
        assert!(off > 0.0 && off < centre, "{off}");
        // Outside the radius nothing changed.
        assert_eq!(storage.sample_height(20.0, 10.0), 0.0);
        // A second dab in the same stroke keeps the ORIGINAL before value.
        storage.sculpt(10.0, 10.0, 5.0, 2.0, &mut edit);
        assert_eq!(storage.undo_edit(&edit), edit.touched());
        assert_eq!(storage.sample_height(10.0, 10.0), 0.0);
        assert_eq!(storage.region_count(), 1);
    }

    #[test]
    fn chunk_selection_culls_by_distance_and_carries_lod_hysteresis() {
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0); // 64 m chunks
        storage.set_vertex(0, 0, 0.5);
        storage.set_vertex(128, 0, 0.5);
        let none = std::collections::HashMap::new();

        // Camera inside region (0,0): the far region starts at x = 128.
        let near = storage.select_chunks([8.0, 0.0, 10.0], 100.0, &none);
        assert_eq!(near.len(), 1);
        assert_eq!(near[0].coord, TerrainRegionCoord::new(0, 0));
        assert_eq!(near[0].span, 1);
        assert_eq!(near[0].distance_m, 0.0);

        let both = storage.select_chunks([8.0, 0.0, 10.0], 200.0, &none);
        assert_eq!(both.len(), 2);
        assert_eq!(both[1].coord, TerrainRegionCoord::new(2, 0));
        assert!((both[1].distance_m - 120.0).abs() < 1e-3);
        // 120 / 64 = 1.875 -> level 0 without memory.
        assert_eq!(both[1].lod, 0);

        // Hysteresis: carrying level 1 keeps it at 120 m (it only drops
        // below 128 * 0.9 = 115.2), so the level does not flicker.
        let mut previous = std::collections::HashMap::new();
        previous.insert(TerrainLodKey::new(TerrainRegionCoord::new(2, 0), 1), 1);
        let kept = storage.select_chunks([8.0, 0.0, 10.0], 200.0, &previous);
        assert_eq!(kept[1].lod, 1);

        // Distance-only: a camera looking the other way still selects the
        // region (frustum culling belongs to the renderer).
        let behind = storage.select_chunks([-1000.0, 0.0, 0.0], 2000.0, &none);
        assert_eq!(behind.len(), 2);
    }

    #[test]
    fn a_far_fully_populated_square_merges_into_one_quadtree_node() {
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0); // 64 m regions
        // A full 2x2 block of regions.
        for x in [0_i64, 64] {
            for z in [0_i64, 64] {
                storage.set_vertex(x, z, 0.5);
            }
        }
        assert_eq!(storage.region_count(), 4);
        let none = std::collections::HashMap::new();

        // Close to the block nothing merges: four leaves are drawn.
        let near = storage.select_chunks([64.0, 0.0, 64.0], 2000.0, &none);
        assert_eq!(near.len(), 4);
        assert!(near.iter().all(|node| node.span == 1));

        // From ~1.4 km away the 2x2 node is past its merge boundary
        // (128 m * 2^2 = 512 m) and is drawn as ONE coarse node.
        let far = storage.select_chunks([-1000.0, 0.0, -1000.0], 2000.0, &none);
        assert_eq!(far.len(), 1, "{far:?}");
        assert_eq!(far[0].span, 2);
        assert_eq!(far[0].coord, TerrainRegionCoord::new(0, 0));
        assert!(far[0].lod >= 2);

        // A hole keeps the node split: three regions never merge.
        let mut holed = TerrainStorage::new(1.0, 1.0, 0.0);
        for x in [0_i64, 64] {
            holed.set_vertex(x, 0, 0.5);
        }
        holed.set_vertex(0, 64, 0.5);
        let split = holed.select_chunks([-1000.0, 0.0, -1000.0], 2000.0, &none);
        assert!(split.iter().all(|node| node.span == 1), "{split:?}");
        assert_eq!(split.len(), 3);
    }

    #[test]
    fn a_merged_quadtree_node_meshes_the_whole_square() {
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        // A full, flat 2x2 block of regions.
        for x in 0..128 {
            for z in 0..128 {
                storage.set_vertex(x, z, 0.5);
            }
        }
        let node = storage
            .grid_chunk_mesh(TerrainRegionCoord::new(0, 0), 2, 1)
            .unwrap();
        let side = (2 * TERRAIN_REGION_CELLS / 2 + 1) as usize; // 65 at LOD 1
        let ring = 4 * (side - 1);
        assert_eq!(node.lod, 1);
        assert_eq!(node.positions.len(), side * side + ring);
        assert_eq!(
            node.triangle_count(),
            (side - 1) * (side - 1) * 2 + ring * 2
        );
        assert!((node.positions[0][1] - 0.5).abs() < 1e-4);
        assert!((node.normals[0][1] - 1.0).abs() < 1e-4);
        // An empty square has no mesh.
        assert!(
            storage
                .grid_chunk_mesh(TerrainRegionCoord::new(9, 9), 2, 0)
                .is_none()
        );
    }

    #[test]
    fn flatten_moves_towards_a_target_and_undoes() {
        let mut storage = TerrainStorage::new(1.0, 10.0, 0.0);
        for x in 0..8 {
            for z in 0..8 {
                storage.set_vertex(x, z, 0.8);
            }
        }
        let mut edit = TerrainEdit::default();
        let changed = storage.flatten(3.0, 3.0, 4.0, 2.0, 1.0, &mut edit);
        assert!(changed > 0);
        // Target 2 m at height scale 10 = 0.2 normalised at the centre.
        let centre = storage.sample_height(3.0, 3.0);
        assert!((centre - 0.2).abs() < 1e-3, "{centre}");
        // The falloff leaves the rim higher than the centre.
        let rim = storage.sample_height(3.0, 6.5);
        assert!(rim > centre, "rim {rim} vs centre {centre}");
        // Outside the radius nothing changed.
        assert!((storage.sample_height(20.0, 20.0) - 0.0).abs() < 1e-6);
        storage.undo_edit(&edit);
        assert!((storage.sample_height(3.0, 3.0) - 0.8).abs() < 1e-3);
    }

    #[test]
    fn heightmap_round_trips_through_a_png() {
        let dir = temp_dir("heightmap");
        let path = dir.join("map.png");
        // A region's interior: 64 cells. The 65th vertex is the shared
        // border, stored by the next region, so import exactly 64.
        let cells = TERRAIN_REGION_CELLS;
        let mut source = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::new(cells, cells);
        for x in 0..cells {
            for z in 0..cells {
                source.put_pixel(x, z, image::Luma([((x * 500 + z * 7) % 65536) as u16]));
            }
        }
        source.save(&path).unwrap();

        let mut storage = TerrainStorage::new(1.0, 10.0, 0.0);
        assert_eq!(storage.import_heightmap(&path).unwrap(), (cells, cells));
        assert_eq!(storage.region_count(), 1);

        let out = dir.join("out.png");
        // Export spans the whole region including its shared border.
        assert_eq!(
            storage.export_heightmap(&out).unwrap(),
            (cells + 1, cells + 1)
        );
        let decoded = image::open(&out).unwrap().to_luma16();
        for x in 0..cells {
            for z in 0..cells {
                let expected = ((x * 500 + z * 7) % 65536) as u16;
                let actual = decoded.get_pixel(x, z)[0];
                assert!(
                    (actual as i32 - expected as i32).abs() <= 1,
                    "{x},{z}: {actual} vs {expected}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_scene_terrain_component_addresses_region_files_through_vela_uris() {
        let dir = temp_dir("component");
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        let paths = vela_core::ProjectPaths::new(&dir).unwrap();
        let mut storage = TerrainStorage::new(2.0, 100.0, -4.0);
        storage.set_vertex(0, 0, 0.25);
        storage.set_vertex(TERRAIN_REGION_CELLS as i64, 0, 0.75);

        let component = TerrainComponent {
            source: "vela://assets/terrain".to_owned(),
            ..TerrainComponent::default()
        };
        assert_eq!(component.save_storage(&paths, &storage).unwrap(), 2);
        assert_eq!(
            component.region_uri(TerrainRegionCoord::new(1, 0)),
            "vela://assets/terrain/1_0.velaterrain"
        );
        assert_eq!(component.load_storage(&paths).unwrap(), storage);

        // The component survives the scene file round-trip and still finds
        // its region files afterwards.
        let mut scene = crate::Scene::default();
        let id = scene.create_entity("Terrain");
        scene
            .add_component(id, crate::Component::Terrain(component))
            .unwrap();
        let scene_path = dir.join("scenes").join("main.velascene");
        scene.save(&scene_path).unwrap();
        let reloaded = crate::Scene::load(&scene_path).unwrap();
        let Some(crate::Component::Terrain(component)) = reloaded
            .entity(id)
            .unwrap()
            .components
            .get(&crate::ComponentKind::Terrain)
        else {
            panic!("terrain component lost in the scene round-trip");
        };
        assert_eq!(component.load_storage(&paths).unwrap(), storage);

        // A source that escapes the project sandbox is refused.
        let escape = TerrainComponent {
            source: "vela://../outside".to_owned(),
            ..TerrainComponent::default()
        };
        assert!(escape.load_storage(&paths).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_heights_only_region_file_still_loads() {
        let coord = TerrainRegionCoord::new(-2, 3);
        let vertices = (TERRAIN_REGION_VERTICES * TERRAIN_REGION_VERTICES) as usize;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(REGION_MAGIC);
        bytes.extend_from_slice(&1_u32.to_le_bytes());
        bytes.extend_from_slice(&coord.x.to_le_bytes());
        bytes.extend_from_slice(&coord.z.to_le_bytes());
        bytes.extend_from_slice(&TERRAIN_REGION_CELLS.to_le_bytes());
        for index in 0..vertices {
            bytes.extend_from_slice(&((index % 65536) as u16).to_le_bytes());
        }
        let (read, region) = TerrainRegion::decode(&bytes).unwrap();
        assert_eq!(read, coord);
        assert_eq!(region.weights, vec![[255, 0, 0, 0]; vertices]);
        assert!((region.height(1, 0) - u16_to_height(1)).abs() < 1e-6);
        // A truncated or extended file is rejected, never half-read.
        assert!(TerrainRegion::decode(&bytes[..bytes.len() - 2]).is_err());
        let mut extended = bytes.clone();
        extended.push(0);
        assert!(TerrainRegion::decode(&extended).is_err());
    }

    #[test]
    fn painting_layers_normalises_and_undoes() {
        assert_eq!(normalise_layer_weights([0.0; 4]), [255, 0, 0, 0]);
        let bytes = normalise_layer_weights([0.5, 0.5, 0.0, 0.0]);
        assert_eq!(bytes.iter().map(|&b| b as u32).sum::<u32>(), 255);
        assert_eq!(bytes, [128, 127, 0, 0]);

        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        storage.set_vertex(4, 4, 0.5);
        assert_eq!(storage.sample_layers(4.0, 4.0), [1.0, 0.0, 0.0, 0.0]);
        let mut edit = TerrainEdit::default();
        let changed = storage.paint_layer(4.0, 4.0, 3.0, 1, 0.5, &mut edit);
        assert!(changed > 0);
        assert_eq!(edit.touched(), changed);
        let weights = storage.sample_layers(4.0, 4.0);
        // Added 0.5 over the base 1.0: 0.5/1.5 of the vertex is layer 1.
        assert!((weights[1] - 1.0 / 3.0).abs() < 0.02, "{weights:?}");
        assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        // Outside the radius nothing changed.
        assert_eq!(storage.sample_layers(100.0, 100.0), [1.0, 0.0, 0.0, 0.0]);
        // Undo restores the base layer.
        storage.undo_edit(&edit);
        assert_eq!(storage.sample_layers(4.0, 4.0), [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn the_layer_image_maps_regions_into_the_shader_domain() {
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        storage.set_vertex(0, 0, 0.5);
        let mut edit = TerrainEdit::default();
        assert!(storage.paint_layer(0.0, 0.0, 64.0, 1, 1.0, &mut edit) > 0);
        let (width, height, pixels) = storage.layer_image(256).unwrap();
        assert_eq!((width, height), (256, 256));
        // World (0,0) is the centre of the shader's 1000 m domain.
        let index = ((128 * 256 + 128) * 4) as usize;
        assert!(pixels[index] > 60, "layer 1 painted: {}", pixels[index]);
        assert_eq!(pixels[index + 1], 0);
        // Outside every region stays on the base layer, opaque.
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[3], 255);

        let (minimum, maximum) = storage.bounds_m().unwrap();
        assert_eq!(minimum[0], 0.0);
        assert_eq!(maximum[0], 64.0);
        assert_eq!(minimum[1], 0.0);
        assert_eq!(maximum[1], 1.0);
        assert!(TerrainStorage::default().bounds_m().is_none());
        assert!(TerrainStorage::default().layer_image(64).is_none());
    }

    #[test]
    fn the_layer_image_paints_regions_off_the_first_row() {
        // The image is filled region by region: a region at (1, 1) must be
        // painted too, not only the ones on row zero.
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        storage.set_vertex(70, 70, 0.5);
        let mut edit = TerrainEdit::default();
        assert!(storage.paint_layer(70.0, 70.0, 8.0, 1, 1.0, &mut edit) > 0);
        let (_, _, pixels) = storage.layer_image(256).unwrap();
        // World (70,70) -> uv (0.57,0.57) -> texel (145,145).
        let index = ((145 * 256 + 145) * 4) as usize;
        assert!(
            pixels[index] > 60,
            "region (1,1) was not painted: {}",
            pixels[index]
        );
    }

    #[test]
    fn region_files_round_trip_and_reject_corruption() {
        let dir = temp_dir("persist");
        let mut storage = TerrainStorage::new(2.0, 100.0, -4.0);
        storage.set_vertex(0, 0, 0.1);
        storage.set_vertex(TERRAIN_REGION_CELLS as i64, 0, 0.9);
        assert_eq!(storage.write_all(&dir).unwrap(), 2);
        let loaded = TerrainStorage::read_all(&dir).unwrap();
        assert_eq!(loaded.region_count(), 2);
        assert!((loaded.sample_height(0.0, 0.0) - 0.1).abs() < 1e-3);
        assert!((loaded.sample_height(128.0, 0.0) - 0.9).abs() < 1e-3);
        assert_eq!(loaded, storage);
        // Authored ground is distinguishable from the implicit flat zero.
        assert!(loaded.covers(0.0, 0.0));
        assert!(loaded.covers(128.0, 0.0));
        assert!(!loaded.covers(100_000.0, 0.0));
        assert!(!loaded.covers(f32::NAN, 0.0));

        // A corrupted file is an error, not silently zeroed terrain.
        let coord = TerrainRegionCoord::new(0, 0);
        std::fs::write(dir.join(coord.file_name()), b"not a region").unwrap();
        assert!(TerrainStorage::read_all(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
