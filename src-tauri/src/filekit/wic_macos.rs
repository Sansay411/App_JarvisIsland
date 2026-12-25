use crate::error::{AppError, AppResult};
use image::ImageDecoder;
use std::path::Path;

pub use super::image_ops::{
    OcrLineBoxes, Rgba, decode_png_bytes, encode_jpeg, encode_png, encode_webp_lossless, flatten_rgb, shrink,
    thumbnail_data_url,
};

pub fn decode(path: &Path, max_side: Option<u32>) -> AppResult<Rgba> {
    let (width, height) = dimensions(path)?;
    if u64::from(width) * u64::from(height) > 80_000_000 {
        return Err(AppError::unsupported(
            "Изображение слишком большое для обработки",
        ));
    }
    let mut decoder = image::ImageReader::open(path)
        .map_err(|e| AppError::invalid(format!("Не удалось открыть изображение: {e}")))?
        .into_decoder()
        .map_err(|e| AppError::invalid(format!("Не удалось прочитать изображение: {e}")))?;
    let orientation = decoder.orientation().map_err(|e| {
        AppError::invalid(format!("Не удалось прочитать ориентацию изображения: {e}"))
    })?;
    let mut image = image::DynamicImage::from_decoder(decoder)
        .map_err(|e| AppError::invalid(format!("Не удалось декодировать изображение: {e}")))?;
    image.apply_orientation(orientation);
    let image = image.to_rgba8();
    let decoded = Rgba {
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw(),
    };
    Ok(match max_side.filter(|m| width.max(height) > *m) {
        Some(max) => shrink(&decoded, max),
        None => decoded,
    })
}
pub fn dimensions(path: &Path) -> AppResult<(u32, u32)> {
    image::image_dimensions(path)
        .map_err(|e| AppError::invalid(format!("Не удалось прочитать изображение: {e}")))
}
pub struct Pdf;
impl Pdf {
    pub fn open(_path: &Path) -> AppResult<Self> {
        Err(AppError::unsupported("PDF пока не поддерживается на macOS"))
    }
    pub fn pages(&self) -> u32 {
        0
    }
    pub fn render_png(&self, _index: u32, _width: u32) -> AppResult<Vec<u8>> {
        Err(AppError::unsupported("PDF пока не поддерживается на macOS"))
    }
    pub fn page_width_pt(&self, _index: u32) -> f32 {
        0.0
    }
}
pub fn ocr_image(_path: &Path) -> AppResult<String> {
    Err(AppError::unsupported("OCR пока не поддерживается на macOS"))
}
pub fn ocr_pdf(_path: &Path, _progress: impl FnMut(u32, u32) -> bool) -> AppResult<String> {
    Err(AppError::unsupported("OCR пока не поддерживается на macOS"))
}

pub type OcrLineBoxes = Vec<(String, [f64; 4])>;

/// Screen text recognition is Windows OCR only.
pub fn ocr_words(
    _width: u32,
    _height: u32,
    _rgba: &[u8],
    _upscale: u32,
) -> AppResult<Vec<OcrLineBoxes>> {
    Err(AppError::unsupported(
        "Распознавание текста на экране доступно в Windows",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    #[test]
    fn decodes_advertised_gif_and_tiff_formats() {
        let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([20, 40, 60, 255]));
        for extension in ["gif", "tiff"] {
            let path = std::env::temp_dir().join(format!(
                "jarvis-format-{}.{extension}",
                uuid::Uuid::new_v4()
            ));
            image.save(&path).unwrap();
            assert_eq!(dimensions(&path).unwrap(), (3, 2));
            let decoded = decode(&path, None).unwrap();
            assert_eq!((decoded.width, decoded.height), (3, 2));
            assert_eq!(decoded.pixels, image.as_raw().as_slice());
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn applies_exif_rotation_before_thumbnailing() {
        let path =
            std::env::temp_dir().join(format!("jarvis-oriented-{}.jpg", uuid::Uuid::new_v4()));
        let image = image::RgbImage::from_fn(16, 8, |x, _| {
            if x < 8 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        });
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 100);
        encoder
            .set_exif_metadata(vec![
                b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0,
                0, 0, 0,
            ])
            .unwrap();
        encoder.encode_image(&image).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let decoded = decode(&path, None).unwrap();
        assert_eq!((decoded.width, decoded.height), (8, 16));
        let pixels =
            image::RgbaImage::from_raw(decoded.width, decoded.height, decoded.pixels).unwrap();
        assert!(pixels.get_pixel(4, 2)[0] > 240);
        assert!(pixels.get_pixel(4, 14)[2] > 240);
        let thumbnail = decode(&path, Some(4)).unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (2, 4));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn decode_file_preserves_pixels_and_limits_size() {
        let path = std::env::temp_dir().join(format!("jarvis-image-{}.png", uuid::Uuid::new_v4()));
        let image = image::RgbaImage::from_pixel(8, 4, image::Rgba([20, 40, 60, 255]));
        image.save(&path).unwrap();
        assert_eq!(dimensions(&path).unwrap(), (8, 4));
        let decoded = decode(&path, None).unwrap();
        assert_eq!(decoded.pixels, image.into_raw());
        let thumbnail = decode(&path, Some(4)).unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (4, 2));
        std::fs::write(&path, []).unwrap();
        assert!(decode(&path, None).is_err());
        std::fs::write(&path, b"not an image").unwrap();
        assert!(dimensions(&path).is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(decode(&path, None).is_err());
    }
}

/// Screen text recognition is Windows OCR only.
pub fn ocr_words(_width: u32, _height: u32, _rgba: &[u8], _upscale: u32) -> AppResult<Vec<OcrLineBoxes>> {
    Err(AppError::unsupported("Распознавание текста на экране доступно в Windows"))
}
