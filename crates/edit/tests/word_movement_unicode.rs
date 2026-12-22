//! Character-based word movement (upstream `Document::NextWordStart` /
//! `NextWordEnd` / `WordPartLeft` / `WordPartRight`): the `SCI_WORD*`
//! movement commands walk whole UTF-8 characters and classify them
//! through upstream `WordCharacterClass` — ASCII through the host's byte
//! classifier, multi-byte through the Unicode categories. NBSP
//! separates words, an em dash is a punctuation run, a Unicode line
//! separator is a terminator, and the deletion commands and extend
//! variants inherit the same classification.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    send_text(editor, 2181, 0, 0, &t);
}

fn caret(editor: &mut Editor) -> usize {
    send(editor, 2008, 0, 0) as usize
}

fn word_right(editor: &mut Editor) -> usize {
    send(editor, 2310, 0, 0);
    caret(editor)
}

fn word_left(editor: &mut Editor) -> usize {
    send(editor, 2308, 0, 0);
    caret(editor)
}

fn word_part_right(editor: &mut Editor) -> usize {
    send(editor, 2392, 0, 0);
    caret(editor)
}

fn word_part_left(editor: &mut Editor) -> usize {
    send(editor, 2390, 0, 0);
    caret(editor)
}

fn text_of(editor: &mut Editor) -> String {
    let mut out = [0u8; 256];
    let mut io = MessageIO::new(&[], &mut out);
    let result = editor.dispatch(2182, 256, 0, &mut io);
    String::from_utf8(out[..result.max(0) as usize].to_vec()).unwrap()
}

#[test]
fn word_right_left_over_cjk() {
    let mut ed = Editor::new();
    // 日本語 [0,9), space, abc.
    set_text(&mut ed, "\u{4e2d}\u{6587}\u{8a9e} abc".as_bytes());
    assert_eq!(
        word_right(&mut ed),
        10,
        "one press crosses the CJK word and the space"
    );
    assert_eq!(word_right(&mut ed), 13, "second press consumes abc");
    assert_eq!(word_right(&mut ed), 13, "stays at the document end");
    assert_eq!(word_left(&mut ed), 10, "stops after the space");
    assert_eq!(
        word_left(&mut ed),
        0,
        "second press crosses back over the CJK word"
    );
    assert_eq!(word_left(&mut ed), 0, "stays at the document start");
}

#[test]
fn nbsp_breaks_word_runs() {
    let mut ed = Editor::new();
    // a b [U+00A0 as 2 bytes] c d: NBSP is a separator, not a word byte.
    set_text(&mut ed, "ab\u{a0}cd".as_bytes());
    assert_eq!(
        word_right(&mut ed),
        4,
        "one press skips 'ab' and the 2-byte NBSP; NBSP never joins the run"
    );
    assert_eq!(word_right(&mut ed), 6);
    assert_eq!(word_left(&mut ed), 4, "stops before the NBSP");
    assert_eq!(word_left(&mut ed), 0);
}

#[test]
fn em_dash_is_its_own_punctuation_run() {
    let mut ed = Editor::new();
    // a [U+2014 as 3 bytes] b: Pd is punctuation, so the dash is a run
    // of its own and never glues 'a' and 'b' into one word.
    set_text(&mut ed, "a\u{2014}b".as_bytes());
    assert_eq!(word_right(&mut ed), 1, "stops before the dash");
    assert_eq!(word_right(&mut ed), 4, "one press consumes the whole dash");
    assert_eq!(word_right(&mut ed), 5);
    assert_eq!(word_left(&mut ed), 4, "stops before the dash");
    assert_eq!(word_left(&mut ed), 1);
    assert_eq!(word_left(&mut ed), 0);
}

#[test]
fn unicode_line_separator_terminates() {
    let mut ed = Editor::new();
    // a [U+2028 LINE SEPARATOR, 3 bytes] b: Zl classifies newLine, its
    // own movement run exactly like \r or \n.
    set_text(&mut ed, "a\u{2028}b".as_bytes());
    assert_eq!(word_right(&mut ed), 1, "stops at the separator");
    assert_eq!(word_right(&mut ed), 4, "one press consumes it");
    assert_eq!(word_right(&mut ed), 5);
    assert_eq!(word_left(&mut ed), 4);
    assert_eq!(word_left(&mut ed), 1);
    assert_eq!(word_left(&mut ed), 0);
}

