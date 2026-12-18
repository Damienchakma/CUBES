//! Camera-driven terrain chunk streaming for the realtime hosts.
//!
//! A scene `Terrain` component addresses a directory of region files through
//! `vela://`; this module turns the regions around a camera into drawable
//! chunk meshes: it loads the storage once, selects the chunks by distance
//! with a per-chunk LOD (hysteresis carried across frames), builds one mesh
//! per chunk and LOD, and keeps the resident set bounded by evicting the
//! chunks that have not been drawn for the longest time.
//!
//! The chunk meshes ride the ordinary asset-mesh path (each chunk is one
//! `MeshKey::Asset`), so the scene pass, the shadow cascades and the material
//! system draw terrain exactly like any other mesh - there is no parallel
//! terrain pipeline. Chunk geometry is in world metres, so its instance model
//! is the identity.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use glam::{Mat4, Vec3};
use vela_core::ProjectPaths;
use vela_scene::{
    MaterialComponent, TerrainChunkMesh, TerrainLodKey, TerrainRegion, TerrainRegionCoord,
    TerrainStorage, terrain_directory_fingerprint,
};

use crate::{MaterialTextures, MeshData, RenderInstance, is_visible};

/// Uploaded chunk meshes kept per terrain source before the least recently
/// used ones are evicted.
pub const DEFAULT_RESIDENT_CHUNKS: usize = 512;

/// How often the source directory is checked for external edits.
pub const DEFAULT_RELOAD_INTERVAL: Duration = Duration::from_secs(1);

/// One chunk to draw this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainChunkDraw {
    /// Asset-mesh key of the chunk: source, region, LOD and content hash.
    pub key: String,
    /// World-space bounding sphere, for the host's culling.
    pub center: Vec3,
    pub radius: f32,
    pub lod: u32,
    /// Terrain band normalisation: (base height, height range) of the
    /// source's relief, so the shader's paint bands read the real height.
    pub bands: [f32; 2],
    /// The material splat texture of the source, when its layers were
    /// painted: the host binds it to the chunk's material.
    pub splat_key: Option<String>,
}

/// A generated splat texture of a terrain's material layers, to upload and
/// bind to its chunks.
pub struct TerrainSplatUpload {
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A chunk mesh generated this frame that still has to be uploaded.
pub struct TerrainMeshUpload {
    pub key: String,
    pub data: MeshData,
}

/// What one terrain source contributes to one frame.
#[derive(Default)]
pub struct TerrainFrame {
    pub chunks: Vec<TerrainChunkDraw>,
    pub uploads: Vec<TerrainMeshUpload>,
    /// A regenerated material splat texture, when the painted layers changed.
    pub splat: Option<TerrainSplatUpload>,
    /// Resident chunk meshes that were evicted and must be dropped from the
    /// renderer before the frame is drawn.
    pub evicted: Vec<String>,
    /// A load error, returned once per failure instead of every frame.
    pub error: Option<String>,
}

/// The cheap identity of a terrain directory at load time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DirectoryStamp {
    files: usize,
    bytes: u64,
    newest: u128,
}

impl DirectoryStamp {
    fn of(directory: &std::path::Path) -> Option<Self> {
        let (files, bytes, newest) = terrain_directory_fingerprint(directory).ok()?;
        Some(Self {
            files,
            bytes,
            newest,
        })
    }
}

struct ResidentChunk {
    last_frame: u64,
    center: Vec3,
    radius: f32,
}

struct SourceEntry {
    /// Where the regions were read from, when they came from the project.
    directory: Option<PathBuf>,
    /// The storage read from disk; `None` for a source provided by a host
    /// through [`TerrainChunkStreamer::select_with_storage`].
    storage: Option<TerrainStorage>,
    /// Hash of each region's heights, so a chunk's mesh key changes when its
    /// own region or one of its eight neighbours (sampled across the border)
    /// is edited.
    region_hashes: BTreeMap<TerrainRegionCoord, u64>,
    /// Hash of each region's material layer weights, for the splat texture.
    layer_hashes: BTreeMap<TerrainRegionCoord, u64>,
    /// The combined layer hash the current splat texture was made from.
    splat_hash: u64,
    /// The splat texture key the chunks bind, when layers were painted.
    splat_key: Option<String>,
    previous_lod: HashMap<TerrainLodKey, u32>,
    resident: HashMap<String, ResidentChunk>,
    frame: u64,
    stamp: Option<DirectoryStamp>,
    checked_at: Instant,
    /// The host's content revision of a provided storage.
    revision: u64,
}

