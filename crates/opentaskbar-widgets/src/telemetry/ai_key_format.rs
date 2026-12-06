//! Advisory API-key shape checks for AI providers.
//!
//! These checks are deliberately local and non-authoritative: they inspect only a
//! provider's documented prefix (and, where the provider guarantees it, length and
//! character class). They never contact a provider, never retain the entered key and
//! are separate from [`test_ai_connection`](crate::telemetry::test_ai_connection),
//! which performs the real authentication request.
//!
//! Provider sources:
//! - Anthropic: keys start with `sk-ant-` (`platform.claude.com/docs/en/get-api-key`).
//! - OpenAI/Codex: keys use the `sk-` prefix.
//! - OpenRouter: `sk-or-v1-` + 64 lowercase hex characters
//!   (`openrouter.ai/docs/api-reference/authentication`).
//! - GitHub: token prefixes `ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`.
//! - Cursor: `crsr_` (`cursor.com/docs/security/api-keys`); the SDK also documents
//!   `cursor_`, so both spellings are accepted.
//! - DeepSeek: documented examples start with `sk-`; only the prefix is checked.
//! - OpenCode Go: no published checkable format is available, so keys are reported as
//!   `Unverified` after basic character checks instead of being guessed at.

/// Result of an advisory API-key shape check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiApiKeyShape {
    /// The input is empty after trimming.
    #[default]
    Empty,
    /// The key matches every documented constraint that can be checked locally.
    Recognized,
    /// The provider documents a prefix and the key does not start with it.
    UnexpectedPrefix,
    /// The documented prefix is present but the documented length/charset is not.
    UnexpectedFormat,
    /// The key contains whitespace or control characters.
    InvalidCharacters,
    /// The provider does not publish a checkable key format.
    Unverified,
}

/// Advisory result plus the documented prefix, when one exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiApiKeyCheck {
    pub shape: AiApiKeyShape,
    /// Human-readable documented prefix(es), never the entered key.
    pub expected_prefix: Option<&'static str>,
}

#[derive(Clone, Copy)]
enum LengthRule {
    Any,
    OpenRouter,
}

#[derive(Clone, Copy)]
struct FormatRule {
    /// Documented prefixes. Empty means the provider publishes no checkable format.
    prefixes: &'static [&'static str],
    /// Prefix text shown to the user when the prefix does not match.
    expected: Option<&'static str>,
    length: LengthRule,
}

fn format_rule(provider_id: &str) -> Option<FormatRule> {
    let rule = match provider_id {
        "aiusage_claude" => FormatRule {
            prefixes: &["sk-ant-"],
            expected: Some("sk-ant-"),
            length: LengthRule::Any,
        },
        "aiusage_codex" => FormatRule {
            prefixes: &["sk-"],
            expected: Some("sk-"),
            length: LengthRule::Any,
        },
        "aiusage_opencode" | "aiusage_ollama" => FormatRule {
            prefixes: &[],
            expected: None,
            length: LengthRule::Any,
        },
        "aiusage_copilot" => FormatRule {
            prefixes: &["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"],
            expected: Some("ghp_ / github_pat_"),
            length: LengthRule::Any,
        },
        "aiusage_deepseek" | "aiusage_kimi" => FormatRule {
            prefixes: &["sk-"],
            expected: Some("sk-"),
            length: LengthRule::Any,
        },
        "aiusage_openrouter" => FormatRule {
            prefixes: &["sk-or-v1-"],
            expected: Some("sk-or-v1-"),
            length: LengthRule::OpenRouter,
        },
        "aiusage_cursor" => FormatRule {
            prefixes: &["crsr_", "cursor_"],
            expected: Some("crsr_"),
            length: LengthRule::Any,
        },
        _ => return None,
    };
    Some(rule)
}

fn has_invalid_characters(key: &str) -> bool {
    key.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn openrouter_body_is_valid(key: &str) -> bool {
    let Some(body) = key.strip_prefix("sk-or-v1-") else {
        return false;
    };
    body.len() == 64 && body.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Checks a key shape for `provider_id` without authenticating it or retaining the key.
pub fn ai_api_key_check(provider_id: &str, key: &str) -> AiApiKeyCheck {
    let Some(rule) = format_rule(provider_id) else {
        return AiApiKeyCheck {
            shape: AiApiKeyShape::Unverified,
            expected_prefix: None,
        };
    };
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return AiApiKeyCheck {
            shape: AiApiKeyShape::Empty,
            expected_prefix: rule.expected,
        };
    }
    if has_invalid_characters(trimmed) {
        return AiApiKeyCheck {
            shape: AiApiKeyShape::InvalidCharacters,
            expected_prefix: rule.expected,
        };
    }
    if rule.prefixes.is_empty() {
        return AiApiKeyCheck {
            shape: AiApiKeyShape::Unverified,
            expected_prefix: None,
        };
    }
    if !rule
        .prefixes
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
    {
        return AiApiKeyCheck {
            shape: AiApiKeyShape::UnexpectedPrefix,
            expected_prefix: rule.expected,
        };
    }
    if matches!(rule.length, LengthRule::OpenRouter) && !openrouter_body_is_valid(trimmed) {
        return AiApiKeyCheck {
            shape: AiApiKeyShape::UnexpectedFormat,
            expected_prefix: rule.expected,
        };
    }
    AiApiKeyCheck {
        shape: AiApiKeyShape::Recognized,
        expected_prefix: rule.expected,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ai_key_format_tests.rs"]
mod tests;
