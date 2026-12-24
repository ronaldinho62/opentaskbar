//! Box art and reward pictures of the Twitch Drops flyout: downloaded once into
//! `%LOCALAPPDATA%\OpenTaskbar\twitch_drops_images` and decoded to small BGRA
//! icons for the flyout rows.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use opentaskbar_platform::http;
use sha2::{Digest, Sha256};

use super::update;

/// Largest picture accepted.
const MAX_BYTES: usize = 4 * 1024 * 1024;
/// Edge of the decoded icon, in pixels.
const ICON_EDGE: u32 = 48;
/// Pictures not used for this long are deleted.
const KEEP_FOR: Duration = Duration::from_hours(24 * 30);
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// URLs loading now, loaded or failed in this session (not asked again).
static TRIED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("OpenTaskbar")
            .join("twitch_drops_images"),
    )
}

fn file_name(url: &str) -> String {
    Sha256::digest(url.as_bytes())[..12]
        .iter()
        .fold(String::new(), |mut out, b| {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
            out
        })
        + ".img"
}

/// Loads every picture of `urls` not loaded yet: from disk, or downloaded, on a
/// background thread.
pub(super) fn fetch_missing(urls: impl IntoIterator<Item = String>) {
    let Some(dir) = cache_dir() else {
        return;
    };
    let missing: Vec<String> = urls
        .into_iter()
        .filter(|url| {
            TRIED
                .lock()
                .is_ok_and(|mut tried| tried.get_or_insert_with(HashSet::new).insert(url.clone()))
        })
        .collect();
    if missing.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("otb-twitch-pictures".to_owned())
        .spawn(move || {
            prune(&dir);
            for url in missing {
                let file = dir.join(file_name(&url));
                let bytes = std::fs::read(&file)
                    .ok()
                    .inspect(|_| touch(&file))
                    .or_else(|| download(&url, &dir, &file));
                if let Some(icon) = bytes.as_deref().and_then(decode) {
                    update(|s| {
                        s.pictures.insert(url, Arc::new(icon));
                    });
                }
            }
        });
}

/// Marks a picture as used now, so pruning keeps it.
fn touch(file: &Path) {
    if let Ok(handle) = std::fs::File::options().append(true).open(file) {
        let _ = handle.set_modified(std::time::SystemTime::now());
    }
}

/// Deletes pictures unused for a month and half-written downloads.
fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let stale = path.extension().and_then(|e| e.to_str()) != Some("img")
            || entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > KEEP_FOR);
        if stale {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn download(url: &str, dir: &Path, file: &Path) -> Option<Vec<u8>> {
    let (host, port, true, path) = http::parse_url(url)? else {
        return None;
    };
    let mut cfg = http::HttpCfg::new(USER_AGENT);
    cfg.port = port;
    cfg.timeouts = [5_000, 5_000, 20_000, 20_000];
    cfg.max_response_bytes = Some(MAX_BYTES);
    cfg.headers = vec![(
        "Accept".to_owned(),
        "image/png,image/jpeg,image/gif,image/*".to_owned(),
    )];
    let mut body = Vec::new();
    let status = http::request(&cfg, &host, &path, "GET", |chunk| {
        body.extend_from_slice(chunk);
    });
    if status != Some(200) || body.len() >= MAX_BYTES || decode(&body).is_none() {
        return None;
    }
    // Written under a temporary name first, so a half-written file is never read.
    let partial = file.with_extension("part");
    let _ = std::fs::create_dir_all(dir);
    (std::fs::write(&partial, &body).is_ok() && std::fs::rename(&partial, file).is_ok())
        .then_some(body)
}

/// A square icon of the picture (centre crop), as `(width, height, BGRA)`.
fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let image = image::load_from_memory(bytes).ok()?;
    let icon = image
        .resize_to_fill(ICON_EDGE, ICON_EDGE, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let (width, height) = icon.dimensions();
    let mut bgra = icon.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Some((width, height, bgra))
}

#[cfg(test)]
mod tests {
    use super::{decode, file_name};

    #[test]
    fn png_decodes_to_a_square_bgra_icon() {
        let image = image::RgbaImage::from_pixel(30, 40, image::Rgba([10, 20, 30, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("png");
        let (w, h, bgra) = decode(png.get_ref()).expect("decode");
        assert_eq!((w, h), (48, 48));
        assert_eq!(&bgra[..4], &[30, 20, 10, 255]);
        assert!(decode(b"<html>").is_none());
    }

    #[test]
    fn file_names_differ_per_url() {
        assert_ne!(file_name("https://a/x.png"), file_name("https://a/y.png"));
        assert!(
            std::path::Path::new(&file_name("https://a/x.png"))
                .extension()
                .is_some_and(|ext| ext == "img")
        );
    }
}
