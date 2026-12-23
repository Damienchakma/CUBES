//! Snapshot mesh provider shared by the offline render hosts.
//!
//! Supplies `vela_scene`'s snapshot builder with geometry from the
//! renderer's own builders - the same primitive, terrain and glTF code the
//! realtime renderer draws - cached per asset/primitive because a showcase
//! scene reuses a handful of meshes across hundreds of entities. Authored
//! material texture PNGs are decoded here too: `vela-scene` carries pixels,
//! not a codec.
//!
//! It lives in the renderer (not in a host) so the CLI's `render-scene` and
//! the editor's Render Lab share ONE implementation instead of drifting
//! apart. `vela-renderer` already depends on `vela-core` (project paths),
//! `vela-scene` (snapshot types) and `image`.

use std::collections::HashMap;

use vela_core::ProjectPaths;
use vela_scene::{
    MeshComponent, PrimitiveKind, SnapshotImage, SnapshotMaterialOverride, SnapshotMeshData,
    SnapshotMeshProvider, SnapshotTextureSet,
};

/// The largest texture the CPU snapshot keeps: a 320x180 frame cannot show
/// 4K texels, and the pool holds every image of the scene in memory, so a
/// 4096-square map would cost 16x the memory of this cap for nothing.
const MAX_SNAPSHOT_TEXTURE_DIMENSION: u32 = 1024;

/// Downscales a decoded texture to [`MAX_SNAPSHOT_TEXTURE_DIMENSION`],
/// keeping the aspect ratio; anything already within the cap is returned
/// untouched.
fn bounded_texture(width: u32, height: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    let largest = width.max(height);
    if largest <= MAX_SNAPSHOT_TEXTURE_DIMENSION || width == 0 || height == 0 {
        return (width, height, rgba);
    }
    let scale = MAX_SNAPSHOT_TEXTURE_DIMENSION as f32 / largest as f32;
    let target_width = ((width as f32 * scale).round() as u32).max(1);
    let target_height = ((height as f32 * scale).round() as u32).max(1);
    let Some(image) = image::RgbaImage::from_raw(width, height, rgba) else {
        return (width, height, Vec::new());
    };
    let resized = image::imageops::resize(
        &image,
        target_width,
        target_height,
        image::imageops::FilterType::Triangle,
    );
    (target_width, target_height, resized.into_raw())
}

/// Resolves and caches snapshot geometry for one project.
pub struct ProjectMeshProvider {
    paths: ProjectPaths,
    cache: HashMap<String, Option<SnapshotMeshData>>,
    /// Parsed glTF primitives by resolved file path: one file is read once,
    /// however many primitives or entities reference it. Re-importing a
    /// large glTF per primitive is what made a showcase scene take hours.
    gltf_primitives: HashMap<std::path::PathBuf, Option<Vec<crate::ImportedPrimitive>>>,
    /// Region terrain by `vela://` source, loaded once per project (an
    /// `Err` entry remembers a missing/corrupt source instead of retrying
    /// every chunk).
    terrains: HashMap<String, Option<vela_scene::TerrainStorage>>,
}

impl ProjectMeshProvider {
    pub fn new(paths: ProjectPaths) -> Self {
        Self {
            paths,
            cache: HashMap::new(),
            gltf_primitives: HashMap::new(),
            terrains: HashMap::new(),
        }
    }

