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
            Ok((width, height, rgba)) => SnapshotImage::new(width, height, rgba, srgb),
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
