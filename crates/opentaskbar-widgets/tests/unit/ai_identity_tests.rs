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
