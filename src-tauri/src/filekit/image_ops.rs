//! Pure-Rust image helpers shared by the Windows (`wic.rs`) and macOS
//! (`wic_macos.rs`) backends.

use image::ImageEncoder;

use crate::error::{AppError, AppResult};

/// Decoded straight-alpha RGBA, orientation and colour normalised to sRGB.
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Downscale so the longer side is `max` (orientation already applied).
pub fn shrink(img: &Rgba, max: u32) -> Rgba {
    let k = max as f64 / img.width.max(img.height) as f64;
    let (w, h) = (
        ((img.width as f64 * k).round() as u32).max(1),
        ((img.height as f64 * k).round() as u32).max(1),
    );
    let Some(buf) = image::RgbaImage::from_raw(img.width, img.height, img.pixels.clone()) else {
        return Rgba {
            width: img.width,
            height: img.height,
            pixels: img.pixels.clone(),
        };
    };
    let out = image::imageops::resize(&buf, w, h, image::imageops::FilterType::Triangle);
    Rgba {
        width: w,
        height: h,
        pixels: out.into_raw(),
    }
}

pub fn encode_png(img: &Rgba) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            &img.pixels,
            img.width,
            img.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| AppError::internal(format!("PNG: {e}")))?;
    Ok(out)
}

pub fn encode_webp_lossless(img: &Rgba) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .write_image(
            &img.pixels,
            img.width,
            img.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| AppError::internal(format!("WebP: {e}")))?;
    Ok(out)
}

/// RGB over white (JPEG and PDF have no alpha).
pub fn flatten_rgb(img: &Rgba) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(img.pixels.len() / 4 * 3);
    for p in img.pixels.chunks_exact(4) {
        let a = p[3] as u32;
        for c in &p[..3] {
            rgb.push(((*c as u32 * a + 255 * (255 - a)) / 255) as u8);
        }
    }
    rgb
}

pub fn encode_jpeg(img: &Rgba, quality: u8) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(
            &flatten_rgb(img),
            img.width,
            img.height,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| AppError::internal(format!("JPEG: {e}")))?;
    Ok(out)
}

pub fn thumbnail_data_url(img: &Rgba) -> Option<String> {
    use base64::Engine;
    let png = encode_png(img).ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    ))
}

pub fn decode_png_bytes(png: &[u8]) -> AppResult<Rgba> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|e| AppError::internal(format!("PNG: {e}")))?;
    let rgba = img.to_rgba8();
    Ok(Rgba {
        width: rgba.width(),
        height: rgba.height(),
        pixels: rgba.into_raw(),
    })
}

/// One recognised line: each word with its box `[x, y, w, h]` in the pixels
/// of the image that was read.
pub type OcrLineBoxes = Vec<(String, [f64; 4])>;

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, pixel: [u8; 4]) -> Rgba {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&pixel);
        }
        Rgba {
            width,
            height,
            pixels,
        }
    }

    #[test]
    fn shrink_preserves_aspect_ratio_and_handles_invalid_buffer() {
        let img = solid(16, 8, [10, 20, 30, 255]);
        let scaled = shrink(&img, 4);
        assert_eq!((scaled.width, scaled.height), (4, 2));
        assert_eq!(scaled.pixels.len(), (4 * 2 * 4) as usize);

        // Extreme aspect ratio still clamps the short side to at least 1 px.
        let thin = solid(20, 1, [200, 100, 50, 255]);
        let thin_scaled = shrink(&thin, 2);
        assert_eq!((thin_scaled.width, thin_scaled.height), (2, 1));

        // Mismatched pixel buffer falls back to returning the original dimensions/bytes.
        let malformed = Rgba {
            width: 4,
            height: 4,
            pixels: vec![1, 2, 3],
        };
        let fallback = shrink(&malformed, 2);
        assert_eq!((fallback.width, fallback.height), (4, 4));
        assert_eq!(fallback.pixels, vec![1, 2, 3]);
    }

    #[test]
    fn flatten_rgb_composites_alpha_over_white() {
        let img = Rgba {
            width: 3,
            height: 1,
            pixels: vec![
                10, 20, 30, 255, // opaque
                10, 20, 30, 0, // fully transparent -> white
                0, 0, 255, 128, // ~50% blue over white
            ],
        };
        let rgb = flatten_rgb(&img);
        assert_eq!(rgb.len(), 9);
        assert_eq!(&rgb[0..3], &[10, 20, 30]);
        assert_eq!(&rgb[3..6], &[255, 255, 255]);
        // (0 * 128 + 255 * 127) / 255 == 127, (255 * 128 + 255 * 127) / 255 == 255
        assert_eq!(&rgb[6..9], &[127, 127, 255]);
    }

    #[test]
    fn png_roundtrip_and_error_handling() {
        let img = Rgba {
            width: 2,
            height: 2,
            pixels: vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 64, 10, 20, 30, 0],
        };
        let bytes = encode_png(&img).unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoded = decode_png_bytes(&bytes).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(decoded.pixels, img.pixels);

        assert!(decode_png_bytes(b"not a png").is_err());

        let empty = Rgba {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
        assert!(encode_png(&empty).is_err());
    }

    #[test]
    fn encode_webp_lossless_roundtrips_pixels() {
        let img = Rgba {
            width: 2,
            height: 2,
            pixels: vec![
                12, 34, 56, 255, 78, 90, 123, 200, 250, 100, 50, 100, 0, 0, 0, 0,
            ],
        };
        let bytes = encode_webp_lossless(&img).unwrap();
        assert!(bytes.starts_with(b"RIFF"));
        assert_eq!(&bytes[8..12], b"WEBP");

        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP)
            .unwrap()
            .to_rgba8();
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
        assert_eq!(decoded.into_raw(), img.pixels);
    }

    #[test]
    fn encode_jpeg_flattens_transparency_and_encodes_valid_jpeg() {
        let img = solid(4, 4, [0, 0, 0, 0]);
        let bytes = encode_jpeg(&img, 95).unwrap();
        assert!(bytes.starts_with(&[0xFF, 0xD8]));

        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
            .unwrap()
            .to_rgb8();
        assert_eq!((decoded.width(), decoded.height()), (4, 4));
        // Transparent pixels flattened over white should decode near white.
        let px = decoded.get_pixel(0, 0);
        assert!(px[0] > 250 && px[1] > 250 && px[2] > 250);
    }

    #[test]
    fn thumbnail_data_url_encodes_base64_png_and_returns_none_on_invalid_input() {
        use base64::Engine;

        let img = solid(3, 2, [40, 80, 120, 255]);
        let url = thumbnail_data_url(&img).unwrap();
        let b64 = url.strip_prefix("data:image/png;base64,").unwrap();
        let png = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let decoded = decode_png_bytes(&png).unwrap();
        assert_eq!((decoded.width, decoded.height), (3, 2));
        assert_eq!(decoded.pixels, img.pixels);

        let empty = Rgba {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
        assert!(thumbnail_data_url(&empty).is_none());
    }
}
