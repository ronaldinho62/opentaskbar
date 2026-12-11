use super::*;

#[test]
fn repository_references_accept_urls_and_short_forms() {
    let gta = parse_repo_ref("https://git.gtahub.st/github/sammwyy--xvalkyrie/releases").unwrap();
    assert_eq!(gta.host, "git.gtahub.st");
    assert_eq!(gta.owner, "github");
    assert_eq!(gta.name, "sammwyy--xvalkyrie");
    assert!(!gta.is_github());
    assert_eq!(
        gta.api_request(),
        (
            "git.gtahub.st".to_owned(),
            "/api/v1/repos/github/sammwyy--xvalkyrie/releases?limit=5&draft=false".to_owned()
        )
    );

    let short = parse_repo_ref(" obsproject/obs-studio ").unwrap();
    assert!(short.is_github());
    assert_eq!(short.setting_text(), "obsproject/obs-studio");

    let url = parse_repo_ref("https://www.GitHub.com/obsproject/obs-studio.git/").unwrap();
    assert_eq!(url.key(), short.key());
    assert_eq!(
        url.releases_url(),
        "https://github.com/obsproject/obs-studio/releases"
    );

    assert!(parse_repo_ref("just-a-word").is_none());
    assert!(parse_repo_ref("https://git.gtahub.st/owner").is_none());
    assert!(parse_repo_ref("owner/../etc").is_none());
    assert!(parse_repo_ref("evil host.com/a/b").is_none());
}

#[test]
fn repository_lists_split_dedupe_and_cap() {
    let value = serde_json::json!(
        "obsproject/obs-studio, https://github.com/obsproject/obs-studio\ngit.gtahub.st/a/b"
    );
    let repos = repo_refs_from_value(Some(&value));
    assert_eq!(repos.len(), 2);
    assert_eq!(repos[1].setting_text(), "git.gtahub.st/a/b");

    let many: Vec<String> = (0..40).map(|i| format!("o/r{i}")).collect();
    assert_eq!(normalize_repo_refs(&many).len(), RELEASES_MAX_REPOS);
}

#[test]
fn release_lists_skip_drafts_and_sort_newest_first() {
    let value = serde_json::json!([
        { "tag_name": "v1.0", "name": "One", "draft": false, "prerelease": false,
          "published_at": "2026-11-01T10:00:00Z", "html_url": "https://x/1" },
        { "tag_name": "v2.0-rc", "draft": true, "published_at": "2026-12-01T10:00:00Z" },
        { "tag_name": "v1.1", "name": "", "draft": false, "prerelease": true,
          "published_at": null, "created_at": "2026-11-20T10:00:00Z", "html_url": "https://x/2" },
        { "name": "no tag" }
    ]);
    let releases = parse_releases(&value);
    assert_eq!(releases.len(), 2);
    assert_eq!(releases[0].tag, "v1.1");
    assert!(releases[0].prerelease);
    assert_eq!(releases[1].tag, "v1.0");
    assert_eq!(
        parse_releases(&serde_json::json!({ "message": "Not Found" })),
        Vec::new()
    );
}

#[test]
fn only_releases_after_the_seen_one_count_as_new() {
    let repo = |name: &str, tag: Option<&str>| RepoReleases {
        repo: parse_repo_ref(&format!("o/{name}")).unwrap(),
        latest: tag.map(|t| ReleaseInfo {
            tag: t.to_owned(),
            name: String::new(),
            published: 0,
            url: String::new(),
            prerelease: false,
        }),
        recent: 1,
        no_releases: tag.is_none(),
        error: None,
        fetched: true,
        avatar: None,
    };
    let repos = vec![
        repo("a", Some("v2")),
        repo("b", Some("v1")),
        repo("c", Some("v1")),
        repo("d", None),
    ];
    let seen: HashMap<String, String> = [
        ("github.com/o/a".to_owned(), "v1".to_owned()),
        ("github.com/o/b".to_owned(), "v1".to_owned()),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        unseen_keys(&repos, &seen),
        vec!["github.com/o/a".to_owned()]
    );
}

#[test]
fn release_ages_pick_the_largest_whole_unit() {
    let now = 1_000_000_000;
    assert_eq!(release_age_parts(now - 5, now), ("ReleasesJustNow", 0));
    assert_eq!(release_age_parts(now - 125, now), ("ReleasesMinutesAgo", 2));
    assert_eq!(release_age_parts(now - 7_200, now), ("ReleasesHoursAgo", 2));
    assert_eq!(
        release_age_parts(now - 3 * 86_400, now),
        ("ReleasesDaysAgo", 3)
    );
    assert_eq!(
        release_age_parts(now - 65 * 86_400, now),
        ("ReleasesMonthsAgo", 2)
    );
    assert_eq!(
        release_age_parts(now - 800 * 86_400, now),
        ("ReleasesYearsAgo", 2)
    );
    assert_eq!(release_age_parts(now + 50, now), ("ReleasesJustNow", 0));
}
