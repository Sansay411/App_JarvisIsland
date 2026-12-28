//! Images, PDF pages and text recognition through Windows itself (WinRT):
//! the system decoders read everything the user's Windows can open —
//! JPEG, PNG, GIF, BMP, TIFF, ICO and, with the Store extensions installed
//! on this machine, HEIC/HEIF, WebP and camera RAW. OCR is Windows.Media.Ocr
//! (Russian and English packs), so recognition stays on this computer.

use std::path::Path;

use windows::core::HSTRING;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode, SoftwareBitmap,
};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{
    DataReader, DataWriter, IRandomAccessStream, InMemoryRandomAccessStream,
};
use windows::Storage::{FileAccessMode, StorageFile};

pub use super::image_ops::{
    decode_png_bytes, encode_jpeg, encode_png, encode_webp_lossless, flatten_rgb, shrink,
    thumbnail_data_url, OcrLineBoxes, Rgba,
};
use crate::error::{AppError, AppResult};

fn platform(what: &str, e: windows::core::Error) -> AppError {
    AppError::platform(format!("{what}: {}", e.message()))
}

/// Absolute Windows path (WinRT refuses relative and forward-slash paths).
fn winrt_path(path: &Path) -> AppResult<HSTRING> {
    let abs = std::path::absolute(path)
        .map_err(|e| AppError::invalid(format!("Путь {}: {e}", path.display())))?;
    Ok(HSTRING::from(abs.to_string_lossy().replace('/', "\\")))
}

fn open_stream(path: &Path) -> AppResult<IRandomAccessStream> {
    let file = StorageFile::GetFileFromPathAsync(&winrt_path(path)?)
        .and_then(|op| op.join())
        .map_err(|e| platform("Не удалось открыть файл", e))?;
    file.OpenAsync(FileAccessMode::Read)
        .and_then(|op| op.join())
        .map_err(|e| platform("Не удалось прочитать файл", e))
}

fn decoder(stream: &IRandomAccessStream) -> AppResult<BitmapDecoder> {
    BitmapDecoder::CreateAsync(stream)
        .and_then(|op| op.join())
        .map_err(|e| {
            platform(
                "Windows не умеет открывать такое изображение (нужен кодек)",
                e,
            )
        })
}

fn decode_with(dec: &BitmapDecoder, max_side: Option<u32>) -> AppResult<Rgba> {
    let (w, h) = (
        dec.OrientedPixelWidth().unwrap_or(0),
        dec.OrientedPixelHeight().unwrap_or(0),
    );
    if w == 0 || h == 0 {
        return Err(AppError::invalid("Изображение пустое"));
    }
    // A 12000×12000 photo is 576 MB of RGBA: scale inside the decoder for a
    // thumbnail, and refuse what could not fit in memory at all.
    let k = max_side
        .filter(|m| w.max(h) > *m)
        .map(|m| m as f64 / w.max(h) as f64);
    if k.is_none() && (w as u64) * (h as u64) > MAX_PIXELS {
        return Err(AppError::unsupported(format!(
            "Изображение {w}×{h} слишком большое для обработки"
        )));
    }
    let transform = BitmapTransform::new().map_err(|e| platform("WIC", e))?;
    let (mut w, mut h) = (w, h);
    if let Some(k) = k {
        // The scale applies to the stored frame, before EXIF rotation.
        let (pw, ph) = (
            dec.PixelWidth().unwrap_or(w),
            dec.PixelHeight().unwrap_or(h),
        );
        let (sw, sh) = (
            ((pw as f64 * k).round() as u32).max(1),
            ((ph as f64 * k).round() as u32).max(1),
        );
        let _ = transform.SetScaledWidth(sw);
        let _ = transform.SetScaledHeight(sh);
        let _ = transform.SetInterpolationMode(BitmapInterpolationMode::Fant);
        (w, h) = if (w, h) == (pw, ph) {
            (sw, sh)
        } else {
            (sh, sw)
        };
    }
    let data = dec
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )
        .and_then(|op| op.join())
        .map_err(|e| platform("Не удалось декодировать изображение", e))?;
    let pixels = data
        .DetachPixelData()
        .map_err(|e| platform("WIC", e))?
        .to_vec();
    if pixels.len() != (w as usize) * (h as usize) * 4 {
        return Err(AppError::platform(
            "Декодер вернул неожиданный размер изображения",
        ));
    }
    Ok(Rgba {
        width: w,
        height: h,
        pixels,
    })
}

