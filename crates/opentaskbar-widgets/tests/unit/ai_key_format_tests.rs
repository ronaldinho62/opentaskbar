use super::*;

#[test]
fn documented_prefixes_are_recognized_without_authenticating() {
    let cases = [
        ("aiusage_claude", "sk-ant-api03-example"),
        ("aiusage_codex", "sk-proj-example"),
        ("aiusage_deepseek", "sk-example"),
        ("aiusage_cursor", "crsr_example"),
        ("aiusage_cursor", "cursor_example"),
        ("aiusage_copilot", "ghp_example"),
        ("aiusage_copilot", "github_pat_example"),
    ];
    for (provider, key) in cases {
        let check = ai_api_key_check(provider, key);
        assert_eq!(
            check.shape,
            AiApiKeyShape::Recognized,
            "{provider} should recognize {key}"
        );
    }
}

#[test]
fn openrouter_checks_the_documented_length_and_hex_charset() {
    let valid = format!("sk-or-v1-{}", "a".repeat(64));
    assert_eq!(
        ai_api_key_check("aiusage_openrouter", &valid).shape,
        AiApiKeyShape::Recognized
    );
    for invalid in [
        format!("sk-or-v1-{}", "a".repeat(63)),
        format!("sk-or-v1-{}", "A".repeat(64)),
        format!("sk-or-v1-{}", "g".repeat(64)),
        "sk-or-v1-example".to_owned(),
    ] {
        let check = ai_api_key_check("aiusage_openrouter", &invalid);
        assert_eq!(
            check.shape,
            AiApiKeyShape::UnexpectedFormat,
            "must reject an undocumented OpenRouter key shape"
        );
        assert_eq!(check.expected_prefix, Some("sk-or-v1-"));
    }
}

#[test]
fn wrong_provider_prefix_is_advisory_only() {
    let claude_with_openai_key = ai_api_key_check("aiusage_claude", "sk-proj-example");
    assert_eq!(
        claude_with_openai_key.shape,
        AiApiKeyShape::UnexpectedPrefix
    );
    assert_eq!(claude_with_openai_key.expected_prefix, Some("sk-ant-"));
    let copilot_with_plain = ai_api_key_check("aiusage_copilot", "example-token");
    assert_eq!(copilot_with_plain.shape, AiApiKeyShape::UnexpectedPrefix);
}

#[test]
fn whitespace_and_control_characters_are_rejected() {
    for key in ["sk-ant-abc def", "sk-ant-abc\nnext"] {
        assert_eq!(
            ai_api_key_check("aiusage_claude", key).shape,
            AiApiKeyShape::InvalidCharacters
        );
    }
    assert_eq!(
        ai_api_key_check("aiusage_claude", "  sk-ant-abc\t").shape,
        AiApiKeyShape::Recognized,
        "outer whitespace is trimmed before saving"
    );
    assert_eq!(
        ai_api_key_check("aiusage_claude", "   ").shape,
        AiApiKeyShape::Empty
    );
}

#[test]
fn providers_without_a_published_format_are_not_guessed_at() {
    let check = ai_api_key_check("aiusage_opencode", "any-non-empty-token");
    assert_eq!(check.shape, AiApiKeyShape::Unverified);
    assert_eq!(check.expected_prefix, None);
    assert_eq!(
        ai_api_key_check("unknown-provider", "any-token").shape,
        AiApiKeyShape::Unverified
    );
}

#[test]
fn check_results_never_contain_the_entered_key() {
    let key = "sk-ant-very-secret-value";
    let check = ai_api_key_check("aiusage_claude", key);
    let rendered = format!("{check:?}");
    assert!(!rendered.contains(key));
    assert!(!rendered.contains("very-secret"));
}

#[test]
fn cloud_balance_key_shapes() {
    assert_eq!(
        ai_api_key_check("aiusage_kimi", " sk-example ").shape,
        AiApiKeyShape::Recognized
    );
    assert_eq!(
        ai_api_key_check("aiusage_ollama", " opaque.key ").shape,
        AiApiKeyShape::Unverified
    );
    assert_eq!(
        ai_api_key_check("aiusage_ollama", "opaque key").shape,
        AiApiKeyShape::InvalidCharacters
    );
    assert_eq!(
        ai_api_key_check("aiusage_ollama", "  ").shape,
        AiApiKeyShape::Empty
    );
}
