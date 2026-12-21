//! The word/line deletion commands apply to every selection when
//! additional selection typing is on (upstream `DeletionCommandOrSimilar`).

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn text_of(editor: &mut Editor) -> String {
    let len = send(editor, 2006, 0, 0).max(0) as usize;
    let mut out = vec![0u8; len + 1];
    let mut io = MessageIO::new(&[], &mut out);
    let n = editor.dispatch(2182, len + 1, 0, &mut io).max(0) as usize;
    String::from_utf8_lossy(&out[..n])
        .trim_end_matches('\0')
        .to_string()
}

#[test]
fn del_word_left_and_right_single_caret() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    send(&mut ed, 2160, 6, 6); // caret before "beta"
    send(&mut ed, 2335, 0, 0); // DelWordLeft
    assert_eq!(text_of(&mut ed), "beta gamma");
    assert_eq!(send(&mut ed, 2008, 0, 0), 0, "caret at the deletion start");
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    send(&mut ed, 2160, 6, 6);
    send(&mut ed, 2336, 0, 0); // DelWordRight
    assert_eq!(text_of(&mut ed), "alpha gamma");
    assert_eq!(send(&mut ed, 2008, 0, 0), 6);
}

#[test]
fn del_word_right_end_stops_at_the_word_end() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta\0");
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2518, 0, 0); // DelWordRightEnd
    assert_eq!(text_of(&mut ed), " beta");
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
}

#[test]
fn del_line_left_and_right() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"abcdef\0");
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2395, 0, 0); // DelLineLeft
    assert_eq!(text_of(&mut ed), "def");
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
    send_text(&mut ed, 2181, 0, 0, b"abcdef\0");
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2396, 0, 0); // DelLineRight
    assert_eq!(text_of(&mut ed), "abc");
    assert_eq!(send(&mut ed, 2008, 0, 0), 3);
}

#[test]
fn line_delete_removes_the_whole_line() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one\ntwo\nthree\0");
    send(&mut ed, 2160, 4, 4); // inside "two"
    send(&mut ed, 2338, 0, 0); // LineDelete
    assert_eq!(text_of(&mut ed), "one\nthree");
    assert_eq!(send(&mut ed, 2008, 0, 0), 4, "caret at the line start");
}

#[test]
fn deletion_applies_to_every_selection() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one two three\0");
    send(&mut ed, 2565, 1, 0); // SetAdditionalSelectionTyping
    // Carets after "one" (3) and after "two" (7).
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2573, 7, 7);
    send(&mut ed, 2335, 0, 0); // DelWordLeft at both carets
    // "one" and "two" are deleted; the two spaces survive.
    assert_eq!(text_of(&mut ed), "  three");
    assert_eq!(send(&mut ed, 2577, 0, 0), 0, "range 0 caret");
    assert_eq!(
        send(&mut ed, 2577, 1, 0),
        1,
        "range 1 at its deletion start"
    );
}

#[test]
fn without_additional_typing_only_main_is_edited() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one two three\0");
    send(&mut ed, 2565, 0, 0); // additional selection typing off
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2573, 7, 7);
    send(&mut ed, 2335, 0, 0); // DelWordLeft
    assert_eq!(send(&mut ed, 2570, 0, 0), 1, "additional ranges dropped");
    // The main selection is the last-added range (caret 7): "two" goes.
    assert_eq!(text_of(&mut ed), "one  three");
}

#[test]
fn multi_selection_delete_is_one_undo_step() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one two three\0");
    send(&mut ed, 2565, 1, 0);
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2573, 7, 7);
    send(&mut ed, 2335, 0, 0);
    assert_eq!(text_of(&mut ed), "  three");
    send(&mut ed, 2176, 0, 0); // a single undo restores everything
    assert_eq!(text_of(&mut ed), "one two three");
}
