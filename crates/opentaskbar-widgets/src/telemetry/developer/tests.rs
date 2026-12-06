use super::*;

fn page_info() -> Value {
    json!({ "hasNextPage": false, "endCursor": null })
}

#[test]
fn resend_uses_rolling_seven_days_and_delivery_events() {
    let now = parse_resend_timestamp("2026-12-06T15:00:00Z").unwrap();
    let body = json!({ "data": [
        { "id": "a", "created_at": "2026-12-06 10:00:00.100+00", "last_event": "opened" },
        { "id": "b", "created_at": "2026-11-29T15:00:00Z", "last_event": "bounced" },
        { "id": "c", "created_at": "2026-11-29T14:59:59Z", "last_event": "delivered" },
        { "id": "d", "created_at": "2026-12-06T14:30:00Z", "last_event": "scheduled" }
    ], "has_more": true });
    let mut metrics = EmailMetrics::default();
    assert!(metrics.add_page(&parse(&body).unwrap(), now).unwrap());
    assert_eq!((metrics.sent, metrics.delivered), (2, 1));
    assert_eq!(metrics.statuses["bounced"], 1);
    assert!(parse::<EmailPage>(&json!({ "data": null })).is_err());
    let empty: EmailPage = parse(&json!({ "data": [], "has_more": false })).unwrap();
    let mut metrics = EmailMetrics::default();
    assert!(!metrics.add_page(&empty, now).unwrap());
    assert_eq!(metrics.sent, 0);
}

#[test]
fn linear_counts_past_the_first_page_and_limits_detail_rows() {
    let node = json!({"identifier": "OT-1", "title": "Fix task", "priority": 2,
        "state": {"name": "Underway", "type": "started"}});
    let (mut total, mut started, mut details) = (0, 0, Vec::new());
    let first = json!({"nodes": vec![node; 50], "pageInfo": {
        "hasNextPage": true, "endCursor": "cursor"
    }});
    let second = json!({"nodes": [{"identifier":"OT-2", "title":"Add task", "priority": 0,
        "state":{"name":"Todo", "type":"unstarted"}}], "pageInfo": page_info()});
    assert_eq!(
        add_linear_page(
            parse(&first).unwrap(),
            &mut total,
            &mut started,
            &mut details
        )
        .unwrap()
        .as_deref(),
        Some("cursor")
    );
    assert_eq!(
        add_linear_page(
            parse(&second).unwrap(),
            &mut total,
            &mut started,
            &mut details
        ),
        Ok(None)
    );
    assert_eq!((total, started, details.len()), (51, 50, DETAILS_LIMIT));
    let empty = json!({"nodes": [], "pageInfo": page_info()});
    let (mut total, mut started, mut details) = (0, 0, Vec::new());
    assert_eq!(
        add_linear_page(
            parse(&empty).unwrap(),
            &mut total,
            &mut started,
            &mut details
        ),
        Ok(None)
    );
    assert_eq!((total, started), (0, 0));
    assert!(parse::<Connection<LinearIssue>>(&json!({"nodes": null})).is_err());
}

#[test]
fn supabase_metrics_sum_buckets_and_respect_analytics_permissions() {
    let bucket = json!({"total_auth_requests": 10, "total_realtime_requests": 1,
        "total_rest_requests": 89, "total_storage_requests": 0});
    let usage = json!({"result": [bucket.clone(), bucket]});
    assert_eq!(optional_analytics(Ok(usage)), Ok(Some(200)));
    assert_eq!(supabase_requests(&json!({"result": []})), Ok(0));
    assert_eq!(
        supabase_requests(&json!({"result": [{}]})),
        Err(Error::InvalidResponse)
    );
    assert_eq!(optional_analytics(Err(Error::Forbidden)), Ok(None));
    assert_eq!(optional_analytics(Err(Error::NotFound)), Ok(None));
    assert_eq!(
        optional_analytics(Err(Error::Unauthorized)),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        optional_analytics(Err(Error::RateLimited(Duration::from_mins(15)))),
        Err(Error::RateLimited(Duration::from_mins(15)))
    );
    let project = json!({"name":"Project", "status":"ACTIVE_HEALTHY"});
    assert!(matches!(
        supabase_project(&project, "abcdefghijklmnopqrst", None),
        Ok(DeveloperData::Supabase { requests: None, .. })
    ));
    assert_eq!(
        supabase_project(&Value::Null, "", None),
        Err(Error::InvalidResponse)
    );
}