    fn load_uncached(&mut self, mesh: &MeshComponent) -> Option<SnapshotMeshData> {
        if let Some(asset) = &mesh.asset {
            let (path_part, primitive_index) = super::split_asset_key(asset);
            let resolved = match self.paths.resolve_existing(path_part) {
                Ok(path) => path,
                Err(error) => {
                    eprintln!("snapshot: asset '{asset}' could not be resolved: {error}");
                    return None;
                }
            };
            let is_gltf = resolved
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("gltf") || extension.eq_ignore_ascii_case("glb")
                });
            let imported = if is_gltf {
                if !self.gltf_primitives.contains_key(&resolved) {
                    let loaded = match crate::gltf::load_gltf_scene(&resolved) {
                        Ok(scene) => Some(scene.primitives),
                        Err(error) => {
                            eprintln!("snapshot: asset '{asset}' could not be loaded: {error}");
                            None
                        }
                    };
                    self.gltf_primitives.insert(resolved.clone(), loaded);
                }
                let primitive = self
                    .gltf_primitives
                    .get(&resolved)
                    .and_then(|primitives| primitives.as_ref())
                    .and_then(|primitives| primitives.get(primitive_index))
                    .cloned();
                match primitive {
                    Some(imported) => imported,
                    None => {
                        eprintln!("snapshot: asset '{asset}' has no primitive {primitive_index}");
                        return None;
                    }
                }
            } else {
                match super::load_model_primitive(&resolved, primitive_index) {
                    Ok(imported) => imported,
                    Err(error) => {
                        eprintln!("snapshot: asset '{asset}' could not be loaded: {error}");
                        return None;
                    }
                }
            };
            let material_override =
                imported
                    .material
                    .as_ref()
                    .map(|material| SnapshotMaterialOverride {
                        base_color: material.base_color,
                        metallic: material.metallic_factor,
                        roughness: material.roughness_factor,
                        emissive_factor: material.emissive_factor,
                    });
            // The importer's already-decoded maps ride along per slot;
            // base colour and emissive are sRGB, the data maps linear -
            // the same roles the realtime loader uploads them under.
            let textures = match &imported.material {
                Some(material) => SnapshotTextureSet {
                    base_color: snapshot_image(&material.texture, true),
                    normal: snapshot_image(&material.normal_texture, false),
                    metallic_roughness: snapshot_image(&material.metallic_roughness_texture, false),
                    occlusion: snapshot_image(&material.occlusion_texture, false),
                    emissive: snapshot_image(&material.emissive_texture, true),
                },
                None => SnapshotTextureSet::default(),
            };
            return Some(snapshot_data(
                &imported.data,
                material_override,
                textures,
                imported.skin.as_ref(),
            ));
        }
        if mesh.primitive == PrimitiveKind::Terrain {
            let params = mesh.terrain_params();
            let data = super::terrain_mesh_with_deltas(&params, &mesh.terrain_deltas);
            return Some(snapshot_data(
                &data,
                None,
                SnapshotTextureSet::default(),
                None,
            ));
        }
        let mesh_data = super::Mesh::primitive(mesh.primitive);
        Some(snapshot_data(
            &mesh_data.data,
            None,
            SnapshotTextureSet::default(),
            None,
        ))
    }
}

impl SnapshotMeshProvider for ProjectMeshProvider {
    /// The LOD chunks of a region terrain around the scene camera, loaded
    /// from the project once per source.
    fn terrain_chunks(
        &mut self,
        terrain: &vela_scene::TerrainComponent,
        camera: [f32; 3],
        view_distance: f32,
    ) -> Vec<vela_scene::SnapshotTerrainChunk> {
        if !self.terrains.contains_key(&terrain.source) {
            let loaded = terrain.load_storage(&self.paths).ok();
            if loaded.is_none() {
                eprintln!("snapshot: terrain '{}' could not be loaded", terrain.source);
            }
            self.terrains.insert(terrain.source.clone(), loaded);
        }
        let Some(storage) = self
            .terrains
            .get(&terrain.source)
            .and_then(|entry| entry.as_ref())
        else {
            return Vec::new();
        };
        let previous = HashMap::new();
        let bands = [storage.translation_y, storage.height_scale_m];
        storage
            .select_chunks(camera, view_distance, &previous)
            .into_iter()
            .filter_map(|selection| {
                let mesh =
                    storage.grid_chunk_mesh(selection.coord, selection.span, selection.lod)?;
                Some(vela_scene::SnapshotTerrainChunk {
                    mesh: SnapshotMeshData {
                        positions: mesh.positions,
                        normals: mesh.normals,
                        uvs: mesh.uvs,
                        indices: mesh.indices,
                        material_override: None,
                        textures: SnapshotTextureSet::default(),
                        ..Default::default()
                    },
                    bands,
                })
            })
            .collect()
    }

