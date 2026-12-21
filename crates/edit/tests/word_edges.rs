//! `SCI_ISRANGEWORD` with the character-based upstream semantics
//! (`Document::IsWordAt`: word/punctuation edges at both ends) over
//! Unicode text.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(2181, 0, 0, &mut io);
}

/// IsRangeWord = 2691.
#[test]
fn ascii_word_edges() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"foo bar");
    assert_eq!(send(&mut ed, 2691, 0, 3), 1, "foo is a word");
    assert_eq!(send(&mut ed, 2691, 1, 3), 0, "cut mid-word");
    assert_eq!(send(&mut ed, 2691, 4, 7), 1, "bar is a word");
    assert_eq!(send(&mut ed, 2691, 0, 4), 0, "includes the space");
    // Punctuation runs are edges too (upstream: word or punctuation).
    set_text(&mut ed, b"a -- b");
    assert_eq!(send(&mut ed, 2691, 2, 4), 1, "-- is a punctuation run");
}

#[test]
fn unicode_word_edges() {
    let mut ed = Editor::new();
    // CJK word between spaces: \u{4e2d}\u{6587} = 6 bytes.
    set_text(&mut ed, " \u{4e2d}\u{6587} ".as_bytes());
    assert_eq!(send(&mut ed, 2691, 1, 7), 1, "the CJK word is a word");
    assert_eq!(send(&mut ed, 2691, 1, 4), 0, "half of one character is not");
    // Cyrillic between digits: digits and letters share the word
    // class, so a mid-run range has no word edge either side —
    // `1д2` is one run to IsRangeWord, exactly like `1a2` in ASCII.
    set_text(&mut ed, "1\u{434}2".as_bytes());
    assert_eq!(send(&mut ed, 2691, 1, 3), 0, "no edge inside the word run");
    assert_eq!(send(&mut ed, 2691, 0, 4), 1, "the whole run is a word");
    // A punctuation separator provides the edge.
    set_text(&mut ed, "1,\u{434}".as_bytes());
    assert_eq!(send(&mut ed, 2691, 2, 4), 1, "the Cyrillic after the comma");
}

#[test]
fn word_edges_at_document_bounds() {
    let mut ed = Editor::new();
    set_text(&mut ed, "\u{4e2d}\u{6587}".as_bytes());
    // Document start/end act as space: the whole run is a word.
    assert_eq!(send(&mut ed, 2691, 0, 6), 1, "whole-document word");
    // Empty and inverted ranges are not words.
    assert_eq!(send(&mut ed, 2691, 0, 0), 0);
    assert_eq!(send(&mut ed, 2691, 3, 1), 0);
}

/// WordLeft = 2308, WordRight = 2311: navigation over Unicode skips
/// whole characters and stops on class transitions.
#[test]
fn word_navigation_over_unicode() {
    let mut ed = Editor::new();
    set_text(&mut ed, "a \u{4e2d}\u{6587} b".as_bytes());
    send(&mut ed, 2160, 0, 0); // caret at 0
    send(&mut ed, 2311, 0, 0); // WordRight
    // After 'a' (position 1), the next word start is the CJK run at 2.
    let caret = send(&mut ed, 2008, 0, 0);
    assert_eq!(caret, 2, "lands on the CJK start");
    send(&mut ed, 2311, 0, 0); // WordRight again
    assert_eq!(send(&mut ed, 2008, 0, 0), 9, "lands after the CJK word");
    send(&mut ed, 2308, 0, 0); // WordLeft back onto the CJK
    assert_eq!(send(&mut ed, 2008, 0, 0), 2, "back at the CJK start");
}
