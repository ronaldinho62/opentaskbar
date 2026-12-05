use super::*;

#[test]
fn relaxed_json_keeps_urls_and_strips_comments_and_trailing_commas() {
    let input = r#"{
            // line comment
            "url": "https://example.com/a//b", /* block */
            "name": "a,b",
        }"#;
    assert_eq!(
        relaxed_json(input),
        "{\n            \n            \"url\": \"https://example.com/a//b\", \n            \"name\": \"a,b\"\n        }"
    );
}

#[test]
fn case_insensitive_lookup_reads_trimmed_strings() {
    let value: Value = serde_json::from_str(r#"{"Name":"  Nord  ","n":7}"#).unwrap();
    assert_eq!(string_ci(&value, "NAME"), "Nord");
    assert_eq!(json_get_ci(&value, "n").and_then(Value::as_i64), Some(7));
    assert_eq!(string_ci(&value, "missing"), "");
}

#[test]
fn relaxed_json_parses_after_transformation() {
    let text = "{/*c*/\"Name\":\"x\",}";
    let value: Value = serde_json::from_str(&relaxed_json(text)).unwrap();
    assert_eq!(string_ci(&value, "name"), "x");
}