impl SourceEntry {
    fn detached() -> Self {
        Self {
            directory: None,
            storage: None,
            region_hashes: BTreeMap::new(),
            layer_hashes: BTreeMap::new(),
            splat_hash: 0,
            splat_key: None,
            previous_lod: HashMap::new(),
            resident: HashMap::new(),
            frame: 0,
            stamp: None,
            checked_at: Instant::now(),
            // The next provided storage always hashes its regions.
            revision: u64::MAX,
        }
    }
}

struct FailedSource {
    error: String,
    reported: bool,
    last_try: Instant,
}

/// The terrain chunk streamer shared by the editor viewport and the runtime.
pub struct TerrainChunkStreamer {
    sources: HashMap<String, SourceEntry>,
    failed: HashMap<String, FailedSource>,
    budget: usize,
    reload_interval: Duration,
}

impl Default for TerrainChunkStreamer {
    fn default() -> Self {
        Self {
            sources: HashMap::new(),
            failed: HashMap::new(),
            budget: DEFAULT_RESIDENT_CHUNKS,
            reload_interval: DEFAULT_RELOAD_INTERVAL,
        }
    }
}

impl TerrainChunkStreamer {
    pub fn new() -> Self {
        Self::default()
    }

    /// A streamer with a custom residency budget (tests use a tiny one).
    pub fn with_budget(budget: usize) -> Self {
        Self {
            budget,
            ..Self::default()
        }
    }

    /// A streamer that re-checks its source directories on every frame
    /// (tests; the realtime default is once per second).
    pub fn with_reload_interval(interval: Duration) -> Self {
        Self {
            reload_interval: interval,
            ..Self::default()
        }
    }

    /// Forgets one source, so the next select loads it again from disk.
    pub fn reload(&mut self, source: &str) {
        self.sources.remove(source);
        self.failed.remove(source);
    }

    /// Forgets every source (project change / manual rescan).
    pub fn clear(&mut self) {
        self.sources.clear();
        self.failed.clear();
    }

    /// The number of sources currently loaded.
    pub fn loaded_sources(&self) -> usize {
        self.sources.len()
    }

    /// The number of resident chunk meshes of one source.
    pub fn resident_chunks(&self, source: &str) -> usize {
        self.sources
            .get(source)
            .map(|entry| entry.resident.len())
            .unwrap_or(0)
    }

    fn load(paths: &ProjectPaths, source: &str) -> Result<SourceEntry, String> {
        let directory = paths
            .resolve_uri(source)
            .map_err(|error| error.to_string())?;
        let storage = TerrainStorage::read_all(&directory).map_err(|error| error.to_string())?;
        let stamp = DirectoryStamp::of(&directory).unwrap_or(DirectoryStamp {
            files: 0,
            bytes: 0,
            newest: 0,
        });
        let (region_hashes, layer_hashes) = hash_regions(&storage);
        Ok(SourceEntry {
            region_hashes,
            layer_hashes,
            splat_hash: 0,
            splat_key: None,
            directory: Some(directory),
            storage: Some(storage),
            previous_lod: HashMap::new(),
            resident: HashMap::new(),
            frame: 0,
            stamp: Some(stamp),
            checked_at: Instant::now(),
            revision: u64::MAX,
        })
    }