/// About 1 GB of RGBA.
const MAX_PIXELS: u64 = 250_000_000;

pub fn decode(path: &Path, max_side: Option<u32>) -> AppResult<Rgba> {
    let stream = open_stream(path)?;
    decode_with(&decoder(&stream)?, max_side)
}

/// Width and height after orientation, without decoding pixels.
pub fn dimensions(path: &Path) -> AppResult<(u32, u32)> {
    let stream = open_stream(path)?;
    let dec = decoder(&stream)?;
    Ok((
        dec.OrientedPixelWidth().unwrap_or(0),
        dec.OrientedPixelHeight().unwrap_or(0),
    ))
}

fn read_stream(stream: &InMemoryRandomAccessStream) -> AppResult<Vec<u8>> {
    let size = stream.Size().map_err(|e| platform("Поток", e))? as u32;
    let input = stream
        .GetInputStreamAt(0)
        .map_err(|e| platform("Поток", e))?;
    let reader = DataReader::CreateDataReader(&input).map_err(|e| platform("Поток", e))?;
    reader
        .LoadAsync(size)
        .and_then(|op| op.join())
        .map_err(|e| platform("Поток", e))?;
    let mut buf = vec![0u8; size as usize];
    reader
        .ReadBytes(&mut buf)
        .map_err(|e| platform("Поток", e))?;
    Ok(buf)
}

pub struct Pdf(PdfDocument);

impl Pdf {
    pub fn open(path: &Path) -> AppResult<Pdf> {
        let file = StorageFile::GetFileFromPathAsync(&winrt_path(path)?)
            .and_then(|op| op.join())
            .map_err(|e| platform("Не удалось открыть PDF", e))?;
        let doc = PdfDocument::LoadFromFileAsync(&file)
            .and_then(|op| op.join())
            .map_err(|e| platform("PDF повреждён или защищён паролем", e))?;
        Ok(Pdf(doc))
    }

    pub fn pages(&self) -> u32 {
        self.0.PageCount().unwrap_or(0)
    }

    /// One page as PNG bytes, `width` pixels wide.
    pub fn render_png(&self, index: u32, width: u32) -> AppResult<Vec<u8>> {
        let page = self
            .0
            .GetPage(index)
            .map_err(|e| platform("Страница PDF", e))?;
        let stream = InMemoryRandomAccessStream::new().map_err(|e| platform("Поток", e))?;
        let opts = PdfPageRenderOptions::new().map_err(|e| platform("PDF", e))?;
        opts.SetDestinationWidth(width)
            .map_err(|e| platform("PDF", e))?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts)
            .and_then(|op| op.join())
            .map_err(|e| platform("Не удалось отрисовать страницу PDF", e))?;
        read_stream(&stream)
    }

    /// Page size in points (1/72 inch).
    pub fn page_width_pt(&self, index: u32) -> f32 {
        self.0
            .GetPage(index)
            .and_then(|p| p.Size())
            .map(|s| s.Width)
            .unwrap_or(612.0)
    }
}

fn ocr_engine() -> AppResult<OcrEngine> {
    // Russian first: it also reads Latin letters; the user profile languages
    // as a fallback.
    for tag in ["ru", "ru-RU"] {
        if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag)) {
            if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false) {
                if let Ok(e) = OcrEngine::TryCreateFromLanguage(&lang) {
                    return Ok(e);
                }
            }
        }
    }
    OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| {
        AppError::unsupported(
            "Распознавание текста недоступно: в Windows не установлен языковой пакет OCR",
        )
    })
}

fn ocr_bitmap(engine: &OcrEngine, img: &Rgba) -> AppResult<String> {
    // OCR wants BGRA8.
    let mut bgra = img.pixels.clone();
    for p in bgra.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let writer = DataWriter::new().map_err(|e| platform("OCR", e))?;
    writer.WriteBytes(&bgra).map_err(|e| platform("OCR", e))?;
    let buffer = writer.DetachBuffer().map_err(|e| platform("OCR", e))?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        img.width as i32,
        img.height as i32,
    )
    .map_err(|e| platform("OCR", e))?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .and_then(|op| op.join())
        .map_err(|e| platform("Не удалось распознать текст", e))?;
    let lines = result.Lines().map_err(|e| platform("OCR", e))?;
    let mut out = Vec::new();
    for line in lines {
        if let Ok(t) = line.Text() {
            out.push(t.to_string());
        }
    }
    Ok(out.join("\n"))
}

