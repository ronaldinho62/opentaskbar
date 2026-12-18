//! Pure helpers of the Twitch Drops widget: the public GQL query texts and the
//! JSON of campaigns, drops and live channels (as Twitch's own pages receive it).

use std::fmt::Write as _;
use std::time::Duration;

use serde_json::Value;

/// One reward of a campaign, earned by watching `required` minutes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drop {
    pub id: String,
    pub name: String,
    /// Minutes the drop needs.
    pub required: u32,
    /// Minutes watched towards it.
    pub watched: u32,
    pub claimed: bool,
    /// Set by Twitch once the drop can be claimed.
    pub instance_id: Option<String>,
    /// Name of the reward item.
    pub benefit: Option<String>,
    /// Picture of the reward item.
    pub image_url: Option<String>,
    /// Twitch's id of the reward item (the inventory lists earned items by it).
    pub benefit_id: Option<String>,
    /// How many times one account can get the reward item (`None`: not said).
    pub benefit_limit: Option<u32>,
    /// Unix seconds the drop can be earned from and until.
    pub starts: Option<i64>,
    pub ends: Option<i64>,
}

impl Drop {
    /// Watched enough and not claimed yet.
    #[must_use]
    pub fn claimable(&self) -> bool {
        !self.claimed && self.required > 0 && self.watched >= self.required
    }

    /// Minutes still to watch.
    #[must_use]
    pub fn remaining(&self) -> u32 {
        self.required.saturating_sub(self.watched)
    }

    /// Whether the drop can still be earned at `now` (Unix seconds).
    #[must_use]
    pub fn open_at(&self, now: i64) -> bool {
        self.starts.is_none_or(|at| at <= now) && self.ends.is_none_or(|at| at > now)
    }
}

/// A drop campaign of a game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Campaign {
    pub id: String,
    pub name: String,
    pub game: String,
    pub game_id: String,
    pub game_slug: String,
    pub box_art: Option<String>,
    pub owner: Option<String>,
    /// Unix seconds.
    pub starts: Option<i64>,
    pub ends: Option<i64>,
    pub details_url: Option<String>,
    pub link_url: Option<String>,
    /// The game account is linked (Twitch only grants drops then).
    pub connected: bool,
    pub drops: Vec<Drop>,
    /// Channels the campaign is limited to (empty: any channel of the game with
    /// drops enabled).
    pub channels: Vec<String>,
    /// The drops were read (details or inventory), not only the campaign row.
    pub drops_known: bool,
}

impl Campaign {
    /// Every drop is claimed.
    #[must_use]
    pub fn finished(&self) -> bool {
        !self.drops.is_empty() && self.drops.iter().all(|d| d.claimed)
    }

    /// The drop being earned now: the unclaimed open one closest to done.
    #[must_use]
    pub fn current_drop(&self, now: i64) -> Option<&Drop> {
        self.drops
            .iter()
            .filter(|d| !d.claimed && d.open_at(now))
            .min_by_key(|d| d.remaining())
    }

    /// Drops watched in full that Twitch will not grant until the game account
    /// is linked.
    pub fn waiting_for_link(&self) -> impl Iterator<Item = &Drop> {
        self.drops
            .iter()
            .filter(move |d| !self.connected && d.claimable())
    }

    /// No unclaimed drop is left to watch for at `now`: every open one is
    /// claimed or watched in full.
    #[must_use]
    pub fn nothing_to_watch(&self, now: i64) -> bool {
        !self
            .drops
            .iter()
            .any(|d| !d.claimed && d.remaining() > 0 && d.open_at(now))
    }

    /// Minutes watched and needed over all drops.
    #[must_use]
    pub fn totals(&self) -> (u32, u32) {
        self.drops.iter().fold((0, 0), |(watched, required), d| {
            (watched + d.watched.min(d.required), required + d.required)
        })
    }

    /// Reward names, comma-separated.
    #[must_use]
    pub fn rewards_text(&self) -> String {
        let mut names: Vec<&str> = Vec::new();
        for drop in &self.drops {
            let name = drop.benefit.as_deref().unwrap_or(&drop.name);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.join(", ")
    }
}

/// A live stream found for a campaign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub login: String,
    /// Unix seconds the stream went live.
    pub since: Option<i64>,
    pub viewers: u64,
}

/// Uptime from which a stream counts as a round-the-clock one.
pub const ALWAYS_ON_SECS: i64 = 12 * 3600;

/// Orders the candidates: round-the-clock streams first (longest up first), then
/// the others by viewers. A long-running stream rarely ends soon, so the widget
/// has to switch channels less.
pub fn rank_candidates(list: &mut [Candidate], now: i64) {
    list.sort_by_key(|c| {
        let up = c.since.map_or(0, |since| now - since);
        if up >= ALWAYS_ON_SECS {
            (0, -up, 0)
        } else {
            (1, 0, -i64::try_from(c.viewers).unwrap_or(i64::MAX))
        }
    });
}

