use super::*;

#[test]
fn compact_count_formats_units_thousands_millions_billions_and_rollovers() {
    assert_eq!(format_social_compact_count(0), "0");
    assert_eq!(format_social_compact_count(42), "42");
    assert_eq!(format_social_compact_count(999), "999");
    assert_eq!(format_social_compact_count(1_000), "1K");
    assert_eq!(format_social_compact_count(1_250), "1.3K");
    assert_eq!(format_social_compact_count(12_400), "12.4K");
    assert_eq!(format_social_compact_count(21_700), "21.7K");
    assert_eq!(format_social_compact_count(999_949), "999.9K");
    assert_eq!(format_social_compact_count(999_950), "1M");
    assert_eq!(format_social_compact_count(1_000_000), "1M");
    assert_eq!(format_social_compact_count(1_200_000), "1.2M");
    assert_eq!(format_social_compact_count(12_345_678), "12.3M");
    assert_eq!(format_social_compact_count(999_950_000), "1B");
    assert_eq!(format_social_compact_count(1_500_000_000), "1.5B");
}

#[test]
fn grouped_count_inserts_commas_every_three_digits() {
    assert_eq!(format_grouped_count(0), "0");
    assert_eq!(format_grouped_count(999), "999");
    assert_eq!(format_grouped_count(1_000), "1,000");
    assert_eq!(format_grouped_count(12_450), "12,450");
    assert_eq!(format_grouped_count(1_234_567), "1,234,567");
}

#[test]
fn youtube_query_builder_switches_between_for_handle_and_id_without_embedding_key() {
    let by_id = build_youtube_channels_path("UC_x5XG1OV2P6uZZ5FSM9Ttw").expect("channel ID path");
    assert_eq!(
        by_id,
        "/youtube/v3/channels?part=snippet,statistics,contentDetails&id=UC_x5XG1OV2P6uZZ5FSM9Ttw"
    );
    assert!(!by_id.contains("forHandle="));
    assert!(!by_id.contains("key="));

    let by_handle = build_youtube_channels_path("  @GoogleDevelopers  ").expect("handle path");
    assert_eq!(
        by_handle,
        "/youtube/v3/channels?part=snippet,statistics,contentDetails&forHandle=GoogleDevelopers"
    );
    assert!(!by_handle.contains("&id="));
    assert!(!by_handle.contains("key="));

    // Reject blank inputs, bare `@`, and whitespace/control characters.
    assert!(build_youtube_channels_path("").is_none());
    assert!(build_youtube_channels_path("@").is_none());
    assert!(build_youtube_channels_path("@bad handle").is_none());
    assert!(build_youtube_channels_path("UC123\n456").is_none());

    // Blank or malformed API keys fail with NotConfigured before any network call.
    assert_eq!(
        fetch_youtube_stats("UC123", ""),
        Err(SocialError::NotConfigured)
    );
    assert_eq!(
        fetch_youtube_stats("UC123", "bad key"),
        Err(SocialError::NotConfigured)
    );
}

#[test]
fn youtube_fixture_parser_extracts_channel_title_and_statistics() {
    let fixture = r#"{
        "kind": "youtube#channelListResponse",
        "items": [
            {
                "id": "UC_x5XG1OV2P6uZZ5FSM9Ttw",
                "snippet": {
                    "title": "Google for Developers"
                },
                "statistics": {
                    "viewCount": "248910234",
                    "subscriberCount": "2380000",
                    "hiddenSubscriberCount": false,
                    "videoCount": "6120"
                }
            }
        ]
    }"#;
    let parsed = parse_youtube_channels_response(fixture).expect("valid youtube fixture");
    assert_eq!(parsed.title, "Google for Developers");
    assert_eq!(parsed.subscriber_count, 2_380_000);
    assert_eq!(parsed.view_count, 248_910_234);
    assert_eq!(parsed.video_count, 6_120);
    assert!(!parsed.hidden_subscriber_count);

    // Hidden subscriber count defaults to 0 instead of failing.
    let hidden = r#"{
        "items": [{
            "snippet": { "title": "Private Subs" },
            "statistics": { "hiddenSubscriberCount": true, "viewCount": "500", "videoCount": "3" }
        }]
    }"#;
    let parsed_hidden = parse_youtube_channels_response(hidden).expect("hidden subs fixture");
    assert!(parsed_hidden.hidden_subscriber_count);
    assert_eq!(parsed_hidden.subscriber_count, 0);
    assert_eq!(parsed_hidden.view_count, 500);
    assert_eq!(parsed_hidden.video_count, 3);

    // Empty items array returns NotFound.
    assert_eq!(
        parse_youtube_channels_response(r#"{"items":[]}"#),
        Err(SocialError::NotFound)
    );
    // Malformed JSON returns InvalidResponse.
    assert_eq!(
        parse_youtube_channels_response("not json"),
        Err(SocialError::InvalidResponse)
    );
}

