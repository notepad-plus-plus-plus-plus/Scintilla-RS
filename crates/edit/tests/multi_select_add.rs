//! `SCI_MULTIPLESELECTADDNEXT` / `SCI_MULTIPLESELECTADDEACH`: Ctrl+D-style
//! selection growth, and `SCI_COUNTCHARACTERS`.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn add_next_selects_word_at_caret_when_empty() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta\0");
    send(&mut ed, 2160, 2, 2); // caret inside "alpha"
    send(&mut ed, 2688, 0, 0); // MultipleSelectAddNext
    assert_eq!(send(&mut ed, 2585, 0, 0), 0, "word start");
    assert_eq!(send(&mut ed, 2587, 0, 0), 5, "word end");
    assert_eq!(send(&mut ed, 2570, 0, 0), 1, "one selection");
}

#[test]
fn add_next_finds_the_next_occurrence() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a b a c a\0");
    // Select the first "a", enable multiple selection, search the document.
    send(&mut ed, 2160, 0, 1);
    send(&mut ed, 2563, 1, 0); // SetMultipleSelection
    send(&mut ed, 2690, 0, 0); // SetTargetWholeDocument
    send(&mut ed, 2688, 0, 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 2, "two selections");
    assert_eq!(send(&mut ed, 2585, 1, 0), 4, "second a start");
    assert_eq!(send(&mut ed, 2587, 1, 0), 5, "second a end");
    assert_eq!(send(&mut ed, 2575, 0, 0), 1, "the new range is main");
    // The next match is found after the main selection (the last "a").
    send(&mut ed, 2688, 0, 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 3);
    assert_eq!(send(&mut ed, 2585, 2, 0), 8);
    // The target range bounds the search: restricting the target to the
    // front half finds only the first "a", added again as main.
    send(&mut ed, 2190, 0, 0); // SetTargetStart 0
    send(&mut ed, 2192, 5, 0); // SetTargetEnd 5
    send(&mut ed, 2688, 0, 0);
    // The addition overlaps the first selection, so it trims to an empty
    // caret at its end (upstream TrimSelection).
    assert_eq!(send(&mut ed, 2570, 0, 0), 4, "four selections");
    assert_eq!(send(&mut ed, 2585, 3, 0), 1, "trimmed to an empty caret");
}

#[test]
fn add_each_selects_all_occurrences() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"ab cd ab cd ab\0");
    send(&mut ed, 2160, 0, 2); // select the first "ab"
    send(&mut ed, 2563, 1, 0);
    send(&mut ed, 2690, 0, 0); // SetTargetWholeDocument
    send(&mut ed, 2689, 0, 0); // MultipleSelectAddEach
    assert_eq!(send(&mut ed, 2570, 0, 0), 3, "three selections");
    assert_eq!(send(&mut ed, 2585, 1, 0), 6, "second ab");
    assert_eq!(send(&mut ed, 2585, 2, 0), 12, "third ab");
}

#[test]
fn add_next_without_multiple_selection_selects_word() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a b a\0");
    // Non-empty selection but multiple selection off: falls back to the
    // word at the caret (the caret sits at the selection's caret end).
    send(&mut ed, 2160, 0, 1); // select "a"
    send(&mut ed, 2688, 0, 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 1);
    assert_eq!(send(&mut ed, 2587, 0, 0), 1, "word at caret");
}

#[test]
fn count_characters_counts_decoded_characters() {
    let mut ed = Editor::new();
    // "a" + é (2 bytes) + emoji (4 bytes) + "b"
    send_text(&mut ed, 2181, 0, 0, b"a\xC3\xA9\xF0\x9F\x98\x80b\0");
    assert_eq!(send(&mut ed, 2633, 0, 8), 4, "four characters");
    assert_eq!(send(&mut ed, 2633, 0, 1), 1);
    assert_eq!(send(&mut ed, 2633, 1, 3), 1, "the two-byte é");
    assert_eq!(send(&mut ed, 2633, 3, 7), 1, "the four-byte emoji");
    // Boundary snapping matches upstream: an end inside a character snaps
    // up, so [2, 3) covers the whole é and [2, 4) covers é plus the emoji.
    assert_eq!(send(&mut ed, 2633, 2, 3), 1, "snapped to the whole é");
    assert_eq!(send(&mut ed, 2633, 2, 4), 2, "é plus the emoji");
}

#[test]
fn add_next_selects_cjk_words_and_stops_at_nbsp() {
    let mut ed = Editor::new();
    // The word at the caret classifies per character: the ideographs are
    // one word, and an NBSP ends it (the byte-level walk merged them).
    send_text(&mut ed, 2181, 0, 0, "日本語\u{a0}cd\0".as_bytes());
    send(&mut ed, 2160, 3, 3); // caret inside the CJK word
    send(&mut ed, 2688, 0, 0); // MultipleSelectAddNext
    assert_eq!(send(&mut ed, 2585, 0, 0), 0, "word start");
    assert_eq!(send(&mut ed, 2587, 0, 0), 9, "word ends at the NBSP");
    // A caret on the NBSP after the word: ExtendWordSelect(-1, true)
    // walks back through the word characters before it, so the CJK word
    // is selected again (a caret after a word selects that word).
    send(&mut ed, 2160, 9, 9);
    send(&mut ed, 2688, 0, 0);
    assert_eq!(send(&mut ed, 2585, 0, 0), 0, "walks back into the CJK word");
    assert_eq!(send(&mut ed, 2587, 0, 0), 9);
    // A caret between the NBSP and "cd" selects the "cd" word forward.
    send(&mut ed, 2160, 11, 11);
    send(&mut ed, 2688, 0, 0);
    assert_eq!(send(&mut ed, 2585, 0, 0), 11);
    assert_eq!(send(&mut ed, 2587, 0, 0), 13);
}

#[test]
fn add_next_at_word_edge_selects_the_word_before() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta\0");
    // A caret right after "alpha" (at the space): ExtendWordSelect(-1)
    // walks back into the word, so the word is selected.
    send(&mut ed, 2160, 5, 5);
    send(&mut ed, 2688, 0, 0);
    assert_eq!(send(&mut ed, 2585, 0, 0), 0, "word start");
    assert_eq!(send(&mut ed, 2587, 0, 0), 5, "word end");
    // On the punctuation run ("a -- b"): upstream selects word
    // characters only, so the caret collapses instead of grabbing "--".
    send_text(&mut ed, 2181, 0, 0, b"a -- b\0");
    send(&mut ed, 2160, 3, 3); // on the dash run
    send(&mut ed, 2688, 0, 0);
    assert_eq!(send(&mut ed, 2650, 0, 0), 1, "dash is not a word");
    assert_eq!(send(&mut ed, 2008, 0, 0), 3, "the caret stays");
}