#[test]
fn github_notifications_count_only_unread_and_bound_the_list() {
    let notice = json!({"unread": true, "reason": "mention",
        "repository":{"full_name":"owner/repo"}, "subject":{"title":"Work item"}});
    let mut read = notice.clone();
    read["unread"] = json!(false);
    let mut notifications = NotificationMetrics::default();
    assert!(notifications.add_page(&json!([read])).unwrap());
    assert_eq!(notifications.unread, 0);
    assert!(
        !notifications
            .add_page(&json!(vec![notice.clone(); 100]))
            .unwrap()
    );
    assert!(notifications.add_page(&json!([notice])).unwrap());
    assert_eq!(notifications.unread, 101);
    assert_eq!(notifications.recent.len(), DETAILS_LIMIT);
    assert_eq!(notifications.recent[0].repository.full_name, "owner/repo");
    assert!(notifications.add_page(&json!([])).unwrap());
    assert_eq!(
        notifications.add_page(&json!([{}])),
        Err(Error::InvalidResponse)
    );
}

fn calendar(days: &Value) -> Value {
    json!({"viewer": {"login": "octocat", "contributionsCollection": {"contributionCalendar": {
        "totalContributions": 99, "weeks": [{"contributionDays": days}]
    }}}})
}

#[test]
fn github_activity_counts_only_the_last_week_and_breaks_at_gaps() {
    let today = parse_day("2026-12-06").unwrap();
    let data = calendar(&json!([
        {"date":"2026-11-29", "contributionCount":99},
        {"date":"2026-11-30", "contributionCount":5},
        {"date":"2026-12-03", "contributionCount":0},
        {"date":"2026-12-04", "contributionCount":3},
        {"date":"2026-12-05", "contributionCount":6},
        {"date":"2026-12-06", "contributionCount":0},
        {"date":"2026-12-07", "contributionCount":99}
    ]));
    let DeveloperData::GitHubActivity {
        today: count,
        week,
        streak,
        recent,
        ..
    } = activity(&data, today).unwrap()
    else {
        panic!("Wrong variant");
    };
    assert_eq!((count, week, streak), (0, 14, 2));
    assert_eq!(recent[0], ("2026-12-06".to_owned(), 0));
    assert!(matches!(
        activity(&calendar(&json!([])), today),
        Ok(DeveloperData::GitHubActivity {
            today: 0,
            week: 0,
            streak: 0,
            ..
        })
    ));
    assert_eq!(
        activity(
            &calendar(&json!([{"date":"2026-02-30", "contributionCount":1}])),
            today
        ),
        Err(Error::InvalidResponse)
    );
}

#[test]
fn github_overview_combines_notifications_pull_requests_and_paginated_stars() {
    let first = json!({"viewer": {"login": "octocat", "repositories": {
        "nodes":[{"stargazerCount":3},{"stargazerCount":9}],
        "pageInfo":{"hasNextPage":true,"endCursor":"next"}
    }}, "search": {"issueCount":2}});
    let last = json!({"viewer": {"login":"octocat", "repositories": {
        "nodes":[{"stargazerCount":8}], "pageInfo":page_info()
    }}, "search":{"issueCount":2}});
    let mut stars = 0;
    assert_eq!(
        overview_page(&first, &mut stars).unwrap().as_deref(),
        Some("next")
    );
    assert_eq!(overview_page(&last, &mut stars), Ok(None));
    assert_eq!(
        overview(&last, 4, stars).unwrap(),
        DeveloperData::GitHubOverview {
            login: "octocat".to_owned(),
            unread: 4,
            pulls: 2,
            stars: 20
        }
    );
    let zero = json!({"viewer":{"login":"no-stars", "repositories":{
        "nodes":[], "pageInfo":page_info()
    }},"search":{"issueCount":0}});
    let mut stars = 0;
    assert_eq!(overview_page(&zero, &mut stars), Ok(None));
    assert!(matches!(
        overview(&zero, 0, stars),
        Ok(DeveloperData::GitHubOverview {
            unread: 0,
            pulls: 0,
            stars: 0,
            ..
        })
    ));
    assert_eq!(overview(&json!({}), 0, 0), Err(Error::InvalidResponse));
}

