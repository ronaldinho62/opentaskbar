use super::*;

fn test_jwt(payload: serde_json::Value) -> String {
    format!(
        "header.{}.signature",
        opentaskbar_platform::cursor_auth::base64url(payload.to_string().as_bytes())
    )
}

#[test]
fn masked_email_keeps_the_domain_and_hides_the_local_part() {
    assert_eq!(mask_email("alice@example.com"), "a***@example.com");
    assert_eq!(mask_email("  A@example.com  "), "A***@example.com");
    assert_eq!(mask_email("not-an-email"), "n***");
    assert_eq!(mask_email(""), "");
}

#[test]
fn codex_identity_reads_email_and_plan_from_a_local_id_token() {
    let id_token = test_jwt(serde_json::json!({
        "email": "alice@example.com",
        "https://api.openai.com/auth": { "chatgpt_plan_type": "plus" }
    }));
    let value = serde_json::json!({
        "tokens": {
            "id_token": id_token,
            "access_token": "secret-access-token",
            "account_id": "account-123"
        }
    });
    let identity = codex_identity_from_value(&value);
    assert_eq!(identity.email.as_deref(), Some("alice@example.com"));
    assert_eq!(identity.plan.as_deref(), Some("Plus"));
    assert_eq!(identity.account, None);
}

#[test]
fn codex_identity_ignores_opaque_tokens_and_empty_files() {
    let value = serde_json::json!({
        "tokens": { "id_token": "opaque-token", "access_token": "secret" }
    });
    assert!(codex_identity_from_value(&value).is_empty());
    assert!(codex_identity_from_value(&serde_json::json!({})).is_empty());
}

#[test]
fn copilot_identity_reads_the_login_but_never_the_oauth_token() {
    let value = serde_json::json!({
        "github.com": {
            "user": "octocat",
            "oauth_token": "ghu_secret"
        }
    });
    let identity = copilot_identity_from_value(&value);
    assert_eq!(identity.account.as_deref(), Some("@octocat"));
    assert_eq!(identity.email, None);
    assert!(copilot_identity_from_value(&serde_json::json!({})).is_empty());
}

#[test]
fn claude_identity_reads_only_the_local_plan_and_optional_email() {
    let home = std::env::temp_dir().join(format!(
        "opentaskbar-ai-identity-test-{}",
        std::process::id()
    ));
    let claude_dir = home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    let credentials = claude_dir.join(".credentials.json");
    std::fs::write(
        &credentials,
        r#"{"claudeAiOauth":{"accessToken":"secret","subscriptionType":"max","email":"alice@example.com"}}"#,
    )
    .unwrap();
    let identity = claude_identity(Some(&home));
    assert_eq!(identity.email.as_deref(), Some("alice@example.com"));
    assert_eq!(identity.plan.as_deref(), Some("Max"));
    assert_eq!(identity.account, None);
    std::fs::remove_file(credentials).unwrap();
    std::fs::remove_dir(claude_dir).unwrap();
    std::fs::remove_dir(home).unwrap();
}

#[test]
fn api_key_providers_have_no_local_identity() {
    assert!(ai_account_identity("aiusage_deepseek").is_empty());
    assert!(ai_account_identity("aiusage_openrouter").is_empty());
    assert!(ai_account_identity("unknown-provider").is_empty());
}

#[test]
fn local_consent_starts_unrecorded_and_is_recorded_per_provider() {
    let mut settings = DockSettings::default();
    for provider in AI_LOCAL_CREDENTIAL_PROVIDERS {
        assert!(ai_requires_local_consent(provider), "{provider}");
        assert!(!ai_local_consent_granted(&settings, provider), "{provider}");
    }
    assert!(record_ai_local_consent(&mut settings, "claude"));
    assert!(ai_local_consent_granted(&settings, "aiusage_claude"));
    assert!(ai_local_consent_granted(&settings, "Claude"));
    assert!(!ai_local_consent_granted(&settings, "aiusage_codex"));

    // API-key-only providers never need local consent.
    for provider in [
        "aiusage_deepseek",
        "aiusage_ollama",
        "aiusage_kimi",
        "aiusage_openrouter",
    ] {
        assert!(!ai_requires_local_consent(provider), "{provider}");
        assert!(ai_local_consent_granted(&settings, provider), "{provider}");
    }
    assert!(!ai_requires_local_consent("unknown-provider"));
    assert!(!ai_local_consent_granted(&settings, "unknown-provider"));
    assert!(!record_ai_local_consent(&mut settings, "unknown-provider"));
}

