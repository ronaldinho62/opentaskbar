//! Lenient JSON helpers shared by icon-pack and theme-pack manifests.
//!
//! The reference serializers accepted comments and trailing commas, and matched
//! manifest keys case-insensitively. Keeping the parsing in one place ensures
//! both manifest readers apply exactly the same relaxations.

use serde_json::{Map, Value};

/// Finds a key in a JSON object, ignoring ASCII case.
pub fn object_get_ci<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value)
}

/// Looks up a case-insensitive key in a JSON object value.
pub fn json_get_ci<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value
        .as_object()
        .and_then(|object| object_get_ci(object, key))
}

/// Reads a trimmed string field, or an empty string when missing/not a string.
pub fn string_ci(value: &Value, key: &str) -> String {
    json_get_ci(value, key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Strips `//` and `/* */` comments and trailing commas, leaving string
/// contents (including URLs such as `https://`) untouched.
pub fn relaxed_json(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            i += 2;
            while i < chars.len() && chars[i] != '\n' && chars[i] != '\r' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        if c == ','
            && let Some(next) = chars[i + 1..].iter().find(|next| !next.is_whitespace())
            && (*next == '}' || *next == ']')
        {
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Parses reference-style JSON: `//` and `/* … */` comments and trailing commas are allowed (matches
/// `JsonSerializerOptions { ReadCommentHandling.Skip, AllowTrailingCommas = true }`).
pub fn parse_json_lenient(text: &str) -> Result<Value, String> {
    // One string/comment scanner; the second pass only handles trailing commas.
    fn strip_comments(text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut cleaned = String::with_capacity(text.len());
        let (mut i, mut in_string, mut escaped) = (0usize, false, false);
        while i < chars.len() {
            let c = chars[i];
            if in_string {
                cleaned.push(c);
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_string = false;
                }
                i += 1;
                continue;
            }
            if c == '"' {
                in_string = true;
                cleaned.push(c);
                i += 1;
                continue;
            }
            if c == '/' && chars.get(i + 1) == Some(&'/') {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            if c == '/' && chars.get(i + 1) == Some(&'*') {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
                continue;
            }
            cleaned.push(c);
            i += 1;
        }
        cleaned
    }

    let cleaned = strip_comments(text);
    // Drop commas directly followed by a closing brace/bracket.
    let chars: Vec<char> = cleaned.chars().collect();
    let mut result = String::with_capacity(cleaned.len());
    let (mut i, mut in_string, mut escaped) = (0usize, false, false);
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            result.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            result.push(c);
            i += 1;
            continue;
        }
        if c == ',' {
            let mut look = i + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if matches!(chars.get(look), Some('}' | ']')) {
                i += 1;
                continue;
            }
        }
        result.push(c);
        i += 1;
    }
    serde_json::from_str(&result).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../tests/unit/json_tests.rs"]
mod tests;