    /// Selects, meshes and caches the chunks of one terrain source for a
    /// camera, reading the source from the project when it is not loaded yet.
    /// `forward` must be a unit vector. The returned uploads must be given to
    /// the renderer before the frame is drawn, and the evicted keys dropped
    /// from it.
    pub fn select(
        &mut self,
        paths: &ProjectPaths,
        source: &str,
        camera_position: Vec3,
        forward: Vec3,
        view_distance: f32,
    ) -> TerrainFrame {
        if !self.sources.contains_key(source) {
            if let Some(failed) = self.failed.get_mut(source) {
                if failed.last_try.elapsed() < self.reload_interval {
                    return TerrainFrame::default();
                }
                let error = failed.error.clone();
                let reported = failed.reported;
                self.failed.remove(source);
                return match Self::load(paths, source) {
                    Ok(entry) => {
                        self.sources.insert(source.to_owned(), entry);
                        self.select_loaded(source, camera_position, forward, view_distance, false)
                    }
                    Err(retry_error) => {
                        let reported = reported || error == retry_error;
                        self.failed.insert(
                            source.to_owned(),
                            FailedSource {
                                error: retry_error.clone(),
                                reported,
                                last_try: Instant::now(),
                            },
                        );
                        if reported {
                            TerrainFrame::default()
                        } else {
                            TerrainFrame {
                                error: Some(retry_error),
                                ..TerrainFrame::default()
                            }
                        }
                    }
                };
            }
            match Self::load(paths, source) {
                Ok(entry) => {
                    self.sources.insert(source.to_owned(), entry);
                }
                Err(error) => {
                    self.failed.insert(
                        source.to_owned(),
                        FailedSource {
                            error: error.clone(),
                            reported: true,
                            last_try: Instant::now(),
                        },
                    );
                    return TerrainFrame {
                        error: Some(error),
                        ..TerrainFrame::default()
                    };
                }
            }
        }
        // The source may exist detached, provided by `select_with_storage`
        // first (the editor does both through the same streamer).
        if self
            .sources
            .get(source)
            .is_some_and(|entry| entry.storage.is_none())
        {
            match Self::load(paths, source) {
                Ok(loaded) => {
                    self.sources.insert(source.to_owned(), loaded);
                }
                Err(error) => {
                    self.sources.remove(source);
                    return TerrainFrame {
                        error: Some(error),
                        ..TerrainFrame::default()
                    };
                }
            }
        }
        self.select_loaded(source, camera_position, forward, view_distance, true)
    }

    /// Selects the chunks of a storage the caller owns instead of one read
    /// from disk: the editor's live terrain while it is being sculpted.
    ///
    /// `revision` must change whenever the storage changes. A changed
    /// revision rehashes the regions, so edited chunks get new mesh keys and
    /// rebuild while untouched ones stay resident.
    pub fn select_with_storage(
        &mut self,
        source: &str,
        storage: &TerrainStorage,
        revision: u64,
        camera_position: Vec3,
        forward: Vec3,
        view_distance: f32,
    ) -> TerrainFrame {
        let budget = self.budget;
        let entry = self
            .sources
            .entry(source.to_owned())
            .or_insert_with(SourceEntry::detached);
        if entry.revision != revision {
            entry.revision = revision;
            let (heights, layers) = hash_regions(storage);
            entry.region_hashes = heights;
            entry.layer_hashes = layers;
        }
        entry.frame += 1;
        let splat = refresh_splat(
            storage,
            &entry.layer_hashes,
            &mut entry.splat_hash,
            &mut entry.splat_key,
            source,
        );
        let (chunks, uploads, evicted) = select_core(
            storage,
            &entry.region_hashes,
            entry.splat_key.as_deref(),
            &mut entry.previous_lod,
            &mut entry.resident,
            entry.frame,
            budget,
            camera_position,
            forward,
            view_distance,
            source,
        );
        TerrainFrame {
            chunks,
            uploads,
            splat,
            evicted,
            error: None,
        }
    }

