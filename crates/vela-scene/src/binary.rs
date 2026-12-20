//! A compact binary container for scene documents.
//!
//! The scene serializes to its JSON value, and that value is written as
//! tagged binary: integers as varints, floats as little-endian `f64`, and a
//! string table so every repeated key or value (`components`, `transform`,
//! texture paths) costs one varint after its first occurrence. The JSON
//! format stays the source of truth and the streaming path; this container
//! is what a large scene is shipped in.
//!
//! Layout: the six magic bytes `VELAB1`, then one encoded value.

use serde_json::Value;
use std::collections::HashMap;

/// The container's magic; it also carries the format version.
pub const MAGIC: &[u8; 6] = b"VELAB1";

const TAG_NULL: u8 = 0;
const TAG_FALSE: u8 = 1;
const TAG_TRUE: u8 = 2;
const TAG_UINT: u8 = 3;
const TAG_INT: u8 = 4;
const TAG_FLOAT: u8 = 5;
const TAG_STRING: u8 = 6;
const TAG_ARRAY: u8 = 7;
const TAG_OBJECT: u8 = 8;
const TAG_STRING_REF: u8 = 9;

#[derive(Debug, thiserror::Error)]
pub enum BinaryError {
    #[error("not a CUBES binary scene: the magic is missing")]
    Magic,
    #[error("the binary scene is truncated")]
    Truncated,
    #[error("unexpected value tag {0}")]
    Tag(u8),
    #[error("a string is not UTF-8")]
    Utf8,
    #[error("a number is not finite")]
    Number,
    #[error("a string reference points past the table")]
    StringIndex,
    #[error("bytes follow the scene value")]
    Trailing,
}

/// Encodes a JSON value into the binary container.
pub fn encode(value: &Value) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let mut strings = HashMap::new();
    write_value(value, &mut out, &mut strings);
    out
}

