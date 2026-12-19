//! Minimal KTX2 texture decoding.
//!
//! KTX2 is the Khronos container for GPU textures. This reads the subset the
//! engine can upload without a transcoder: an uncompressed 8-bit RGBA (or
//! BGRA) image, top level only. Basis-supercompressed files - the common
//! distribution of KTX2 - are rejected with a clear error instead of being
//! decoded wrongly; a transcoder is a separate dependency decision.

/// The 12-byte KTX2 file identifier.
const IDENTIFIER: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];

/// A decoded KTX2 image: RGBA8 pixels of the top mip level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ktx2Image {
    pub width: u32,
    pub height: u32,
    /// Whether the file's format is the sRGB variant (the host picks the
    /// texture role, but this is what the asset says).
    pub srgb: bool,
    pub rgba: Vec<u8>,
}

/// Whether a path's extension is KTX2.
pub fn is_ktx2(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ktx2"))
}

/// Decodes a texture file into RGBA8: KTX2 through the container reader
/// above, every other format through the image crate. Radiance HDR images are
/// tone-mapped (they are linear and can exceed 1.0).
pub fn decode_texture_file(path: &std::path::Path) -> Result<(u32, u32, Vec<u8>), String> {
    if is_ktx2(path) {
        let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
        let image = decode_ktx2(&bytes)?;
        Ok((image.width, image.height, image.rgba))
    } else {
        let decoded = image::open(path).map_err(|error| error.to_string())?;
        let rgba = match decoded {
            image::DynamicImage::ImageRgb32F(buffer) => tone_map_hdr(&buffer),
            other => other.to_rgba8(),
        };
        let (width, height) = rgba.dimensions();
        Ok((width, height, rgba.into_raw()))
    }
}

/// Tone-maps a linear HDR image into the 8-bit sRGB texture the renderer
/// uploads: Reinhard compression (`c / (1 + c)`) keeps bright values distinct
/// instead of clipping them to white, then the sRGB transfer encodes them.
pub fn tone_map_hdr(buffer: &image::Rgb32FImage) -> image::RgbaImage {
    let mut rgba = Vec::with_capacity(buffer.len() * 4);
    for pixel in buffer.pixels() {
        let channel = |value: f32| {
            let value = if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            };
            let mapped = value / (1.0 + value);
            (mapped.powf(1.0 / 2.2) * 255.0).round() as u8
        };
        rgba.extend_from_slice(&[channel(pixel[0]), channel(pixel[1]), channel(pixel[2]), 255]);
    }
    image::RgbaImage::from_raw(buffer.width(), buffer.height(), rgba)
        .expect("the tone-mapped buffer matches the source size")
}

