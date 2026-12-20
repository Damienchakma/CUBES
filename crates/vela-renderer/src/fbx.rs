//! Wavefront FBX import (ASCII and binary files, geometry only).
//!
//! FBX is Autodesk's interchange format. The ASCII form is a small
//! node/property text grammar; the binary form is a nested record container
//! with typed properties (zlib-compressed arrays for the mesh data). Both
//! are read into the same node tree.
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

/// Parses an FBX file - ASCII text or the binary container - into its
/// top-level nodes and turns every geometry into a primitive. `name` names
/// the primitives.
pub fn parse_fbx(bytes: &[u8], name: &str) -> Result<Vec<ImportedPrimitive>, RendererError> {
    let document = if bytes.starts_with(BINARY_MAGIC) {
        parse_binary_fbx(bytes)?
    } else {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| RendererError::Model("the FBX file is not ASCII text".to_owned()))?;
        let tokens = tokenize(text);
        let mut parser = Parser { tokens, cursor: 0 };
        parser.parse_document()
    };
    let mut primitives = Vec::new();
    let mut index = 0;
    collect_geometries(&document, name, &mut index, &mut primitives);
    Ok(primitives)
}

/// The full binary header before the version: the magic, two spaces, a NUL,
/// `0x1a` and `0x00`.
const BINARY_HEADER_LEN: usize = 23;

/// Reads a binary FBX container into the same node tree the ASCII parser
/// builds, so the geometry extraction is shared.
///
/// Layout (FBX 7.x): a fixed header, a little-endian `u32` version, then
/// nested records. A record is `EndOffset`, `NumProperties`,
/// `PropertyListLen` - `u32` each before version 7500, `u64` after - a `u8`
/// name length, the name, the properties and the child records, ending at
/// the absolute `EndOffset`. An all-zero record closes the current level.
fn parse_binary_fbx(bytes: &[u8]) -> Result<Vec<FbxNode>, RendererError> {
    let mut reader = BinaryReader {
        bytes,
        cursor: BINARY_HEADER_LEN,
    };
    let version = reader.u32()?;
    read_binary_nodes(&mut reader, version >= 7500)
}

fn read_binary_nodes(
    reader: &mut BinaryReader<'_>,
    wide: bool,
) -> Result<Vec<FbxNode>, RendererError> {
    let mut nodes = Vec::new();
    loop {
        let (end_offset, property_count, property_len) = if wide {
            (reader.u64()?, reader.u64()?, reader.u64()?)
        } else {
            (
                u64::from(reader.u32()?),
                u64::from(reader.u32()?),
                u64::from(reader.u32()?),
            )
        };
        let name_len = reader.u8()? as usize;
        if end_offset == 0 {
            // The null record that closes this level.
            break;
        }
        let name = String::from_utf8_lossy(reader.take(name_len)?).into_owned();
        let properties_end = reader
            .cursor
            .checked_add(property_len as usize)
            .filter(|end| *end <= reader.bytes.len())
            .ok_or_else(|| malformed("a property list runs past the end of the file"))?;
        let mut values = Vec::new();
        for _ in 0..property_count {
            read_binary_property(reader, &mut values)?;
        }
        // Trust the declared end over the parsed values: some exporters pad.
        reader.cursor = properties_end;
        let end_offset = usize::try_from(end_offset)
            .map_err(|_| malformed("a record offset does not fit this machine"))?;
        if end_offset > reader.bytes.len() {
            return Err(malformed("a record ends outside the file"));
        }
        // A record has children exactly when its declared end lies past the
        // properties; a leaf must not read its next sibling as a child.
        let mut children = Vec::new();
        while reader.cursor < end_offset {
            children.extend(read_binary_nodes(reader, wide)?);
        }
        if reader.cursor != end_offset {
            return Err(malformed("a record ends outside its declared offset"));
        }
        nodes.push(FbxNode {
            name,
            values,
            children,
        });
    }
    Ok(nodes)
}

