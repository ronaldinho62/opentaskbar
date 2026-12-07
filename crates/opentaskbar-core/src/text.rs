//! Unicode-aware text folding shared by pickers and catalogue lookups.
//!
//! Display strings are never rewritten: callers keep the original label and only
//! compare folded copies. Search folding uses Unicode compatibility decomposition,
//! case normalization and mark removal so canonically equivalent text matches.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Folds one string for case- and accent-insensitive matching.
pub fn fold_search_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars().flat_map(char::to_lowercase).nfkd() {
        if !is_combining_mark(ch) {
            push_folded(&mut out, ch);
        }
    }
    out
}

fn push_folded(out: &mut String, ch: char) {
    match ch {
        'ı' | 'İ' => out.push('i'),
        'ß' => out.push_str("ss"),
        'æ' => out.push_str("ae"),
        'œ' => out.push_str("oe"),
        'ø' => out.push('o'),
        'đ' | 'ð' => out.push('d'),
        'ł' => out.push('l'),
        'þ' => out.push_str("th"),
        'ħ' => out.push('h'),
        'ŋ' => out.push('n'),
        'ŧ' => out.push('t'),
        'ſ' => out.push('s'),
        'ĳ' => out.push_str("ij"),
        'ĸ' => out.push('k'),
        'ς' => out.push('σ'),
        _ => out.push(ch),
    }
}

#[cfg(test)]
#[path = "../tests/unit/text_tests.rs"]
mod tests;
