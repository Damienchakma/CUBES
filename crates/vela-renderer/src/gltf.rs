use crate::backend::RendererError;
use crate::mesh::{MeshData, Vertex};
use glam::Mat4;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ImportedTexture {
    pub key: String,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub source_path: Option<PathBuf>,
}

/// PBR maps decoded from one glTF material.
#[derive(Clone, Debug)]
pub struct ImportedMaterial {
    pub base_color: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    /// Base colour (`baseColorTexture`) â€” sRGB.
    pub texture: Option<ImportedTexture>,
    /// Tangent-space normal map â€” linear.
    pub normal_texture: Option<ImportedTexture>,
    /// Packed occlusion (R), roughness (G), metallic (B) â€” linear.
    pub metallic_roughness_texture: Option<ImportedTexture>,
    /// Ambient occlusion â€” linear. glTF usually packs this in the ORM red channel.
    pub occlusion_texture: Option<ImportedTexture>,
    /// Emissive map â€” sRGB.
    pub emissive_texture: Option<ImportedTexture>,
    pub emissive_factor: [f32; 3],
}

impl Default for ImportedMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0; 4],
            metallic_factor: 1.0,
            roughness_factor: 1.0,
            texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
            emissive_factor: [0.0; 3],
        }
    }
}

#[derive(Clone, Debug)]
pub struct ImportedMesh {
    pub data: MeshData,
    /// `None` when the glTF primitive carries no material of its own.
    pub material: Option<ImportedMaterial>,
}

/// One mesh primitive from a glTF file, including its own material and textures.
///
/// The material is optional: a primitive without a material must not be treated as if it
/// had the glTF default (white, fully metallic, fully rough). Callers keep the material
/// that was authored in the scene in that case.
#[derive(Clone, Debug)]
pub struct ImportedPrimitive {
    pub name: String,
    pub data: MeshData,
    pub material: Option<ImportedMaterial>,
}

/// All mesh primitives in a glTF file, in traversal order.
#[derive(Clone, Debug)]
pub struct ImportedScene {
    pub primitives: Vec<ImportedPrimitive>,
}

/// Loads every mesh primitive from a glTF 2.0 file.
///
/// Node transforms (including ancestors) are baked into the vertices, so each primitive can be
/// instanced as an independent scene entity with an identity transform. Each primitive keeps its
/// own material and base-colour texture. Skins, morph targets and animations are still not imported.
pub fn load_gltf_scene(path: &Path) -> Result<ImportedScene, RendererError> {
    let (document, buffers, _images) = gltf::import(path)?;
    let base_dir = path.parent().unwrap_or(Path::new("."));
    let mut nodes = Vec::new();
    for scene in document.scenes() {
        for root in scene.nodes() {
            collect_mesh_nodes(root, Mat4::IDENTITY, &mut nodes);
        }
    }
    if nodes.is_empty() {
        // Some files have nodes outside a declared scene; fall back to the node list.
        for node in document.nodes() {
            if node.mesh().is_some() {
                nodes.push((node, Mat4::IDENTITY));
            }
        }
    }

    let mut primitives = Vec::new();
    for (node, world_transform) in nodes {
        let Some(mesh) = node.mesh() else {
            continue;
        };
        let name = mesh
            .name()
            .or_else(|| node.name())
            .unwrap_or("mesh")
            .to_owned();
        for primitive in mesh.primitives() {
            if let Some(imported) =
                read_primitive(path, &primitive, &buffers, base_dir, world_transform, &name)?
            {
                primitives.push(imported);
            }
        }
    }
    if primitives.is_empty() {
        return Err(RendererError::EmptyAsset(path.display().to_string()));
    }
    Ok(ImportedScene { primitives })
}

/// Loads the first usable mesh primitive from a glTF 2.0 file.
///
/// Kept as the simple entry point for callers that only need one mesh.
pub fn load_gltf_mesh(path: &Path) -> Result<ImportedMesh, RendererError> {
    let scene = load_gltf_scene(path)?;
    let first = scene
        .primitives
        .into_iter()
        .next()
        .ok_or_else(|| RendererError::EmptyAsset(path.display().to_string()))?;
    Ok(ImportedMesh {
        data: first.data,
        material: first.material,
    })
}

/// Loads one primitive by index. Asset keys use `path#index` to address it.
pub fn load_gltf_primitive(path: &Path, index: usize) -> Result<ImportedPrimitive, RendererError> {
    let scene = load_gltf_scene(path)?;
    let count = scene.primitives.len();
    scene
        .primitives
        .into_iter()
        .nth(index)
        .ok_or_else(|| RendererError::PrimitiveOutOfRange {
            path: path.display().to_string(),
            index,
            count,
        })
}

