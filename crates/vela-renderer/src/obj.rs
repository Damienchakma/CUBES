//! Wavefront OBJ import.
//!
//! The text format is read directly: `v`/`vn`/`vt` fill the vertex pools and
//! `f` builds faces from `v/vt/vn` triplets (1-based; negative indices count
//! from the end). Polygons are triangulated as a fan, and the same
//! position/uv/normal combination is one output vertex.
//!
//! Files without normals get smooth normals: every face normal is
//! accumulated per position and normalised. Materials (`usemtl` and the MTL
//! file) are not imported - the primitive carries no material, so the
//! material authored in the scene stays in charge. One OBJ file is one
//! primitive.

use crate::backend::RendererError;
use crate::gltf::{ImportedPrimitive, ImportedScene};
use crate::mesh::{MeshData, Vertex};
use glam::Vec3;
use std::collections::HashMap;
use std::path::Path;

/// Loads an OBJ file as a one-primitive scene.
pub fn load_obj_scene(path: &Path) -> Result<ImportedScene, RendererError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        RendererError::Model(format!("{} could not be read: {error}", path.display()))
    })?;
    let primitive = parse_obj(&text, path)?;
    Ok(ImportedScene {
        primitives: vec![primitive],
    })
}

/// One face corner of an OBJ face: the indices into the position, uv and
/// normal pools (already zero-based).
type Corner = (usize, Option<usize>, Option<usize>);

/// Parses OBJ text into one primitive. `path` only labels errors.
pub fn parse_obj(text: &str, path: &Path) -> Result<ImportedPrimitive, RendererError> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut triangles: Vec<[Corner; 3]> = Vec::new();

    let invalid = |line_number: usize, detail: &str| {
        RendererError::Model(format!("{}:{}: {detail}", path.display(), line_number + 1))
    };

    for (line_number, line) in text.lines().enumerate() {
        // Comments run to the end of the line.
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("v") => {
                let values = floats(&mut parts, 3)
                    .ok_or_else(|| invalid(line_number, "a position needs three numbers"))?;
                positions.push([values[0], values[1], values[2]]);
            }
            Some("vn") => {
                let values = floats(&mut parts, 3)
                    .ok_or_else(|| invalid(line_number, "a normal needs three numbers"))?;
                normals.push([values[0], values[1], values[2]]);
            }
            Some("vt") => {
                let values = floats(&mut parts, 2)
                    .ok_or_else(|| invalid(line_number, "a uv needs two numbers"))?;
                uvs.push([values[0], values[1]]);
            }
            Some("f") => {
                let mut face: Vec<Corner> = Vec::new();
                for token in parts {
                    let corner = resolve_corner(token, positions.len(), uvs.len(), normals.len())
                        .ok_or_else(|| {
                        invalid(line_number, &format!("bad face index '{token}'"))
                    })?;
                    face.push(corner);
                }
                if face.len() < 3 {
                    continue;
                }
                // Fan triangulation: (0, i, i+1) keeps the winding.
                for index in 1..face.len() - 1 {
                    triangles.push([face[0], face[index], face[index + 1]]);
                }
            }
            // Groups, materials, smoothing and the rest are ignored.
            _ => {}
        }
    }

    if triangles.is_empty() {
        return Err(RendererError::EmptyAsset(path.display().to_string()));
    }

    // Smooth normals for the corners that carry none: accumulate every
    // face normal per position.
    let mut accumulated: HashMap<usize, Vec3> = HashMap::new();
    for triangle in &triangles {
        let [a, b, c] = triangle.map(|(position, _, _)| Vec3::from_array(positions[position]));
        let face_normal = (b - a).cross(c - a);
        if face_normal.length_squared() > 1e-20 {
            for (position, _, _) in triangle {
                *accumulated.entry(*position).or_insert(Vec3::ZERO) += face_normal;
            }
        }
    }

    let mut data = MeshData::default();
    let mut seen: HashMap<Corner, u32> = HashMap::new();
    for triangle in triangles {
        for (position, uv, normal) in triangle {
            let index = *seen.entry((position, uv, normal)).or_insert_with(|| {
                let normal = match normal {
                    Some(normal) => Vec3::from_array(normals[normal]).normalize_or_zero(),
                    None => accumulated
                        .get(&position)
                        .copied()
                        .unwrap_or(Vec3::Y)
                        .normalize_or_zero(),
                };
                let uv = uv.map(|uv| uvs[uv]).unwrap_or([0.0, 0.0]);
                data.vertices
                    .push(Vertex::new(positions[position], normal.to_array(), uv));
                (data.vertices.len() - 1) as u32
            });
            data.indices.push(index);
        }
    }

    Ok(ImportedPrimitive {
        name: path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("obj")
            .to_owned(),
        data,
        material: None,
        skin: None,
        animation: None,
    })
}