/// One typed property, appended to `values`.
///
/// Array properties are expanded into plain number values: `FbxNode::array`
/// already falls back to the node's own values when there is no `a` child,
/// so mesh data reads the same from both containers.
fn read_binary_property(
    reader: &mut BinaryReader<'_>,
    values: &mut Vec<FbxValue>,
) -> Result<(), RendererError> {
    let kind = reader.u8()?;
    match kind {
        b'Y' => values.push(FbxValue::Number(f64::from(reader.i16()?))),
        b'C' => values.push(FbxValue::Number(f64::from(reader.u8()?))),
        b'I' => values.push(FbxValue::Number(f64::from(reader.i32()?))),
        b'F' => values.push(FbxValue::Number(f64::from(reader.f32()?))),
        b'D' => values.push(FbxValue::Number(reader.f64()?)),
        b'L' => values.push(FbxValue::Number(reader.i64()? as f64)),
        b'S' | b'R' => {
            let length = reader.u32()? as usize;
            let text = String::from_utf8_lossy(reader.take(length)?).into_owned();
            values.push(FbxValue::Text(text));
        }
        b'f' | b'd' | b'i' | b'l' | b'b' => {
            let count = reader.u32()? as usize;
            let encoding = reader.u32()?;
            let byte_length = reader.u32()? as usize;
            let raw = reader.take(byte_length)?;
            let data = match encoding {
                0 => raw.to_vec(),
                1 => inflate(raw)?,
                other => {
                    return Err(malformed(&format!(
                        "an array uses unknown compression {other}"
                    )));
                }
            };
            let element = match kind {
                b'f' | b'i' => 4,
                b'd' | b'l' => 8,
                _ => 1,
            };
            if data.len() < count * element {
                return Err(malformed("an array is shorter than its element count"));
            }
            for chunk in data.chunks_exact(element).take(count) {
                let value = match kind {
                    b'f' => f64::from(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])),
                    b'd' => f64::from_le_bytes(chunk.try_into().expect("eight bytes")),
                    b'i' => f64::from(i32::from_le_bytes(chunk.try_into().expect("four bytes"))),
                    b'l' => i64::from_le_bytes(chunk.try_into().expect("eight bytes")) as f64,
                    _ => f64::from(chunk[0]),
                };
                values.push(FbxValue::Number(value));
            }
        }
        other => {
            return Err(malformed(&format!(
                "unknown property type '{}'",
                char::from(other)
            )));
        }
    }
    Ok(())
}

fn inflate(bytes: &[u8]) -> Result<Vec<u8>, RendererError> {
    use std::io::Read as _;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|error| malformed(&format!("an array could not be decompressed: {error}")))?;
    Ok(out)
}

fn malformed(reason: &str) -> RendererError {
    RendererError::Model(format!("invalid binary FBX: {reason}"))
}