#[test]
fn http_status_classification_handles_401_403_404_429_and_retry_after_backoff() {
    assert_eq!(
        classify_social_http_response(401, "{}", None, parse_youtube_channels_response),
        Err(SocialError::Unauthorized)
    );
    assert_eq!(
        classify_social_http_response(403, "{}", None, parse_youtube_channels_response),
        Err(SocialError::Unauthorized)
    );
    assert_eq!(
        classify_social_http_response(404, "{}", None, parse_youtube_channels_response),
        Err(SocialError::NotFound)
    );
    assert_eq!(
        classify_social_http_response(429, "{}", Some(180), parse_youtube_channels_response),
        Err(SocialError::RateLimited {
            retry_after_secs: Some(180)
        })
    );
    assert_eq!(
        classify_social_http_response(503, "", None, parse_youtube_channels_response),
        Err(SocialError::Network)
    );

    assert_eq!(
        social_retry_delay(SocialError::RateLimited {
            retry_after_secs: Some(180)
        }),
        Duration::from_mins(3)
    );
    assert_eq!(
        social_retry_delay(SocialError::RateLimited {
            retry_after_secs: Some(5)
        }),
        Duration::from_secs(SOCIAL_RATE_LIMIT_MIN_SECS)
    );
    assert_eq!(
        social_retry_delay(SocialError::RateLimited {
            retry_after_secs: Some(99_999)
        }),
        Duration::from_secs(SOCIAL_RATE_LIMIT_MAX_SECS)
    );
    assert_eq!(
        social_retry_delay(SocialError::RateLimited {
            retry_after_secs: None
        }),
        Duration::from_secs(SOCIAL_RATE_LIMIT_DEFAULT_SECS)
    );
    assert_eq!(
        social_retry_delay(SocialError::Unauthorized),
        Duration::from_secs(SOCIAL_AUTH_ERROR_RETRY_SECS)
    );
    assert_eq!(
        social_retry_delay(SocialError::Network),
        Duration::from_secs(SOCIAL_TRANSIENT_RETRY_SECS)
    );
}