    /// Decodes one authored material texture PNG from the project
    /// (sandboxed like every other project-relative path; the snapshot
    /// caches per path+role, so each file decodes once).
    fn texture(&mut self, path: &str, srgb: bool) -> Option<SnapshotImage> {
        let resolved = match self.paths.resolve_existing(path) {
            Ok(resolved) => resolved,
            Err(error) => {
                eprintln!("snapshot: texture '{path}' could not be resolved: {error}");
                return None;
            }
        };
        match crate::ktx2::decode_texture_file(&resolved) {
            Ok((width, height, rgba)) => {
                let (width, height, rgba) = bounded_texture(width, height, rgba);
                SnapshotImage::new(width, height, rgba, srgb)
            }
            Err(error) => {
                eprintln!("snapshot: texture '{path}' could not be decoded: {error}");
                None
            }
        }
    }

    fn mesh(&mut self, mesh: &MeshComponent) -> Option<SnapshotMeshData> {
        let key = if let Some(asset) = &mesh.asset {
            format!("asset:{asset}")
        } else if mesh.primitive == PrimitiveKind::Terrain {
            let params = mesh.terrain_params();
            format!(
                "terrain:{}:{}:{}:{:x}",
                params.seed,
                params.resolution,
                params.island,
                super::TerrainMeshParams::hash_deltas(&mesh.terrain_deltas)
            )
        } else {
            format!("primitive:{:?}", mesh.primitive)
        };
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        let loaded = self.load_uncached(mesh);
        self.cache.insert(key, loaded.clone());
        loaded
    }
}

fn snapshot_data(
    data: &super::MeshData,
    material_override: Option<SnapshotMaterialOverride>,
    textures: SnapshotTextureSet,
    skin: Option<&crate::ImportedSkin>,
) -> SnapshotMeshData {
    SnapshotMeshData {
        positions: data.vertices.iter().map(|vertex| vertex.position).collect(),
        normals: data.vertices.iter().map(|vertex| vertex.normal).collect(),
        uvs: data.vertices.iter().map(|vertex| vertex.uv).collect(),
        indices: data.indices.clone(),
        material_override,
        textures,
        joints: skin.map(|skin| skin.joints.clone()).unwrap_or_default(),
        weights: skin.map(|skin| skin.weights.clone()).unwrap_or_default(),
        morph_targets: data
            .morph_targets
            .iter()
            .map(|target| vela_scene::SnapshotMorphTarget {
                positions: target.positions.clone(),
                normals: target.normals.clone(),
            })
            .collect(),
        morph_weights: data.morph_weights.clone(),
    }
}

/// Converts one already-decoded glTF texture (RGBA8 from the importer's
/// `image` decode) into a snapshot image for its role's colour space.
fn snapshot_image(texture: &Option<super::ImportedTexture>, srgb: bool) -> Option<SnapshotImage> {
    texture.as_ref().and_then(|texture| {
        SnapshotImage::new(texture.width, texture.height, texture.rgba.clone(), srgb)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_textures_are_bounded_and_small_ones_kept() {
        // A 4K square comes down to the cap, with its pixel data intact.
        let (width, height, rgba) = bounded_texture(4096, 4096, vec![128; 4096 * 4096 * 4]);
        assert_eq!((width, height), (1024, 1024));
        assert_eq!(rgba.len(), 1024 * 1024 * 4);
        // The aspect ratio is kept.
        let (width, height, _) = bounded_texture(2048, 1024, vec![0; 2048 * 1024 * 4]);
        assert_eq!((width, height), (1024, 512));
        // Within the cap nothing changes.
        let original = vec![7; 512 * 256 * 4];
        let (width, height, rgba) = bounded_texture(512, 256, original.clone());
        assert_eq!((width, height), (512, 256));
        assert_eq!(rgba, original);
        // Degenerate sizes are passed through, not panicked on.
        assert_eq!(bounded_texture(0, 0, Vec::new()), (0, 0, Vec::new()));
    }
}
