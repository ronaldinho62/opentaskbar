//! Read-only developer API clients. Provider payloads and credentials stay out of logs.
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{parse_civil_date, winhttp_developer_json};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DeveloperWidget {
    Resend,
    Linear,
    Supabase,
    GitHubNotifications,
    GitHubActivity,
    GitHubOverview,
    LeetCode,
}

impl DeveloperWidget {
    pub const ALL: [Self; 7] = [
        Self::Resend,
        Self::Linear,
        Self::Supabase,
        Self::GitHubNotifications,
        Self::GitHubActivity,
        Self::GitHubOverview,
        Self::LeetCode,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Resend => "dev_resend",
            Self::Linear => "dev_linear",
            Self::Supabase => "dev_supabase",
            Self::GitHubNotifications => "dev_github_notifications",
            Self::GitHubActivity => "dev_github_activity",
            Self::GitHubOverview => "dev_github_overview",
            Self::LeetCode => "dev_leetcode",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|widget| widget.id() == id)
    }

    pub const fn secret_key(self) -> Option<&'static str> {
        match self {
            Self::Resend => Some("dev_resend_api_key"),
            Self::Linear => Some("dev_linear_api_key"),
            Self::Supabase => Some("dev_supabase_token"),
            Self::GitHubNotifications | Self::GitHubActivity | Self::GitHubOverview => {
                Some("dev_github_token")
            }
            Self::LeetCode => None,
        }
    }

    pub const fn group(self) -> Self {
        match self {
            Self::GitHubActivity | Self::GitHubOverview => Self::GitHubNotifications,
            _ => self,
        }
    }

    pub fn valid_account(self, account: &str) -> bool {
        match self {
            Self::Supabase => {
                account.len() == 20 && account.bytes().all(|b| b.is_ascii_lowercase())
            }
            Self::LeetCode => {
                !account.is_empty()
                    && account.len() <= 64
                    && account
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            }
            _ => true,
        }
    }
}

pub fn valid_developer_secret(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 512
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeveloperData {
    Resend {
        sent: u64,
        delivered: u64,
        statuses: BTreeMap<String, u64>,
    },
    Linear {
        name: String,
        assigned: u64,
        started: u64,
        issues: Vec<LinearIssue>,
    },
    Supabase {
        name: String,
        status: String,
        project_ref: String,
        requests: Option<u64>,
    },
    GitHubNotifications {
        login: String,
        unread: u64,
        recent: Vec<Notification>,
    },
    GitHubActivity {
        login: String,
        today: u64,
        week: u64,
        streak: u64,
        recent: Vec<(String, u64)>,
    },
    GitHubOverview {
        login: String,
        unread: u64,
        pulls: u64,
        stars: u64,
    },
    LeetCode {
        username: String,
        solved: u64,
        easy: u64,
        medium: u64,
        hard: u64,
        streak: u64,
        active: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LinearIssue {
    pub identifier: String,
    pub title: String,
    pub state: IssueState,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct IssueState {
    pub name: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Notification {
    pub repository: NotificationRepository,
    pub subject: NotificationSubject,
    pub reason: String,
    unread: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NotificationRepository {
    pub full_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NotificationSubject {
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeveloperError {
    Unconfigured,
    Unauthorized,
    Forbidden,
    NotFound,
    RateLimited(Duration),
    Unavailable,
    InvalidResponse,
}

type Result<T> = std::result::Result<T, DeveloperError>;
use DeveloperError as Error;

const DETAILS_LIMIT: usize = 7;
const MAX_PAGES: usize = 100;
const SECONDS_PER_DAY: i64 = 86_400;
const GITHUB: &str = "api.github.com";
const LINEAR: &str = "api.linear.app";
const SUPABASE: &str = "api.supabase.com";

const LINEAR_QUERY: &str = r#"query($after: String) {
  viewer { name assignedIssues(first: 50, after: $after,
    filter: { state: { type: { nin: ["completed", "canceled"] } } }) {
    nodes { identifier title state { name type } priority }
    pageInfo { hasNextPage endCursor }
  } }
}"#;
const ACTIVITY_QUERY: &str = "{ viewer { login contributionsCollection { contributionCalendar {
    totalContributions weeks { contributionDays { date contributionCount } }
} } } }";
const OVERVIEW_QUERY: &str = r#"query($after: String) {
  viewer { login repositories(ownerAffiliations: OWNER, first: 100, after: $after) {
    nodes { stargazerCount } pageInfo { hasNextPage endCursor }
  } }
  search(query: "is:pr is:open author:@me", type: ISSUE, first: 1) { issueCount }
}"#;
const LEETCODE_QUERY: &str = "query userProfile($username: String!) {
  matchedUser(username: $username) { username
    submitStatsGlobal { acSubmissionNum { difficulty count } }
    userCalendar { streak totalActiveDays }
  }
}";

fn checked_reply(reply: Option<(u32, String, Option<u32>)>) -> Result<Value> {
    let (status, body, retry_after) = reply.ok_or(Error::Unavailable)?;
    match status {
        200..=299 => serde_json::from_str(&body).map_err(|_| Error::InvalidResponse),
        401 => Err(Error::Unauthorized),
        403 if retry_after.is_none() => Err(Error::Forbidden),
        404 => Err(Error::NotFound),
        403 | 429 => Err(Error::RateLimited(Duration::from_secs(u64::from(
            retry_after.unwrap_or(300),
        )))),
        _ => Err(Error::Unavailable),
    }
}

fn graphql_data(value: Value) -> Result<Value> {
    if let Some(errors) = value.get("errors").and_then(Value::as_array)
        && !errors.is_empty()
    {
        let code = errors[0]["extensions"]["code"]
            .as_str()
            .or_else(|| errors[0]["type"].as_str());
        return Err(match code {
            Some("RATELIMITED" | "RATE_LIMITED" | "RATE_LIMIT_EXCEEDED") => {
                Error::RateLimited(Duration::from_mins(5))
            }
            Some("FORBIDDEN") => Error::Forbidden,
            Some("UNAUTHENTICATED") => Error::Unauthorized,
            _ => Error::InvalidResponse,
        });
    }
    value
        .get("data")
        .filter(|data| data.is_object())
        .cloned()
        .ok_or(Error::InvalidResponse)
}

struct Client<'a> {
    active: &'a dyn Fn() -> bool,
    authorization: &'a str,
}

