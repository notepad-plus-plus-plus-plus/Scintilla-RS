//! Regex search integration through the message surface: the engine's
//! `SCFIND_REGEXP` path is backed by the approved `fancy-regex`, so hosts
//! get backreferences and look-around on top of the classic capture-group
//! replacement flow. These tests pin the observable behaviour through
//! `SCI_SEARCHINTARGET`, `SCI_SEARCHNEXT` / `SCI_SEARCHPREV`,
//! `SCI_REPLACETARGETRE`, and `SCI_GETTAG`.

use notepadrust_edit::{Editor, MessageIO, find_option};

/// Sends a message with both buffers; returns the `sptr_t` result.
fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// Sends a message carrying text input (NUL-terminated where the message
/// expects a string).
fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// Sends a message with an output buffer; returns (result, bytes written).
fn send_query(
    editor: &mut Editor,
    msg: u32,
    wparam: usize,
    lparam: isize,
    out: &mut [u8],
) -> (isize, Vec<u8>) {
    let mut io = MessageIO::new(&[], out);
    let result = editor.dispatch(msg, wparam, lparam, &mut io);
    let n = result.max(0) as usize;
    (result, out[..n.min(out.len())].to_vec())
}

/// Sets a whole-document target, applies the search flags, and searches.
fn search_all(editor: &mut Editor, pattern: &[u8], flags: usize) -> isize {
    let len = send(editor, 2006, 0, 0); // SCI_GETLENGTH
    send(editor, 2190, 0, 0); // SetTargetStart 0
    send(editor, 2192, len as usize, 0); // SetTargetEnd = length
    send(editor, 2198, flags, 0); // SetSearchFlags
    send_text(editor, 2197, pattern.len(), 0, pattern) // SearchInTarget
}

#[test]
fn regex_backreference_finds_repeated_word() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one one two\0"); // SetText
    let found = search_all(&mut ed, b"(\\w+) \\1", find_option::REG_EXP as usize);
    assert_eq!(found, 0, "doubled word found at 0");
    // Target covers the whole match "one one".
    assert_eq!(send(&mut ed, 2191, 0, 0), 0); // GetTargetStart
    assert_eq!(send(&mut ed, 2193, 0, 0), 7); // GetTargetEnd
}

#[test]
fn regex_backreference_replace_uses_captures() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"ping ping\0");
    assert_eq!(
        search_all(&mut ed, b"(\\w+) \\1", find_option::REG_EXP as usize),
        0
    );
    // Replace the repeated pair with just the captured word.
    let replaced = send_text(&mut ed, 2195, usize::MAX, 0, b"\\1\0"); // ReplaceTargetRE
    assert_eq!(replaced, 4, "expanded replacement length");
    let mut out = [0u8; 16];
    let (_, bytes) = send_query(&mut ed, 2182, 16, 0, &mut out); // GetText
    assert_eq!(bytes, b"ping");
}

#[test]
fn regex_lookahead_matches_without_consuming() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"value: 42 value: 7\0");
    // Digits followed by whitespace, without consuming it.
    let found = search_all(&mut ed, b"[0-9]+(?= )", find_option::REG_EXP as usize);
    assert_eq!(found, 7, "42 found before its space");
    assert_eq!(
        send(&mut ed, 2193, 0, 0),
        9,
        "look-ahead kept the match to 42"
    );
}

#[test]
fn regex_search_next_and_prev_with_backref() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"ab ab cd cd\0");
    let flags = find_option::REG_EXP as usize;
    // Anchor at 0 (SearchAnchor pins the selection start).
    send(&mut ed, 2366, 0, 0); // SearchAnchor
    assert_eq!(
        send_text(&mut ed, 2367, flags, 0, b"(\\w+) \\1\0"),
        0,
        "first repeated pair at 0"
    );
    // Re-anchor at the caret (match end) and continue to the next pair.
    send(&mut ed, 2366, 0, 0);
    assert_eq!(
        send_text(&mut ed, 2367, flags, 0, b"(\\w+) \\1\0"),
        6,
        "second repeated pair at 6"
    );
    // Walk backwards from the document end.
    send(&mut ed, 2025, 11, 0); // GotoPos
    send(&mut ed, 2366, 0, 0); // SearchAnchor
    assert_eq!(
        send_text(&mut ed, 2368, flags, 0, b"(\\w+) \\1\0"),
        6,
        "SearchPrev finds the last pair"
    );
    send(&mut ed, 2366, 0, 0);
    assert_eq!(
        send_text(&mut ed, 2368, flags, 0, b"(\\w+) \\1\0"),
        0,
        "SearchPrev walks to the earlier pair"
    );
}

#[test]
fn regex_gettag_returns_groups() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"na na\0");
    assert_eq!(
        search_all(&mut ed, b"(na) (na)", find_option::REG_EXP as usize),
        0
    );
    let (n, bytes) = send_query(&mut ed, 2616, 1, 0, &mut [0u8; 8]); // GetTag 1
    assert_eq!(n, 2);
    assert_eq!(bytes, b"na");
}

#[test]
fn regex_unicode_case_insensitive_search() {
    let mut ed = Editor::new();
    // "café CAFÉ": é = C3 A9 at 3..5, É = C3 89 at 9..11, CAFÉ at 6..11.
    send_text(&mut ed, 2181, 0, 0, b"caf\xC3\xA9 CAF\xC3\x89\0");
    let found = search_all(&mut ed, b"caf\xC3\xA9", find_option::REG_EXP as usize);
    assert_eq!(found, 0, "case-insensitive regex matches the first café");
    // With MATCH_CASE the accented form is distinct from its uppercase.
    let found = search_all(
        &mut ed,
        b"caf\xC3\x89",
        (find_option::REG_EXP | find_option::MATCH_CASE) as usize,
    );
    assert_eq!(found, -1, "case-sensitive é does not match É");
    // Case-sensitive search for the uppercase form finds the second word.
    let found = search_all(
        &mut ed,
        b"CAF\xC3\x89",
        (find_option::REG_EXP | find_option::MATCH_CASE) as usize,
    );
    assert_eq!(found, 6, "exact case matches the second CAFÉ");
}

#[test]
fn regex_invalid_pattern_fails_cleanly() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"text\0");
    // Unbalanced group: the search reports failure, the document stands.
    let found = search_all(&mut ed, b"(", find_option::REG_EXP as usize);
    assert_eq!(found, -1, "unbalanced group reports not-found");
    // A pattern that is not valid UTF-8 is rejected the same way.
    let found = search_all(&mut ed, b"\xFF(", find_option::REG_EXP as usize);
    assert_eq!(found, -1, "non-UTF-8 pattern reports not-found");
    assert_eq!(send(&mut ed, 2006, 0, 0), 4, "document untouched");
}

#[test]
fn regex_catastrophic_pattern_is_bounded() {
    let mut ed = Editor::new();
    let mut long = String::with_capacity(48);
    for _ in 0..40 {
        long.push('a');
    }
    long.push_str("!\0");
    send_text(&mut ed, 2181, 0, 0, long.as_bytes());
    // (a+)+b against many a's is the classic backtracking blow-up; the
    // engine's backtrack limit turns it into a clean failure, not a hang.
    let found = search_all(&mut ed, b"(a+)+b", find_option::REG_EXP as usize);
    assert_eq!(found, -1, "bounded engine fails fast on pathological input");
}
