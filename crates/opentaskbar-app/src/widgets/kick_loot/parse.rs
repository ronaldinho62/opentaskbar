//! Pure helpers of the Kick Loot widget: request filters, the HLS playlist trim
//! and the reward-challenge JSON.

use serde_json::Value;

/// A Kick reward challenge (daily, weekly or event case).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    pub id: String,
    pub name: String,
    /// Minutes watched towards the case.
    pub progress: u32,
    /// Minutes the case needs.
    pub threshold: u32,
    pub status: ChallengeStatus,
    /// What the opened case gave, once Kick reports it.
    pub reward: Option<Reward>,
}

/// The item an opened case gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reward {
    /// Item name, when Kick's card or picture names it.
    pub name: Option<String>,
    /// `common`, `uncommon`, `rare`, `epic`, `legendary` or `mythic`.
    pub rarity: String,
    /// Picture of the item (skin thumbnail or collectible card), when Kick gives one.
    pub image_url: Option<String>,
}

/// Account level from `GET web.kick.com/api/v1/gamification/user/level`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Level {
    pub number: u32,
    /// XP earned inside the current level.
    pub progress_xp: u64,
    /// XP still needed for the next level.
    pub xp_to_next: u64,
    pub total_xp: u64,
}

impl Level {
    /// Share of the current level done, 0..=1.
    #[must_use]
    pub fn ratio(&self) -> f32 {
        let span = self.progress_xp + self.xp_to_next;
        if span == 0 {
            0.0
        } else {
            (self.progress_xp as f32 / span as f32).clamp(0.0, 1.0)
        }
    }
}

const RARITIES: [&str; 7] = [
    "common",
    "uncommon",
    "rare",
    "epic",
    "legendary",
    "mythic",
    "myth",
];

/// Item name from a collectible card picture such as
/// `.../peepoWave_Uncommon_card_<hash>.png`: the part before the rarity.
#[must_use]
pub fn name_from_card_url(url: &str) -> Option<String> {
    let file = url.rsplit('/').next()?;
    let stem = file.split('.').next()?;
    let parts: Vec<&str> = stem.split('_').collect();
    let at = parts
        .iter()
        .position(|part| RARITIES.iter().any(|r| part.eq_ignore_ascii_case(r)))?;
    (at > 0).then(|| parts[..at].join("_"))
}