#[test]
fn word_end_movement_stops_at_terminators() {
    let mut ed = Editor::new();
    // "foo\r\n  bar": \r\n is a newLine run, not space, so the
    // WordLeftEnd/WordRightEnd walks treat it as a class of its own.
    set_text(&mut ed, b"foo\r\n  bar");
    // SCI_WORDRIGHTEND (2441): end of "foo", then the whole \r\n, then
    // the end of "bar".
    send(&mut ed, 2441, 0, 0);
    assert_eq!(caret(&mut ed), 3);
    send(&mut ed, 2441, 0, 0);
    assert_eq!(
        caret(&mut ed),
        5,
        "the terminator run ends at the leading spaces"
    );
    send(&mut ed, 2441, 0, 0);
    assert_eq!(caret(&mut ed), 10);
    // SCI_WORDLEFTEND (2439): from the end back over the spaces (the
    // newLine run stops them), then the run itself, then "foo".
    send(&mut ed, 2439, 0, 0);
    assert_eq!(caret(&mut ed), 5, "the spaces go; the \r\n run stays whole");
    send(&mut ed, 2439, 0, 0);
    assert_eq!(caret(&mut ed), 3, "the \r\n run is consumed as one step");
    send(&mut ed, 2439, 0, 0);
    assert_eq!(caret(&mut ed), 0);
}

#[test]
fn word_part_runs_over_multibyte() {
    let mut ed = Editor::new();
    // a b 日本語 [2,11) c d: the non-ASCII run is one word part.
    set_text(&mut ed, "ab\u{65e5}\u{672c}\u{8a9e}cd".as_bytes());
    assert_eq!(word_part_right(&mut ed), 2, "the lowercase part");
    assert_eq!(
        word_part_right(&mut ed),
        11,
        "the ideograph run is one part"
    );
    assert_eq!(word_part_right(&mut ed), 13);
    assert_eq!(word_part_left(&mut ed), 11);
    assert_eq!(
        word_part_left(&mut ed),
        2,
        "back to the start of the ideograph run"
    );
    assert_eq!(word_part_left(&mut ed), 0);
}

#[test]
fn word_part_left_lands_before_the_cjk_run() {
    let mut ed = Editor::new();
    // a 日 [1,4) b: walking left from 'b' lands at the start of the
    // ideograph (the non-ASCII run is one part), not at its trail byte.
    set_text(&mut ed, "a\u{65e5}b".as_bytes());
    assert_eq!(word_part_right(&mut ed), 1);
    assert_eq!(word_part_right(&mut ed), 4);
    assert_eq!(word_part_right(&mut ed), 5);
    // From the end: the 'b' run is the nearest part behind the caret
    // (its re-add stops at the ideograph), so the first press lands
    // at 4; the next steps back over the ideograph run and 'a'.
    assert_eq!(word_part_left(&mut ed), 4);
    assert_eq!(word_part_left(&mut ed), 1);
    assert_eq!(word_part_left(&mut ed), 0);
}

#[test]
fn custom_whitespace_chars_shape_movement() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"a.b");
    // SCI_SETWHITESPACECHARS (2443) moving '.' into the space class:
    // the movement commands classify through the byte table, so the
    // dot is crossed like a space instead of stopping as punctuation.
    let mut io = MessageIO::new(b".\0", &mut []);
    ed.dispatch(2443, 0, 0, &mut io);
    assert_eq!(word_right(&mut ed), 2, "'.' is crossed like a space");
    // SCI_WORDLEFTEND (2439) from the end: over 'b', then the dot as a
    // space run, landing at the start of 'a'.
    send(&mut ed, 2439, 0, 0);
    assert_eq!(caret(&mut ed), 1);
}

#[test]
fn custom_word_chars_make_punctuation_a_part_separator() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"ab+cd");
    // SCI_SETWORDCHARS (2077) with '+' in the word set: '+' is both
    // word-class and ASCII punctuation, so it is a word-part separator
    // exactly like '_' — one WordPartRight press crosses it together
    // with the following run.
    let mut io = MessageIO::new(b"ab_+\0", &mut []);
    ed.dispatch(2077, 0, 0, &mut io);
    assert_eq!(word_part_right(&mut ed), 2, "the 'ab' part");
    assert_eq!(
        word_part_right(&mut ed),
        5,
        "'+' is a separator, 'cd' one run"
    );
    // The plain word run also glues over the word-class '+'.
    let mut ed = Editor::new();
    set_text(&mut ed, b"ab+cd");
    let mut io = MessageIO::new(b"ab_+\0", &mut []);
    ed.dispatch(2077, 0, 0, &mut io);
    assert_eq!(word_right(&mut ed), 3, "a, b, and '+' are one word run");
    assert_eq!(word_right(&mut ed), 5, "'c' is not in the custom word set");
}