/// A bounds-checked little-endian cursor over the file.
struct BinaryReader<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> BinaryReader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], RendererError> {
        let end = self
            .cursor
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| malformed("the file ends inside a record"))?;
        let slice = &self.bytes[self.cursor..end];
        self.cursor = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, RendererError> {
        Ok(self.take(1)?[0])
    }

    fn i16(&mut self) -> Result<i16, RendererError> {
        Ok(i16::from_le_bytes(
            self.take(2)?.try_into().expect("two bytes"),
        ))
    }

    fn u32(&mut self) -> Result<u32, RendererError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn i32(&mut self) -> Result<i32, RendererError> {
        Ok(i32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn u64(&mut self) -> Result<u64, RendererError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    fn i64(&mut self) -> Result<i64, RendererError> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    fn f32(&mut self) -> Result<f32, RendererError> {
        Ok(f32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn f64(&mut self) -> Result<f64, RendererError> {
        Ok(f64::from_le_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }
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
                animation: None,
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
    fn truncated_binary_fbx_and_garbage_are_rejected_with_a_reason() {
        // The magic alone promises a version and records that are not there.
        let error = parse_fbx(b"Kaydara FBX Binary  \0\x1a\x00", "robot").unwrap_err();
        assert!(error.to_string().contains("invalid binary FBX"), "{error}");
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

    /// One record of a hand-built binary FBX: narrow (version 7400)
    /// records with absolute end offsets.
    struct BinNode {
        name: &'static str,
        properties: Vec<u8>,
        property_count: u32,
        children: Vec<BinNode>,
    }

    fn write_bin_node(node: &BinNode, start: usize, out: &mut Vec<u8>) {
        let header = 13; // end offset, property count, property length, name length
        let mut children = Vec::new();
        let child_base = start + header + node.name.len() + node.properties.len();
        for child in &node.children {
            write_bin_node(child, child_base + children.len(), &mut children);
        }
        if !node.children.is_empty() {
            children.extend_from_slice(&[0_u8; 13]);
        }
        let end = start + header + node.name.len() + node.properties.len() + children.len();
        out.extend_from_slice(&(end as u32).to_le_bytes());
        out.extend_from_slice(&node.property_count.to_le_bytes());
        out.extend_from_slice(&(node.properties.len() as u32).to_le_bytes());
        out.push(node.name.len() as u8);
        out.extend_from_slice(node.name.as_bytes());
        out.extend_from_slice(&node.properties);
        out.extend_from_slice(&children);
    }

    fn bin_double_array(values: &[f64], compress: bool) -> (Vec<u8>, u32) {
        let raw = values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        let (data, encoding) = if compress {
            use std::io::Write as _;
            let mut encoder =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(&raw).unwrap();
            (encoder.finish().unwrap(), 1_u32)
        } else {
            (raw, 0)
        };
        let mut bytes = vec![b'd'];
        bytes.extend_from_slice(&(values.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&encoding.to_le_bytes());
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&data);
        (bytes, 1)
    }

    fn bin_int_array(values: &[i32]) -> (Vec<u8>, u32) {
        let mut bytes = vec![b'i'];
        bytes.extend_from_slice(&(values.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&0_u32.to_le_bytes());
        bytes.extend_from_slice(&((values.len() * 4) as u32).to_le_bytes());
        for value in values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        (bytes, 1)
    }

    fn bin_string(text: &str) -> Vec<u8> {
        let mut bytes = vec![b'S'];
        bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
        bytes.extend_from_slice(text.as_bytes());
        bytes
    }

    #[test]
    fn a_binary_fbx_triangle_parses_like_the_ascii_one() {
        let (vertices, vertex_count) =
            bin_double_array(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0], true);
        let (corners, corner_count) = bin_int_array(&[0, 1, -3]);
        let geometry = BinNode {
            name: "Geometry",
            properties: [
                [vec![b'L'], 1_i64.to_le_bytes().to_vec()].concat(),
                bin_string("Geometry"),
                bin_string("Mesh"),
            ]
            .concat(),
            property_count: 3,
            children: vec![
                BinNode {
                    name: "Vertices",
                    properties: vertices,
                    property_count: vertex_count,
                    children: Vec::new(),
                },
                BinNode {
                    name: "PolygonVertexIndex",
                    properties: corners,
                    property_count: corner_count,
                    children: Vec::new(),
                },
            ],
        };
        let objects = BinNode {
            name: "Objects",
            properties: Vec::new(),
            property_count: 0,
            children: vec![geometry],
        };
        // The real header, version 7.4, the records and the closing null record.
        let mut file = b"Kaydara FBX Binary  \x00\x1a\x00".to_vec();
        file.extend_from_slice(&7400_u32.to_le_bytes());
        write_bin_node(&objects, file.len(), &mut file);
        file.extend_from_slice(&[0_u8; 13]);

        let primitives = parse_fbx(&file, "tri").unwrap();
        assert_eq!(primitives.len(), 1);
        // A compressed double array survived inflation, and the int corners
        // triangulated the same way as the ASCII fixture.
        assert_eq!(primitives[0].data.vertices.len(), 3);
        assert_eq!(primitives[0].data.indices.len(), 3);
        assert_eq!(primitives[0].name, "tri #0");
    }
}