/// Live streams of a game with drops enabled.
#[must_use]
pub fn streams_query(game_id: &str) -> String {
    let id = serde_json::to_string(game_id).unwrap_or_default();
    format!(
        "query {{ game(id: {id}) {{ streams(first: 30, options: {{ systemFilters: [DROPS_ENABLED] }}) \
         {{ edges {{ node {{ createdAt viewersCount broadcaster {{ login }} }} }} }} }} }}"
    )
}

/// Live state and game of `logins`, one alias each.
#[must_use]
pub fn channels_query(logins: &[String]) -> String {
    let mut out = String::from("query { ");
    for (index, login) in logins.iter().enumerate() {
        let login = serde_json::to_string(login).unwrap_or_default();
        let _ = write!(
            out,
            "u{index}: user(login: {login}) {{ login stream {{ createdAt viewersCount game {{ id }} }} }} "
        );
    }
    out.push('}');
    out
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn minutes(value: &Value, key: &str) -> u32 {
    value
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

/// `2026-12-13T03:04:41Z` (or with fractions / an offset) → Unix seconds.
#[must_use]
pub fn parse_time(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let date = raw.get(..10)?;
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    let time = raw.get(11..19)?;
    let mut parts = time.split(':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days from 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let mut secs = days * 86_400 + hour * 3600 + minute * 60 + second;
    // A `+03:00` style offset after the seconds (and any fraction).
    let rest = &raw[19..];
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(sign) = rest.chars().next().filter(|c| *c == '+' || *c == '-')
        && let (Some(h), Some(m)) = (rest.get(1..3), rest.get(4..6))
        && let (Ok(h), Ok(m)) = (h.parse::<i64>(), m.parse::<i64>())
    {
        let offset = h * 3600 + m * 60;
        secs += if sign == '+' { -offset } else { offset };
    }
    Some(secs)
}

fn time(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_str).and_then(parse_time)
}

fn drops_from(list: &Value) -> Vec<Drop> {
    list.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = text(item, "id")?;
                    // A drop that needs no watch time is earned by subscribing
                    // (or gifting subs): watching never gets it, so it is left out.
                    if minutes(item, "requiredMinutesWatched") == 0
                        || minutes(item, "requiredSubs") > 0
                    {
                        return None;
                    }
                    let benefit = item
                        .get("benefitEdges")
                        .and_then(Value::as_array)
                        .and_then(|edges| edges.first())
                        .and_then(|edge| edge.get("benefit"));
                    let own = item.get("self").filter(|v| !v.is_null());
                    Some(Drop {
                        name: text(item, "name").unwrap_or_else(|| id.clone()),
                        id,
                        required: minutes(item, "requiredMinutesWatched"),
                        watched: own.map_or(0, |own| minutes(own, "currentMinutesWatched")),
                        claimed: own
                            .and_then(|own| own.get("isClaimed"))
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        instance_id: own.and_then(|own| text(own, "dropInstanceID")),
                        benefit: benefit.and_then(|b| text(b, "name")),
                        image_url: benefit.and_then(|b| text(b, "imageAssetURL")),
                        benefit_id: benefit.and_then(|b| text(b, "id")),
                        benefit_limit: benefit
                            .map(|b| minutes(b, "entitlementLimit"))
                            .filter(|limit| *limit > 0),
                        starts: time(item, "startAt"),
                        ends: time(item, "endAt"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn campaign_from(item: &Value) -> Option<Campaign> {
    let game = item.get("game").filter(|g| !g.is_null());
    Some(Campaign {
        id: text(item, "id")?,
        name: text(item, "name").unwrap_or_default(),
        game: game
            .and_then(|g| text(g, "displayName"))
            .unwrap_or_default(),
        game_id: game.and_then(|g| text(g, "id")).unwrap_or_default(),
        game_slug: game.and_then(|g| text(g, "slug")).unwrap_or_default(),
        box_art: game.and_then(|g| text(g, "boxArtURL")),
        owner: item.get("owner").and_then(|o| text(o, "name")),
        starts: time(item, "startAt"),
        ends: time(item, "endAt"),
        details_url: text(item, "detailsURL"),
        link_url: text(item, "accountLinkURL"),
        connected: item
            .get("self")
            .and_then(|s| s.get("isAccountConnected"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
        drops: Vec::new(),
        channels: Vec::new(),
        drops_known: false,
    })
}

/// The signed-in user's id and login from a dashboard answer's `currentUser`.
#[must_use]
pub fn user_of(current_user: &Value) -> Option<(String, String)> {
    Some((
        text(current_user, "id")?,
        text(current_user, "login").unwrap_or_default(),
    ))
}

/// Active campaigns of a `ViewerDropsDashboard` answer's `currentUser`.
/// `previous` keeps drops and channels read earlier for the same campaign.
#[must_use]
pub fn campaigns_from_dashboard(current_user: &Value, previous: &[Campaign]) -> Vec<Campaign> {
    let mut list: Vec<Campaign> = current_user
        .get("dropCampaigns")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| {
                    item.get("status")
                        .and_then(Value::as_str)
                        .is_none_or(|s| s.eq_ignore_ascii_case("ACTIVE"))
                })
                .filter_map(|item| {
                    let mut campaign = campaign_from(item)?;
                    let listed = item
                        .get("timeBasedDrops")
                        .and_then(Value::as_array)
                        .is_some_and(|drops| !drops.is_empty());
                    // The dashboard names no reward: its drops only give the minutes.
                    campaign.drops = drops_from(item.get("timeBasedDrops").unwrap_or(&Value::Null))
                        .into_iter()
                        .map(|mut drop| {
                            drop.name.clone_from(&campaign.name);
                            drop
                        })
                        .collect();
                    // Only subscription drops: nothing to earn by watching.
                    (!listed || !campaign.drops.is_empty()).then_some(campaign)
                })
                .collect()
        })
        .unwrap_or_default();
    for campaign in &mut list {
        if let Some(old) = previous.iter().find(|old| old.id == campaign.id) {
            for drop in &mut campaign.drops {
                if let Some(before) = old.drops.iter().find(|d| d.id == drop.id) {
                    drop.benefit.clone_from(&before.benefit);
                    drop.image_url.clone_from(&before.image_url);
                    if drop.benefit_id.is_none() {
                        drop.benefit_id.clone_from(&before.benefit_id);
                    }
                    if drop.benefit_limit.is_none() {
                        drop.benefit_limit = before.benefit_limit;
                    }
                    drop.claimed |= before.claimed;
                    drop.watched = drop.watched.max(before.watched);
                }
            }
        }
        if let Some(old) = previous.iter().find(|old| old.id == campaign.id)
            && old.drops_known
        {
            campaign.drops.clone_from(&old.drops);
            campaign.channels.clone_from(&old.channels);
            campaign.drops_known = true;
        }
        if campaign.game_slug.is_empty()
            && let Some(old) = previous.iter().find(|old| old.id == campaign.id)
        {
            campaign.game_slug.clone_from(&old.game_slug);
        }
    }
    // Campaigns started but missing from the dashboard (rare) stay listed.
    for old in previous {
        if old.drops_known
            && old.drops.iter().any(|d| d.watched > 0)
            && !list.iter().any(|c| c.id == old.id)
            && old
                .ends
                .is_none_or(|end| end > crate::widgets::twitch_drops::now_unix())
        {
            list.push(old.clone());
        }
    }
    list
}

/// Puts an `Inventory` answer's `currentUser` (the campaigns with progress)
/// into `campaigns`.
pub fn apply_inventory(campaigns: &mut Vec<Campaign>, current_user: &Value) {
    let started = current_user
        .get("inventory")
        .and_then(|inv| inv.get("dropCampaignsInProgress"))
        .and_then(Value::as_array);
    for item in started.into_iter().flatten() {
        let Some(fresh) = campaign_from(item) else {
            continue;
        };
        let drops = drops_from(item.get("timeBasedDrops").unwrap_or(&Value::Null));
        if let Some(campaign) = campaigns.iter_mut().find(|c| c.id == fresh.id) {
            merge_drops(campaign, drops, true);
        } else {
            let mut fresh = fresh;
            merge_drops(&mut fresh, drops, true);
            campaigns.push(fresh);
        }
    }
}

/// Puts a `DropCurrentSessionContext` answer's `currentUser` (the drop the
/// channel playing now earns) into `campaigns`; returns that drop's id.
pub fn apply_session(campaigns: &mut [Campaign], current_user: &Value) -> Option<String> {
    let session = current_user
        .get("dropCurrentSession")
        .filter(|v| !v.is_null())?;
    let drop_id = text(session, "dropID")?;
    let watched = minutes(session, "currentMinutesWatched");
    for campaign in campaigns.iter_mut() {
        if let Some(drop) = campaign.drops.iter_mut().find(|d| d.id == drop_id) {
            drop.watched = drop.watched.max(watched);
        }
    }
    Some(drop_id)
}

/// Takes the drops of a newer read, keeping progress that only the older one
/// carried (the details answer may lack it while the inventory has it).
fn merge_drops(campaign: &mut Campaign, drops: Vec<Drop>, progress_known: bool) {
    if drops.is_empty() {
        return;
    }
    let old = std::mem::take(&mut campaign.drops);
    campaign.drops = drops
        .into_iter()
        .map(|mut drop| {
            if let Some(before) = old.iter().find(|o| o.id == drop.id) {
                if !progress_known {
                    drop.watched = drop.watched.max(before.watched);
                }
                drop.claimed |= before.claimed;
                if drop.instance_id.is_none() {
                    drop.instance_id.clone_from(&before.instance_id);
                }
                // The campaigns page's names and pictures stay until read again.
                if drop.benefit.is_none() {
                    drop.benefit.clone_from(&before.benefit);
                }
                if drop.image_url.is_none() {
                    drop.image_url.clone_from(&before.image_url);
                }
                if drop.benefit_id.is_none() {
                    drop.benefit_id.clone_from(&before.benefit_id);
                }
                if drop.benefit_limit.is_none() {
                    drop.benefit_limit = before.benefit_limit;
                }
            }
            drop
        })
        .collect();
    campaign.drops_known = true;
}

/// Puts a details answer (`data.user`, aliases `c0`, `c1`, …) into `campaigns`.
pub fn apply_details(campaigns: &mut [Campaign], user: &Value) {
    let Some(map) = user.as_object() else {
        return;
    };
    for item in map.values().filter(|v| !v.is_null()) {
        let Some(id) = text(item, "id") else {
            continue;
        };
        let Some(campaign) = campaigns.iter_mut().find(|c| c.id == id) else {
            continue;
        };
        let channels: Vec<String> = item
            .get("allow")
            .filter(|allow| {
                allow
                    .get("isEnabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true)
            })
            .and_then(|allow| allow.get("channels"))
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|c| text(c, "name"))
                    .map(|name| name.to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        campaign.channels = channels;
        if let Some(game) = item.get("game")
            && let Some(slug) = text(game, "slug")
        {
            campaign.game_slug = slug;
        }
        let drops = drops_from(item.get("timeBasedDrops").unwrap_or(&Value::Null));
        // A details answer without `self` must not reset inventory progress.
        merge_drops(campaign, drops, false);
    }
}

/// Live streams of a streams answer (`data.game`).
#[must_use]
pub fn candidates_from_streams(game: &Value) -> Vec<Candidate> {
    game.get("streams")
        .and_then(|s| s.get("edges"))
        .and_then(Value::as_array)
        .map(|edges| {
            edges
                .iter()
                .filter_map(|edge| {
                    let node = edge.get("node")?;
                    Some(Candidate {
                        login: node
                            .get("broadcaster")
                            .and_then(|b| text(b, "login"))?
                            .to_ascii_lowercase(),
                        since: time(node, "createdAt"),
                        viewers: node
                            .get("viewersCount")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The channels of a channels answer (`data`) that are live and play the game
/// `game_id` (any game when it is empty), in the order asked.
#[must_use]
pub fn channels_live(data: &Value, count: usize, game_id: &str) -> Vec<Candidate> {
    (0..count)
        .filter_map(|index| {
            let user = data.get(format!("u{index}")).filter(|v| !v.is_null())?;
            let stream = user.get("stream").filter(|v| !v.is_null())?;
            let game = stream
                .get("game")
                .and_then(|g| text(g, "id"))
                .unwrap_or_default();
            (game_id.is_empty() || game == game_id).then(|| Candidate {
                login: text(user, "login").unwrap_or_default().to_ascii_lowercase(),
                since: time(stream, "createdAt"),
                viewers: stream
                    .get("viewersCount")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            })
        })
        .filter(|c| !c.login.is_empty())
        .collect()
}

/// Puts the reward names and pictures read from the campaigns page on the
/// drops of `campaign`. `rewards` are `(name, picture URL)`; `order` names the
/// reward of each drop from the shortest watch to the longest, as the page's
/// "how to earn" lines list them.
pub fn apply_rewards(campaign: &mut Campaign, rewards: &[(String, String)], order: &[String]) {
    let mut by_time: Vec<usize> = (0..campaign.drops.len()).collect();
    by_time.sort_by_key(|&i| campaign.drops[i].required);
    let names: Vec<&String> = if order.len() == campaign.drops.len() {
        order.iter().collect()
    } else if rewards.len() == campaign.drops.len() && campaign.drops.len() == 1 {
        rewards.iter().map(|(name, _)| name).collect()
    } else {
        return;
    };
    for (slot, name) in by_time.into_iter().zip(names) {
        let drop = &mut campaign.drops[slot];
        drop.benefit = Some(name.clone());
        if let Some((_, url)) = rewards.iter().find(|(n, _)| n == name) {
            drop.image_url = Some(url.clone());
        }
    }
}

/// Whether a "how to earn" line of the campaigns page asks for a subscription
/// or gifted subs rather than watch time.
#[must_use]
pub fn is_subscription_line(line: &str) -> bool {
    let line = line.to_lowercase();
    ["abone", "subscri", "hediye", "gift"]
        .iter()
        .any(|word| line.contains(word))
}

/// The file name of a picture URL, without query or folder: the campaigns
/// page and the inventory may serve the same picture from other paths.
fn picture_key(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase()
}

/// Marks the drops whose reward the inventory lists as earned (matched by
/// reward id, picture or name) as claimed, so a game whose rewards were all
/// collected drops out of the list. A reward earned before the campaign began
/// counts too (Twitch does not grant it again, so watching for it never moves),
/// unless Twitch says the account may get it more times than it has.
pub fn apply_earned(campaigns: &mut [Campaign], current_user: &Value) {
    struct Earned {
        id: String,
        picture: String,
        name: String,
        at: Option<i64>,
        count: Option<u32>,
    }
    let earned: Vec<Earned> = current_user
        .get("inventory")
        .and_then(|inv| inv.get("gameEventDropsConnection"))
        .and_then(|c| c.get("edges"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|edge| {
            let node = edge.get("node")?;
            Some(Earned {
                id: text(node, "id").unwrap_or_default(),
                picture: text(node, "imageURL")
                    .map(|url| picture_key(&url))
                    .unwrap_or_default(),
                name: text(node, "name").unwrap_or_default().trim().to_lowercase(),
                at: time(node, "lastAwardedAt"),
                count: node
                    .get("totalCount")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok()),
            })
        })
        .collect();
    for campaign in campaigns {
        let since = campaign.starts.unwrap_or(0);
        for drop in &mut campaign.drops {
            if drop.claimed {
                continue;
            }
            let picture = drop.image_url.as_deref().map(picture_key);
            let name = drop.benefit.as_deref().map(|n| n.trim().to_lowercase());
            let hit = earned.iter().any(|e| {
                let earned_again = drop
                    .benefit_limit
                    .is_some_and(|limit| e.count.unwrap_or(1) < limit);
                (e.at.is_none_or(|at| at >= since) || !earned_again)
                    && (drop
                        .benefit_id
                        .as_deref()
                        .is_some_and(|id| !e.id.is_empty() && id == e.id)
                        || picture
                            .as_deref()
                            .is_some_and(|p| !p.is_empty() && p == e.picture)
                        || name
                            .as_deref()
                            .is_some_and(|n| !n.is_empty() && n == e.name))
            });
            if hit {
                drop.claimed = true;
                drop.watched = drop.watched.max(drop.required);
            }
        }
    }
}

/// Games whose campaigns are started first when the started one is done,
/// most wanted first; matched against the game name in lower case.
pub const PREFERRED_GAMES: [&[&str]; 10] = [
    &["grand theft auto vi", "gta vi", "gta 6"],
    &["grand theft auto v", "gta v", "gta 5"],
    &["rocket league"],
    &["battlefield 6"],
    &["arc raiders"],
    &["the witcher 3", "witcher 3"],
    &["the witcher 4", "witcher 4", "the witcher iv"],
    &["diablo iv", "diablo 4"],
    &["007 first light"],
    &["sea of thieves"],
];

/// Rank of `game` in [`PREFERRED_GAMES`], `None` for another game.
#[must_use]
pub fn preferred_rank(game: &str) -> Option<usize> {
    let game = game.trim().to_lowercase();
    PREFERRED_GAMES
        .iter()
        .position(|names| names.iter().any(|name| game == *name))
}

/// Whether `campaign` can still be watched for a drop now.
fn watchable(campaign: &Campaign, now: i64) -> bool {
    !campaign.finished()
        && campaign.starts.is_none_or(|at| at <= now)
        && campaign.ends.is_none_or(|at| at > now + 600)
        && !campaign.nothing_to_watch(now)
}

/// Whether two campaigns are of the same game.
#[must_use]
pub fn same_game(a: &Campaign, b: &Campaign) -> bool {
    if !a.game_id.is_empty() && !b.game_id.is_empty() {
        return a.game_id == b.game_id;
    }
    !a.game.trim().is_empty() && a.game.trim().eq_ignore_ascii_case(b.game.trim())
}

/// The campaign to start after `current` is done, other than those in `skip`:
/// another watchable campaign of the same game (linked ones first, then the
/// earliest ending), so every reward of a started game is collected; else the
/// first watchable one of `queue`; else a linked, unfinished one
/// whose game is not in `hidden`, a preferred game's first (the earliest
/// ending among equals), else a random one (`seed`).
#[must_use]
pub fn pick_next(
    campaigns: &[Campaign],
    current: &str,
    skip: &[String],
    queue: &[String],
    hidden: &[String],
    now: i64,
    seed: u64,
) -> Option<String> {
    if let Some(current) = campaigns.iter().find(|c| c.id == current)
        && let Some(next) = campaigns
            .iter()
            .filter(|c| {
                c.id != current.id
                    && !skip.contains(&c.id)
                    && same_game(c, current)
                    && watchable(c, now)
            })
            .min_by_key(|c| (!c.connected, c.ends.unwrap_or(i64::MAX)))
    {
        return Some(next.id.clone());
    }
    if let Some(next) = queue.iter().find(|id| {
        !skip.contains(id) && campaigns.iter().any(|c| &c.id == *id && watchable(c, now))
    }) {
        return Some(next.clone());
    }
    let open: Vec<&Campaign> = campaigns
        .iter()
        .filter(|c| {
            !skip.contains(&c.id)
                && c.connected
                && !hidden.iter().any(|g| g.eq_ignore_ascii_case(c.game.trim()))
                && watchable(c, now)
        })
        .collect();
    if let Some(best) = open
        .iter()
        .filter_map(|c| preferred_rank(&c.game).map(|rank| (rank, c.ends.unwrap_or(i64::MAX), c)))
        .min_by_key(|(rank, ends, _)| (*rank, *ends))
    {
        return Some(best.2.id.clone());
    }
    if open.is_empty() {
        return None;
    }
    let index = usize::try_from(seed % open.len() as u64).unwrap_or(0);
    Some(open[index].id.clone())
}

/// Watch time after which a campaign that earned (almost) nothing is given up:
/// Twitch counts nothing for it (a reward the account already has, a channel
/// that does not really credit it), so watching on only wastes the time.
pub const STALL_LIMIT: Duration = Duration::from_hours(1);
/// Minutes a campaign has to gain over [`STALL_LIMIT`] of watching to go on.
/// Twitch credits about a minute per minute watched, so a real campaign gains
/// far more even with channel switches; a minute or two trickling in (a new
/// channel's first minute that is never kept) is no progress.
pub const STALL_MIN_GAIN: u32 = 15;

/// Counts the watch time spent on a campaign and what it gained meanwhile.
#[derive(Debug, Default)]
pub struct Stall {
    campaign: String,
    /// Watched minutes when the current hour began.
    baseline: u32,
    idle: Duration,
}

impl Stall {
    /// Adds `step` of watching `campaign`, which now has `watched` minutes;
    /// returns whether [`STALL_LIMIT`] of watching gained it less than
    /// [`STALL_MIN_GAIN`] minutes. `fresh` says the minutes were read lately:
    /// watch time without a recent read does not count.
    pub fn observe(&mut self, campaign: &str, watched: u32, fresh: bool, step: Duration) -> bool {
        if self.campaign != campaign {
            campaign.clone_into(&mut self.campaign);
            self.baseline = watched;
            self.idle = Duration::ZERO;
            return false;
        }
        if fresh {
            self.idle += step;
        }
        if self.idle < STALL_LIMIT {
            return false;
        }
        if watched.saturating_sub(self.baseline) < STALL_MIN_GAIN {
            return true;
        }
        self.baseline = watched;
        self.idle = Duration::ZERO;
        false
    }
}

/// Requests the hidden pages never need: ads and trackers.
#[must_use]
pub fn is_blocked_request(uri: &str) -> bool {
    const HOSTS: [&str; 9] = [
        "doubleclick.net",
        "imasdk.googleapis.com",
        "googlesyndication.com",
        "googleadservices.com",
        "amazon-adsystem.com",
        "adnxs.com",
        "scorecardresearch.com",
        "facebook.net",
        "branch.io",
    ];
    let host = uri
        .split_once("://")
        .map_or(uri, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    HOSTS
        .iter()
        .any(|blocked| host == *blocked || host.ends_with(&format!(".{blocked}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn times_parse_with_fractions_and_offsets() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-12-13T03:04:41Z"), Some(1_797_131_081));
        assert_eq!(parse_time("2026-12-13T03:04:41.123Z"), Some(1_797_131_081));
        assert_eq!(parse_time("2026-12-13T06:04:41+03:00"), Some(1_797_131_081));
        assert_eq!(parse_time("bad"), None);
    }

    #[test]
    fn dashboard_merges_started_drops_and_skips_inactive() {
        let user = json!({
            "id": "1", "login": "me",
            "dropCampaigns": [
                { "id": "a", "name": "Winter", "status": "ACTIVE", "endAt": "2026-12-20T00:00:00Z",
                  "game": { "id": "9", "slug": "rust", "displayName": "Rust", "boxArtURL": "https://x/a.jpg" },
                  "self": { "isAccountConnected": false } },
                { "id": "b", "name": "Old", "status": "EXPIRED" }
            ],
            "inventory": { "dropCampaignsInProgress": [
                { "id": "a", "timeBasedDrops": [
                    { "id": "d1", "name": "Hat", "requiredMinutesWatched": 60,
                      "benefitEdges": [ { "benefit": { "name": "Red hat", "imageAssetURL": "https://x/h.png" } } ],
                      "self": { "currentMinutesWatched": 60, "dropInstanceID": "i1", "isClaimed": false } },
                    { "id": "d2", "name": "Coat", "requiredMinutesWatched": 120,
                      "self": { "currentMinutesWatched": 0, "isClaimed": false } }
                ] }
            ] }
        });
        assert_eq!(user_of(&user), Some(("1".to_owned(), "me".to_owned())));
        let mut list = campaigns_from_dashboard(&user, &[]);
        apply_inventory(&mut list, &user);
        assert_eq!(list.len(), 1);
        let campaign = &list[0];
        assert!(!campaign.connected);
        assert!(campaign.drops_known);
        assert!(campaign.drops[0].claimable());
        assert_eq!(campaign.drops[0].instance_id.as_deref(), Some("i1"));
        assert_eq!(campaign.rewards_text(), "Red hat, Coat");
        assert_eq!(campaign.totals(), (60, 180));
        assert_eq!(campaign.current_drop(0).map(|d| d.id.as_str()), Some("d1"));
    }

    #[test]
    fn details_bring_channels_and_keep_progress() {
        let mut list = vec![Campaign {
            id: "a".to_owned(),
            drops: vec![Drop {
                id: "d1".to_owned(),
                watched: 30,
                required: 60,
                ..Drop::default()
            }],
            drops_known: true,
            ..Campaign::default()
        }];
        let user = json!({ "c0": { "id": "a",
            "allow": { "isEnabled": true, "channels": [ { "name": "StreamerOne" } ] },
            "timeBasedDrops": [ { "id": "d1", "name": "Hat", "requiredMinutesWatched": 60, "self": null } ] } });
        apply_details(&mut list, &user);
        assert_eq!(list[0].channels, ["streamerone"]);
        assert_eq!(list[0].drops[0].watched, 30);
        assert_eq!(list[0].drops[0].name, "Hat");
    }

    #[test]
    fn round_the_clock_streams_rank_first() {
        let now = 100_000;
        let mut list = vec![
            Candidate {
                login: "big".to_owned(),
                since: Some(now - 3600),
                viewers: 9000,
            },
            Candidate {
                login: "allday".to_owned(),
                since: Some(now - 20 * 3600),
                viewers: 10,
            },
            Candidate {
                login: "small".to_owned(),
                since: Some(now - 600),
                viewers: 50,
            },
            Candidate {
                login: "allweek".to_owned(),
                since: Some(now - 90 * 3600),
                viewers: 5,
            },
        ];
        rank_candidates(&mut list, now);
        let order: Vec<&str> = list.iter().map(|c| c.login.as_str()).collect();
        assert_eq!(order, ["allweek", "allday", "big", "small"]);
    }

    #[test]
    fn channels_answer_keeps_live_ones_playing_the_game() {
        let data = json!({
            "u0": { "login": "One", "stream": { "createdAt": "2026-12-13T00:00:00Z", "viewersCount": 5, "game": { "id": "9" } } },
            "u1": { "login": "two", "stream": null },
            "u2": { "login": "three", "stream": { "viewersCount": 1, "game": { "id": "8" } } }
        });
        let found = channels_live(&data, 3, "9");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].login, "one");
        assert_eq!(channels_live(&data, 3, "").len(), 2);
    }

    fn timed(id: &str, required: u32) -> Drop {
        Drop {
            id: id.to_owned(),
            name: "Campaign".to_owned(),
            required,
            ..Drop::default()
        }
    }

    #[test]
    fn rewards_follow_the_watch_order_and_earned_ones_are_claimed() {
        let mut campaign = Campaign {
            id: "c".to_owned(),
            starts: Some(100),
            drops: vec![timed("long", 120), timed("short", 30)],
            ..Campaign::default()
        };
        apply_rewards(
            &mut campaign,
            &[
                ("Cape".to_owned(), "https://x/cape.png".to_owned()),
                ("Hat".to_owned(), "https://x/hat.png".to_owned()),
            ],
            &["Hat".to_owned(), "Cape".to_owned()],
        );
        assert_eq!(campaign.drops[1].benefit.as_deref(), Some("Hat"));
        assert_eq!(
            campaign.drops[0].image_url.as_deref(),
            Some("https://x/cape.png")
        );
        let user = json!({ "inventory": { "gameEventDropsConnection": { "edges": [
            { "node": { "imageURL": "https://x/hat.png", "name": "Hat", "lastAwardedAt": "1970-01-01T00:05:00Z" } },
            { "node": { "imageURL": "https://x/cape.png", "name": "Cape", "lastAwardedAt": "1970-01-01T00:00:10Z" } }
        ] } } });
        let mut repeatable = campaign.clone();
        repeatable.drops[0].benefit_limit = Some(2);
        let mut list = vec![campaign, repeatable];
        apply_earned(&mut list, &user);
        assert!(list[0].drops[1].claimed, "earned after the start");
        assert!(list[0].drops[0].claimed, "earned before the start");
        assert!(
            !list[1].drops[0].claimed,
            "earned before the start, but Twitch grants it once more"
        );
    }

    #[test]
    fn collected_campaigns_finish_by_reward_id_picture_or_name() {
        let drop = |id: &str| Drop {
            benefit_id: None,
            ..timed(id, 60)
        };
        let mut by_id = drop("a");
        by_id.benefit_id = Some("b1".to_owned());
        let mut by_picture = drop("b");
        by_picture.image_url = Some("https://page/rewards/AXE.png?w=80".to_owned());
        let mut by_name = drop("c");
        by_name.benefit = Some("Jagged Impaler ".to_owned());
        let old = Campaign {
            id: "old".to_owned(),
            starts: Some(100),
            drops: vec![by_id, by_picture, by_name],
            ..Campaign::default()
        };
        // A later campaign with the same rewards: earned before it began, and
        // Twitch does not grant them again.
        let mut new = old.clone();
        new.id = "new".to_owned();
        new.starts = Some(1_000);
        let user = json!({ "inventory": { "gameEventDropsConnection": { "edges": [
            { "node": { "id": "b1", "lastAwardedAt": "1970-01-01T00:05:00Z" } },
            { "node": { "imageURL": "https://cdn/x/axe.png", "lastAwardedAt": "1970-01-01T00:05:00Z" } },
            { "node": { "name": "jagged impaler", "lastAwardedAt": "1970-01-01T00:05:00Z" } }
        ] } } });
        let mut list = vec![old, new];
        apply_earned(&mut list, &user);
        assert!(list[0].finished());
        assert!(list[1].finished());
    }

    #[test]
    fn a_campaign_counts_as_stalled_after_an_hour_without_progress() {
        let tick = Duration::from_mins(1);
        let mut stall = Stall::default();
        assert!(!stall.observe("rl", 2, true, tick));
        for minute in 1..60 {
            // A minute or two trickling in and dropping back is no progress.
            assert!(!stall.observe("rl", 2 + minute % 3, true, tick));
        }
        // A read that is not fresh does not count.
        assert!(!stall.observe("rl", 2, false, tick));
        assert!(stall.observe("rl", 4, true, tick));
        // Another campaign starts the count again.
        assert!(!stall.observe("other", 0, true, tick));
        assert!(!stall.observe("other", 0, true, Duration::from_mins(59)));
        // Real progress over the hour goes on and starts the next hour.
        assert!(!stall.observe("other", 50, true, tick));
        assert!(!stall.observe("other", 55, true, Duration::from_mins(59)));
        assert!(stall.observe("other", 55, true, tick));
    }

    #[test]
    fn next_campaign_prefers_listed_games() {
        let open = |id: &str, game: &str, ends: i64| Campaign {
            id: id.to_owned(),
            game: game.to_owned(),
            connected: true,
            ends: Some(ends),
            drops: vec![timed(id, 60)],
            ..Campaign::default()
        };
        let list = vec![
            open("other", "Some Game", 5_000),
            open("rl", "Rocket League", 9_000),
            open("gta", "Grand Theft Auto V", 8_000),
        ];
        assert_eq!(
            pick_next(&list, "", &[], &[], &[], 0, 7).as_deref(),
            Some("gta")
        );
        let skip = vec!["gta".to_owned(), "rl".to_owned()];
        assert_eq!(
            pick_next(&list, "", &skip, &[], &[], 0, 7).as_deref(),
            Some("other")
        );
        assert_eq!(preferred_rank("Diablo IV"), Some(7));
        // The queue goes first; a hidden game is never picked by itself.
        let queue = vec!["gone".to_owned(), "other".to_owned()];
        assert_eq!(
            pick_next(&list, "", &[], &queue, &[], 0, 7).as_deref(),
            Some("other")
        );
        let hidden = vec!["some game".to_owned()];
        assert_eq!(pick_next(&list, "", &skip, &[], &hidden, 0, 7), None);
        // A done campaign hands over to another one of its game first.
        let mut more = list.clone();
        more.push(open("rl-2", "Rocket League", 9_500));
        assert_eq!(
            pick_next(&more, "rl", &["rl".to_owned()], &queue, &[], 0, 7).as_deref(),
            Some("rl-2")
        );
    }

    #[test]
    fn subscription_drops_are_left_out() {
        let user = serde_json::json!({ "dropCampaigns": [
            { "id": "mixed", "name": "Mixed", "status": "ACTIVE", "timeBasedDrops": [
                { "id": "watch", "requiredMinutesWatched": 30 },
                { "id": "sub", "requiredMinutesWatched": 0, "requiredSubs": 1 }
            ] },
            { "id": "subs", "name": "Subs", "status": "ACTIVE", "timeBasedDrops": [
                { "id": "sub-only", "requiredMinutesWatched": 0, "requiredSubs": 1 }
            ] }
        ] });
        let list = campaigns_from_dashboard(&user, &[]);
        assert_eq!(list.len(), 1, "a subscription-only campaign is dropped");
        let ids: Vec<&str> = list[0].drops.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["watch"]);
        assert!(is_subscription_line("Abone olun ve Ciri ödülünü alın"));
        assert!(!is_subscription_line(
            "30 dakika süreyle izleyin ve Geralt ödülünü alın"
        ));
    }

    #[test]
    fn ad_hosts_are_blocked() {
        assert!(is_blocked_request("https://pubads.g.doubleclick.net/x"));
        assert!(!is_blocked_request("https://gql.twitch.tv/gql"));
    }

    #[test]
    fn queries_alias_each_item() {
        let q = channels_query(&["a".to_owned(), "b".to_owned()]);
        assert!(q.contains("u1: user(login: \"b\")"));
        assert!(streams_query("9").contains("game(id: \"9\")"));
    }
}
