//! Plain-text search and replace on character indices (not bytes).

fn chars_equal(a: char, b: char, match_case: bool) -> bool {
    if a == b {
        return true;
    }
    if match_case {
        return false;
    }
    a.to_lowercase().eq(b.to_lowercase())
}

/// True when `needle` matches the text starting at byte offset `byte_start`.
fn matches_at(text: &str, byte_start: usize, needle: &str, match_case: bool) -> bool {
    let mut hay = text[byte_start..].chars();
    for wanted in needle.chars() {
        match hay.next() {
            Some(found) if chars_equal(found, wanted, match_case) => {}
            _ => return false,
        }
    }
    true
}

/// Byte offset just past `count` characters starting at `byte_start`.
fn advance_bytes(text: &str, byte_start: usize, count: usize) -> usize {
    text[byte_start..]
        .char_indices()
        .nth(count)
        .map(|(offset, _)| byte_start + offset)
        .unwrap_or(text.len())
}

/// Character index of the first match at or after `from_char`.
fn find_forward(
    text: &str,
    needle: &str,
    from_char: usize,
    text_chars: usize,
    needle_chars: usize,
    match_case: bool,
) -> Option<usize> {
    if needle_chars == 0 || needle_chars > text_chars || from_char > text_chars - needle_chars {
        return None;
    }
    text.char_indices()
        .enumerate()
        .skip(from_char)
        .take(text_chars - needle_chars - from_char + 1)
        .find(|&(_, (byte, _))| matches_at(text, byte, needle, match_case))
        .map(|(char_index, _)| char_index)
}

/// Character index of the last match that starts before `before_char`.
fn find_backward(
    text: &str,
    needle: &str,
    before_char: usize,
    text_chars: usize,
    needle_chars: usize,
    match_case: bool,
) -> Option<usize> {
    if needle_chars == 0 || needle_chars > text_chars || before_char == 0 {
        return None;
    }
    let last_start = (text_chars - needle_chars).min(before_char - 1);
    let mut found = None;
    for (char_index, (byte, _)) in text.char_indices().enumerate() {
        if char_index > last_start {
            break;
        }
        if matches_at(text, byte, needle, match_case) {
            found = Some(char_index);
        }
    }
    found
}

/// Find the next match from a selection or cursor, wrapping at the ends.
/// Returns a character-index range. `anchor_start..anchor_end` is the current selection.
pub fn find(
    text: &str,
    needle: &str,
    anchor_start: usize,
    anchor_end: usize,
    forward: bool,
    match_case: bool,
) -> Option<(usize, usize)> {
    let text_chars = text.chars().count();
    let needle_chars = needle.chars().count();
    if needle_chars == 0 || needle_chars > text_chars {
        return None;
    }
    let start = anchor_start.min(text_chars);
    let end = anchor_end.min(text_chars).max(start);

    let found = if forward {
        find_forward(text, needle, end, text_chars, needle_chars, match_case)
            .or_else(|| find_forward(text, needle, 0, text_chars, needle_chars, match_case))
    } else {
        find_backward(text, needle, start, text_chars, needle_chars, match_case)
            .or_else(|| find_backward(text, needle, text_chars, text_chars, needle_chars, match_case))
    };

    found.map(|at| (at, at + needle_chars))
}

/// Replace every non-overlapping match. Returns the new text and match count.
pub fn replace_all(text: &str, needle: &str, replacement: &str, match_case: bool) -> (String, usize) {
    let needle_chars = needle.chars().count();
    if needle_chars == 0 {
        return (text.to_owned(), 0);
    }

    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0usize;
    let mut next_allowed = 0usize;
    let mut count = 0usize;
    for (char_index, (byte, _)) in text.char_indices().enumerate() {
        if char_index < next_allowed {
            continue;
        }
        if matches_at(text, byte, needle, match_case) {
            out.push_str(&text[copied_to..byte]);
            out.push_str(replacement);
            copied_to = advance_bytes(text, byte, needle_chars);
            next_allowed = char_index + needle_chars;
            count += 1;
        }
    }
    out.push_str(&text[copied_to..]);
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_forward_backward_and_wraps() {
        let text = "one two one two";
        assert_eq!(find(text, "two", 0, 0, true, true), Some((4, 7)));
        assert_eq!(find(text, "two", 7, 7, true, true), Some((12, 15)));
        assert_eq!(find(text, "two", 15, 15, true, true), Some((4, 7)));
        assert_eq!(find(text, "two", 15, 15, false, true), Some((12, 15)));
        assert_eq!(find(text, "two", 12, 12, false, true), Some((4, 7)));
        assert_eq!(find(text, "two", 4, 4, false, true), Some((12, 15)));
        assert_eq!(find(text, "missing", 0, 0, true, true), None);
    }

    #[test]
    fn case_insensitive_search_and_unicode_indices() {
        let text = "Café CAFÉ café";
        let first = find(text, "café", 0, 0, true, false).unwrap();
        assert_eq!(first, (0, 4));
        let second = find(text, "café", 4, 4, true, false).unwrap();
        assert_eq!(second, (5, 9));
        assert_eq!(find(text, "café", 0, 0, true, true), Some((10, 14)));
    }

    #[test]
    fn replace_all_is_non_overlapping_and_case_aware() {
        let (text, count) = replace_all("aAaA", "aa", "X", false);
        assert_eq!((text.as_str(), count), ("XX", 2));
        let (text, count) = replace_all("aAaA", "aa", "X", true);
        assert_eq!((text.as_str(), count), ("aAaA", 0));
        let (text, count) = replace_all("x x x", "x", "yy", true);
        assert_eq!((text.as_str(), count), ("yy yy yy", 3));
        assert_eq!(replace_all("abc", "", "x", true), ("abc".to_owned(), 0));
    }
}
