//! Wavefront FBX import (ASCII files, geometry only).
//!
//! FBX is Autodesk's interchange format. Its binary form is a proprietary
//! tagged binary and is not read here; the ASCII form is a small
//! node/property text grammar that this module parses into a tree.
//!
//! From the tree only mesh geometry is taken: `Vertices`,
//! `PolygonVertexIndex` (triangulated as a fan, like the OBJ reader),
//! per-corner normals and UVs when the layer elements are
//! `ByPolygonVertex`/`Direct`, and computed smooth normals otherwise.
//! Materials, skins, animations, transforms and the scene graph are not
//! imported - one primitive per geometry node, like a multi-primitive glTF.
//! Every geometry is returned in its own space; the caller decides where it
//! goes.

use crate::backend::RendererError;
use crate::gltf::{ImportedPrimitive, ImportedScene};
use crate::mesh::{MeshData, Vertex};
use glam::Vec3;
use std::path::Path;

/// The magic of a binary FBX file ("Kaydara FBX Binary  \0").
const BINARY_MAGIC: &[u8] = b"Kaydara FBX Binary";

/// Whether a path's extension is FBX.
pub fn is_fbx(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("fbx"))
}

/// Loads the geometries of an ASCII FBX file.
pub fn load_fbx_scene(path: &Path) -> Result<ImportedScene, RendererError> {
    let bytes = std::fs::read(path).map_err(|error| {
        RendererError::Model(format!("{} could not be read: {error}", path.display()))
    })?;
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("fbx")
        .to_owned();
    let primitives = parse_fbx(&bytes, &name)?;
    if primitives.is_empty() {
        return Err(RendererError::EmptyAsset(path.display().to_string()));
    }
    Ok(ImportedScene { primitives })
}

/// One parsed FBX node: a name, the flat properties before its block and
/// the child nodes inside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FbxNode {
    pub name: String,
    pub values: Vec<FbxValue>,
    pub children: Vec<FbxNode>,
}

/// A property of an FBX node.
#[derive(Clone, Debug, PartialEq)]
pub enum FbxValue {
    Number(f64),
    /// A quoted string or a bare identifier (`T`, `Y`, `Model::Name`).
    Text(String),
}

impl FbxValue {
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }
}

impl FbxNode {
    /// The first child with this name.
    pub fn child(&self, name: &str) -> Option<&FbxNode> {
        self.children.iter().find(|child| child.name == name)
    }

    /// Every child with this name.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a FbxNode> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The numbers of an FBX array node (`Vertices: *N { a: ... }`): the
    /// values of its `a` child, or its own values when it is flat.
    pub fn array(&self) -> Vec<f64> {
        match self.child("a") {
            Some(array) => array
                .values
                .iter()
                .filter_map(FbxValue::as_number)
                .collect(),
            None => self.values.iter().filter_map(FbxValue::as_number).collect(),
        }
    }

    /// The text of the first value, if any.
    pub fn first_text(&self) -> Option<&str> {
        self.values.first().and_then(FbxValue::as_text)
    }
}

/// Parses ASCII FBX text into its top-level nodes and turns every geometry
/// into a primitive. `name` names the primitives.
pub fn parse_fbx(bytes: &[u8], name: &str) -> Result<Vec<ImportedPrimitive>, RendererError> {
    if bytes.starts_with(BINARY_MAGIC) {
        return Err(RendererError::Model(
            "binary FBX is not supported; export the file as ASCII FBX".to_owned(),
        ));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| RendererError::Model("the FBX file is not ASCII text".to_owned()))?;
    let tokens = tokenize(text);
    let mut parser = Parser { tokens, cursor: 0 };
    let document = parser.parse_document();
    let mut primitives = Vec::new();
    let mut index = 0;
    collect_geometries(&document, name, &mut index, &mut primitives);
    Ok(primitives)
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    String(String),
    Open,
    Close,
    Colon,
    Comma,
}

fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];
        match character {
            _ if character.is_whitespace() => {}
            ';' => {
                // A comment runs to the end of the line.
                rest = rest.split_once('\n').map(|(_, tail)| tail).unwrap_or("");
            }
            '{' => tokens.push(Token::Open),
            '}' => tokens.push(Token::Close),
            ':' => tokens.push(Token::Colon),
            ',' => tokens.push(Token::Comma),
            '"' => {
                let (value, tail) = rest.split_once('"').unwrap_or((rest, ""));
                tokens.push(Token::String(value.to_owned()));
                rest = tail;
            }
            _ => {
                let end = rest
                    .find(|candidate: char| {
                        candidate.is_whitespace()
                            || matches!(candidate, '{' | '}' | ':' | ',' | '"' | ';')
                    })
                    .unwrap_or(rest.len());
                let word = format!("{character}{}", &rest[..end]);
                rest = &rest[end..];
                tokens.push(Token::Word(word));
            }
        }
    }
    tokens
}