/// Decodes an uncompressed KTX2 file into RGBA8.
pub fn decode_ktx2(bytes: &[u8]) -> Result<Ktx2Image, String> {
    // Header (80 bytes) + one 24-byte level index entry.
    if bytes.len() < 104 {
        return Err("not a KTX2 file (too short)".to_owned());
    }
    if bytes[0..12] != IDENTIFIER {
        return Err("not a KTX2 file (bad identifier)".to_owned());
    }
    let read_u32 = |offset: usize| {
        u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("four bytes"))
    };
    let read_u64 = |offset: usize| {
        u64::from_le_bytes(bytes[offset..offset + 8].try_into().expect("eight bytes"))
    };
    let vk_format = read_u32(12);
    let width = read_u32(20);
    let height = read_u32(24);
    let layer_count = read_u32(32).max(1);
    let face_count = read_u32(36).max(1);
    let level_count = read_u32(40);
    let supercompression = read_u32(44);
    if width == 0 || height == 0 {
        return Err("KTX2 image has no size".to_owned());
    }
    if level_count == 0 {
        return Err("KTX2 image has no mip levels".to_owned());
    }
    if layer_count != 1 || face_count != 1 {
        return Err("KTX2 arrays and cube maps are not supported".to_owned());
    }
    if supercompression != 0 {
        return Err(format!(
            "KTX2 uses supercompression scheme {supercompression}; only uncompressed KTX2 is \
             supported (a Basis transcoder is not part of the engine)"
        ));
    }
    // VK_FORMAT_R8G8B8A8_UNORM/_SRGB and their BGRA twins.
    let (channels_swapped, srgb) = match vk_format {
        37 => (false, false),
        43 => (false, true),
        44 => (true, false),
        50 => (true, true),
        other => {
            return Err(format!(
                "KTX2 pixel format {other} is not supported; upload 8-bit RGBA"
            ));
        }
    };
    let level_offset = read_u64(80) as usize;
    let level_length = read_u64(88) as usize;
    let expected = width as usize * height as usize * 4;
    if level_length < expected {
        return Err(format!(
            "KTX2 level 0 has {level_length} bytes, expected {expected}"
        ));
    }
    let data = bytes
        .get(level_offset..level_offset + expected)
        .ok_or_else(|| "KTX2 level 0 is outside the file".to_owned())?;
    let rgba = if channels_swapped {
        let mut rgba = Vec::with_capacity(expected);
        for pixel in data.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
        rgba
    } else {
        data.to_vec()
    };
    Ok(Ktx2Image {
        width,
        height,
        srgb,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One uncompressed RGBA8 KTX2 with a 2x1 image.
    fn ktx2(vk_format: u32, supercompression: u32, pixels: [u8; 8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&IDENTIFIER);
        bytes.extend_from_slice(&vk_format.to_le_bytes()); // vkFormat
        bytes.extend_from_slice(&1_u32.to_le_bytes()); // typeSize
        bytes.extend_from_slice(&2_u32.to_le_bytes()); // width
        bytes.extend_from_slice(&1_u32.to_le_bytes()); // height
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // depth
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // layers
        bytes.extend_from_slice(&1_u32.to_le_bytes()); // faces
        bytes.extend_from_slice(&1_u32.to_le_bytes()); // levels
        bytes.extend_from_slice(&supercompression.to_le_bytes());
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // dfd offset
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // dfd length
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // kvd offset
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // kvd length
        bytes.extend_from_slice(&0_u64.to_le_bytes()); // sgv offset
        bytes.extend_from_slice(&0_u64.to_le_bytes()); // sgv length
        // Level index: the pixels start right after the header + index.
        bytes.extend_from_slice(&104_u64.to_le_bytes());
        bytes.extend_from_slice(&8_u64.to_le_bytes());
        bytes.extend_from_slice(&8_u64.to_le_bytes());
        bytes.extend_from_slice(&pixels);
        bytes
    }

    #[test]
    fn an_uncompressed_rgba_ktx2_decodes() {
        let decoded = decode_ktx2(&ktx2(37, 0, [1, 2, 3, 4, 5, 6, 7, 8])).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 1));
        assert!(!decoded.srgb);
        assert_eq!(decoded.rgba, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        // The sRGB format is reported, the bytes are the same.
        assert!(decode_ktx2(&ktx2(43, 0, [9; 8])).unwrap().srgb);
        // BGRA is swapped to RGBA.
        let swapped = decode_ktx2(&ktx2(44, 0, [1, 2, 3, 4, 5, 6, 7, 8])).unwrap();
        assert_eq!(swapped.rgba, vec![3, 2, 1, 4, 7, 6, 5, 8]);
    }

    #[test]
    fn compressed_or_unknown_ktx2_files_are_rejected_with_a_reason() {
        let error = decode_ktx2(&ktx2(37, 1, [0; 8])).unwrap_err();
        assert!(error.contains("supercompression"), "{error}");
        let error = decode_ktx2(&ktx2(999, 0, [0; 8])).unwrap_err();
        assert!(error.contains("pixel format"), "{error}");
        assert!(decode_ktx2(b"not a texture").is_err());
        // A truncated level is an error, never a half image.
        let mut truncated = ktx2(37, 0, [0; 8]);
        truncated.truncate(truncated.len() - 2);
        assert!(decode_ktx2(&truncated).is_err());
        assert!(is_ktx2(std::path::Path::new("assets/rock.KTX2")));
        assert!(!is_ktx2(std::path::Path::new("assets/rock.png")));
    }

    #[test]
    fn hdr_values_are_tone_mapped_not_clipped() {
        let mut buffer = image::Rgb32FImage::new(2, 1);
        buffer.put_pixel(0, 0, image::Rgb([0.0, 1.0, 10.0]));
        buffer.put_pixel(1, 0, image::Rgb([f32::NAN, -3.0, 0.5]));
        let mapped = tone_map_hdr(&buffer);
        assert_eq!(mapped.dimensions(), (2, 1));
        assert_eq!(mapped.get_pixel(0, 0)[0], 0);
        // Reinhard keeps 10 above 1 instead of clipping both to white.
        assert!(mapped.get_pixel(0, 0)[2] > mapped.get_pixel(0, 0)[1]);
        assert!(mapped.get_pixel(0, 0)[1] > 180);
        assert!(mapped.get_pixel(0, 0)[2] > 240);
        // Garbage is black, a real value survives, alpha opaque.
        assert_eq!(mapped.get_pixel(1, 0)[0], 0);
        assert_eq!(mapped.get_pixel(1, 0)[1], 0);
        assert!(mapped.get_pixel(1, 0)[2] > 0);
        assert_eq!(mapped.get_pixel(1, 0)[3], 255);
    }

    #[test]
    fn a_radiance_hdr_file_decodes_through_the_texture_reader() {
        let dir = std::env::temp_dir().join(format!(
            "cubes-hdr-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sky.hdr");
        let pixels = vec![image::Rgb([0.25_f32, 1.0, 8.0]); 4];
        let file = std::fs::File::create(&path).unwrap();
        image::codecs::hdr::HdrEncoder::new(std::io::BufWriter::new(file))
            .encode(&pixels, 2, 2)
            .unwrap();
        let (width, height, rgba) = decode_texture_file(&path).unwrap();
        assert_eq!((width, height), (2, 2));
        assert_eq!(rgba.len(), 2 * 2 * 4);
        // The 8.0 channel is tone-mapped below white instead of clipping
        // (RGBE quantises, so this is a generous bound).
        assert!(rgba[2] > 200 && rgba[2] < 255, "{}", rgba[2]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
