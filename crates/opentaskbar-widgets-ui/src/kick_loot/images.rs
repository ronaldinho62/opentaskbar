//! Reward pictures of the Kick Loot flyout: downloaded once into
//! `%LOCALAPPDATA%\OpenTaskbar\kick_rewards` and drawn from there.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use opentaskbar_platform::http;
use sha2::{Digest, Sha256};

use super::update;

/// Largest picture accepted.
const MAX_BYTES: usize = 4 * 1024 * 1024;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// URLs downloading now or that failed in this session (not asked again).
static TRIED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("OpenTaskbar").join("kick_rewards"))
}

/// Picture types kept in the cache, as file extensions. A GIF is saved as the
/// PNG of its fullest frame.
const EXTENSIONS: [&str; 3] = ["png", "webp", "jpg"];

/// File name stem of a picture: a hash of its URL.
fn stem(url: &str) -> String {
    Sha256::digest(url.as_bytes())[..12]
        .iter()
        .fold(String::new(), |mut out, b| {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// The picture type of `bytes`, from its first bytes: the decoder picks the
/// format by extension, and Kick's URLs do not always say (an animated emote
/// can sit behind a `.png` URL).
fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG") {
        Some("png")
    } else if bytes.starts_with(b"GIF8") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else {
        None
    }
}

/// The saved picture of `url`, if one with a matching extension is on disk.
fn cached(dir: &Path, url: &str) -> Option<PathBuf> {
    let stem = stem(url);
    EXTENSIONS.iter().find_map(|ext| {
        let file = dir.join(format!("{stem}.{ext}"));
        file.is_file().then_some(file)
    })
}

/// Makes every picture of `urls` available: saved ones at once, the rest after
/// a download on a background thread. Pictures of rewards no longer listed are
/// deleted, so a new reward of a case replaces the old one's picture.
pub(super) fn fetch_missing(urls: impl IntoIterator<Item = String>) {
    let Some(dir) = cache_dir() else {
        return;
    };
    let urls: Vec<String> = urls.into_iter().collect();
    prune(&dir, &urls);
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for url in &urls {
        if let Some(file) = cached(&dir, url) {
            found.push((url.clone(), file.to_string_lossy().into_owned()));
        } else if TRIED
            .lock()
            .is_ok_and(|mut tried| tried.get_or_insert_with(HashSet::new).insert(url.clone()))
        {
            missing.push(url.clone());
        }
    }
    update(|s| {
        s.reward_images.retain(|url, _| urls.contains(url));
        s.reward_images.extend(found);
    });
    if missing.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("otb-kick-rewards".to_owned())
        .spawn(move || {
            for url in missing {
                if let Some(file) = download(&url, &dir) {
                    let path = file.to_string_lossy().into_owned();
                    update(|s| {
                        s.reward_images.insert(url, path);
                    });
                }
            }
        });
}

/// Deletes every file of the cache that is not the picture of one of `urls`
/// (old rewards, half-written downloads, files saved under a wrong extension).
fn prune(dir: &Path, urls: &[String]) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let keep: HashSet<String> = urls.iter().map(|url| stem(url)).collect();
    for entry in entries.flatten() {
        let path = entry.path();
        let valid = path.extension().and_then(|e| e.to_str()) != Some("gif")
            && path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| keep.contains(s))
            && std::fs::read(&path).ok().as_deref().and_then(sniff)
                == path.extension().and_then(|e| e.to_str());
        if !valid {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn download(url: &str, dir: &Path) -> Option<PathBuf> {
    let (host, port, true, path) = http::parse_url(url)? else {
        return None;
    };
    let mut cfg = http::HttpCfg::new(USER_AGENT);
    cfg.port = port;
    cfg.timeouts = [5_000, 5_000, 20_000, 20_000];
    cfg.max_response_bytes = Some(MAX_BYTES);
    cfg.headers = vec![
        (
            "Accept".to_owned(),
            "image/webp,image/png,image/*".to_owned(),
        ),
        ("Referer".to_owned(), "https://kick.com/".to_owned()),
    ];
    let mut body = Vec::new();
    let status = http::request(&cfg, &host, &path, "GET", |chunk| {
        body.extend_from_slice(chunk);
    });
    if status != Some(200) || body.len() >= MAX_BYTES {
        return None;
    }
    let mut ext = sniff(&body)?;
    if ext == "gif" {
        body = fullest_gif_frame(&body)?;
        ext = "png";
    }
    let file = dir.join(format!("{}.{ext}", stem(url)));
    // Written under a temporary name first, so a half-written file is never drawn.
    let partial = file.with_extension("part");
    (std::fs::create_dir_all(dir).is_ok()
        && std::fs::write(&partial, &body).is_ok()
        && std::fs::rename(&partial, &file).is_ok())
    .then_some(file)
}

/// The PNG of the GIF frame with the most visible pixels: an animated emote may
/// start empty (it walks in), and only the first frame would be drawn.
fn fullest_gif_frame(bytes: &[u8]) -> Option<Vec<u8>> {
    use image::AnimationDecoder as _;
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let mut best: Option<(usize, image::RgbaImage)> = None;
    for frame in decoder.into_frames().take(300) {
        let buffer = frame.ok()?.into_buffer();
        let visible = buffer.pixels().filter(|p| p.0[3] > 128).count();
        if best.as_ref().is_none_or(|(most, _)| visible > *most) {
            best = Some((visible, buffer));
        }
    }
    let (_, image) = best?;
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{fullest_gif_frame, sniff, stem};

    #[test]
    fn picture_type_comes_from_the_bytes() {
        assert_eq!(sniff(b"GIF89a\x80\x00"), Some("gif"));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(sniff(b"RIFF\x18\xeb\x00\x00WEBPVP8 "), Some("webp"));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(sniff(b"<html>"), None);
    }

    #[test]
    fn gif_keeps_its_fullest_frame() {
        use image::codecs::gif::GifEncoder;
        use image::{Delay, Frame, Rgba, RgbaImage};
        let empty = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 0]));
        let mut full = empty.clone();
        for x in 0..4 {
            full.put_pixel(x, 1, Rgba([255, 0, 0, 255]));
        }
        let mut gif = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut gif);
            for image in [empty.clone(), full, empty] {
                encoder
                    .encode_frame(Frame::from_parts(
                        image,
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .expect("frame");
            }
        }
        let png = fullest_gif_frame(&gif).expect("png");
        assert_eq!(sniff(&png), Some("png"));
        let decoded = image::load_from_memory(&png).expect("decode").to_rgba8();
        assert_eq!(decoded.get_pixel(0, 1).0[3], 255);
    }

    #[test]
    fn stem_differs_per_url() {
        assert_eq!(stem("https://a/x.png").len(), 24);
        assert_ne!(stem("https://a/x.png"), stem("https://a/y.png"));
    }
}
