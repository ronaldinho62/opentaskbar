//! Unicode-aware text folding shared by pickers and catalogue lookups.
//!
//! Display strings are never rewritten: callers keep the original label and only
//! compare folded copies. Folding lowercases, unifies Turkish dotted/dotless `i`,
//! strips common combining marks, and removes diacritics from Latin/Greek letters
//! so `İzmir`, `izmir` and `IZMIR` all match while `İzmir` stays displayed.

/// Folds one string for case- and accent-insensitive matching.
pub fn fold_search_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        for lower in ch.to_lowercase() {
            if is_combining_mark(lower) {
                continue;
            }
            push_folded(&mut out, lower);
        }
    }
    out
}

fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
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
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ȁ' | 'ȃ' | 'ȧ' | 'ạ' | 'ả'
        | 'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' => {
            out.push('a');
        }
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => out.push('c'),
        'ď' => out.push('d'),
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ȅ' | 'ȇ' | 'ẹ' | 'ẻ' | 'ẽ' | 'ế'
        | 'ề' | 'ể' | 'ễ' | 'ệ' | 'ё' => out.push('e'),
        'ğ' | 'ĝ' | 'ġ' | 'ģ' => out.push('g'),
        'ĥ' => out.push('h'),
        'í' | 'ì' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ǐ' | 'ȉ' | 'ȋ' | 'ỉ' | 'ị' | 'ϊ' | 'ΐ' =>
        {
            out.push('i');
        }
        'ĵ' => out.push('j'),
        'ķ' => out.push('k'),
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' => out.push('l'),
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŉ' => out.push('n'),
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' | 'ŏ' | 'ő' | 'ǒ' | 'ȍ' | 'ȏ' | 'ơ' | 'ọ' | 'ỏ' | 'ố'
        | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ớ' | 'ờ' | 'ở' | 'ỡ' | 'ợ' => out.push('o'),
        'ŕ' | 'ŗ' | 'ř' => out.push('r'),
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => out.push('s'),
        'ţ' | 'ť' | 'ț' => out.push('t'),
        'ú' | 'ù' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ǔ' | 'ȕ' | 'ȗ' | 'ư' | 'ụ'
        | 'ủ' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' | 'ϋ' | 'ΰ' => out.push('u'),
        'ŵ' => out.push('w'),
        'ý' | 'ÿ' | 'ŷ' | 'ȳ' | 'ỳ' | 'ỵ' | 'ỷ' | 'ỹ' => out.push('y'),
        'ź' | 'ż' | 'ž' => out.push('z'),
        'ά' => out.push('α'),
        'έ' => out.push('ε'),
        'ή' => out.push('η'),
        'ί' => out.push('ι'),
        'ό' => out.push('ο'),
        'ύ' => out.push('υ'),
        'ώ' => out.push('ω'),
        _ => out.push(ch),
    }
}

#[cfg(test)]
#[path = "../tests/unit/text_tests.rs"]
mod tests;