#[test]
fn leetcode_extracts_difficulty_counts_and_distinguishes_missing_user() {
    let mut data = json!({"matchedUser":{"username":"coder",
        "userCalendar":{"streak":3,"totalActiveDays":84},
        "submitStatsGlobal":{"acSubmissionNum":[
            {"difficulty":"All","count":12},{"difficulty":"Easy","count":4},
            {"difficulty":"Medium","count":5},{"difficulty":"Hard","count":3}
        ]}
    }});
    assert_eq!(
        leetcode(&data).unwrap(),
        DeveloperData::LeetCode {
            username: "coder".to_owned(),
            solved: 12,
            easy: 4,
            medium: 5,
            hard: 3,
            streak: 3,
            active: 84,
        }
    );
    data["matchedUser"]["submitStatsGlobal"]["acSubmissionNum"] = json!([]);
    data["matchedUser"]["userCalendar"] = json!({"streak":0,"totalActiveDays":0});
    assert!(matches!(
        leetcode(&data),
        Ok(DeveloperData::LeetCode {
            solved: 0,
            streak: 0,
            active: 0,
            ..
        })
    ));
    assert_eq!(leetcode(&json!({"matchedUser":null})), Err(Error::NotFound));
    assert_eq!(
        leetcode(&json!({"matchedUser":{}})),
        Err(Error::InvalidResponse)
    );
}

#[test]
fn shared_transport_handles_authentication_rate_limits_and_malformed_json() {
    for (status, delay, expected) in [
        (401, None, Error::Unauthorized),
        (403, None, Error::Forbidden),
        (403, Some(900), Error::RateLimited(Duration::from_mins(15))),
        (429, None, Error::RateLimited(Duration::from_mins(5))),
        (429, Some(600), Error::RateLimited(Duration::from_mins(10))),
        (200, None, Error::InvalidResponse),
    ] {
        assert_eq!(
            checked_reply(Some((status, "<html>".to_owned(), delay))),
            Err(expected)
        );
    }
    assert_eq!(checked_reply(None), Err(Error::Unavailable));
    assert_eq!(
        graphql_data(json!({"data":{}, "errors":[{"extensions":{"code":"RATELIMITED"}}]})),
        Err(Error::RateLimited(Duration::from_mins(5)))
    );
}

#[test]
fn github_credentials_are_shared_and_inputs_cannot_inject_headers_or_paths() {
    for widget in [
        DeveloperWidget::GitHubNotifications,
        DeveloperWidget::GitHubActivity,
        DeveloperWidget::GitHubOverview,
    ] {
        assert_eq!(widget.secret_key(), Some("dev_github_token"));
        assert_eq!(widget.group(), DeveloperWidget::GitHubNotifications);
    }
    assert!(valid_developer_secret("ghp_example"));
    assert!(!valid_developer_secret("a\r\nHeader: b"));
    assert!(DeveloperWidget::Supabase.valid_account("abcdefghijklmnopqrst"));
    assert!(!DeveloperWidget::Supabase.valid_account("../projects"));
    assert!(DeveloperWidget::LeetCode.valid_account("coder_42"));
    assert!(!DeveloperWidget::LeetCode.valid_account(""));
}