/// Decodes a container written by [`encode`].
pub fn decode(bytes: &[u8]) -> Result<Value, BinaryError> {
    let payload = bytes
        .strip_prefix(MAGIC.as_slice())
        .ok_or(BinaryError::Magic)?;
    let mut reader = Reader {
        bytes: payload,
        at: 0,
        strings: Vec::new(),
    };
    let value = reader.value()?;
    if reader.at != reader.bytes.len() {
        return Err(BinaryError::Trailing);
    }
    Ok(value)
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

fn unzigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

fn write_string(text: &str, out: &mut Vec<u8>, strings: &mut HashMap<String, u32>) {
    if let Some(index) = strings.get(text) {
        out.push(TAG_STRING_REF);
        write_varint(out, u64::from(*index));
    } else {
        strings.insert(text.to_owned(), strings.len() as u32);
        out.push(TAG_STRING);
        write_varint(out, text.len() as u64);
        out.extend_from_slice(text.as_bytes());
    }
}

fn write_value(value: &Value, out: &mut Vec<u8>, strings: &mut HashMap<String, u32>) {
    match value {
        Value::Null => out.push(TAG_NULL),
        Value::Bool(false) => out.push(TAG_FALSE),
        Value::Bool(true) => out.push(TAG_TRUE),
        Value::Number(number) => {
            if let Some(value) = number.as_u64() {
                out.push(TAG_UINT);
                write_varint(out, value);
            } else if let Some(value) = number.as_i64() {
                out.push(TAG_INT);
                write_varint(out, zigzag(value));
            } else {
                out.push(TAG_FLOAT);
                out.extend_from_slice(&number.as_f64().unwrap_or(f64::NAN).to_le_bytes());
            }
        }
        Value::String(text) => write_string(text, out, strings),
        Value::Array(items) => {
            out.push(TAG_ARRAY);
            write_varint(out, items.len() as u64);
            for item in items {
                write_value(item, out, strings);
            }
        }
        Value::Object(map) => {
            out.push(TAG_OBJECT);
            write_varint(out, map.len() as u64);
            for (key, item) in map {
                write_string(key, out, strings);
                write_value(item, out, strings);
            }
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    strings: Vec<String>,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, BinaryError> {
        let byte = *self.bytes.get(self.at).ok_or(BinaryError::Truncated)?;
        self.at += 1;
        Ok(byte)
    }

    fn varint(&mut self) -> Result<u64, BinaryError> {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(BinaryError::Truncated)
    }

    /// A length-prefixed string body (not yet in the table).
    fn string_body(&mut self) -> Result<String, BinaryError> {
        let length = self.varint()? as usize;
        let end = self.at.checked_add(length).ok_or(BinaryError::Truncated)?;
        let bytes = self.bytes.get(self.at..end).ok_or(BinaryError::Truncated)?;
        self.at = end;
        String::from_utf8(bytes.to_vec()).map_err(|_| BinaryError::Utf8)
    }

    /// A string that may be a reference into the table; keys and values
    /// share it.
    fn string(&mut self) -> Result<String, BinaryError> {
        let text = self.string_body()?;
        self.strings.push(text.clone());
        Ok(text)
    }

    /// The element count of a container, checked against what is left: an
    /// element takes at least one byte, so a corrupt count cannot allocate
    /// its way out of memory.
    fn count(&mut self) -> Result<usize, BinaryError> {
        let count = self.varint()? as usize;
        if count > self.bytes.len() - self.at {
            return Err(BinaryError::Truncated);
        }
        Ok(count)
    }

    fn value(&mut self) -> Result<Value, BinaryError> {
        match self.byte()? {
            TAG_NULL => Ok(Value::Null),
            TAG_FALSE => Ok(Value::Bool(false)),
            TAG_TRUE => Ok(Value::Bool(true)),
            TAG_UINT => Ok(Value::Number(self.varint()?.into())),
            TAG_INT => Ok(Value::Number(unzigzag(self.varint()?).into())),
            TAG_FLOAT => {
                let end = self.at + 8;
                let bytes = self.bytes.get(self.at..end).ok_or(BinaryError::Truncated)?;
                self.at = end;
                let value = f64::from_le_bytes(bytes.try_into().expect("eight bytes"));
                serde_json::Number::from_f64(value)
                    .map(Value::Number)
                    .ok_or(BinaryError::Number)
            }
            TAG_STRING => Ok(Value::String(self.string()?)),
            TAG_ARRAY => {
                let count = self.count()?;
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    items.push(self.value()?);
                }
                Ok(Value::Array(items))
            }
            TAG_OBJECT => {
                let count = self.count()?;
                let mut map = serde_json::Map::new();
                for _ in 0..count {
                    let key = self.key()?;
                    let value = self.value()?;
                    map.insert(key, value);
                }
                Ok(Value::Object(map))
            }
            TAG_STRING_REF => {
                let index = self.varint()? as usize;
                self.strings
                    .get(index)
                    .cloned()
                    .map(Value::String)
                    .ok_or(BinaryError::StringIndex)
            }
            tag => Err(BinaryError::Tag(tag)),
        }
    }

    /// A key is a string that may be a table reference, like a value.
    fn key(&mut self) -> Result<String, BinaryError> {
        match self.byte()? {
            TAG_STRING => self.string(),
            TAG_STRING_REF => {
                let index = self.varint()? as usize;
                self.strings
                    .get(index)
                    .cloned()
                    .ok_or(BinaryError::StringIndex)
            }
            tag => Err(BinaryError::Tag(tag)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_value_type_round_trips() {
        let value = json!({
            "schemaVersion": 1,
            "name": "Round Trip",
            "entities": {
                "1": { "id": 1, "name": "Tree", "visible": true, "locked": false,
                       "parent": null, "position": [1.5, -2.0, 0.25] },
                "2": { "id": 2, "name": "Tree", "visible": true, "locked": false,
                       "parent": 1, "position": [0.0, 3.125, -0.5] }
            },
            "big": u64::MAX,
            "negative": i64::MIN,
            "fraction": 0.1
        });
        let decoded = decode(&encode(&value)).unwrap();
        assert_eq!(decoded, value);
        // Integers keep their sign and floats stay floats.
        assert!(decoded["fraction"].is_f64());
        assert_eq!(decoded["negative"], json!(i64::MIN));
    }

    #[test]
    fn repeated_strings_cost_one_index() {
        // The same long key repeated 64 times: the table makes it cheap.
        let mut map = serde_json::Map::new();
        for index in 0..64 {
            map.insert(
                format!("a_repeated_key_that_is_long_{index}"),
                json!("the_same_value_over_and_over"),
            );
        }
        let value = Value::Object(map);
        let binary = encode(&value);
        let json = serde_json::to_vec(&value).unwrap();
        assert!(
            binary.len() < json.len(),
            "binary {} vs json {}",
            binary.len(),
            json.len()
        );
        assert_eq!(decode(&binary).unwrap(), value);
    }

    #[test]
    fn corrupt_input_is_an_error_not_a_panic() {
        assert!(matches!(decode(b"junk"), Err(BinaryError::Magic)));
        assert!(matches!(decode(b"VELAB1"), Err(BinaryError::Truncated)));
        assert!(matches!(decode(b"VELAB1\xff"), Err(BinaryError::Tag(255))));
        // A truncated array cannot allocate its way out.
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&[TAG_ARRAY]);
        write_varint(&mut bytes, u64::MAX);
        assert!(matches!(decode(&bytes), Err(BinaryError::Truncated)));
        // Trailing bytes are refused.
        let mut bytes = encode(&json!(1));
        bytes.push(0);
        assert!(matches!(decode(&bytes), Err(BinaryError::Trailing)));
    }
}