/// Item name from a skin picture such as `.../skins/forest-lime/thumbnail.webp`.
#[must_use]
pub fn name_from_skin_url(url: &str) -> Option<String> {
    let mut segments = url.split('/');
    segments.by_ref().find(|segment| *segment == "skins")?;
    let slug = segments
        .next()
        .filter(|s| !s.is_empty() && !s.contains('.'))?;
    Some(
        slug.split(['-', '_'])
            .filter(|word| !word.is_empty())
            .map(|word| {
                let mut chars = word.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(chars).collect()
                })
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// The reward of one challenge: its `winner`, named from its own pictures or,
/// failing that, from the matching entry of the collectibles list.
fn reward_from_json(winner: &Value, collectibles: &[Value]) -> Option<Reward> {
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let id = text(winner, "id");
    let matching = collectibles
        .iter()
        .find(|entry| !id.is_empty() && entry.get("id").and_then(Value::as_str) == Some(&id));
    let name = name_from_card_url(&text(winner, "card_url"))
        .or_else(|| name_from_skin_url(&text(winner, "thumbnail_url")))
        .or_else(|| matching.and_then(|entry| name_from_card_url(&text(entry, "card_url"))))
        .or_else(|| {
            matching
                .and_then(|entry| entry.get("name").and_then(Value::as_str))
                .map(str::to_owned)
        });
    let rarity = text(winner, "rarity").to_ascii_lowercase();
    let image_url = std::iter::once(winner)
        .chain(matching)
        .flat_map(|value| {
            ["thumbnail_url", "card_url", "image_url"]
                .into_iter()
                .map(move |key| text(value, key))
        })
        .find(|url| url.starts_with("https://"));
    (name.is_some() || !rarity.is_empty()).then_some(Reward {
        name,
        rarity,
        image_url,
    })
}

/// Reads the level answer, under `data` or bare.
#[must_use]
pub fn level_from_json(value: &Value) -> Option<Level> {
    let data = value.get("data").unwrap_or(value);
    let number = |key: &str| data.get(key).and_then(Value::as_u64);
    Some(Level {
        number: u32::try_from(number("level")?).unwrap_or(u32::MAX),
        progress_xp: number("progress_xp").unwrap_or(0),
        xp_to_next: number("xp_to_next_level").unwrap_or(0),
        total_xp: number("total_xp").unwrap_or(0),
    })
}

/// Reads the daily streak from the streak answer.
#[must_use]
pub fn streak_from_json(value: &Value) -> Option<u32> {
    let data = value.get("data").unwrap_or(value);
    data.get("current_streak")
        .and_then(Value::as_u64)
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeStatus {
    InProgress,
    Claimable,
    Claimed,
}

impl Challenge {
    /// Minutes still to watch, as of the fetch.
    #[must_use]
    pub fn remaining(&self) -> u32 {
        self.threshold.saturating_sub(self.progress)
    }
}

/// Reads `GET web.kick.com/api/v1/gamification/challenges`: either a bare array
/// or one under `data` / `challenges`.
#[must_use]
pub fn challenges_from_json(value: &Value) -> Vec<Challenge> {
    challenges_with_rewards(value, &[])
}

/// Like [`challenges_from_json`], naming rewards from the collectibles list too.
#[must_use]
pub fn challenges_with_rewards(value: &Value, collectibles: &[Value]) -> Vec<Challenge> {
    let list = value
        .as_array()
        .or_else(|| value.get("data").and_then(Value::as_array))
        .or_else(|| value.get("challenges").and_then(Value::as_array));
    let Some(list) = list else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            let id = match item.get("id")? {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => return None,
            };
            let condition = item.get("condition");
            let number = |key: &str| {
                condition
                    .and_then(|c| c.get(key))
                    .and_then(Value::as_f64)
                    .map_or(0, |v| v.max(0.0).round() as u32)
            };
            let status = match item.get("status").and_then(Value::as_str).unwrap_or("") {
                "claimable" => ChallengeStatus::Claimable,
                "claimed" => ChallengeStatus::Claimed,
                _ => ChallengeStatus::InProgress,
            };
            Some(Challenge {
                id,
                name: item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Reward")
                    .trim()
                    .to_owned(),
                progress: number("progress"),
                threshold: number("threshold"),
                status,
                reward: item
                    .get("winner")
                    .filter(|w| w.is_object())
                    .and_then(|w| reward_from_json(w, collectibles)),
            })
        })
        .collect()
}

/// Longest gap between two reads of the cases.
pub const FETCH_MAX_GAP: std::time::Duration = std::time::Duration::from_mins(60);
/// Shortest gap between two scheduled reads.
pub const FETCH_MIN_GAP: std::time::Duration = std::time::Duration::from_mins(5);
/// Wait before asking again after a failed read.
pub const FETCH_RETRY: std::time::Duration = std::time::Duration::from_mins(15);

/// When to read the cases next: hourly, or a little after the closest case should
/// be earned while a stream plays, so it is opened soon after.
#[must_use]
pub fn next_fetch_delay(challenges: &[Challenge], watching: bool) -> std::time::Duration {
    let soonest = challenges
        .iter()
        .filter(|c| c.status == ChallengeStatus::InProgress && c.threshold > 0)
        .map(Challenge::remaining)
        .min();
    match (watching, soonest) {
        (true, Some(minutes)) => std::time::Duration::from_mins(u64::from(minutes) + 2)
            .clamp(FETCH_MIN_GAP, FETCH_MAX_GAP),
        _ => FETCH_MAX_GAP,
    }
}

/// Whether a request URL goes to an ad or marketing tracker; such requests are
/// answered with an empty 403. Kick's own hosts and the video CDN are never
/// blocked, so watch time is reported as usual.
#[must_use]
pub fn is_blocked_request(uri: &str) -> bool {
    let rest = uri.split_once("://").map_or(uri, |(_, r)| r);
    let host = rest.split(['/', '?']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    let host_is = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    if host == "static.kick.com" {
        return rest.contains("/ads/");
    }
    [
        "doubleclick.net",
        "googlesyndication.com",
        "googleadservices.com",
        "imasdk.googleapis.com",
        "adnxs.com",
        "amazon-adsystem.com",
        "facebook.net",
        "facebook.com",
        "tiktok.com",
        "quora.com",
    ]
    .iter()
    .any(|domain| host_is(domain))
}

/// Whether `uri` is the HLS master playlist of a Kick (Amazon IVS) stream.
#[must_use]
pub fn is_master_playlist(uri: &str) -> bool {
    let rest = uri.split_once("://").map_or(uri, |(_, r)| r);
    let host = rest.split(['/', '?']).next().unwrap_or("");
    host.to_ascii_lowercase()
        .ends_with(".playback.live-video.net")
        && rest.contains("/api/video/v1/")
        && rest.split('?').next().is_some_and(|path| {
            path.rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("m3u8"))
        })
}

/// Keeps only the lowest-resolution variant of an HLS master playlist, so the
/// player can only pick it. Returns `None` when the text is no master playlist.
#[must_use]
pub fn lowest_variant(text: &str) -> Option<String> {
    if !text.contains("#EXT-X-STREAM-INF") {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut head = Vec::new();
    let mut variants: Vec<(u32, u64, &str, &str)> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if line.starts_with("#EXT-X-STREAM-INF") {
            let height = line
                .split("RESOLUTION=")
                .nth(1)
                .and_then(|v| v.split(',').next())
                .and_then(|r| r.split('x').nth(1))
                .and_then(|h| h.trim().parse().ok())
                .unwrap_or(u32::MAX);
            let bandwidth = line
                .split("BANDWIDTH=")
                .nth(1)
                .and_then(|v| v.split(',').next())
                .and_then(|b| b.trim().parse().ok())
                .unwrap_or(u64::MAX);
            let uri = lines.get(index + 1).copied().unwrap_or("");
            variants.push((height, bandwidth, line, uri));
            index += 2;
            continue;
        }
        if variants.is_empty() {
            head.push(line);
        }
        index += 1;
    }
    variants.sort_by_key(|v| (v.0, v.1));
    let low = variants.first()?;
    let mut out = head.join("\n");
    out.push('\n');
    out.push_str(low.2);
    out.push('\n');
    out.push_str(low.3);
    out.push('\n');
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenges_parse_kick_shape() {
        let json = serde_json::json!({ "data": [
            { "id": "a1", "name": "Daily Reward", "status": "claimed",
              "condition": { "progress": 60, "threshold": 60 } },
            { "id": 7, "name": "Christmas Reward Case", "status": "claimable",
              "condition": { "progress": 180, "threshold": 180 } },
            { "id": "w", "name": "Weekly Reward", "status": "in_progress",
              "condition": { "progress": 154.4, "threshold": 600 } },
            { "name": "no id" }
        ]});
        let list = challenges_from_json(&json);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].status, ChallengeStatus::Claimed);
        assert_eq!(list[1].id, "7");
        assert_eq!(list[1].status, ChallengeStatus::Claimable);
        assert_eq!(list[2].progress, 154);
        assert_eq!(list[2].remaining(), 446);
        assert_eq!(challenges_from_json(&serde_json::json!([])).len(), 0);
    }

    #[test]
    fn next_read_follows_the_closest_case() {
        let case = |remaining: u32, status| Challenge {
            id: String::new(),
            name: String::new(),
            progress: 180 - remaining,
            threshold: 180,
            status,
            reward: None,
        };
        let mins = |m| std::time::Duration::from_mins(m);
        let list = [
            case(26, ChallengeStatus::InProgress),
            case(0, ChallengeStatus::Claimed),
        ];
        assert_eq!(next_fetch_delay(&list, true), mins(28));
        assert_eq!(next_fetch_delay(&list, false), mins(60));
        assert_eq!(
            next_fetch_delay(&[case(1, ChallengeStatus::InProgress)], true),
            mins(5)
        );
        assert_eq!(
            next_fetch_delay(&[case(170, ChallengeStatus::InProgress)], true),
            mins(60)
        );
        assert_eq!(next_fetch_delay(&[], true), mins(60));
    }

    #[test]
    fn blocks_ads_but_not_kick_or_video() {
        assert!(is_blocked_request(
            "https://static.kick.com/ads/black_2s.mp4"
        ));
        assert!(is_blocked_request(
            "https://imasdk.googleapis.com/js/sdkloader/ima3.js"
        ));
        assert!(is_blocked_request(
            "https://pagead2.googlesyndication.com/x"
        ));
        assert!(is_blocked_request(
            "https://connect.facebook.net/en_US/fbevents.js"
        ));
        assert!(!is_blocked_request(
            "https://static.kick.com/rewards/daily/idle"
        ));
        assert!(!is_blocked_request(
            "https://web.kick.com/api/v1/gamification/challenges"
        ));
        assert!(!is_blocked_request(
            "https://x.us-west-2.playback.live-video.net/a.m3u8"
        ));
        assert!(!is_blocked_request("https://notfacebook.net.example.com/"));
    }

    #[test]
    fn master_playlist_is_recognized() {
        assert!(is_master_playlist(
            "https://fa72.us-west-2.playback.live-video.net/api/video/v1/us-west-2.1.channel.X.m3u8?token=1"
        ));
        assert!(!is_master_playlist(
            "https://fa72.euc11.playlist.live-video.net/v1/playlist/abc.m3u8"
        ));
    }

    #[test]
    fn keeps_the_lowest_variant() {
        let master = "#EXTM3U\n#EXT-X-INDEPENDENT-SEGMENTS\n\
            #EXT-X-STREAM-INF:BANDWIDTH=8000000,RESOLUTION=1920x1080,CODECS=\"avc1\"\nhttps://a/1080.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=230000,RESOLUTION=284x160,CODECS=\"avc1\"\nhttps://a/160.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1400000,RESOLUTION=852x480\nhttps://a/480.m3u8\n";
        let out = lowest_variant(master).expect("master playlist");
        assert!(out.starts_with("#EXTM3U\n#EXT-X-INDEPENDENT-SEGMENTS\n"));
        assert!(out.contains("RESOLUTION=284x160"));
        assert!(out.contains("https://a/160.m3u8"));
        assert!(!out.contains("1080"));
        assert!(!out.contains("480.m3u8"));
        assert_eq!(lowest_variant("#EXTM3U\n#EXTINF:2.0,\nseg.ts\n"), None);
    }

    #[test]
    fn rewards_are_named_from_cards_skins_or_collectibles() {
        let body = serde_json::json!({ "data": [
            { "id": "a", "name": "Daily Reward", "status": "claimed",
              "condition": { "progress": 60, "threshold": 60 },
              "winner": { "id": "w1", "rarity": "uncommon",
                "card_url": "https://ext.cdn.kick.com/chat/emotes/cards/peepoWave_Uncommon_card_2e9e.png" } },
            { "id": "b", "name": "Weekly Reward", "status": "claimed",
              "condition": { "progress": 600, "threshold": 600 },
              "winner": { "id": "w2", "rarity": "epic", "card_url": "",
                "thumbnail_url": "https://static.kick.com/gamification/skins/forest-lime/thumbnail.webp" } },
            { "id": "c", "name": "Christmas Reward Case", "status": "claimed",
              "condition": { "progress": 180, "threshold": 180 },
              "winner": { "id": "w3", "rarity": "Uncommon", "card_url": "",
                "thumbnail_url": "https://content.kick.com/public/rewards/thumbnails/01a2.webp" } },
            { "id": "d", "name": "Other", "status": "claimed",
              "condition": { "progress": 1, "threshold": 1 },
              "winner": { "id": "w4", "rarity": "rare", "card_url": "" } }
        ]});
        let collectibles = vec![serde_json::json!({ "id": "w3",
            "card_url": "https://ext.cdn.kick.com/chat/badges/cards/Snowman_Uncommon_card_1.png" })];
        let list = challenges_with_rewards(&body, &collectibles);
        let names: Vec<_> = list
            .iter()
            .map(|c| c.reward.as_ref().and_then(|r| r.name.clone()))
            .collect();
        assert_eq!(
            names,
            [
                Some("peepoWave".to_owned()),
                Some("Forest Lime".to_owned()),
                Some("Snowman".to_owned()),
                None
            ]
        );
        assert_eq!(list[2].reward.as_ref().unwrap().rarity, "uncommon");
        assert_eq!(list[3].reward.as_ref().unwrap().rarity, "rare");
        let images: Vec<_> = list
            .iter()
            .map(|c| c.reward.as_ref().and_then(|r| r.image_url.clone()))
            .collect();
        assert_eq!(
            images,
            [
                Some(
                    "https://ext.cdn.kick.com/chat/emotes/cards/peepoWave_Uncommon_card_2e9e.png"
                        .to_owned()
                ),
                Some(
                    "https://static.kick.com/gamification/skins/forest-lime/thumbnail.webp"
                        .to_owned()
                ),
                Some("https://content.kick.com/public/rewards/thumbnails/01a2.webp".to_owned()),
                None
            ]
        );
        assert_eq!(
            name_from_card_url("https://x/cards/2f9d2b87-fcab.png"),
            None
        );
    }

    #[test]
    fn level_and_streak_parse() {
        let level = level_from_json(&serde_json::json!({ "data": {
            "level": 46, "progress_xp": 5552, "total_xp": 121_914, "xp_to_next_level": 2367 } }))
        .unwrap();
        assert_eq!(level.number, 46);
        assert_eq!(level.total_xp, 121_914);
        assert!((level.ratio() - 5552.0 / 7919.0).abs() < 1e-4);
        assert_eq!(
            streak_from_json(&serde_json::json!({ "data": { "current_streak": 64 } })),
            Some(64)
        );
        assert_eq!(level_from_json(&serde_json::json!({ "data": {} })), None);
    }
}
