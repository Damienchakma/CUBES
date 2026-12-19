//! Model import dispatch across the supported formats.
//!
//! glTF/GLB (static meshes, skins and clips), Wavefront OBJ and ASCII FBX
//! (geometry only) are the formats the engine imports; the extension picks
//! the importer so every host (editor drop, runtime, Render Lab snapshot)
//! goes through one call.

use crate::backend::RendererError;
use crate::gltf::ImportedPrimitive;
use std::path::Path;

/// Whether a path is a Wavefront OBJ (case-insensitive extension).
pub fn is_obj(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("obj"))
}

/// The number of importable primitives of a model file. An OBJ is always one;
/// an FBX has one per geometry.
pub fn model_primitive_count(path: &Path) -> Result<usize, RendererError> {
    if is_obj(path) {
        Ok(1)
    } else if crate::fbx::is_fbx(path) {
        Ok(crate::fbx::load_fbx_scene(path)?.primitives.len())
    } else {
        crate::gltf::gltf_primitive_count(path)
    }
}

/// Loads one primitive of a model file, choosing the importer by extension.
pub fn load_model_primitive(path: &Path, index: usize) -> Result<ImportedPrimitive, RendererError> {
    if is_obj(path) {
        let scene = crate::obj::load_obj_scene(path)?;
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
    } else if crate::fbx::is_fbx(path) {
        let scene = crate::fbx::load_fbx_scene(path)?;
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
    } else {
        crate::gltf::load_gltf_primitive(path, index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_picks_the_importer() {
        assert!(is_obj(Path::new("assets/rock.OBJ")));
        assert!(!is_obj(Path::new("assets/robot.glb")));
        assert_eq!(model_primitive_count(Path::new("rock.obj")).unwrap(), 1);
        assert!(crate::fbx::is_fbx(Path::new("assets/robot.FBX")));
    }
}