#[test]
fn del_word_over_unicode_runs() {
    let mut ed = Editor::new();
    // SCI_DELWORDRIGHT (2336) at the NBSP: only the NBSP goes — a
    // word byte would have taken 'cd' with it.
    set_text(&mut ed, "ab\u{a0}cd".as_bytes());
    send(&mut ed, 2025, 2, 0); // SCI_GOTOPOS at the NBSP
    send(&mut ed, 2336, 0, 0);
    assert_eq!(
        text_of(&mut ed),
        "abcd",
        "only the separator byte range is deleted"
    );
    // SCI_DELWORDLEFT (2335) at the NBSP: the word run before it.
    let mut ed = Editor::new();
    set_text(&mut ed, "ab\u{a0}cd".as_bytes());
    send(&mut ed, 2025, 2, 0);
    send(&mut ed, 2335, 0, 0);
    assert_eq!(
        text_of(&mut ed),
        "\u{a0}cd",
        "the word run goes, the separator stays"
    );
}

#[test]
fn movement_boundaries_in_tiny_documents() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"");
    assert_eq!(word_right(&mut ed), 0);
    assert_eq!(word_left(&mut ed), 0);
    assert_eq!(word_part_right(&mut ed), 0);
    assert_eq!(word_part_left(&mut ed), 0);
    send(&mut ed, 2441, 0, 0);
    assert_eq!(caret(&mut ed), 0);
    send(&mut ed, 2439, 0, 0);
    assert_eq!(caret(&mut ed), 0);

    let mut ed = Editor::new();
    // A single ideograph: whole-document runs in every direction.
    set_text(&mut ed, "\u{65e5}".as_bytes());
    assert_eq!(word_right(&mut ed), 3);
    assert_eq!(word_left(&mut ed), 0);
    assert_eq!(word_part_right(&mut ed), 3);
    assert_eq!(word_part_left(&mut ed), 0);
}

#[test]
fn extend_variants_select_over_cjk() {
    let mut ed = Editor::new();
    set_text(&mut ed, "\u{4e2d}\u{6587}\u{8a9e} abc".as_bytes());
    // SCI_WORDRIGHTEXTEND (2311): the caret end of the selection moves,
    // the anchor stays — selecting the CJK word and the space.
    send(&mut ed, 2311, 0, 0);
    assert_eq!(send(&mut ed, 2143, 0, 0), 0, "selection start");
    assert_eq!(send(&mut ed, 2145, 0, 0), 10, "selection end");
    // SCI_WORDLEFTEXTEND (2309) walks back to the document start.
    send(&mut ed, 2309, 0, 0);
    send(&mut ed, 2309, 0, 0);
    assert_eq!(send(&mut ed, 2143, 0, 0), 0);
    assert_eq!(send(&mut ed, 2145, 0, 0), 0, "collapsed at the start");
}

#[test]
fn movement_applies_to_every_selection() {
    let mut ed = Editor::new();
    // One caret inside the CJK word, one at the ASCII word: WordRight
    // moves each over its own run to the start of 'x', then past it.
    set_text(&mut ed, "\u{4e2d}\u{6587}\u{8a9e} x".as_bytes());
    send(&mut ed, 2025, 3, 0); // SCI_GOTOPOS inside the CJK word
    send(&mut ed, 2573, 10, 10); // SCI_ADDSELECTION at the start of "x"
    send(&mut ed, 2310, 0, 0); // SCI_WORDRIGHT on every caret
    assert_eq!(
        send(&mut ed, 2577, 0, 0),
        10,
        "the CJK caret moved over the word and the space"
    );
    assert_eq!(send(&mut ed, 2579, 0, 0), 10);
    assert_eq!(
        send(&mut ed, 2577, 1, 0),
        11,
        "the ASCII caret moved past 'x'"
    );
    assert_eq!(send(&mut ed, 2579, 1, 0), 11);
}