impl Client<'_> {
    fn request(&self, host: &str, path: &str, body: Option<&str>) -> Result<Value> {
        if !(self.active)() {
            return Err(Error::Unavailable);
        }
        let mut headers = vec![("User-Agent", "OpenTaskbar")];
        if !self.authorization.is_empty() {
            headers.push(("Authorization", self.authorization));
        }
        if host == GITHUB {
            headers.push(("Accept", "application/vnd.github+json"));
        }
        if body.is_some() {
            headers.push(("Content-Type", "application/json"));
        }
        checked_reply(winhttp_developer_json(host, path, &headers, body))
    }

    fn graphql(&self, host: &str, query: &str, variables: Value) -> Result<Value> {
        let payload = json!({ "query": query, "variables": variables });
        let value = self.request(host, "/graphql", Some(&payload.to_string()))?;
        graphql_data(value)
    }
}

fn parse<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    T::deserialize(value).map_err(|_| Error::InvalidResponse)
}

fn parse_day(date: &str) -> Option<i64> {
    let (year, month, day) = parse_civil_date(date)?;
    Some(opentaskbar_core::days_from_civil(
        year,
        month as i64,
        day as i64,
    ))
}

fn parse_resend_timestamp(timestamp: &str) -> Option<i64> {
    let (date, time) = timestamp.split_once(['T', ' '])?;
    let (hours, remainder) = time.split_once(':')?;
    let (minutes, seconds) = remainder.split_once(':')?;
    // Resend emits UTC ("+00", "+00:00" or "Z"), optionally with fractional seconds.
    let seconds = seconds
        .strip_suffix('Z')
        .or_else(|| seconds.strip_suffix("+00:00"))
        .or_else(|| seconds.strip_suffix("+00"))?;
    let hours: i64 = hours.parse().ok()?;
    let minutes: i64 = minutes.parse().ok()?;
    let seconds: i64 = seconds.split('.').next()?.parse().ok()?;
    if !(0..24).contains(&hours) || !(0..60).contains(&minutes) || !(0..60).contains(&seconds) {
        return None;
    }
    Some(parse_day(date)? * SECONDS_PER_DAY + hours * 3600 + minutes * 60 + seconds)
}

#[derive(Deserialize)]
struct Email {
    id: String,
    created_at: String,
    last_event: String,
}

#[derive(Deserialize)]
struct EmailPage {
    data: Vec<Email>,
    has_more: bool,
}

#[derive(Default)]
struct EmailMetrics {
    sent: u64,
    delivered: u64,
    statuses: BTreeMap<String, u64>,
}