#[test]
fn refresh_gate_enforces_ten_minute_poll_backoff_and_config_requirement() {
    let mut slot = SocialWidgetSnapshot::<YouTubeStats>::default();
    let t0 = Instant::now();

    // Unconfigured: never schedules a fetch.
    assert!(prepare_refresh(&mut slot, "", true, false, t0).is_none());
    assert_eq!(slot.error, Some(SocialError::NotConfigured));
    assert!(prepare_refresh(&mut slot, "@demo", false, false, t0).is_none());
    assert_eq!(slot.error, Some(SocialError::NotConfigured));

    // Configured: first refresh runs and marks loading.
    let gen1 = prepare_refresh(&mut slot, "@demo", true, false, t0).expect("first fetch");
    assert!(slot.loading);
    assert!(prepare_refresh(&mut slot, "@demo", true, false, t0).is_none());

    // Apply success; next automatic fetch waits full 10 minutes.
    apply_refresh_result(
        &mut slot,
        gen1,
        Ok(YouTubeStats {
            title: "Demo".to_owned(),
            subscriber_count: 12_400,
            view_count: 500_000,
            video_count: 40,
            hidden_subscriber_count: false,
            ..YouTubeStats::default()
        }),
        t0,
    );
    assert!(!slot.loading);
    assert!(
        prepare_refresh(
            &mut slot,
            "@demo",
            true,
            false,
            t0 + Duration::from_secs(599)
        )
        .is_none()
    );
    let gen2 = prepare_refresh(&mut slot, "@demo", true, false, t0 + SOCIAL_POLL_INTERVAL)
        .expect("10-minute poll due");

    // 429 preserves last good data while setting Retry-After backoff.
    apply_refresh_result(
        &mut slot,
        gen2,
        Err(SocialError::RateLimited {
            retry_after_secs: Some(120),
        }),
        t0 + SOCIAL_POLL_INTERVAL,
    );
    assert!(slot.data.is_some());
    assert!(
        prepare_refresh(
            &mut slot,
            "@demo",
            true,
            false,
            t0 + SOCIAL_POLL_INTERVAL + Duration::from_secs(119)
        )
        .is_none()
    );
    // Manual force refresh respects active 429 Retry-After backoff, then succeeds once expired.
    assert!(
        prepare_refresh(
            &mut slot,
            "@demo",
            true,
            true,
            t0 + SOCIAL_POLL_INTERVAL + Duration::from_secs(10),
        )
        .is_none()
    );
    let gen3 = prepare_refresh(
        &mut slot,
        "@demo",
        true,
        true,
        t0 + SOCIAL_POLL_INTERVAL + Duration::from_secs(121),
    )
    .expect("forced refresh after backoff");

    // 401 clears stale data so invalid credentials surface cleanly.
    apply_refresh_result(
        &mut slot,
        gen3,
        Err(SocialError::Unauthorized),
        t0 + SOCIAL_POLL_INTERVAL + Duration::from_secs(125),
    );
    assert!(slot.data.is_none());
    assert_eq!(slot.error, Some(SocialError::Unauthorized));
}

#[test]
fn secret_keys_match_dpapi_contract() {
    assert_eq!(
        social_secret_key("social_youtube"),
        Some("social_youtube_api_key")
    );
    assert_eq!(
        social_secret_key("SocialYouTube"),
        Some("social_youtube_api_key")
    );
    assert_eq!(social_secret_key("unknown"), None);
}

#[test]
fn youtube_recent_uploads_and_comments_parse() {
    let playlist = r#"{"items":[{"contentDetails":{"videoId":"vid_A-1"}},{"contentDetails":{"videoId":"bad id"}},{"contentDetails":{"videoId":"vidB"}}]}"#;
    let ids = parse_youtube_playlist_video_ids(playlist);
    assert_eq!(ids, vec!["vid_A-1".to_owned(), "vidB".to_owned()]);

    // The API may answer in any order; the playlist order is kept.
    let videos = r#"{"items":[
        {"id":"vidB","snippet":{"title":"Second","publishedAt":"2026-12-01T10:00:00Z"},"statistics":{"viewCount":"50"}},
        {"id":"vid_A-1","snippet":{"title":" First ","publishedAt":"2026-12-07T18:30:00Z"},"statistics":{"viewCount":"1200","likeCount":"85","commentCount":"9"}}
    ]}"#;
    let parsed = parse_youtube_videos(videos, &ids);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].title, "First");
    assert_eq!(parsed[0].views, 1_200);
    assert_eq!(parsed[0].likes, Some(85));
    assert_eq!(parsed[0].comments, Some(9));
    assert!(parsed[0].published_unix.is_some());
    assert_eq!(parsed[1].likes, None);
    assert_eq!(parsed[1].comments, None);

    let comments = r#"{"items":[{"snippet":{"topLevelComment":{"id":"c1","snippet":{"videoId":"vid_A-1","authorDisplayName":"@viewer","textDisplay":"Great\nvideo  !","publishedAt":"2026-12-08T09:00:00Z","likeCount":3}}}}]}"#;
    let parsed = parse_youtube_comments(comments);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].author, "@viewer");
    assert_eq!(parsed[0].text, "Great video !");
    assert_eq!(parsed[0].likes, 3);
    assert_eq!(parsed[0].video_id, "vid_A-1");
}