/// Number of importable mesh primitives in a glTF file.
pub fn gltf_primitive_count(path: &Path) -> Result<usize, RendererError> {
    Ok(load_gltf_scene(path)?.primitives.len())
}

/// Splits an asset key such as `assets/robot.glb#2` into its path and primitive index.
///
/// A key without a fragment addresses primitive 0, so existing projects keep working.
pub fn split_asset_key(asset: &str) -> (&str, usize) {
    if let Some((path, index)) = asset.rsplit_once('#')
        && let Ok(index) = index.parse::<usize>()
    {
        return (path, index);
    }
    (asset, 0)
}

fn collect_mesh_nodes<'a>(
    node: gltf::Node<'a>,
    parent: Mat4,
    output: &mut Vec<(gltf::Node<'a>, Mat4)>,
) {
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let world = parent * local;
    if node.mesh().is_some() {
        output.push((node.clone(), world));
    }
    for child in node.children() {
        collect_mesh_nodes(child, world, output);
    }
}

fn read_primitive(
    path: &Path,
    primitive: &gltf::Primitive<'_>,
    buffers: &[gltf::buffer::Data],
    base_dir: &Path,
    world_transform: Mat4,
    name: &str,
) -> Result<Option<ImportedPrimitive>, RendererError> {
    let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));
    let Some(positions) = reader.read_positions() else {
        return Ok(None);
    };
    let normals = reader.read_normals();
    let tex_coords = reader
        .read_tex_coords(0)
        .map(|reader| reader.into_f32().collect::<Vec<_>>())
        .unwrap_or_default();
    let mut data = MeshData::default();

    for (index, position) in positions.enumerate() {
        let normal = normals
            .as_ref()
            .and_then(|reader| reader.clone().nth(index))
            .unwrap_or([0.0, 1.0, 0.0]);
        let uv = tex_coords.get(index).copied().unwrap_or([0.0, 0.0]);
        let world_position = world_transform.transform_point3(glam::Vec3::from_array(position));
        let world_normal = world_transform
            .transform_vector3(glam::Vec3::from_array(normal))
            .normalize_or_zero();
        data.vertices.push(Vertex {
            position: world_position.to_array(),
            normal: world_normal.to_array(),
            uv,
        });
    }

    if let Some(indices) = reader.read_indices() {
        data.indices.extend(indices.into_u32());
    } else {
        data.indices.extend(0..data.vertices.len() as u32);
    }
    if data.vertices.is_empty() || data.indices.is_empty() {
        return Err(RendererError::EmptyAsset(path.display().to_string()));
    }

    let material = primitive.material();
    // A primitive without a material must not be imported as the glTF default: that
    // default is white, fully metallic and fully rough, and applying it would destroy
    // the material that was authored in the scene (the pond water, for instance).
    let imported_material = if material.index().is_none() {
        None
    } else {
        let pbr = material.pbr_metallic_roughness();
        // A glTF texture index is an index into `document.textures()`, not into `images()`.
        // The image is resolved through the texture's `source` field; using the texture index
        // against `images()` silently picks the wrong image (or none) whenever the two differ.
        let decode = |texture: gltf::Texture<'_>| decode_image(texture.source(), buffers, base_dir);
        Some(ImportedMaterial {
            base_color: pbr.base_color_factor(),
            metallic_factor: pbr.metallic_factor(),
            roughness_factor: pbr.roughness_factor(),
            texture: pbr
                .base_color_texture()
                .and_then(|info| decode(info.texture())),
            normal_texture: material
                .normal_texture()
                .and_then(|info| decode(info.texture())),
            metallic_roughness_texture: pbr
                .metallic_roughness_texture()
                .and_then(|info| decode(info.texture())),
            occlusion_texture: material
                .occlusion_texture()
                .and_then(|info| decode(info.texture())),
            emissive_texture: material
                .emissive_texture()
                .and_then(|info| decode(info.texture())),
            emissive_factor: material.emissive_factor(),
        })
    };
    Ok(Some(ImportedPrimitive {
        name: name.to_owned(),
        data,
        material: imported_material,
    }))
}