/// Words with their boxes, line by line, from raw RGBA pixels (a screen
/// capture). `upscale` 2 reads small UI text better; boxes come back in the
/// original image's pixels either way.
pub fn ocr_words(
    width: u32,
    height: u32,
    rgba: &[u8],
    upscale: u32,
) -> AppResult<Vec<OcrLineBoxes>> {
    let engine = ocr_engine()?;
    let limit = ocr_limit();
    let k = if upscale > 1 && width.max(height) * upscale <= limit {
        upscale
    } else {
        1
    };
    let img = if k > 1 {
        let buf = image::RgbaImage::from_raw(width, height, rgba.to_vec())
            .ok_or_else(|| AppError::internal("Неверный размер снимка"))?;
        let big = image::imageops::resize(
            &buf,
            width * k,
            height * k,
            image::imageops::FilterType::CatmullRom,
        );
        Rgba {
            width: width * k,
            height: height * k,
            pixels: big.into_raw(),
        }
    } else if width.max(height) > limit {
        shrink(
            &Rgba {
                width,
                height,
                pixels: rgba.to_vec(),
            },
            limit,
        )
    } else {
        Rgba {
            width,
            height,
            pixels: rgba.to_vec(),
        }
    };
    let fx = width as f64 / img.width as f64;
    let fy = height as f64 / img.height as f64;
    let mut bgra = img.pixels;
    for p in bgra.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let writer = DataWriter::new().map_err(|e| platform("OCR", e))?;
    writer.WriteBytes(&bgra).map_err(|e| platform("OCR", e))?;
    let buffer = writer.DetachBuffer().map_err(|e| platform("OCR", e))?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        img.width as i32,
        img.height as i32,
    )
    .map_err(|e| platform("OCR", e))?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .and_then(|op| op.join())
        .map_err(|e| platform("Не удалось распознать текст", e))?;
    let mut out = Vec::new();
    for line in result.Lines().map_err(|e| platform("OCR", e))? {
        let mut words = Vec::new();
        for w in line.Words().map_err(|e| platform("OCR", e))? {
            let (Ok(t), Ok(r)) = (w.Text(), w.BoundingRect()) else {
                continue;
            };
            words.push((
                t.to_string(),
                [
                    r.X as f64 * fx,
                    r.Y as f64 * fy,
                    r.Width as f64 * fx,
                    r.Height as f64 * fy,
                ],
            ));
        }
        if !words.is_empty() {
            out.push(words);
        }
    }
    Ok(out)
}

fn ocr_limit() -> u32 {
    OcrEngine::MaxImageDimension().unwrap_or(4096).max(1024)
}

/// Text on a picture.
pub fn ocr_image(path: &Path) -> AppResult<String> {
    let engine = ocr_engine()?;
    let img = decode(path, Some(ocr_limit()))?;
    ocr_bitmap(&engine, &img)
}

/// Text of every PDF page (rendered at ~200 dpi, then recognised), with a
/// progress callback per page. Works for scans and text PDFs alike.
pub fn ocr_pdf(path: &Path, mut progress: impl FnMut(u32, u32) -> bool) -> AppResult<String> {
    let engine = ocr_engine()?;
    let pdf = Pdf::open(path)?;
    let n = pdf.pages();
    let mut pages = Vec::new();
    for i in 0..n {
        if !progress(i, n) {
            return Err(AppError::Cancelled);
        }
        let width = ((pdf.page_width_pt(i) / 72.0 * 200.0) as u32).clamp(800, ocr_limit());
        let png = pdf.render_png(i, width)?;
        let img = decode_png_bytes(&png)?;
        let text = ocr_bitmap(&engine, &img)?;
        pages.push(if n > 1 {
            format!("— Страница {} —\n{text}", i + 1)
        } else {
            text
        });
    }
    Ok(pages.join("\n\n"))
}
