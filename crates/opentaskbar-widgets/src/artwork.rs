//! Bounded artwork decoding and premultiplied BGRA32 conversion for SMTC/widget imagery.

use std::io::Cursor;
use std::sync::Arc;

use image::ImageDecoder;

/// Largest source edge (pixels) accepted *before* decoding SMTC artwork.
pub const ARTWORK_MAX_SOURCE_EDGE: u32 = 4096;
/// Largest source pixel count accepted before decoding (bounds the decoder allocation).
pub const ARTWORK_MAX_SOURCE_PIXELS: u64 = 12_000_000;
/// Decoded artwork is downsampled so neither edge exceeds this (covers 160 dip at 150% DPI).
pub const ARTWORK_MAX_EDGE: u32 = 256;
/// Hard decoder allocation ceiling handed to the `image` crate.
const ARTWORK_MAX_ALLOC: u64 = 96 * 1024 * 1024;

/// Converts an RGBA8 image into premultiplied BGRA32 pixels for Direct2D upload.
pub fn rgba_to_premultiplied_bgra(image: image::RgbaImage) -> Arc<(u32, u32, Vec<u8>)> {
    let (w, h) = image.dimensions();
    let mut bgra = Vec::with_capacity(w as usize * h as usize * 4);
    for pixel in image.pixels() {
        let [r, g, b, a] = pixel.0;
        bgra.extend_from_slice(&[
            (u16::from(b) * u16::from(a) / 255) as u8,
            (u16::from(g) * u16::from(a) / 255) as u8,
            (u16::from(r) * u16::from(a) / 255) as u8,
            a,
        ]);
    }
    Arc::new((w, h, bgra))
}

/// Pre-decode guard: rejects zero-sized, over-wide and over-budget images.
pub fn artwork_dimensions_ok(w: u32, h: u32) -> bool {
    w != 0
        && h != 0
        && w <= ARTWORK_MAX_SOURCE_EDGE
        && h <= ARTWORK_MAX_SOURCE_EDGE
        && u64::from(w) * u64::from(h) <= ARTWORK_MAX_SOURCE_PIXELS
}

/// Edge-capped target size preserving aspect ratio (never upscales, never zero).
pub fn artwork_target_size(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    let longest = w.max(h);
    if longest <= max_edge || longest == 0 {
        return (w.max(1), h.max(1));
    }
    let scale = f64::from(max_edge) / f64::from(longest);
    (
        ((f64::from(w) * scale).round() as u32).max(1),
        ((f64::from(h) * scale).round() as u32).max(1),
    )
}

/// Decodes untrusted in-memory artwork with strict pre-decode dimension/allocation bounds and
/// downsamples it to at most [`ARTWORK_MAX_EDGE`] on the long edge (premultiplied BGRA32).
pub fn decode_artwork_bounded(bytes: &[u8]) -> Option<Arc<(u32, u32, Vec<u8>)>> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(ARTWORK_MAX_SOURCE_EDGE);
    limits.max_image_height = Some(ARTWORK_MAX_SOURCE_EDGE);
    limits.max_alloc = Some(ARTWORK_MAX_ALLOC);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if !artwork_dimensions_ok(w, h) {
        return None;
    }
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;

    let mut img = image::DynamicImage::from_decoder(decoder).ok()?;
    let (tw, th) = artwork_target_size(w, h, ARTWORK_MAX_EDGE);
    if (tw, th) != (w, h) {
        img = img.thumbnail_exact(tw, th);
    }
    Some(rgba_to_premultiplied_bgra(img.into_rgba8()))
}
