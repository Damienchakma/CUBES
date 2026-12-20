use crate::backend::RendererError;
use crate::mesh::{MeshData, Vertex};
use glam::Mat4;
use std::collections::HashMap;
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

/// Skin influences of one primitive and the bind-pose skeleton they index.
#[derive(Clone, Debug, Default)]
pub struct ImportedSkin {
    /// Joint indices and weights per vertex, parallel to the mesh vertices.
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// The bind-pose skeleton. Its joints are in the glTF skin's order,
    /// which is exactly the order the joint indices refer to.
    pub skeleton: vela_scene::Skeleton,
    /// The animations of the file, mapped onto this skeleton.
    pub clips: Vec<vela_scene::SkeletalClip>,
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
    /// Set when the primitive is skinned: per-vertex joint influences and
    /// the skeleton they index. The positions are in skin (bind) space; the
    /// transform of a skinned mesh node is ignored, as the glTF spec says.
    pub skin: Option<ImportedSkin>,
    /// The object animation of the node the primitive belongs to (its
    /// translation, rotation and scale channels), ready to become the
    /// entity's `Animation` component. `None` when the node is not animated.
    pub animation: Option<vela_scene::AnimationClip>,
}

/// All mesh primitives in a glTF file, in traversal order.
#[derive(Clone, Debug)]
pub struct ImportedScene {
    pub primitives: Vec<ImportedPrimitive>,
}

