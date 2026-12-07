//! Bounded artwork decoding, fingerprint deduplication, and premultiplied BGRA32 conversion
//! for SMTC/widget imagery.

use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::{Arc, LazyLock, Mutex};

use image::ImageDecoder;
use sha2::{Digest, Sha256};

/// Largest encoded thumbnail payload accepted before probing or decoding (5 MiB).
pub const ARTWORK_MAX_ENCODED_BYTES: usize = 5 * 1024 * 1024;
/// Largest source edge (pixels) accepted *before* decoding SMTC artwork.
pub const ARTWORK_MAX_SOURCE_EDGE: u32 = 4096;
/// Largest source pixel count accepted before decoding (bounds the decoder allocation).
pub const ARTWORK_MAX_SOURCE_PIXELS: u64 = 12_000_000;
/// Decoded artwork is downsampled so neither edge exceeds this (covers 160 dip at 150% DPI).
pub const ARTWORK_MAX_EDGE: u32 = 256;
/// Maximum number of decoded covers retained in memory simultaneously via LRU eviction.
pub const ARTWORK_CACHE_MAX_ENTRIES: usize = 16;
/// Hard decoder allocation ceiling handed to the `image` crate.
const ARTWORK_MAX_ALLOC: u64 = 96 * 1024 * 1024;

/// Shared decoded premultiplied BGRA32 artwork buffer `(width, height, bgra_bytes)`.
pub type DecodedArtwork = Arc<(u32, u32, Vec<u8>)>;

/// Collision-resistant content fingerprint for encoded thumbnail bytes (`len` + truncated SHA-256).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArtworkFingerprint {
    pub len: usize,
    pub digest: [u8; 16],
}

/// Computes a fast, deterministic content fingerprint for encoded artwork bytes.
pub fn artwork_fingerprint(bytes: &[u8]) -> ArtworkFingerprint {
    let full = Sha256::digest(bytes);
    let mut digest = [0u8; 16];
    digest.copy_from_slice(&full[..16]);
    ArtworkFingerprint {
        len: bytes.len(),
        digest,
    }
}

/// Strictly bounded LRU cache of decoded premultiplied BGRA32 covers keyed by
/// [`ArtworkFingerprint`]. Prevents re-decoding identical album covers across album tracks,
/// player switches, and repeated SMTC polls while keeping RAM flat over long sessions.
#[derive(Debug)]
pub struct ArtworkCache {
    max_entries: usize,
    entries: VecDeque<(ArtworkFingerprint, DecodedArtwork)>,
    decode_count: u64,
    hit_count: u64,
}

impl Default for ArtworkCache {
    fn default() -> Self {
        Self::new(ARTWORK_CACHE_MAX_ENTRIES)
    }
}