fn floats<'a>(parts: &mut impl Iterator<Item = &'a str>, count: usize) -> Option<Vec<f32>> {
    let values: Vec<f32> = parts
        .take(count)
        .map(|part| part.parse::<f32>().ok())
        .collect::<Option<_>>()?;
    (values.len() == count && values.iter().all(|value| value.is_finite())).then_some(values)
}

/// One `v`, `v/vt`, `v//vn` or `v/vt/vn` corner, resolved to zero-based
/// indices (negative values count from the end of their pool).
fn resolve_corner(token: &str, positions: usize, uvs: usize, normals: usize) -> Option<Corner> {
    let mut fields = token.split('/');
    let position = resolve_index(fields.next()?, positions)?;
    let uv = match fields.next() {
        Some("") | None => None,
        Some(field) => Some(resolve_index(field, uvs)?),
    };
    let normal = match fields.next() {
        Some("") | None => None,
        Some(field) => Some(resolve_index(field, normals)?),
    };
    Some((position, uv, normal))
}

fn resolve_index(field: &str, count: usize) -> Option<usize> {
    let value: i64 = field.parse().ok()?;
    if value > 0 {
        let index = (value - 1) as usize;
        (index < count).then_some(index)
    } else if value < 0 {
        let index = count as i64 + value;
        (index >= 0 && index < count as i64).then_some(index as usize)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> ImportedPrimitive {
        parse_obj(text, Path::new("test.obj")).unwrap()
    }

    #[test]
    fn a_quad_becomes_two_triangles_with_its_winding() {
        let primitive = parse(
            "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\n\
             vn 0 0 1\n\
             f 1//1 2//1 3//1 4//1\n",
        );
        assert_eq!(primitive.data.vertices.len(), 4);
        assert_eq!(primitive.data.indices, vec![0, 1, 2, 0, 2, 3]);
        assert_eq!(primitive.data.vertices[0].normal, [0.0, 0.0, 1.0]);
        assert!(primitive.material.is_none());
        assert!(primitive.skin.is_none());
    }

    #[test]
    fn uvs_are_read_and_negative_indices_count_from_the_end() {
        let primitive = parse(
            "v 0 0 0\nv 1 0 0\nv 0 1 0\n\
             vt 0 0\nvt 1 0\nvt 0 1\n\
             f -3/1 -2/2 -1/3\n",
        );
        assert_eq!(primitive.data.indices, vec![0, 1, 2]);
        assert_eq!(primitive.data.vertices[0].uv, [0.0, 0.0]);
        assert_eq!(primitive.data.vertices[1].uv, [1.0, 0.0]);
        assert_eq!(primitive.data.vertices[2].uv, [0.0, 1.0]);
    }

    #[test]
    fn a_file_without_normals_gets_smooth_normals() {
        // Two triangles in the plane z=0 share an edge: the shared corners
        // have one normal, the outer ones too - all facing +Z.
        let primitive = parse(
            "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\n\
             f 1 2 3\nf 1 3 4\n",
        );
        for vertex in &primitive.data.vertices {
            assert!((vertex.normal[2] - 1.0).abs() < 1e-6, "{:?}", vertex.normal);
        }
        // The shared corners 1 and 3 are one vertex each.
        assert_eq!(primitive.data.vertices.len(), 4);
    }

    #[test]
    fn comments_groups_and_materials_are_ignored_and_bad_faces_fail() {
        let primitive = parse(
            "# a comment\no name\nusemtl stone\ns 1\n\
             v 0 0 0\nv 1 0 0\nv 0 1 0\n\
             f 1 2 3 # trailing comment\n",
        );
        assert_eq!(primitive.data.indices.len(), 3);

        let error = parse_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 9\n", Path::new("bad.obj"));
        assert!(
            matches!(error, Err(RendererError::Model(message)) if message.contains("bad.obj:4"))
        );
        assert!(matches!(
            parse_obj("# nothing\n", Path::new("empty.obj")),
            Err(RendererError::EmptyAsset(_))
        ));
    }
}