/// Loads every mesh primitive from a glTF 2.0 file.
///
/// Node transforms (including ancestors) are baked into the vertices, so each primitive can be
/// instanced as an independent scene entity with an identity transform - except for skinned
/// primitives, whose node transform is ignored (the glTF spec) and whose vertices stay in skin
/// space, accompanied by their joint influences and skeleton. Each primitive keeps its own
/// material and base-colour texture. Morph targets and animations are still not imported.
pub fn load_gltf_scene(path: &Path) -> Result<ImportedScene, RendererError> {
    let (document, buffers, _images) = gltf::import(path)?;
    let base_dir = path.parent().unwrap_or(Path::new("."));
    let animations: Vec<gltf::Animation<'_>> = document.animations().collect();
    let mut hierarchy = NodeHierarchy::default();
    let mut nodes = Vec::new();
    for scene in document.scenes() {
        for root in scene.nodes() {
            collect_nodes(root, None, Mat4::IDENTITY, &mut hierarchy, &mut nodes);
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

    let context = PrimitiveImport {
        buffers: &buffers,
        base_dir,
        hierarchy: &hierarchy,
        animations: &animations,
    };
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
        let skin = node.skin();
        // A skinned mesh is posed by its joints: its node transform is
        // ignored (glTF 2.0 spec, "Skinned Meshes").
        let world_transform = if skin.is_some() {
            Mat4::IDENTITY
        } else {
            world_transform
        };
        // The blend-shape weights belong to the mesh, shared by its
        // primitives.
        let morph_weights: Vec<f32> = mesh.weights().map(<[f32]>::to_vec).unwrap_or_default();
        // The node's object animation, shared by its primitives.
        let object_animation = node_animation(&animations, node.index(), &buffers);
        for primitive in mesh.primitives() {
            if let Some(mut imported) = read_primitive(
                path,
                &primitive,
                &context,
                world_transform,
                &name,
                skin.clone(),
            )? {
                imported.data.morph_weights = morph_weights.clone();
                imported.animation = object_animation.clone();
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

/// The node hierarchy of one document: parent links and bind-pose world
/// transforms, by node index. A skin's joints are nodes, so their rest pose
/// and inverse bind matrices both come from here.
#[derive(Default)]
struct NodeHierarchy {
    parents: HashMap<usize, Option<usize>>,
    worlds: HashMap<usize, Mat4>,
}

/// The per-document data every primitive import shares.
struct PrimitiveImport<'a> {
    buffers: &'a [gltf::buffer::Data],
    base_dir: &'a Path,
    hierarchy: &'a NodeHierarchy,
    animations: &'a [gltf::Animation<'a>],
}

fn collect_nodes<'a>(
    node: gltf::Node<'a>,
    parent: Option<usize>,
    parent_world: Mat4,
    hierarchy: &mut NodeHierarchy,
    output: &mut Vec<(gltf::Node<'a>, Mat4)>,
) {
    let index = node.index();
    hierarchy.parents.insert(index, parent);
    let world = parent_world * Mat4::from_cols_array_2d(&node.transform().matrix());
    hierarchy.worlds.insert(index, world);
    if node.mesh().is_some() {
        output.push((node.clone(), world));
    }
    for child in node.children() {
        collect_nodes(child, Some(index), world, hierarchy, output);
    }
}

/// Builds the bind-pose skeleton of one skin: joints in the skin's order
/// (the order the vertex joint indices refer to), parented to their nearest
/// joint ancestor (glTF allows non-joint nodes between joints).
fn read_skeleton(
    skin: gltf::Skin<'_>,
    buffers: &[gltf::buffer::Data],
    hierarchy: &NodeHierarchy,
) -> Option<vela_scene::Skeleton> {
    let joint_nodes: Vec<gltf::Node<'_>> = skin.joints().collect();
    if joint_nodes.is_empty() {
        return None;
    }
    let slots: HashMap<usize, usize> = joint_nodes
        .iter()
        .enumerate()
        .map(|(slot, node)| (node.index(), slot))
        .collect();
    let reader = skin.reader(|buffer| Some(&buffers[buffer.index()]));
    let inverse_binds: Vec<Mat4> = reader
        .read_inverse_bind_matrices()
        .map(|iter| {
            iter.map(|matrix| Mat4::from_cols_array_2d(&matrix))
                .collect()
        })
        .unwrap_or_default();
    let mut joints = Vec::with_capacity(joint_nodes.len());
    for (slot, node) in joint_nodes.iter().enumerate() {
        let world = hierarchy
            .worlds
            .get(&node.index())
            .copied()
            .unwrap_or(Mat4::IDENTITY);
        let mut parent_slot = None;
        let mut current = hierarchy.parents.get(&node.index()).copied().flatten();
        let mut guard = 0;
        while let Some(ancestor) = current {
            if let Some(found) = slots.get(&ancestor) {
                parent_slot = Some(*found);
                break;
            }
            current = hierarchy.parents.get(&ancestor).copied().flatten();
            guard += 1;
            if guard > hierarchy.parents.len() {
                break;
            }
        }
        let parent_world = parent_slot
            .and_then(|slot| hierarchy.worlds.get(&joint_nodes[slot].index()))
            .copied()
            .unwrap_or(Mat4::IDENTITY);
        let local = parent_world.inverse() * world;
        let (scale, rotation, translation) = local.to_scale_rotation_translation();
        joints.push(vela_scene::Joint {
            name: node.name().unwrap_or("joint").to_owned(),
            parent: parent_slot,
            rest_local: vela_scene::Transform {
                translation,
                rotation,
                scale,
            },
            inverse_bind: inverse_binds
                .get(slot)
                .copied()
                .unwrap_or_else(|| world.inverse()),
        });
    }
    Some(vela_scene::Skeleton { joints })
}

/// One node's object animation as the engine's clip: the translation,
/// rotation (as XYZ Euler degrees, the engine's convention) and scale
/// channels that target the node, merged across the file's animations.
///
/// Cubic-spline samplers are read at their keyframe values (their tangents
/// are ignored), like the skeletal clips.
fn node_animation(
    animations: &[gltf::Animation<'_>],
    node_index: usize,
    buffers: &[gltf::buffer::Data],
) -> Option<vela_scene::AnimationClip> {
    let mut tracks: Vec<vela_scene::AnimationTrack> = Vec::new();
    let mut duration = 0.0_f32;
    let mut name = String::new();
    for animation in animations {
        for channel in animation.channels() {
            let target = channel.target();
            if target.node().index() != node_index {
                continue;
            }
            let property = match target.property() {
                gltf::animation::Property::Translation => vela_scene::AnimationProperty::Position,
                gltf::animation::Property::Rotation => vela_scene::AnimationProperty::Rotation,
                gltf::animation::Property::Scale => vela_scene::AnimationProperty::Scale,
                gltf::animation::Property::MorphTargetWeights => continue,
            };
            let sampler = channel.sampler();
            let cubic = sampler.interpolation() == gltf::animation::Interpolation::CubicSpline;
            let interpolation = match sampler.interpolation() {
                gltf::animation::Interpolation::Step => vela_scene::Interpolation::Step,
                // Linear, and the cubic values without their tangents.
                _ => vela_scene::Interpolation::Linear,
            };
            let reader = channel.reader(|buffer| Some(&buffers[buffer.index()]));
            let Some(times) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = times.collect();
            let Some(outputs) = reader.read_outputs() else {
                continue;
            };
            let values: Vec<[f32; 3]> = match outputs {
                gltf::animation::util::ReadOutputs::Translations(iter) => {
                    iter.map(|value| [value[0], value[1], value[2]]).collect()
                }
                gltf::animation::util::ReadOutputs::Rotations(iter) => {
                    let mut previous = None;
                    iter.into_f32()
                        .map(|value| {
                            let euler = vela_scene::euler_degrees_from_quat(
                                glam::Quat::from_array(value),
                                previous,
                            );
                            previous = Some(euler);
                            euler
                        })
                        .collect()
                }
                gltf::animation::util::ReadOutputs::Scales(iter) => {
                    iter.map(|value| [value[0], value[1], value[2]]).collect()
                }
                gltf::animation::util::ReadOutputs::MorphTargetWeights(_) => continue,
            };
            let mut keyframes = Vec::with_capacity(times.len());
            for (index, time) in times.iter().enumerate() {
                // A cubic keyframe stores its in-tangent, value and
                // out-tangent: the value is the middle one.
                let value_index = if cubic { index * 3 + 1 } else { index };
                let Some(value) = values.get(value_index).copied() else {
                    break;
                };
                duration = duration.max(*time);
                keyframes.push(vela_scene::Keyframe {
                    time: *time,
                    value,
                    interpolation,
                });
            }
            if !keyframes.is_empty() {
                tracks.push(vela_scene::AnimationTrack {
                    property,
                    keyframes,
                });
            }
        }
        if name.is_empty()
            && let Some(animation_name) = animation.name()
        {
            name = animation_name.to_owned();
        }
    }
    if tracks.is_empty() {
        return None;
    }
    Some(vela_scene::AnimationClip {
        name: if name.is_empty() {
            "Object".to_owned()
        } else {
            name
        },
        duration,
        loop_mode: vela_scene::LoopMode::default(),
        tracks,
    })
}

/// Maps the glTF animations onto one skeleton: a channel that targets a
/// joint keeps that joint's slot, channels for other nodes are dropped.
///
/// Cubic-spline samplers are read at their keyframe values (the in/out
/// tangents are ignored), so they play as linear.
fn read_clips(
    skin: gltf::Skin<'_>,
    animations: &[gltf::Animation<'_>],
    buffers: &[gltf::buffer::Data],
) -> Vec<vela_scene::SkeletalClip> {
    let slots: HashMap<usize, usize> = skin
        .joints()
        .enumerate()
        .map(|(slot, node)| (node.index(), slot))
        .collect();
    let mut clips = Vec::new();
    for animation in animations {
        let mut channels = Vec::new();
        for channel in animation.channels() {
            let target = channel.target();
            let Some(&joint) = slots.get(&target.node().index()) else {
                continue;
            };
            let property = match target.property() {
                gltf::animation::Property::Translation => vela_scene::JointProperty::Translation,
                gltf::animation::Property::Rotation => vela_scene::JointProperty::Rotation,
                gltf::animation::Property::Scale => vela_scene::JointProperty::Scale,
                gltf::animation::Property::MorphTargetWeights => continue,
            };
            let sampler = channel.sampler();
            let cubic = sampler.interpolation() == gltf::animation::Interpolation::CubicSpline;
            let interpolation = match sampler.interpolation() {
                gltf::animation::Interpolation::Step => vela_scene::Interpolation::Step,
                // Linear, and the cubic values without their tangents.
                _ => vela_scene::Interpolation::Linear,
            };
            let reader = channel.reader(|buffer| Some(&buffers[buffer.index()]));
            let Some(times) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = times.collect();
            let Some(outputs) = reader.read_outputs() else {
                continue;
            };
            let values: Vec<[f32; 4]> = match outputs {
                gltf::animation::util::ReadOutputs::Translations(iter) => iter
                    .map(|value| [value[0], value[1], value[2], 0.0])
                    .collect(),
                gltf::animation::util::ReadOutputs::Rotations(iter) => iter
                    .into_f32()
                    .map(|value| [value[0], value[1], value[2], value[3]])
                    .collect(),
                gltf::animation::util::ReadOutputs::Scales(iter) => iter
                    .map(|value| [value[0], value[1], value[2], 0.0])
                    .collect(),
                gltf::animation::util::ReadOutputs::MorphTargetWeights(_) => continue,
            };
            let mut keyframes = Vec::with_capacity(times.len());
            for (index, time) in times.iter().enumerate() {
                // A cubic keyframe stores its in-tangent, value and
                // out-tangent: the value is the middle one.
                let value_index = if cubic { index * 3 + 1 } else { index };
                let Some(value) = values.get(value_index).copied() else {
                    break;
                };
                keyframes.push(vela_scene::JointKeyframe {
                    time: *time,
                    value,
                    interpolation,
                });
            }
            if !keyframes.is_empty() {
                channels.push(vela_scene::JointChannel {
                    joint,
                    property,
                    keyframes,
                });
            }
        }
        if !channels.is_empty() {
            clips.push(vela_scene::SkeletalClip {
                name: animation.name().unwrap_or("Animation").to_owned(),
                channels,
                events: Vec::new(),
            });
        }
    }
    clips
}

fn read_primitive(
    path: &Path,
    primitive: &gltf::Primitive<'_>,
    context: &PrimitiveImport<'_>,
    world_transform: Mat4,
    name: &str,
    skin: Option<gltf::Skin<'_>>,
) -> Result<Option<ImportedPrimitive>, RendererError> {
    let buffers = context.buffers;
    let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));
    let Some(positions) = reader.read_positions() else {
        return Ok(None);
    };
    let normals = reader.read_normals();
    let tex_coords = reader
        .read_tex_coords(0)
        .map(|reader| reader.into_f32().collect::<Vec<_>>())
        .unwrap_or_default();
    // Skinning influences: joint indices and weights per vertex, when the
    // primitive is skinned (parallel to the positions).
    let joint_indices: Option<Vec<[u16; 4]>> =
        reader.read_joints(0).map(|read| read.into_u16().collect());
    let joint_weights: Option<Vec<[f32; 4]>> =
        reader.read_weights(0).map(|read| read.into_f32().collect());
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
        let mut vertex = Vertex::new(world_position.to_array(), world_normal.to_array(), uv);
        if let (Some(joints), Some(weights)) = (&joint_indices, &joint_weights)
            && let (Some(joints), Some(weights)) = (joints.get(index), weights.get(index))
        {
            vertex.joints = *joints;
            vertex.weights = weights.map(|weight| {
                (if weight.is_finite() {
                    weight.clamp(0.0, 1.0)
                } else {
                    0.0
                } * 255.0)
                    .round() as u8
            });
        }
        data.vertices.push(vertex);
    }

    if let Some(indices) = reader.read_indices() {
        data.indices.extend(indices.into_u32());
    } else {
        data.indices.extend(0..data.vertices.len() as u32);
    }
    // Blend shapes: per-target position/normal deltas in the same vertex
    // order as the base mesh, transformed like the base geometry, plus the
    // mesh's default weights.
    for (positions, normals, _tangents) in reader.read_morph_targets() {
        data.morph_targets.push(crate::mesh::MorphTarget {
            positions: positions
                .map(|iter| {
                    iter.map(|delta| {
                        world_transform
                            .transform_vector3(glam::Vec3::from_array(delta))
                            .to_array()
                    })
                    .collect()
                })
                .unwrap_or_default(),
            normals: normals
                .map(|iter| {
                    iter.map(|delta| {
                        world_transform
                            .transform_vector3(glam::Vec3::from_array(delta))
                            .to_array()
                    })
                    .collect()
                })
                .unwrap_or_default(),
        });
    }
    data.morph_weights = Vec::new();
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
        let decode =
            |texture: gltf::Texture<'_>| decode_image(texture.source(), buffers, context.base_dir);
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
    // Skinning: JOINTS_0/WEIGHTS_0 plus the skeleton they index. Only kept
    // when the influences cover every vertex (a partial set cannot be used).
    let imported_skin = match (skin, joint_indices, joint_weights) {
        (Some(skin), Some(joints), Some(weights))
            if joints.len() == data.vertices.len() && weights.len() == data.vertices.len() =>
        {
            read_skeleton(skin.clone(), buffers, context.hierarchy).map(|skeleton| {
                let clips = read_clips(skin, context.animations, buffers);
                ImportedSkin {
                    joints,
                    weights,
                    skeleton,
                    clips,
                }
            })
        }
        _ => None,
    };
    Ok(Some(ImportedPrimitive {
        name: name.to_owned(),
        data,
        material: imported_material,
        skin: imported_skin,
        // Attached by the caller, which knows the node.
        animation: None,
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
    fn node_animations_import_as_object_clips() {
        // A triangle node animated by translation and rotation channels:
        // the primitive carries the clip, translation keys verbatim and
        // rotation keys as the engine's XYZ Euler degrees.
        let root = std::env::temp_dir().join(format!(
            "vela-gltf-anim-{}-{}",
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
        bin.extend_from_slice(
            &[0_u16, 1, 2]
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        for _ in 0..3 {
            bin.extend_from_slice(bytemuck::bytes_of(&[0.0_f32, 0.0]));
        }
        // The animation accessors need 4-byte alignment.
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let times_offset = bin.len();
        for time in [0.0_f32, 1.0] {
            bin.extend_from_slice(&time.to_le_bytes());
        }
        let translations_offset = bin.len();
        for value in [[0.0_f32, 0.0, 0.0], [0.0, 2.0, 0.0]] {
            for channel in value {
                bin.extend_from_slice(&channel.to_le_bytes());
            }
        }
        let rotations_offset = bin.len();
        let half = std::f32::consts::FRAC_1_SQRT_2;
        for value in [[0.0_f32, 0.0, 0.0, 1.0], [0.0, half, 0.0, half]] {
            for channel in value {
                bin.extend_from_slice(&channel.to_le_bytes());
            }
        }
        std::fs::write(root.join("anim.bin"), &bin).unwrap();
        let manifest = serde_json::json!({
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
                { "bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC2" },
                { "bufferView": 4, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0], "max": [1] },
                { "bufferView": 5, "componentType": 5126, "count": 2, "type": "VEC3" },
                { "bufferView": 6, "componentType": 5126, "count": 2, "type": "VEC4" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
                { "buffer": 0, "byteOffset": 36, "byteLength": 36 },
                { "buffer": 0, "byteOffset": 72, "byteLength": 6 },
                { "buffer": 0, "byteOffset": 78, "byteLength": 24 },
                { "buffer": 0, "byteOffset": times_offset, "byteLength": 8 },
                { "buffer": 0, "byteOffset": translations_offset, "byteLength": 24 },
                { "buffer": 0, "byteOffset": rotations_offset, "byteLength": 32 }
            ],
            "buffers": [ { "uri": "anim.bin", "byteLength": bin.len() } ],
            "animations": [ {
                "channels": [
                    { "sampler": 0, "target": { "node": 0, "path": "translation" } },
                    { "sampler": 1, "target": { "node": 0, "path": "rotation" } }
                ],
                "samplers": [
                    { "input": 4, "output": 5 },
                    { "input": 4, "output": 6 }
                ]
            } ]
        });
        std::fs::write(
            root.join("anim.gltf"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();

        let scene = load_gltf_scene(&root.join("anim.gltf")).unwrap();
        let animation = scene.primitives[0]
            .animation
            .as_ref()
            .expect("the node is animated");
        assert_eq!(animation.duration, 1.0);
        let position = animation
            .tracks
            .iter()
            .find(|track| matches!(track.property, vela_scene::AnimationProperty::Position))
            .expect("a translation track");
        assert_eq!(position.keyframes.len(), 2);
        assert_eq!(position.keyframes[1].value, [0.0, 2.0, 0.0]);
        let rotation = animation
            .tracks
            .iter()
            .find(|track| matches!(track.property, vela_scene::AnimationProperty::Rotation))
            .expect("a rotation track");
        assert_eq!(rotation.keyframes.len(), 2);
        // 90 degrees around Y, in the engine's Euler degrees.
        assert!(
            (rotation.keyframes[1].value[1] - 90.0).abs() < 0.01,
            "{:?}",
            rotation.keyframes[1].value
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loads_a_skinned_gltf_with_its_skeleton() {
        let root = std::env::temp_dir().join(format!(
            "vela-gltf-skin-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();

        let positions = [[0.0_f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let joints = [[0_u16, 1, 0, 0], [1, 0, 0, 0], [0, 0, 1, 0]];
        let weights = [
            [0.75_f32, 0.25, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ];
        let indices = [0_u16, 1, 2];
        let mut bin = Vec::new();
        for position in positions {
            bin.extend_from_slice(bytemuck::bytes_of(&position));
        }
        let joints_offset = bin.len();
        for joint in joints {
            bin.extend_from_slice(bytemuck::cast_slice(&joint));
        }
        let weights_offset = bin.len();
        for weight in weights {
            bin.extend_from_slice(bytemuck::cast_slice(&weight));
        }
        let indices_offset = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&indices));
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let ibm_offset = bin.len();
        // The inverse of each joint's bind world: root at x=2, tip at (2,3).
        for matrix in [
            glam::Mat4::from_translation(glam::Vec3::new(-2.0, 0.0, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(-2.0, -3.0, 0.0)),
        ] {
            bin.extend_from_slice(bytemuck::cast_slice(&matrix.to_cols_array()));
        }
        // An animation rotating the tip joint 90 degrees over one second.
        let times_offset = bin.len();
        for time in [0.0_f32, 1.0] {
            bin.extend_from_slice(bytemuck::bytes_of(&time));
        }
        let rotations_offset = bin.len();
        for rotation in [
            glam::Quat::IDENTITY,
            glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        ] {
            bin.extend_from_slice(bytemuck::cast_slice(&rotation.to_array()));
        }
        let bin_len = bin.len();
        std::fs::write(root.join("skin.bin"), &bin).unwrap();

        let manifest = format!(
            r#"{{
  "asset": {{ "version": "2.0" }},
  "scene": 0,
  "scenes": [ {{ "nodes": [0, 1] }} ],
  "nodes": [
    {{ "mesh": 0, "skin": 0 }},
    {{ "name": "root", "translation": [2.0, 0.0, 0.0], "children": [2] }},
    {{ "name": "tip", "translation": [0.0, 3.0, 0.0] }}
  ],
  "skins": [ {{ "joints": [1, 2], "inverseBindMatrices": 4 }} ],
  "animations": [ {{
    "name": "Wave",
    "samplers": [ {{ "input": 5, "output": 6, "interpolation": "LINEAR" }} ],
    "channels": [ {{ "sampler": 0, "target": {{ "node": 2, "path": "rotation" }} }} ]
  }} ],
  "meshes": [ {{ "primitives": [ {{
    "attributes": {{ "POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2 }},
    "indices": 3,
    "mode": 4
  }} ] }} ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] }},
    {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "VEC4" }},
    {{ "bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4" }},
    {{ "bufferView": 3, "componentType": 5123, "count": 3, "type": "SCALAR" }},
    {{ "bufferView": 4, "componentType": 5126, "count": 2, "type": "MAT4" }},
    {{ "bufferView": 5, "componentType": 5126, "count": 2, "type": "SCALAR" }},
    {{ "bufferView": 6, "componentType": 5126, "count": 2, "type": "VEC4" }}
  ],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": {joints_offset}, "byteLength": 24 }},
    {{ "buffer": 0, "byteOffset": {weights_offset}, "byteLength": 48 }},
    {{ "buffer": 0, "byteOffset": {indices_offset}, "byteLength": 6 }},
    {{ "buffer": 0, "byteOffset": {ibm_offset}, "byteLength": 128 }},
    {{ "buffer": 0, "byteOffset": {times_offset}, "byteLength": 8 }},
    {{ "buffer": 0, "byteOffset": {rotations_offset}, "byteLength": 32 }}
  ],
  "buffers": [ {{ "uri": "skin.bin", "byteLength": {bin_len} }} ]
}}"#
        );
        let path = root.join("skin.gltf");
        std::fs::write(&path, manifest).unwrap();

        let imported = load_gltf_primitive(&path, 0).unwrap();
        let skin = imported.skin.expect("the primitive is skinned");
        assert_eq!(skin.joints[0], [0, 1, 0, 0]);
        assert_eq!(skin.weights[2], [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(skin.skeleton.joints.len(), 2);
        assert_eq!(skin.skeleton.joints[0].name, "root");
        assert_eq!(skin.skeleton.joints[1].name, "tip");
        assert_eq!(skin.skeleton.joints[1].parent, Some(0));
        // The skinned mesh node's own transform is ignored: vertices stay
        // in the space the skin expects.
        assert_eq!(imported.data.vertices[0].position, [0.0, 0.0, 0.0]);
        // The bind pose palette is the identity when the inverse bind
        // matrices invert the bind world.
        for matrix in skin.skeleton.joint_matrices(&skin.skeleton.rest_pose()) {
            for (actual, expected) in matrix
                .to_cols_array()
                .iter()
                .zip(glam::Mat4::IDENTITY.to_cols_array())
            {
                assert!((actual - expected).abs() < 1e-5);
            }
        }
        // The animation is mapped onto the skeleton by joint slot.
        assert_eq!(skin.clips.len(), 1);
        let clip = &skin.clips[0];
        assert_eq!(clip.name, "Wave");
        assert_eq!(clip.channels.len(), 1);
        assert_eq!(clip.channels[0].joint, 1, "the tip joint");
        assert_eq!(
            clip.channels[0].property,
            vela_scene::JointProperty::Rotation
        );
        let half = clip.sample(0.5, &skin.skeleton.rest_pose());
        let expected = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
        assert!(
            half[1].rotation.dot(expected).abs() > 0.999,
            "{:?}",
            half[1].rotation
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loads_morph_targets_and_default_weights() {
        let root = std::env::temp_dir().join(format!(
            "vela-gltf-morph-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let mut bin = Vec::new();
        for value in [
            // positions
            0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // normals
            0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, // morph position deltas
            0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0,
        ] {
            bin.extend_from_slice(&value.to_le_bytes());
        }
        let indices = [0_u16, 1, 2]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        bin.extend_from_slice(&indices);
        std::fs::write(root.join("morph.bin"), &bin).unwrap();

        let manifest = r#"{
  "asset": { "version": "2.0" },
  "scene": 0,
  "scenes": [ { "nodes": [0] } ],
  "nodes": [ { "mesh": 0 } ],
  "meshes": [ { "weights": [0.5], "primitives": [ {
    "attributes": { "POSITION": 0, "NORMAL": 1 },
    "indices": 2,
    "targets": [ { "POSITION": 3 } ],
    "mode": 4
  } ] } ],
  "accessors": [
    { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
    { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3" },
    { "bufferView": 2, "componentType": 5123, "count": 3, "type": "SCALAR" },
    { "bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC3" }
  ],
  "bufferViews": [
    { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
    { "buffer": 0, "byteOffset": 36, "byteLength": 36 },
    { "buffer": 0, "byteOffset": 108, "byteLength": 6 },
    { "buffer": 0, "byteOffset": 72, "byteLength": 36 }
  ],
  "buffers": [ { "uri": "morph.bin", "byteLength": 114 } ]
}"#;
        let path = root.join("morph.gltf");
        std::fs::write(&path, manifest).unwrap();

        let imported = load_gltf_mesh(&path).unwrap();
        assert_eq!(imported.data.morph_targets.len(), 1);
        assert_eq!(imported.data.morph_targets[0].positions[0], [0.0, 1.0, 0.0]);
        assert!(imported.data.morph_targets[0].normals.is_empty());
        assert_eq!(imported.data.morph_weights, vec![0.5]);

        // Half of the delta moves the vertex half way.
        let morphed = imported.data.morphed(&imported.data.morph_weights);
        assert_eq!(morphed.vertices[0].position, [0.0, 0.5, 0.0]);
        // A zero weight changes nothing.
        let rest = imported.data.morphed(&[0.0]);
        assert_eq!(rest.vertices[0].position, [0.0, 0.0, 0.0]);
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