impl ArtworkCache {
    pub fn new(max_entries: usize) -> Self {
        let cap = max_entries.max(1);
        Self {
            max_entries: cap,
            entries: VecDeque::with_capacity(cap),
            decode_count: 0,
            hit_count: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub const fn decode_count(&self) -> u64 {
        self.decode_count
    }

    pub const fn hit_count(&self) -> u64 {
        self.hit_count
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.entries.shrink_to_fit();
    }

    /// Looks up a previously decoded cover by fingerprint, promoting it to MRU on hit.
    pub fn get(&mut self, fingerprint: ArtworkFingerprint) -> Option<DecodedArtwork> {
        let pos = self.entries.iter().position(|(fp, _)| *fp == fingerprint)?;
        if pos > 0
            && let Some(entry) = self.entries.remove(pos)
        {
            self.entries.push_front(entry);
        }
        self.hit_count = self.hit_count.saturating_add(1);
        self.entries.front().map(|(_, pixels)| Arc::clone(pixels))
    }

    /// Inserts `pixels` under `fingerprint` at the MRU front, evicting the oldest entry when full.
    pub fn insert(&mut self, fingerprint: ArtworkFingerprint, pixels: DecodedArtwork) {
        if let Some(pos) = self.entries.iter().position(|(fp, _)| *fp == fingerprint) {
            self.entries.remove(pos);
        } else if self.entries.len() >= self.max_entries {
            self.entries.pop_back();
        }
        self.entries.push_front((fingerprint, pixels));
    }

    /// Returns a cached decoded cover for `bytes` or decodes and caches it with strict bounds.
    pub fn get_or_decode(&mut self, bytes: &[u8]) -> Option<(ArtworkFingerprint, DecodedArtwork)> {
        if bytes.is_empty() || bytes.len() > ARTWORK_MAX_ENCODED_BYTES {
            return None;
        }
        let fingerprint = artwork_fingerprint(bytes);
        if let Some(cached) = self.get(fingerprint) {
            return Some((fingerprint, cached));
        }
        let decoded = decode_artwork_bounded(bytes)?;
        self.decode_count = self.decode_count.saturating_add(1);
        self.insert(fingerprint, Arc::clone(&decoded));
        Some((fingerprint, decoded))
    }
}

static SHARED_ARTWORK_CACHE: LazyLock<Mutex<ArtworkCache>> =
    LazyLock::new(|| Mutex::new(ArtworkCache::default()));

/// Decodes `bytes` through the shared bounded LRU cache without holding the lock during decoding.
pub fn decode_artwork_cached(bytes: &[u8]) -> Option<(ArtworkFingerprint, DecodedArtwork)> {
    if bytes.is_empty() || bytes.len() > ARTWORK_MAX_ENCODED_BYTES {
        return None;
    }
    let fingerprint = artwork_fingerprint(bytes);
    {
        let mut cache = SHARED_ARTWORK_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cached) = cache.get(fingerprint) {
            return Some((fingerprint, cached));
        }
    }
    let decoded = decode_artwork_bounded(bytes)?;
    {
        let mut cache = SHARED_ARTWORK_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache.decode_count = cache.decode_count.saturating_add(1);
        cache.insert(fingerprint, Arc::clone(&decoded));
    }
    Some((fingerprint, decoded))
}

/// Drops all cached decoded SMTC covers (called when the Media widget is disabled/cleared).
pub fn clear_artwork_cache() {
    let mut cache = SHARED_ARTWORK_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.clear();
}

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
    if bytes.is_empty() || bytes.len() > ARTWORK_MAX_ENCODED_BYTES {
        return None;
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    fn solid_png(w: u32, h: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        let mut out = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut out);
        encoder
            .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
            .expect("encode png");
        out
    }

    #[test]
    fn artwork_cache_deduplicates_identical_bytes_and_stays_strictly_bounded() {
        let mut cache = ArtworkCache::new(ARTWORK_CACHE_MAX_ENTRIES);
        let cover_a = solid_png(32, 32, 220, 40, 80);

        let (fp1, px1) = cache.get_or_decode(&cover_a).expect("first decode");
        let (fp2, px2) = cache.get_or_decode(&cover_a).expect("second hit");
        assert_eq!(fp1, fp2);
        assert!(Arc::ptr_eq(&px1, &px2), "must reuse exact decoded Arc");
        assert_eq!(cache.decode_count(), 1);
        assert_eq!(cache.hit_count(), 1);

        // Decoding 64 distinct covers must never exceed ARTWORK_CACHE_MAX_ENTRIES.
        for i in 0u8..64 {
            let png = solid_png(16, 16, i, i.wrapping_mul(3), i.wrapping_mul(7));
            assert!(cache.get_or_decode(&png).is_some());
            assert!(cache.len() <= ARTWORK_CACHE_MAX_ENTRIES);
        }
        assert_eq!(cache.len(), ARTWORK_CACHE_MAX_ENTRIES);
    }

    #[test]
    fn artwork_decoder_rejects_empty_malformed_oversized_and_zero_dim_inputs() {
        let mut cache = ArtworkCache::default();
        assert!(cache.get_or_decode(&[]).is_none());
        assert!(cache.get_or_decode(b"not a valid image").is_none());
        assert!(!artwork_dimensions_ok(0, 64));
        assert!(!artwork_dimensions_ok(64, 0));
        assert!(!artwork_dimensions_ok(ARTWORK_MAX_SOURCE_EDGE + 1, 64));
        assert!(!artwork_dimensions_ok(4096, 4096));
        assert!(cache.is_empty());
        assert_eq!(cache.decode_count(), 0);
    }
}