fn decode_image(
    image: gltf::Image<'_>,
    buffers: &[gltf::buffer::Data],
    base_dir: &Path,
) -> Option<ImportedTexture> {
    let (key, bytes, source_path) = match image.source() {
        gltf::image::Source::Uri { uri, .. } => {
            let source = base_dir.join(uri);
            let bytes = std::fs::read(&source).ok()?;
            (uri.to_owned(), bytes, Some(source))
        }
        gltf::image::Source::View { view, .. } => {
            let buffer = buffers.get(view.buffer().index())?;
            let start = view.offset();
            let end = start + view.length();
            let bytes = buffer.get(start..end)?.to_vec();
            (format!("embedded-{}.png", image.index()), bytes, None)
        }
    };
    let decoded = image::load_from_memory(&bytes).ok()?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(ImportedTexture {
        key,
        rgba: rgba.into_raw(),
        width,
        height,
        source_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn loads_a_minimal_gltf_triangle() {
        let root = std::env::temp_dir().join(format!(
            "vela-gltf-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let mut bin = Vec::new();
        for position in [[0.0_f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            bin.extend_from_slice(bytemuck::bytes_of(&position));
        }
        for _ in 0..3 {
            bin.extend_from_slice(bytemuck::bytes_of(&[0.0_f32, 0.0, 1.0]));
        }
        let indices = [0_u16, 1, 2]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        bin.extend_from_slice(&indices);
        for _ in 0..3 {
            bin.extend_from_slice(bytemuck::bytes_of(&[0.0_f32, 0.0]));
        }
        std::fs::write(root.join("tri.bin"), &bin).unwrap();

        let manifest = r#"{
  "asset": { "version": "2.0" },
  "scene": 0,
  "scenes": [ { "nodes": [0] } ],
  "nodes": [ { "mesh": 0 } ],
  "meshes": [ { "primitives": [ {
    "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 3 },
    "indices": 2,
    "mode": 4
  } ] } ],
  "accessors": [
    { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
    { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3" },
    { "bufferView": 2, "componentType": 5123, "count": 3, "type": "SCALAR" },
    { "bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC2" }
  ],
  "bufferViews": [
    { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
    { "buffer": 0, "byteOffset": 36, "byteLength": 36 },
    { "buffer": 0, "byteOffset": 72, "byteLength": 6 },
    { "buffer": 0, "byteOffset": 78, "byteLength": 24 }
  ],
  "buffers": [ { "uri": "tri.bin", "byteLength": 102 } ]
}"#;
        let path = root.join("tri.gltf");
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(manifest.as_bytes()).unwrap();

        let mesh = load_gltf_mesh(&path).unwrap();
        assert_eq!(mesh.data.vertices.len(), 3);
        assert_eq!(mesh.data.indices, vec![0, 1, 2]);
        assert_eq!(mesh.data.vertices[0].normal, [0.0, 0.0, 1.0]);
        // The primitive has no material of its own: the import must not invent the glTF
        // default, because the scene may have authored a material for it.
        assert!(mesh.material.is_none());

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loads_an_external_base_color_texture() {
        let root = std::env::temp_dir().join(format!(
            "vela-gltf-texture-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let rgba = [
            255_u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ];
        crate::write_rgba_png(&root.join("tex.png"), &rgba, 2, 2).unwrap();
        // An unused first image makes the texture index differ from the image index.
        let unused = [0_u8, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        crate::write_rgba_png(&root.join("unused.png"), &unused, 2, 2).unwrap();

        let bin = [
            0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0,
        ]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect::<Vec<_>>();
        std::fs::write(root.join("tri.bin"), &bin).unwrap();
        let manifest = r#"{
  "asset": { "version": "2.0" },
  "scene": 0,
  "scenes": [ { "nodes": [0] } ],
  "nodes": [ { "mesh": 0 } ],
  "meshes": [ { "primitives": [ {
    "attributes": { "POSITION": 0, "TEXCOORD_0": 1 },
    "material": 0,
    "mode": 4
  } ] } ],
  "materials": [ { "pbrMetallicRoughness": {
    "baseColorFactor": [0.5, 0.25, 0.75, 1.0],
    "baseColorTexture": { "index": 0 }
  } } ],
  "textures": [ { "sampler": 0, "source": 1 } ],
  "samplers": [ { "magFilter": 9729, "minFilter": 9729, "wrapS": 10497, "wrapT": 10497 } ],
  "images": [ { "uri": "unused.png" }, { "uri": "tex.png" } ],
  "accessors": [
    { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
    { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2" }
  ],
  "bufferViews": [
    { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
    { "buffer": 0, "byteOffset": 36, "byteLength": 24 }
  ],
  "buffers": [ { "uri": "tri.bin", "byteLength": 60 } ]
}"#;
        let path = root.join("tri.gltf");
        std::fs::write(&path, manifest).unwrap();

        let imported = load_gltf_mesh(&path).unwrap();
        let material = imported.material.expect("the glTF has a material");
        assert_eq!(material.base_color, [0.5, 0.25, 0.75, 1.0]);
        let texture = material.texture.unwrap();
        assert_eq!(texture.key, "tex.png");
        assert_eq!((texture.width, texture.height), (2, 2));
        assert_eq!(texture.rgba.len(), 16);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loads_all_pbr_maps_from_a_material() {
        let root = std::env::temp_dir().join(format!(
            "vela-gltf-pbr-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["base", "normal", "orm", "ao", "emissive"] {
            let bytes = [
                255_u8, 128, 64, 255, 0, 0, 0, 255, 10, 20, 30, 255, 255, 255, 255, 255,
            ];
            crate::write_rgba_png(&root.join(format!("{name}.png")), &bytes, 2, 2).unwrap();
        }
        let bin = [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let bin = bin.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        std::fs::write(root.join("tri.bin"), &bin).unwrap();
        let manifest = r#"{
  "asset": { "version": "2.0" },
  "scene": 0,
  "scenes": [ { "nodes": [0] } ],
  "nodes": [ { "mesh": 0 } ],
  "meshes": [ { "primitives": [ { "attributes": { "POSITION": 0 }, "material": 0 } ] } ],
  "materials": [ {
    "pbrMetallicRoughness": {
      "baseColorFactor": [0.8, 0.7, 0.6, 1.0],
      "baseColorTexture": { "index": 0 },
      "metallicRoughnessTexture": { "index": 1 }
    },
    "normalTexture": { "index": 2 },
    "occlusionTexture": { "index": 3 },
    "emissiveTexture": { "index": 4 },
    "emissiveFactor": [0.1, 0.2, 0.3]
  } ],
  "textures": [ {"source":0}, {"source":1}, {"source":2}, {"source":3}, {"source":4} ],
  "images": [ {"uri":"base.png"}, {"uri":"orm.png"}, {"uri":"normal.png"}, {"uri":"ao.png"}, {"uri":"emissive.png"} ],
  "accessors": [ { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] } ],
  "bufferViews": [ { "buffer": 0, "byteOffset": 0, "byteLength": 36 } ],
  "buffers": [ { "uri": "tri.bin", "byteLength": 36 } ]
}"#;
        let path = root.join("pbr.gltf");
        std::fs::write(&path, manifest).unwrap();

        let mesh = load_gltf_mesh(&path).unwrap();
        let pbr = mesh.material.as_ref().expect("the glTF has a material");
        assert_eq!(pbr.base_color, [0.8, 0.7, 0.6, 1.0]);
        assert_eq!(pbr.texture.as_ref().unwrap().key, "base.png");
        assert_eq!(pbr.normal_texture.as_ref().unwrap().key, "normal.png");
        assert_eq!(
            pbr.metallic_roughness_texture.as_ref().unwrap().key,
            "orm.png"
        );
        assert_eq!(pbr.occlusion_texture.as_ref().unwrap().key, "ao.png");
        assert_eq!(pbr.emissive_texture.as_ref().unwrap().key, "emissive.png");
        assert_eq!(pbr.emissive_factor, [0.1, 0.2, 0.3]);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loads_every_primitive_with_its_own_material() {
        let root = std::env::temp_dir().join(format!(
            "vela-gltf-primitives-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let bin = [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        std::fs::write(root.join("tri.bin"), &bin).unwrap();
        let manifest = r#"{
  "asset": { "version": "2.0" },
  "scene": 0,
  "scenes": [ { "nodes": [0] } ],
  "nodes": [ { "mesh": 0 } ],
  "meshes": [ { "name": "parts", "primitives": [
    { "attributes": { "POSITION": 0 }, "material": 0, "mode": 4 },
    { "attributes": { "POSITION": 0 }, "material": 1, "mode": 4 }
  ] } ],
  "materials": [
    { "pbrMetallicRoughness": { "baseColorFactor": [1.0, 0.0, 0.0, 1.0] } },
    { "pbrMetallicRoughness": { "baseColorFactor": [0.0, 0.0, 1.0, 1.0] } }
  ],
  "accessors": [
    { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] }
  ],
  "bufferViews": [ { "buffer": 0, "byteOffset": 0, "byteLength": 36 } ],
  "buffers": [ { "uri": "tri.bin", "byteLength": 36 } ]
}"#;
        let path = root.join("parts.gltf");
        std::fs::write(&path, manifest).unwrap();

        assert_eq!(gltf_primitive_count(&path).unwrap(), 2);
        let scene = load_gltf_scene(&path).unwrap();
        assert_eq!(scene.primitives.len(), 2);
        assert_eq!(
            scene.primitives[0]
                .material
                .as_ref()
                .expect("material 0")
                .base_color,
            [1.0, 0.0, 0.0, 1.0]
        );
        assert_eq!(
            scene.primitives[1]
                .material
                .as_ref()
                .expect("material 1")
                .base_color,
            [0.0, 0.0, 1.0, 1.0]
        );
        assert_eq!(scene.primitives[1].name, "parts");
        assert_eq!(
            load_gltf_primitive(&path, 1)
                .unwrap()
                .material
                .unwrap()
                .base_color[2],
            1.0
        );
        assert!(matches!(
            load_gltf_primitive(&path, 2),
            Err(RendererError::PrimitiveOutOfRange {
                index: 2,
                count: 2,
                ..
            })
        ));

        std::fs::remove_dir_all(root).unwrap();
    }
}