struct Parser {
    tokens: Vec<Token>,
    cursor: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.cursor)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.cursor).cloned();
        if token.is_some() {
            self.cursor += 1;
        }
        token
    }

    fn parse_document(&mut self) -> Vec<FbxNode> {
        let mut nodes = Vec::new();
        while self.peek().is_some() {
            if let Some(node) = self.parse_node() {
                nodes.push(node);
            } else {
                // Never spin on a stray token.
                self.cursor += 1;
            }
        }
        nodes
    }

    fn parse_node(&mut self) -> Option<FbxNode> {
        let name = match self.next()? {
            Token::Word(word) => word,
            _ => return None,
        };
        let mut values = Vec::new();
        loop {
            // A word followed by a colon starts the NEXT node (FBX has no
            // other separator): the current one ends here without a block.
            if matches!(self.peek(), Some(Token::Word(_)))
                && matches!(self.tokens.get(self.cursor + 1), Some(Token::Colon))
            {
                return Some(FbxNode {
                    name,
                    values,
                    children: Vec::new(),
                });
            }
            match self.peek().cloned()? {
                Token::Colon | Token::Comma => {
                    self.cursor += 1;
                }
                Token::Open => {
                    self.cursor += 1;
                    let mut children = Vec::new();
                    loop {
                        match self.peek() {
                            Some(Token::Close) => {
                                self.cursor += 1;
                                break;
                            }
                            Some(_) => match self.parse_node() {
                                Some(child) => children.push(child),
                                None => {
                                    self.cursor += 1;
                                }
                            },
                            None => break,
                        }
                    }
                    return Some(FbxNode {
                        name,
                        values,
                        children,
                    });
                }
                Token::Word(word) => {
                    self.cursor += 1;
                    values.push(match word.parse::<f64>() {
                        Ok(number) => FbxValue::Number(number),
                        Err(_) => FbxValue::Text(word),
                    });
                }
                Token::String(value) => {
                    self.cursor += 1;
                    values.push(FbxValue::Text(value));
                }
                // The next node starts without a block.
                Token::Close => {
                    return Some(FbxNode {
                        name,
                        values,
                        children: Vec::new(),
                    });
                }
            }
        }
    }
}

/// Walks the document for `Geometry` nodes and appends their primitives.
fn collect_geometries(
    nodes: &[FbxNode],
    name: &str,
    index: &mut usize,
    primitives: &mut Vec<ImportedPrimitive>,
) {
    for node in nodes {
        if node.name == "Geometry"
            && let Some(data) = geometry_mesh(node)
        {
            primitives.push(ImportedPrimitive {
                name: format!("{name} #{}", *index),
                data,
                material: None,
                skin: None,
            });
            *index += 1;
        }
        collect_geometries(&node.children, name, index, primitives);
    }
}