    fn select_loaded(
        &mut self,
        source: &str,
        camera_position: Vec3,
        forward: Vec3,
        view_distance: f32,
        check_reload: bool,
    ) -> TerrainFrame {
        let budget = self.budget;
        let reload_interval = self.reload_interval;
        let entry = self
            .sources
            .get_mut(source)
            .expect("select_loaded is called with a loaded source");
        entry.frame += 1;
        let frame_number = entry.frame;

        let mut error = None;
        if check_reload && entry.checked_at.elapsed() >= reload_interval {
            entry.checked_at = Instant::now();
            let before = entry.stamp;
            let directory = entry.directory.clone();
            if let Some(directory) = directory
                && let Some(stamp) = DirectoryStamp::of(&directory)
                && Some(stamp) != before
            {
                match TerrainStorage::read_all(&directory) {
                    Ok(storage) => {
                        let (heights, layers) = hash_regions(&storage);
                        entry.region_hashes = heights;
                        entry.layer_hashes = layers;
                        entry.storage = Some(storage);
                        entry.stamp = Some(stamp);
                    }
                    Err(io_error) => {
                        // A half-written directory keeps the last good
                        // storage; the next check tries again.
                        error = Some(format!("{source}: {io_error}"));
                    }
                }
            }
        }

        let storage = entry
            .storage
            .as_ref()
            .expect("a source reaching select_loaded has a storage");
        let splat = refresh_splat(
            storage,
            &entry.layer_hashes,
            &mut entry.splat_hash,
            &mut entry.splat_key,
            source,
        );
        let (chunks, uploads, evicted) = select_core(
            storage,
            &entry.region_hashes,
            entry.splat_key.as_deref(),
            &mut entry.previous_lod,
            &mut entry.resident,
            frame_number,
            budget,
            camera_position,
            forward,
            view_distance,
            source,
        );
        TerrainFrame {
            chunks,
            uploads,
            splat,
            evicted,
            error,
        }
    }
}

/// The selection, meshing and residency step shared by the disk-backed and
/// the host-provided storage paths.
#[allow(clippy::too_many_arguments)]
fn select_core(
    storage: &TerrainStorage,
    region_hashes: &BTreeMap<TerrainRegionCoord, u64>,
    splat_key: Option<&str>,
    previous_lod: &mut HashMap<TerrainLodKey, u32>,
    resident: &mut HashMap<String, ResidentChunk>,
    frame_number: u64,
    budget: usize,
    camera_position: Vec3,
    forward: Vec3,
    view_distance: f32,
    source: &str,
) -> (Vec<TerrainChunkDraw>, Vec<TerrainMeshUpload>, Vec<String>) {
    let selections = storage.select_chunks(camera_position.to_array(), view_distance, previous_lod);
    previous_lod.clear();
    for selection in &selections {
        previous_lod.insert(
            TerrainLodKey::new(selection.coord, selection.span),
            selection.lod,
        );
    }

    let mut chunks = Vec::new();
    let mut uploads = Vec::new();
    let bands = [storage.translation_y, storage.height_scale_m];
    for selection in selections {
        let coord = selection.coord;
        let span = selection.span;
        let lod = selection.lod;
        let hash = rect_hash(region_hashes, coord, span);
        let key = format!(
            "terrain-chunk/{source}/{}_{}_s{span}/lod{lod}/{hash:016x}",
            coord.x, coord.z
        );
        if let Some(chunk) = resident.get_mut(&key) {
            chunk.last_frame = frame_number;
            if is_visible(
                chunk.center - camera_position,
                forward,
                chunk.radius,
                view_distance,
            ) {
                chunks.push(TerrainChunkDraw {
                    key,
                    center: chunk.center,
                    radius: chunk.radius,
                    lod,
                    bands,
                    splat_key: splat_key.map(str::to_owned),
                });
            }
            continue;
        }
        let Some(mesh) = storage.grid_chunk_mesh(coord, span, lod) else {
            continue;
        };
        let (center, radius) = mesh_bounds(&mesh);
        if !is_visible(center - camera_position, forward, radius, view_distance) {
            // Not drawn this frame: do not pay for the upload yet.
            continue;
        }
        resident.insert(
            key.clone(),
            ResidentChunk {
                last_frame: frame_number,
                center,
                radius,
            },
        );
        uploads.push(TerrainMeshUpload {
            key: key.clone(),
            data: MeshData::from_terrain_chunk(&mesh),
        });
        chunks.push(TerrainChunkDraw {
            key,
            center,
            radius,
            lod,
            bands,
            splat_key: splat_key.map(str::to_owned),
        });
    }

    // Content changes make new keys; the old ones stay resident until the
    // budget pushes the least recently drawn of them out.
    let mut evicted = Vec::new();
    if resident.len() > budget {
        let mut stale: Vec<(u64, String)> = resident
            .iter()
            .filter(|(_, chunk)| chunk.last_frame < frame_number)
            .map(|(key, chunk)| (chunk.last_frame, key.clone()))
            .collect();
        stale.sort();
        let excess = resident.len() - budget;
        for (_, key) in stale.into_iter().take(excess) {
            resident.remove(&key);
            evicted.push(key);
        }
    }
    (chunks, uploads, evicted)
}

