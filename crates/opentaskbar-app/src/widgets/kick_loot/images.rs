//! Reward pictures of the Kick Loot flyout: downloaded once into
//! `%LOCALAPPDATA%\OpenTaskbar\kick_rewards` and drawn from there.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::platform::http;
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

/// Picture types the flyout can draw, as saved file extensions.
const EXTENSIONS: [&str; 4] = ["png", "gif", "webp", "jpg"];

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
        let valid = path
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
    let ext = sniff(&body)?;
    let file = dir.join(format!("{}.{ext}", stem(url)));
    // Written under a temporary name first, so a half-written file is never drawn.
    let partial = file.with_extension("part");
    (std::fs::create_dir_all(dir).is_ok()
        && std::fs::write(&partial, &body).is_ok()
        && std::fs::rename(&partial, &file).is_ok())
    .then_some(file)
}

#[cfg(test)]
mod tests {
    use super::{sniff, stem};

    #[test]
    fn picture_type_comes_from_the_bytes() {
        assert_eq!(sniff(b"GIF89a\x80\x00"), Some("gif"));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(sniff(b"RIFF\x18\xeb\x00\x00WEBPVP8 "), Some("webp"));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(sniff(b"<html>"), None);
    }

    #[test]
    fn stem_differs_per_url() {
        assert_eq!(stem("https://a/x.png").len(), 24);
        assert_ne!(stem("https://a/x.png"), stem("https://a/y.png"));
    }
}