impl EmailMetrics {
    fn add_page(&mut self, page: &EmailPage, now: i64) -> Result<bool> {
        let cutoff = now - 7 * SECONDS_PER_DAY;
        let mut reached_cutoff = false;
        for email in &page.data {
            let timestamp =
                parse_resend_timestamp(&email.created_at).ok_or(Error::InvalidResponse)?;
            if timestamp < cutoff {
                reached_cutoff = true;
            } else if timestamp <= now
                && !matches!(
                    email.last_event.as_str(),
                    "scheduled" | "canceled" | "failed"
                )
            {
                self.sent += 1;
                self.delivered += u64::from(matches!(
                    email.last_event.as_str(),
                    "delivered" | "opened" | "clicked" | "complained"
                ));
                *self.statuses.entry(email.last_event.clone()).or_default() += 1;
            }
        }
        Ok(reached_cutoff)
    }
}

fn fetch_resend(client: &Client<'_>, now: i64) -> Result<DeveloperData> {
    let mut metrics = EmailMetrics::default();
    let mut path = "/emails?limit=100".to_owned();
    for _ in 0..MAX_PAGES {
        let page: EmailPage = parse(&client.request("api.resend.com", &path, None)?)?;
        if metrics.add_page(&page, now)? || !page.has_more {
            return Ok(DeveloperData::Resend {
                sent: metrics.sent,
                delivered: metrics.delivered,
                statuses: metrics.statuses,
            });
        }
        let id = &page.data.last().ok_or(Error::InvalidResponse)?.id;
        if !valid_developer_secret(id) {
            return Err(Error::InvalidResponse);
        }
        path = format!("/emails?limit=100&after={id}");
        // Resend's default quota is two requests per second per team.
        std::thread::sleep(Duration::from_millis(550));
    }
    Err(Error::Unavailable)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

impl PageInfo {
    fn next(self) -> Result<Option<String>> {
        if self.has_next_page {
            self.end_cursor
                .filter(|cursor| !cursor.is_empty())
                .map(Some)
                .ok_or(Error::InvalidResponse)
        } else {
            Ok(None)
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Connection<T> {
    nodes: Vec<T>,
    page_info: PageInfo,
}

fn add_linear_page(
    page: Connection<LinearIssue>,
    assigned: &mut u64,
    started: &mut u64,
    issues: &mut Vec<LinearIssue>,
) -> Result<Option<String>> {
    *assigned += page.nodes.len() as u64;
    *started += page
        .nodes
        .iter()
        .filter(|issue| issue.state.kind == "started")
        .count() as u64;
    issues.extend(
        page.nodes
            .into_iter()
            .take(DETAILS_LIMIT.saturating_sub(issues.len())),
    );
    page.page_info.next()
}

fn fetch_linear(client: &Client<'_>) -> Result<DeveloperData> {
    let (mut assigned, mut started, mut issues) = (0, 0, Vec::new());
    let mut after = None;
    for _ in 0..MAX_PAGES {
        let data = client.graphql(LINEAR, LINEAR_QUERY, json!({ "after": after }))?;
        let viewer = &data["viewer"];
        after = add_linear_page(
            parse(&viewer["assignedIssues"])?,
            &mut assigned,
            &mut started,
            &mut issues,
        )?;
        if after.is_none() {
            return Ok(DeveloperData::Linear {
                name: parse(&viewer["name"])?,
                assigned,
                started,
                issues,
            });
        }
    }
    Err(Error::Unavailable)
}

fn supabase_requests(response: &Value) -> Result<u64> {
    let rows = response["result"]
        .as_array()
        .ok_or(Error::InvalidResponse)?;
    let mut total = 0u64;
    for row in rows {
        for field in [
            "total_auth_requests",
            "total_realtime_requests",
            "total_rest_requests",
            "total_storage_requests",
        ] {
            let count: u64 = parse(&row[field])?;
            total = total.checked_add(count).ok_or(Error::InvalidResponse)?;
        }
    }
    Ok(total)
}

fn supabase_project(
    project: &Value,
    project_ref: &str,
    requests: Option<u64>,
) -> Result<DeveloperData> {
    Ok(DeveloperData::Supabase {
        name: parse(&project["name"])?,
        status: parse(&project["status"])?,
        project_ref: project_ref.to_owned(),
        requests,
    })
}

fn optional_analytics(response: Result<Value>) -> Result<Option<u64>> {
    match response {
        Ok(value) => supabase_requests(&value).map(Some),
        Err(Error::Forbidden | Error::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

fn fetch_supabase(client: &Client<'_>, project_ref: &str) -> Result<DeveloperData> {
    let path = format!("/v1/projects/{project_ref}");
    let project = client.request(SUPABASE, &path, None)?;
    let requests = optional_analytics(client.request(
        SUPABASE,
        &format!("{path}/analytics/endpoints/usage.api-counts?interval=1day"),
        None,
    ))?;
    supabase_project(&project, project_ref, requests)
}

#[derive(Default)]
struct NotificationMetrics {
    unread: u64,
    recent: Vec<Notification>,
}

impl NotificationMetrics {
    fn add_page(&mut self, data: &Value) -> Result<bool> {
        let page: Vec<Notification> = parse(data)?;
        let last_page = page.len() < 100;
        self.unread += page
            .iter()
            .filter(|notification| notification.unread)
            .count() as u64;
        self.recent.extend(
            page.into_iter()
                .filter(|notification| notification.unread)
                .take(DETAILS_LIMIT.saturating_sub(self.recent.len())),
        );
        Ok(last_page)
    }
}

fn fetch_notifications(client: &Client<'_>) -> Result<NotificationMetrics> {
    let mut result = NotificationMetrics::default();
    for page in 1..=MAX_PAGES {
        let data = client.request(
            GITHUB,
            &format!("/notifications?all=false&per_page=100&page={page}"),
            None,
        )?;
        if result.add_page(&data)? {
            return Ok(result);
        }
    }
    Err(Error::Unavailable)
}

fn activity(data: &Value, current_day: i64) -> Result<DeveloperData> {
    let viewer = &data["viewer"];
    let mut days = BTreeMap::new();
    let weeks = viewer
        .pointer("/contributionsCollection/contributionCalendar/weeks")
        .and_then(Value::as_array)
        .ok_or(Error::InvalidResponse)?;
    for week in weeks {
        for day in week["contributionDays"]
            .as_array()
            .ok_or(Error::InvalidResponse)?
        {
            let date: String = parse(&day["date"])?;
            let number = parse_day(&date).ok_or(Error::InvalidResponse)?;
            if number <= current_day {
                let count: u64 = parse(&day["contributionCount"])?;
                days.insert(number, (date, count));
            }
        }
    }
    let today = days.get(&current_day).map_or(0, |(_, count)| *count);
    let recent: Vec<_> = days
        .range((current_day - 6)..)
        .rev()
        .map(|(_, value)| value.clone())
        .collect();
    let week = recent.iter().map(|(_, count)| count).sum();
    // A day with no contributions yet leaves yesterday's streak intact.
    let streak_start = current_day - i64::from(today == 0);
    let streak = (0..days.len())
        .take_while(|offset| {
            days.get(&(streak_start - *offset as i64))
                .is_some_and(|(_, count)| *count > 0)
        })
        .count() as u64;
    Ok(DeveloperData::GitHubActivity {
        login: parse(&viewer["login"])?,
        today,
        week,
        streak,
        recent,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    stargazer_count: u64,
}

fn overview_page(data: &Value, stars: &mut u64) -> Result<Option<String>> {
    let page: Connection<Repository> = parse(&data["viewer"]["repositories"])?;
    *stars += page
        .nodes
        .iter()
        .map(|repo| repo.stargazer_count)
        .sum::<u64>();
    page.page_info.next()
}

fn overview(data: &Value, unread: u64, stars: u64) -> Result<DeveloperData> {
    Ok(DeveloperData::GitHubOverview {
        login: parse(&data["viewer"]["login"])?,
        unread,
        pulls: parse(&data["search"]["issueCount"])?,
        stars,
    })
}

fn fetch_overview(client: &Client<'_>, unread: u64) -> Result<DeveloperData> {
    let (mut stars, mut after) = (0, None);
    for _ in 0..MAX_PAGES {
        let data = client.graphql(GITHUB, OVERVIEW_QUERY, json!({ "after": after }))?;
        after = overview_page(&data, &mut stars)?;
        if after.is_none() {
            return overview(&data, unread, stars);
        }
    }
    Err(Error::Unavailable)
}

fn leetcode(data: &Value) -> Result<DeveloperData> {
    let profile = data.get("matchedUser").ok_or(Error::InvalidResponse)?;
    if profile.is_null() {
        return Err(Error::NotFound);
    }
    let counts = profile
        .pointer("/submitStatsGlobal/acSubmissionNum")
        .and_then(Value::as_array)
        .ok_or(Error::InvalidResponse)?;
    let get_count = |difficulty: &str| {
        counts
            .iter()
            .find(|item| item["difficulty"].as_str() == Some(difficulty))
            .map_or(Ok(0), |item| parse(&item["count"]))
    };
    let calendar = &profile["userCalendar"];
    Ok(DeveloperData::LeetCode {
        username: parse(&profile["username"])?,
        solved: get_count("All")?,
        easy: get_count("Easy")?,
        medium: get_count("Medium")?,
        hard: get_count("Hard")?,
        streak: parse(&calendar["streak"])?,
        active: parse(&calendar["totalActiveDays"])?,
    })
}

/// Fetches one provider group. A batch shares its notification read and respects a provider-wide
/// cooldown after any rate-limited response. The caller can cancel between HTTPS requests.
pub fn fetch_developer_group(
    widgets: &[DeveloperWidget],
    account: &str,
    active: &dyn Fn() -> bool,
) -> Vec<(DeveloperWidget, Result<DeveloperData>)> {
    use DeveloperWidget as Widget;
    let Some(&first) = widgets.first() else {
        return Vec::new();
    };
    let secret = first.secret_key().and_then(super::read_dpapi_secret);
    if !first.valid_account(account)
        || (first.secret_key().is_some() && !secret.as_deref().is_some_and(valid_developer_secret))
    {
        return widgets
            .iter()
            .map(|&widget| (widget, Err(Error::Unconfigured)))
            .collect();
    }
    let token = secret.as_deref().unwrap_or_default();
    let authorization = match first {
        Widget::LeetCode => String::new(),
        Widget::Linear => token.to_owned(),
        _ => format!("Bearer {token}"),
    };
    let client = Client {
        active,
        authorization: &authorization,
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    let notifications = widgets
        .iter()
        .any(|widget| matches!(widget, Widget::GitHubNotifications | Widget::GitHubOverview))
        .then(|| fetch_notifications(&client));
    let mut cooldown = match notifications {
        Some(Err(Error::RateLimited(delay))) => Some(delay),
        _ => None,
    };
    let mut login = None;
    let mut results = Vec::with_capacity(widgets.len());
    // Activity and Overview already return a login. Only call /user if neither yielded one.
    for &widget in widgets
        .iter()
        .filter(|&&widget| widget != Widget::GitHubNotifications)
    {
        let result = if let Some(delay) = cooldown {
            Err(Error::RateLimited(delay))
        } else {
            match widget {
                Widget::Resend => fetch_resend(&client, now),
                Widget::Linear => fetch_linear(&client),
                Widget::Supabase => fetch_supabase(&client, account),
                Widget::GitHubActivity => client
                    .graphql(GITHUB, ACTIVITY_QUERY, json!({}))
                    .and_then(|data| activity(&data, now.div_euclid(SECONDS_PER_DAY))),
                Widget::GitHubOverview => match notifications.as_ref() {
                    Some(Ok(metrics)) => fetch_overview(&client, metrics.unread),
                    Some(Err(error)) => Err(*error),
                    None => Err(Error::Unavailable),
                },
                Widget::LeetCode => client
                    .graphql(
                        "leetcode.com",
                        LEETCODE_QUERY,
                        json!({ "username": account }),
                    )
                    .and_then(|data| leetcode(&data)),
                Widget::GitHubNotifications => continue,
            }
        };
        match &result {
            Ok(
                DeveloperData::GitHubActivity { login: name, .. }
                | DeveloperData::GitHubOverview { login: name, .. },
            ) => {
                login = Some(name.clone());
            }
            Err(Error::RateLimited(delay)) => cooldown = Some(*delay),
            _ => {}
        }
        results.push((widget, result));
    }

    if widgets.contains(&Widget::GitHubNotifications) {
        let result = match notifications {
            Some(Ok(metrics)) => {
                let username = match (login, cooldown) {
                    (Some(name), _) => Ok(name),
                    (_, Some(delay)) => Err(Error::RateLimited(delay)),
                    _ => client
                        .request(GITHUB, "/user", None)
                        .and_then(|user| parse(&user["login"])),
                };
                username.map(|login| DeveloperData::GitHubNotifications {
                    login,
                    unread: metrics.unread,
                    recent: metrics.recent,
                })
            }
            Some(Err(error)) => Err(error),
            None => Err(Error::Unavailable),
        };
        results.push((Widget::GitHubNotifications, result));
    }
    results
}

#[cfg(test)]
mod tests;
