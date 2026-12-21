//! Unicode word classification in the word-position messages:
//! `SCI_WORDSTARTPOSITION`/`SCI_WORDENDPOSITION` walk whole UTF-8
//! characters and classify them through the Unicode categories, so
//! CJK text, Cyrillic, combining marks, and NBSP behave like upstream.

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

/// WordEndPosition = 2267, WordStartPosition = 2266.
#[test]
fn word_positions_over_cjk() {
    let mut ed = Editor::new();
    // One CJK word followed by ASCII.
    set_text(&mut ed, "\u{4e2d}\u{6587}abc".as_bytes());
    // Letters merge across scripts: the whole run is one word.
    assert_eq!(
        send(&mut ed, 2267, 0, 1),
        9,
        "CJK + ASCII letters are one word"
    );
    assert_eq!(send(&mut ed, 2266, 9, 1), 0, "walking back reaches 0");
}

#[test]
fn word_positions_stop_at_punctuation() {
    let mut ed = Editor::new();
    set_text(&mut ed, "foo\u{2014}bar".as_bytes()); // foo—bar (em dash)
    // The em dash (Pd) is punctuation, not a word character: the word
    // starting at 0 ends before it.
    assert_eq!(send(&mut ed, 2267, 0, 1), 3);
    // And walking back from the b stops after the dash.
    assert_eq!(send(&mut ed, 2266, 6, 1), 6, "the dash blocks the walk");
}

#[test]
fn nbsp_is_a_separator() {
    let mut ed = Editor::new();
    set_text(&mut ed, "a\u{a0}b".as_bytes()); // a<U+00A0>b
    // NBSP (Zs) is a space class: the word at 0 ends at 1.
    assert_eq!(send(&mut ed, 2267, 0, 1), 1);
    assert_eq!(send(&mut ed, 2267, 1, 1), 1, "space is its own run");
    assert_eq!(send(&mut ed, 2267, 3, 1), 4, "the b is a word");
}

#[test]
fn combining_marks_stick_to_the_word() {
    let mut ed = Editor::new();
    // e + combining acute (Mn) + space.
    set_text(&mut ed, "e\u{301} x".as_bytes());
    // The mark is a word character: the word extends through it.
    assert_eq!(send(&mut ed, 2267, 0, 1), 3);
    // Walking back from the space stops at 3.
    assert_eq!(send(&mut ed, 2266, 3, 1), 0);
}

#[test]
fn cyrillic_word_runs() {
    let mut ed = Editor::new();
    set_text(&mut ed, "\u{434}\u{43e}\u{43c} 42".as_bytes()); // дом 42
    assert_eq!(send(&mut ed, 2267, 0, 1), 6, "the whole Cyrillic word");
    assert_eq!(send(&mut ed, 2267, 7, 1), 9, "digits are a word run");
    assert_eq!(send(&mut ed, 2266, 7, 1), 7, "walk back stops at the space");
}

#[test]
fn only_word_characters_mode() {
    let mut ed = Editor::new();
    set_text(&mut ed, "  \u{4e2d}\u{6587} ".as_bytes());
    // onlyWordCharacters=1 (lparam nonzero): WordEnd from a leading
    // space stays put (upstream: the class at pos differs from word,
    // the loop breaks immediately). WordStart from the trailing space
    // walks back over the ideographs (CharacterBefore at 8 is the
    // last word character, so the walk enters the word) and stops at
    // the leading space.
    assert_eq!(
        send(&mut ed, 2267, 0, 1),
        0,
        "space is not a word, walk stops"
    );
    assert_eq!(
        send(&mut ed, 2266, 8, 1),
        2,
        "walk stops at the leading space"
    );
    // Inside the word: the two ideographs span 2..8 (3 bytes each).
    assert_eq!(send(&mut ed, 2266, 6, 1), 2);
    assert_eq!(send(&mut ed, 2267, 2, 1), 8);
}
