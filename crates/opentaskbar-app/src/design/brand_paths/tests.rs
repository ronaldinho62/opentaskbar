use super::{brand_path_data, parse_stream_geometry};

#[test]
fn all_reference_brand_logos_parse_cleanly() {
    let ids = [
        "aiusage_claude",
        "aiusage_codex",
        "aiusage_opencode",
        "aiusage_copilot",
        "aiusage_deepseek",
        "aiusage_ollama",
        "aiusage_kimi",
        "aiusage_openrouter",
        "aiusage_cursor",
    ];
    for id in ids {
        let raw = brand_path_data(id).expect("missing brand path");
        let (_, ops, consumed) = parse_stream_geometry(raw);
        assert_eq!(
            consumed,
            raw.len(),
            "parser stopped early for {id} at {consumed}/{}",
            raw.len()
        );
        assert!(
            ops.len() >= 5,
            "expected non-trivial path ops for {id}, got {}",
            ops.len()
        );
    }
}

#[test]
fn malformed_path_data_is_rejected_instead_of_drawn_partially() {
    // `build_path_geometry` now refuses input the parser could not fully
    // consume. These all stop early with a partially built op list.
    for bad in ["M0 0 X10 10", "M0 0 L10 10 Z Q ? 1"] {
        let (_, _, consumed) = parse_stream_geometry(bad);
        assert!(
            consumed != bad.len(),
            "{bad:?} was fully consumed; expected malformed input"
        );
    }
    // Valid input is still fully consumed.
    let (_, _, consumed) = parse_stream_geometry("M0 0 L10 10 Z");
    assert_eq!(consumed, "M0 0 L10 10 Z".len());
}
