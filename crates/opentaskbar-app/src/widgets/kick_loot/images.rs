//! Reward pictures of the Kick Loot flyout: downloaded once into
//! `%LOCALAPPDATA%\OpenTaskbar\kick_rewards` and drawn from there.

use std::collections::HashSet;
use std::path::PathBuf;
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

/// The file a picture is saved in: a hash of its URL plus the URL's extension.
fn cache_file(url: &str) -> Option<PathBuf> {
    let digest = Sha256::digest(url.as_bytes());
    let name = digest[..12].iter().fold(String::new(), |mut out, b| {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
        out
    });
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let ext = path
        .rsplit('/')
        .next()
        .and_then(|file| file.rsplit_once('.'))
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .filter(|ext| matches!(ext.as_str(), "png" | "webp" | "jpg" | "jpeg" | "gif"))
        .unwrap_or_else(|| "png".to_owned());
    Some(cache_dir()?.join(format!("{name}.{ext}")))
}

/// Makes every picture of `urls` available: saved ones at once, the rest after
/// a download on a background thread.
pub(super) fn fetch_missing(urls: impl IntoIterator<Item = String>) {
    let known = super::state().reward_images;
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for url in urls {
        if known.contains_key(&url) {
            continue;
        }
        let Some(file) = cache_file(&url) else {
            continue;
        };
        if file.is_file() {
            found.push((url, file.to_string_lossy().into_owned()));
        } else if TRIED
            .lock()
            .is_ok_and(|mut tried| tried.get_or_insert_with(HashSet::new).insert(url.clone()))
        {
            missing.push((url, file));
        }
    }
    if !found.is_empty() {
        update(|s| s.reward_images.extend(found));
    }
    if missing.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("otb-kick-rewards".to_owned())
        .spawn(move || {
            for (url, file) in missing {
                if download(&url, &file) {
                    let path = file.to_string_lossy().into_owned();
                    update(|s| {
                        s.reward_images.insert(url, path);
                    });
                }
            }
        });
}

fn download(url: &str, file: &std::path::Path) -> bool {
    let Some((host, port, true, path)) = http::parse_url(url) else {
        return false;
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
    if status != Some(200) || body.is_empty() || body.len() >= MAX_BYTES {
        return false;
    }
    let Some(dir) = file.parent() else {
        return false;
    };
    // Written under a temporary name first, so a half-written file is never drawn.
    let partial = file.with_extension("part");
    std::fs::create_dir_all(dir).is_ok()
        && std::fs::write(&partial, &body).is_ok()
        && std::fs::rename(&partial, file).is_ok()
}

#[cfg(test)]
mod tests {
    use super::cache_file;

    #[test]
    fn cache_file_keeps_the_picture_extension() {
        let webp = cache_file("https://static.kick.com/skins/forest-lime/thumbnail.webp?v=2")
            .expect("LOCALAPPDATA");
        assert_eq!(webp.extension().and_then(|e| e.to_str()), Some("webp"));
        let other = cache_file("https://x/cards/abc").expect("LOCALAPPDATA");
        assert_eq!(other.extension().and_then(|e| e.to_str()), Some("png"));
        assert_ne!(webp, other);
    }
}
