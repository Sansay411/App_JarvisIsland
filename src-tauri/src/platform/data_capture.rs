use super::display::Rect;
use serde::Serialize;

pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// RGBA8
    pub pixels: Vec<u8>,
    /// Screen rect (physical px) the frame covers.
    pub rect: Rect,
    pub capture_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodedCapture {
    pub data_url: String,
    pub image_width: u32,
    pub image_height: u32,
    /// Screen rect the image covers, physical pixels.
    pub screen_rect: Rect,
    /// Screen pixels per image pixel.
    pub scale: f64,
    pub capture_ms: u64,
    pub encode_ms: u64,
    pub bytes: usize,
}

/// The same frame drawn `times` as big: small things are easier to tell apart
/// for a model. The screen rect stays, so coordinates map back unchanged.
pub fn enlarge(frame: Frame, times: u32) -> Frame {
    let (w, h) = (frame.width * times, frame.height * times);
    let Some(img) = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels.clone())
    else {
        return frame;
    };
    let big = image::imageops::resize(&img, w, h, image::imageops::FilterType::CatmullRom);
    Frame {
        width: w,
        height: h,
        pixels: big.into_raw(),
        ..frame
    }
}