/// Builds the mesh of one geometry node, or `None` when it has no polygons.
///
/// Corners are emitted without deduplication (each triangle owns its three
/// vertices), which keeps the per-corner UV and normal layers exact.
fn geometry_mesh(geometry: &FbxNode) -> Option<MeshData> {
    let positions: Vec<[f32; 3]> = geometry
        .child("Vertices")?
        .array()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|chunk| [chunk[0] as f32, chunk[1] as f32, chunk[2] as f32])
        .collect();
    if positions.is_empty() {
        return None;
    }
    let uv = layer_floats(geometry, "LayerElementUV", "UV", 2);
    let normals = layer_floats(geometry, "LayerElementNormal", "Normals", 3);
    // The polygon corners in file order; a negative index ends its polygon
    // (`~value` is the real index).
    let mut corners: Vec<u32> = Vec::new();
    let mut polygons: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for value in geometry.child("PolygonVertexIndex")?.array() {
        let value = value as i64;
        let (position, last) = if value < 0 {
            ((!value) as u32, true)
        } else {
            (value as u32, false)
        };
        if position as usize >= positions.len() {
            continue;
        }
        corners.push(position);
        if last {
            polygons.push((start, corners.len()));
            start = corners.len();
        }
    }
    // Fan-triangulate every polygon, keeping the non-degenerate triangles.
    let mut triangles: Vec<[usize; 3]> = Vec::new();
    for (begin, end) in polygons {
        for index in begin + 1..end.saturating_sub(1) {
            let triangle = [begin, index, index + 1];
            let points =
                triangle.map(|corner| Vec3::from_array(positions[corners[corner] as usize]));
            let face = (points[1] - points[0]).cross(points[2] - points[0]);
            if face.length_squared() > 1e-20 {
                triangles.push(triangle);
            }
        }
    }
    if triangles.is_empty() {
        return None;
    }
    // Smooth normals for files that carry none: the face normals around a
    // position add up.
    let mut accumulated: Vec<Vec3> = vec![Vec3::ZERO; positions.len()];
    for triangle in &triangles {
        let points = triangle.map(|corner| Vec3::from_array(positions[corners[corner] as usize]));
        let face = (points[1] - points[0]).cross(points[2] - points[0]);
        for corner in triangle {
            accumulated[corners[*corner] as usize] += face;
        }
    }
    let mut data = MeshData::default();
    for triangle in &triangles {
        for corner in triangle {
            let position_index = corners[*corner] as usize;
            let uv_value = uv
                .as_ref()
                .and_then(|values| Some([*values.get(corner * 2)?, *values.get(corner * 2 + 1)?]))
                .unwrap_or([0.0, 0.0]);
            let normal = normals
                .as_ref()
                .and_then(|values| {
                    Some(Vec3::new(
                        *values.get(corner * 3)?,
                        *values.get(corner * 3 + 1)?,
                        *values.get(corner * 3 + 2)?,
                    ))
                })
                .filter(|normal| normal.length_squared() > 1e-12)
                .unwrap_or_else(|| accumulated[position_index].normalize_or_zero());
            data.vertices.push(Vertex::new(
                positions[position_index],
                normal.to_array(),
                uv_value,
            ));
            data.indices.push((data.vertices.len() - 1) as u32);
        }
    }
    Some(data)
}
/// The floats of a layered element (`LayerElementUV`, `LayerElementNormal`)
/// when it is stored directly per polygon vertex.
fn layer_floats(geometry: &FbxNode, element: &str, array: &str, stride: usize) -> Option<Vec<f32>> {
    let layer = geometry.child(element)?;
    let mapping = layer.child("MappingInformationType")?.first_text()?;
    let reference = layer.child("ReferenceInformationType")?.first_text()?;
    if mapping != "ByPolygonVertex" || reference != "Direct" {
        return None;
    }
    let values: Vec<f32> = layer
        .child(array)?
        .array()
        .into_iter()
        .map(|value| value as f32)
        .collect();
    values.len().is_multiple_of(stride).then_some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-triangle quad with per-corner normals and UVs.
    const QUAD: &str = "\
; FBX 7.4.0 project file
FBXHeaderExtension:  {
    FBXHeaderVersion: 1003
}
Objects:  {
    Geometry: 1234, \"Geometry::\", \"Mesh\" {
        Vertices: *12 {
            a: 0,0,0, 1,0,0, 1,1,0, 0,1,0
        }
        PolygonVertexIndex: *4 {
            a: 0,1,2,-4
        }
        LayerElementNormal: 0 {
            Version: 102
            Name: \"\"
            MappingInformationType: \"ByPolygonVertex\"
            ReferenceInformationType: \"Direct\"
            Normals: *12 {
                a: 0,0,1, 0,0,1, 0,0,1, 0,0,1
            }
        }
        LayerElementUV: 0 {
            Name: \"UVMap\"
            MappingInformationType: \"ByPolygonVertex\"
            ReferenceInformationType: \"Direct\"
            UV: *8 {
                a: 0,0, 1,0, 1,1, 0,1
            }
        }
    }
}
";

    #[test]
    fn an_ascii_fbx_quad_parses_into_a_triangulated_mesh() {
        let primitives = parse_fbx(QUAD.as_bytes(), "quad").unwrap();
        assert_eq!(primitives.len(), 1);
        let primitive = &primitives[0];
        assert_eq!(primitive.name, "quad #0");
        assert_eq!(primitive.data.indices.len(), 6, "one quad is two triangles");
        // Two triangles, three vertices each (no deduplication).
        assert_eq!(primitive.data.vertices.len(), 6);
        for vertex in &primitive.data.vertices {
            assert_eq!(vertex.normal, [0.0, 0.0, 1.0]);
        }
        // The UVs come from the per-corner layer.
        assert!(
            primitive
                .data
                .vertices
                .iter()
                .any(|vertex| vertex.uv == [1.0, 0.0])
        );
        // Every index is in range.
        assert!(
            primitive
                .data
                .indices
                .iter()
                .all(|index| (*index as usize) < primitive.data.vertices.len())
        );
    }

    #[test]
    fn binary_fbx_and_garbage_are_rejected_with_a_reason() {
        let error = parse_fbx(b"Kaydara FBX Binary  \0\x1a\x00", "robot").unwrap_err();
        assert!(error.to_string().contains("binary FBX"), "{error}");
        // Empty text has no geometry (the loader turns that into an
        // EmptyAsset error).
        assert!(parse_fbx(b"", "empty").unwrap().is_empty());
        // Without normals or UVs the mesh still comes out, with smooth
        // computed normals.
        let text = "Objects: { Geometry: 1 { Vertices: *9 { a: 0,0,0, 1,0,0, 0,1,0 } \
                    PolygonVertexIndex: *3 { a: 0,1,-3 } } }";
        let primitives = parse_fbx(text.as_bytes(), "tri").unwrap();
        assert_eq!(primitives[0].data.vertices.len(), 3);
        for vertex in &primitives[0].data.vertices {
            assert!((Vec3::from_array(vertex.normal).length() - 1.0).abs() < 1e-4);
        }
    }
}
