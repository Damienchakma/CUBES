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

/// Cells per region edge. A region stores `CELLS + 1` vertices per edge
/// (the shared border with its neighbours).
pub const TERRAIN_REGION_CELLS: u32 = 64;
/// Vertices per region edge.
pub const TERRAIN_REGION_VERTICES: u32 = TERRAIN_REGION_CELLS + 1;

/// File magic + version for one region file.
const REGION_MAGIC: &[u8; 6] = b"CUBTR1";
const REGION_VERSION: u32 = 1;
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

/// One square terrain region: `(CELLS + 1)^2` normalised heights,
/// row-major (`row * VERTICES + column`, row = z).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainRegion {
    pub heights: Vec<u16>,
}

impl Default for TerrainRegion {
    fn default() -> Self {
        Self {
            heights: vec![0; (TERRAIN_REGION_VERTICES * TERRAIN_REGION_VERTICES) as usize],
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

    /// Exact serialized size of one region file.
    pub const fn byte_len() -> usize {
        REGION_MAGIC.len()
            + 4 // version
            + 4 // coord x
            + 4 // coord z
            + 4 // resolution
            + (TERRAIN_REGION_VERTICES * TERRAIN_REGION_VERTICES) as usize * 2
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
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<(TerrainRegionCoord, Self), String> {
        if bytes.len() != Self::byte_len() {
            return Err(format!(
                "terrain region has {} bytes, expected {}",
                bytes.len(),
                Self::byte_len()
            ));
        }
        if &bytes[0..6] != REGION_MAGIC {
            return Err("not a CUBES terrain region (bad magic)".to_owned());
        }
        let mut cursor = 6;
        let read_u32 = |bytes: &[u8], cursor: &mut usize| -> u32 {
            let value = u32::from_le_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap());
            *cursor += 4;
            value
        };
        let version = read_u32(bytes, &mut cursor);
        if version != REGION_VERSION {
            return Err(format!("unsupported terrain region version {version}"));
        }
        let x = read_u32(bytes, &mut cursor) as i32;
        let z = read_u32(bytes, &mut cursor) as i32;
        let cells = read_u32(bytes, &mut cursor);
        if cells != TERRAIN_REGION_CELLS {
            return Err(format!(
                "terrain region has {cells} cells, this build supports {TERRAIN_REGION_CELLS}"
            ));
        }
        let mut heights =
            Vec::with_capacity((TERRAIN_REGION_VERTICES * TERRAIN_REGION_VERTICES) as usize);
        while cursor + 2 <= bytes.len() {
            heights.push(u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]));
            cursor += 2;
        }
        Ok((TerrainRegionCoord::new(x, z), Self { heights }))
    }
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

        // A corrupted file is an error, not silently zeroed terrain.
        let coord = TerrainRegionCoord::new(0, 0);
        std::fs::write(dir.join(coord.file_name()), b"not a region").unwrap();
        assert!(TerrainStorage::read_all(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