/// How wide the generated material splat texture is, in texels over the
/// shader's fixed 1000 m domain. 512 gives about 2 m per texel: enough to
/// read painted layers while staying cheap to regenerate after a stroke.
pub const TERRAIN_SPLAT_RESOLUTION: u32 = 512;

/// Regenerates a terrain's material splat texture when its painted layers
/// changed, and remembers the key. Returns the image to upload.
fn refresh_splat(
    storage: &TerrainStorage,
    layer_hashes: &BTreeMap<TerrainRegionCoord, u64>,
    splat_hash: &mut u64,
    splat_key: &mut Option<String>,
    source: &str,
) -> Option<TerrainSplatUpload> {
    let layer_key = combined_hash(layer_hashes);
    if *splat_hash == layer_key {
        return None;
    }
    *splat_hash = layer_key;
    let (width, height, rgba) = storage.layer_image(TERRAIN_SPLAT_RESOLUTION)?;
    let key = format!("terrain-splat/{source}/{layer_key:016x}");
    *splat_key = Some(key.clone());
    Some(TerrainSplatUpload {
        key,
        width,
        height,
        rgba,
    })
}

/// FNV-1a over one region's 16-bit heights.
fn height_hash(region: &TerrainRegion) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &height in &region.heights {
        hash ^= height as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// FNV-1a over one region's material layer weights.
fn layer_hash(region: &TerrainRegion) -> u64 {
    let mut hash = 0x8422_2325_cbf2_9ce4_u64;
    for weight in &region.weights {
        hash ^= u32::from_le_bytes(*weight) as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

type RegionHashes = (
    BTreeMap<TerrainRegionCoord, u64>,
    BTreeMap<TerrainRegionCoord, u64>,
);

fn hash_regions(storage: &TerrainStorage) -> RegionHashes {
    let mut heights = BTreeMap::new();
    let mut layers = BTreeMap::new();
    for (&coord, region) in storage.regions() {
        heights.insert(coord, height_hash(region));
        layers.insert(coord, layer_hash(region));
    }
    (heights, layers)
}

/// One order-stable number for a set of region hashes.
fn combined_hash(hashes: &BTreeMap<TerrainRegionCoord, u64>) -> u64 {
    let mut hash = 0x9e37_79b9_7f4a_7c15_u64;
    for (coord, value) in hashes {
        hash ^= coord.x as u32 as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        hash ^= coord.z as u32 as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        hash ^= *value;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The hash of a node's regions and the ring around them: the mesh of a
/// chunk samples across its border, so an edit next door changes it too.
fn rect_hash(
    hashes: &BTreeMap<TerrainRegionCoord, u64>,
    origin: TerrainRegionCoord,
    span: u32,
) -> u64 {
    let mut hash = 0x9e37_79b9_7f4a_7c15_u64;
    let span = span as i32;
    for dz in -1..=span {
        for dx in -1..=span {
            let neighbour = hashes
                .get(&TerrainRegionCoord::new(origin.x + dx, origin.z + dz))
                .copied()
                .unwrap_or(0);
            hash ^= neighbour;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

fn mesh_bounds(mesh: &TerrainChunkMesh) -> (Vec3, f32) {
    let mut minimum = Vec3::splat(f32::INFINITY);
    let mut maximum = Vec3::splat(f32::NEG_INFINITY);
    for position in &mesh.positions {
        let point = Vec3::from_array(*position);
        minimum = minimum.min(point);
        maximum = maximum.max(point);
    }
    if !minimum.is_finite() || !maximum.is_finite() {
        return (Vec3::ZERO, 0.0);
    }
    (
        (minimum + maximum) * 0.5,
        (maximum - minimum).length() * 0.5,
    )
}

/// The scene instance of one terrain chunk: identity model (the geometry is
/// already in world metres), the entity's material, painted as terrain.
pub fn terrain_render_instance(
    draw: &TerrainChunkDraw,
    material: &MaterialComponent,
    cast_shadow: bool,
) -> RenderInstance {
    RenderInstance {
        asset: Some(draw.key.clone()),
        model: Mat4::IDENTITY,
        texture: material.base_color_texture.clone(),
        base_color: material.base_color,
        metallic: material.metallic,
        roughness: material.roughness,
        cast_shadow,
        maps: MaterialTextures {
            base_color: material.base_color_texture.clone(),
            normal: material.normal_texture.clone(),
            metallic_roughness: material.metallic_roughness_texture.clone(),
            occlusion: material.occlusion_texture.clone(),
            emissive: material.emissive_texture.clone(),
            // A painted terrain's generated splat wins over an authored one.
            splat: draw
                .splat_key
                .clone()
                .or_else(|| material.splat_texture.clone()),
            layer1: material.layer1_texture.clone(),
            layer2: material.layer2_texture.clone(),
            layer3: material.layer3_texture.clone(),
        },
        emissive_factor: material.emissive_factor,
        splat_blend: draw.splat_key.is_some() || material.splat_texture.is_some(),
        alpha_cutout: material.alpha_cutout,
        alpha_threshold: material.alpha_threshold,
        // The geometry IS terrain: band it by slope and height even when the
        // shared material did not opt in. The bands use the terrain's own
        // relief instead of the legacy model-derived sheet height.
        terrain_paint: true,
        terrain_bands: draw.bands,
        ..RenderInstance::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vela_scene::TerrainComponent;

    fn temp_project(label: &str) -> (PathBuf, ProjectPaths) {
        let dir = std::env::temp_dir().join(format!(
            "cubes-terrain-stream-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        let paths = ProjectPaths::new(&dir).unwrap();
        (dir, paths)
    }

    fn store(paths: &ProjectPaths, source: &str, storage: &TerrainStorage) {
        TerrainComponent {
            source: source.to_owned(),
            ..TerrainComponent::default()
        }
        .save_storage(paths, storage)
        .unwrap();
    }

    #[test]
    fn streams_each_chunk_once_and_reuses_its_key() {
        let (dir, paths) = temp_project("reuse");
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0); // 64 m chunks
        storage.set_vertex(10, 10, 0.4);
        storage.set_vertex(70, 10, 0.6);
        store(&paths, "vela://assets/terrain", &storage);

        let mut streamer = TerrainChunkStreamer::new();
        let camera = Vec3::new(8.0, 0.0, 10.0);
        let first = streamer.select(&paths, "vela://assets/terrain", camera, Vec3::NEG_Z, 500.0);
        assert!(first.error.is_none(), "{:?}", first.error);
        assert_eq!(first.chunks.len(), 2);
        assert_eq!(first.uploads.len(), 2);
        assert_eq!(streamer.resident_chunks("vela://assets/terrain"), 2);
        assert_eq!(streamer.loaded_sources(), 1);

        // The next frame draws the same chunks from the resident set: no new
        // meshes, no uploads, the same keys.
        let second = streamer.select(&paths, "vela://assets/terrain", camera, Vec3::NEG_Z, 500.0);
        assert!(second.uploads.is_empty());
        assert_eq!(
            second
                .chunks
                .iter()
                .map(|chunk| &chunk.key)
                .collect::<Vec<_>>(),
            first
                .chunks
                .iter()
                .map(|chunk| &chunk.key)
                .collect::<Vec<_>>()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_source_reports_once_and_recovers_after_reload() {
        let (dir, paths) = temp_project("missing");
        let mut streamer = TerrainChunkStreamer::new();
        let first = streamer.select(
            &paths,
            "vela://assets/nowhere",
            Vec3::ZERO,
            Vec3::NEG_Z,
            500.0,
        );
        assert!(first.error.is_some());
        // No repeated error while the retry interval has not elapsed.
        let second = streamer.select(
            &paths,
            "vela://assets/nowhere",
            Vec3::ZERO,
            Vec3::NEG_Z,
            500.0,
        );
        assert!(second.error.is_none());
        // Once the directory exists, an explicit reload picks it up.
        let mut storage = TerrainStorage::default();
        storage.set_vertex(0, 0, 0.5);
        store(&paths, "vela://assets/nowhere", &storage);
        streamer.reload("vela://assets/nowhere");
        let recovered = streamer.select(
            &paths,
            "vela://assets/nowhere",
            Vec3::ZERO,
            Vec3::NEG_Z,
            500.0,
        );
        assert!(recovered.error.is_none());
        assert_eq!(recovered.chunks.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn evicts_the_least_recently_drawn_chunks_over_the_budget() {
        let (dir, paths) = temp_project("evict");
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        storage.set_vertex(10, 10, 0.4);
        storage.set_vertex(650, 10, 0.6);
        store(&paths, "vela://assets/terrain", &storage);

        let mut streamer = TerrainChunkStreamer::with_budget(1);
        // Looking -X from the origin draws only the near region.
        let first = streamer.select(
            &paths,
            "vela://assets/terrain",
            Vec3::new(8.0, 0.0, 10.0),
            Vec3::NEG_X,
            2000.0,
        );
        assert_eq!(first.chunks.len(), 1);
        assert!(first.evicted.is_empty());
        assert_eq!(streamer.resident_chunks("vela://assets/terrain"), 1);
        let near_key = first.chunks[0].key.clone();

        // Looking +X from the far region draws it instead; the near chunk is
        // no longer selected and is evicted to stay inside the budget.
        let second = streamer.select(
            &paths,
            "vela://assets/terrain",
            Vec3::new(648.0, 0.0, 10.0),
            Vec3::X,
            2000.0,
        );
        assert_eq!(second.chunks.len(), 1);
        assert_eq!(second.evicted, vec![near_key]);
        assert_eq!(streamer.resident_chunks("vela://assets/terrain"), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_edited_region_yields_a_new_chunk_key() {
        let (dir, paths) = temp_project("reload");
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        storage.set_vertex(10, 10, 0.4);
        store(&paths, "vela://assets/terrain", &storage);

        let mut streamer = TerrainChunkStreamer::with_reload_interval(Duration::ZERO);
        let camera = Vec3::new(8.0, 0.0, 10.0);
        let first = streamer.select(&paths, "vela://assets/terrain", camera, Vec3::NEG_Z, 500.0);
        let first_key = first.chunks[0].key.clone();

        // Raise the region and write it again, as a sculpt would.
        storage.sculpt(10.0, 10.0, 5.0, 2.0, &mut Default::default());
        store(&paths, "vela://assets/terrain", &storage);
        let second = streamer.select(&paths, "vela://assets/terrain", camera, Vec3::NEG_Z, 500.0);
        assert_eq!(second.chunks.len(), 1);
        assert_ne!(second.chunks[0].key, first_key, "the edit was not noticed");
        assert_eq!(second.uploads.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_lod_grows_with_the_distance_to_the_chunk() {
        let (dir, paths) = temp_project("lod");
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0); // 64 m chunks
        storage.set_vertex(10, 10, 0.5);
        storage.set_vertex(-330, -330, 0.5);
        store(&paths, "vela://assets/terrain", &storage);

        let mut streamer = TerrainChunkStreamer::new();
        // Looking -Z from the origin: region 0 is at the camera, region
        // (-6,-6) (x/z = -384..-320) is about 500 m ahead.
        let frame = streamer.select(
            &paths,
            "vela://assets/terrain",
            Vec3::ZERO,
            Vec3::NEG_Z,
            5000.0,
        );
        let near = frame
            .chunks
            .iter()
            .find(|chunk| chunk.center.z > -64.0)
            .expect("near chunk");
        let far = frame
            .chunks
            .iter()
            .find(|chunk| chunk.center.z < -300.0)
            .expect("far chunk");
        assert_eq!(near.lod, 0, "the chunk under the camera is full detail");
        assert!(
            far.lod >= 2,
            "a 320 m chunk should be coarse, got {}",
            far.lod
        );
        assert_eq!(far.bands, [0.0, 1.0], "bands carry the source relief");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_provided_storage_streams_without_files_and_follows_its_revision() {
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        storage.set_vertex(10, 10, 0.4);
        let mut streamer = TerrainChunkStreamer::new();
        let camera = Vec3::new(8.0, 0.0, 10.0);
        let first =
            streamer.select_with_storage("vela://live", &storage, 1, camera, Vec3::NEG_Z, 500.0);
        assert!(first.error.is_none());
        assert_eq!(first.chunks.len(), 1);
        assert_eq!(first.uploads.len(), 1);

        // The same revision reuses the resident mesh.
        let second =
            streamer.select_with_storage("vela://live", &storage, 1, camera, Vec3::NEG_Z, 500.0);
        assert!(second.uploads.is_empty());
        assert_eq!(second.chunks[0].key, first.chunks[0].key);

        // An edit under a new revision rehashes the regions and rebuilds.
        storage.sculpt(10.0, 10.0, 5.0, 2.0, &mut Default::default());
        let third =
            streamer.select_with_storage("vela://live", &storage, 2, camera, Vec3::NEG_Z, 500.0);
        assert_eq!(third.chunks.len(), 1);
        assert_ne!(third.chunks[0].key, first.chunks[0].key);
        assert_eq!(third.uploads.len(), 1);
    }

    #[test]
    fn painted_layers_generate_one_splat_texture_per_change() {
        let mut storage = TerrainStorage::new(1.0, 1.0, 0.0);
        storage.set_vertex(4, 4, 0.5);
        let mut streamer = TerrainChunkStreamer::new();
        let camera = Vec3::new(4.0, 0.0, 4.0);
        // The first selection makes the initial splat from the base layers.
        let first =
            streamer.select_with_storage("vela://live", &storage, 1, camera, Vec3::NEG_Z, 500.0);
        let first_splat = first.splat.expect("the first splat");
        assert!(
            first
                .chunks
                .iter()
                .all(|chunk| chunk.splat_key.as_deref() == Some(first_splat.key.as_str()))
        );
        // An unchanged revision makes no new splat.
        let second =
            streamer.select_with_storage("vela://live", &storage, 1, camera, Vec3::NEG_Z, 500.0);
        assert!(second.splat.is_none());
        // Painting a layer makes a new one.
        storage.paint_layer(4.0, 4.0, 8.0, 1, 1.0, &mut Default::default());
        let third =
            streamer.select_with_storage("vela://live", &storage, 2, camera, Vec3::NEG_Z, 500.0);
        let third_splat = third.splat.expect("the painted splat");
        assert_ne!(third_splat.key, first_splat.key);
        assert!(
            third
                .chunks
                .iter()
                .all(|chunk| chunk.splat_key.as_deref() == Some(third_splat.key.as_str()))
        );
    }

    #[test]
    fn a_chunk_instance_carries_the_material_and_identity_model() {
        let draw = TerrainChunkDraw {
            key: "terrain-chunk/x".to_owned(),
            center: Vec3::ZERO,
            radius: 1.0,
            lod: 0,
            bands: [-4.0, 40.0],
            splat_key: None,
        };
        let material = MaterialComponent {
            base_color: [0.2, 0.4, 0.6, 1.0],
            roughness: 0.9,
            ..MaterialComponent::default()
        };
        let instance = terrain_render_instance(&draw, &material, false);
        assert_eq!(instance.asset.as_deref(), Some("terrain-chunk/x"));
        assert_eq!(instance.model, Mat4::IDENTITY);
        assert_eq!(instance.base_color, material.base_color);
        assert_eq!(instance.roughness, 0.9);
        assert!(!instance.cast_shadow);
        assert!(instance.terrain_paint);
        assert_eq!(instance.terrain_bands, [-4.0, 40.0]);
        assert!(!instance.water && instance.wind == 0.0);
    }
}