fn temp_home_with(tag: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!(
        "opentaskbar-ai-consent-test-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&home);
    home
}

#[test]
fn codex_file_token_is_read_only_with_consent() {
    let home = temp_home_with("codex");
    let codex_dir = home.join(".codex");
    std::fs::create_dir_all(&codex_dir).unwrap();
    std::fs::write(
        codex_dir.join("auth.json"),
        r#"{"tokens":{"access_token":"file-token","account_id":"acct-1"}}"#,
    )
    .unwrap();

    // Without consent the local file source must not be read at all; only a
    // DPAPI key saved in OpenTaskbar itself could be returned instead.
    let denied = read_provider_token_inner("aiusage_codex", Some(&home), None, false);
    assert_ne!(
        denied.as_ref().map(|(token, _)| token.as_str()),
        Some("file-token")
    );

    let allowed = read_provider_token_inner("aiusage_codex", Some(&home), None, true);
    assert_eq!(
        allowed,
        Some(("file-token".to_owned(), Some("acct-1".to_owned())))
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn claude_file_token_is_read_only_with_consent() {
    let home = temp_home_with("claude");
    let claude_dir = home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(
        claude_dir.join(".credentials.json"),
        r#"{"claudeAiOauth":{"accessToken":"claude-file-token","subscriptionType":"max"}}"#,
    )
    .unwrap();

    let denied = read_provider_token_inner("aiusage_claude", Some(&home), None, false);
    assert_ne!(
        denied.as_ref().map(|(token, _)| token.as_str()),
        Some("claude-file-token")
    );

    let allowed = read_provider_token_inner("aiusage_claude", Some(&home), None, true);
    assert_eq!(
        allowed.map(|(token, _)| token),
        Some("claude-file-token".to_owned())
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn account_identity_is_hidden_without_consent() {
    let home = temp_home_with("identity");
    let claude_dir = home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(
        claude_dir.join(".credentials.json"),
        r#"{"claudeAiOauth":{"accessToken":"secret","email":"alice@example.com"}}"#,
    )
    .unwrap();

    assert!(ai_account_identity_inner("aiusage_claude", Some(&home), None, false).is_empty());
    let allowed = ai_account_identity_inner("aiusage_claude", Some(&home), None, true);
    assert_eq!(allowed.email.as_deref(), Some("alice@example.com"));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn auth_probe_without_consent_never_reports_local_sources() {
    // Deterministic on any machine: without consent the probe must not
    // consult env vars or CLI files, so it can never report them.
    for provider in AI_LOCAL_CREDENTIAL_PROVIDERS {
        let probe = ai_auth_probe_inner(provider, false);
        assert!(!probe.env_override, "{provider}");
        assert_ne!(probe.source, AiAuthSource::CliFile, "{provider}");
        assert_ne!(probe.source, AiAuthSource::Env, "{provider}");
        assert_ne!(probe.source, AiAuthSource::GhKeyring, "{provider}");
        assert_ne!(probe.source, AiAuthSource::CursorPkce, "{provider}");
    }
}

#[test]
fn ollama_usage_preserves_daily_totals_and_balance() {
    let mut detail = AiFullDetail {
        credits: Some(50.0),
        ..Default::default()
    };
    append_ollama_usage(
        &mut detail,
        r#"{"totals":{"request_count":15,"input_tokens":106000,"cached_input_tokens":46000,"output_tokens":13600,"usage_usd":0.01718}}"#,
    );
    let values: Vec<_> = detail
        .balance_rows
        .iter()
        .map(|row| row.1.as_str())
        .collect();
    assert_eq!(values, ["15", "106000", "46000", "13600", "$0.01718"]);
    append_ollama_usage(&mut detail, "invalid");
    assert_eq!(detail.credits, Some(50.0));
}

#[test]
fn balance_requests_share_retry_after_and_allow_authentication_retries() {
    let cooldown = Mutex::new(None);
    assert_eq!(
        balance_request(&cooldown, || Some((401, String::new(), None)))
            .unwrap()
            .0,
        401
    );
    assert_eq!(
        balance_request(&cooldown, || Some((429, String::new(), Some(120))))
            .unwrap()
            .2,
        Some(120)
    );
    let blocked = balance_request(&cooldown, || panic!("request during backoff")).unwrap();
    assert_eq!(blocked.0, 429);
    assert!(blocked.2.unwrap() >= 119);
}

#[test]
fn merge_ai_snapshot_never_carries_readings_across_credentials() {
    let previous = AiUsageSnapshot {
        credential_id: "fnv1a:aaaaaaaaaaaaaaa1".to_owned(),
        has_cred: true,
        data_at: Some(std::time::Instant::now()),
        windows: vec![AiWindowData {
            label: "5h".to_owned(),
            used: 0.4,
            reset_text: String::new(),
            reset_unix_ms: Some(i64::MAX),
        }],
        ..Default::default()
    };
    // Same credential: stale readings survive a failed fetch.
    let same = AiUsageSnapshot {
        credential_id: previous.credential_id.clone(),
        has_cred: true,
        ..Default::default()
    };
    let merged = merge_ai_snapshot(Some(&previous), same, 0);
    assert_eq!(merged.windows.len(), 1);
    // Rotated credential: the previous account's readings must not leak over.
    let rotated = AiUsageSnapshot {
        credential_id: "fnv1a:bbbbbbbbbbbbbbb2".to_owned(),
        has_cred: true,
        ..Default::default()
    };
    let merged = merge_ai_snapshot(Some(&previous), rotated, 0);
    assert!(merged.windows.is_empty());
    assert!(merged.data_at.is_none());
}
