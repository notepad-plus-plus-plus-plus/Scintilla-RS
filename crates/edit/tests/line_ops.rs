//! Line movement, case conversion, and selection duplication through their
//! upstream messages.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// SCI_SETEOLMODE with LF, so tests match the LF text they set.
fn use_lf(editor: &mut Editor) {
    send(editor, 2031, 2, 0);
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
fn move_selected_lines_up_and_down() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\ngamma\0");
    use_lf(&mut ed);
    // Select "beta" and move it up: it swaps with "alpha".
    send(&mut ed, 2160, 6, 10); // SetSel over "beta"
    send(&mut ed, 2620, 0, 0);
    assert_eq!(text_of(&mut ed), "beta\nalpha\ngamma");
    // The selection covers the moved block ("beta\n" now at 0..5).
    assert_eq!(send(&mut ed, 2143, 0, 0), 0, "selection start");
    assert_eq!(send(&mut ed, 2145, 0, 0), 5, "selection end");
    // Move it back down.
    send(&mut ed, 2621, 0, 0);
    assert_eq!(text_of(&mut ed), "alpha\nbeta\ngamma");
    assert_eq!(send(&mut ed, 2143, 0, 0), 6, "block start after down move");
}

#[test]
fn line_move_bails_at_document_edges() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\0");
    use_lf(&mut ed);
    // First line cannot move up.
    send(&mut ed, 2160, 0, 2);
    send(&mut ed, 2620, 0, 0);
    assert_eq!(text_of(&mut ed), "alpha\nbeta");
    // Last line cannot move down.
    send(&mut ed, 2160, 6, 8);
    send(&mut ed, 2621, 0, 0);
    assert_eq!(text_of(&mut ed), "alpha\nbeta");
    // An empty selection in the middle moves its whole line up.
    send(&mut ed, 2160, 8, 8); // caret inside "beta"
    send(&mut ed, 2620, 0, 0);
    assert_eq!(text_of(&mut ed), "beta\nalpha");
    assert_eq!(send(&mut ed, 2143, 0, 0), 0);
    assert_eq!(send(&mut ed, 2145, 0, 0), 5, "the whole line moved");
}

#[test]
fn case_conversion_maps_ascii() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"HeLLo w\xC3\xB6rld\0");
    use_lf(&mut ed);
    send(&mut ed, 2160, 0, 7); // Select "HeLLo w" (7 chars)
    send(&mut ed, 2341, 0, 0); // UpperCase
    assert_eq!(text_of(&mut ed), "HELLO W\u{f6}rld");
    // The selection is preserved (length unchanged).
    assert_eq!(send(&mut ed, 2143, 0, 0), 0);
    assert_eq!(send(&mut ed, 2145, 0, 0), 7);
    send(&mut ed, 2340, 0, 0); // LowerCase
    assert_eq!(text_of(&mut ed), "hello w\u{f6}rld");
    // Non-ASCII now maps through the Unicode tables: ö -> Ö. The
    // selection starts at the 'w' (position 6; ö is two bytes at
    // 7..9).
    send(&mut ed, 2160, 6, 10); // "w" + "ö" + "r"
    send(&mut ed, 2341, 0, 0);
    assert_eq!(text_of(&mut ed), "hello W\u{d6}Rld");
    // And back down.
    send(&mut ed, 2160, 6, 10);
    send(&mut ed, 2340, 0, 0);
    assert_eq!(text_of(&mut ed), "hello w\u{f6}rld");
}

#[test]
fn selection_duplicate_copies_text_or_line() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\0");
    use_lf(&mut ed);
    // Non-empty selection: the copy lands after the selection.
    send(&mut ed, 2160, 0, 5); // "alpha"
    send(&mut ed, 2469, 0, 0);
    assert_eq!(text_of(&mut ed), "alphaalpha\nbeta");
    assert_eq!(
        send(&mut ed, 2143, 0, 0),
        0,
        "selection stays on the original"
    );
    assert_eq!(send(&mut ed, 2145, 0, 0), 5);
    // Empty selection: duplicates the caret's line.
    send(&mut ed, 2160, 12, 12); // caret inside "beta" (11..15)
    send(&mut ed, 2469, 0, 0);
    assert_eq!(text_of(&mut ed), "alphaalpha\nbeta\nbeta");
}

#[test]
fn duplicate_and_case_group_undo() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one\ntwo\0");
    use_lf(&mut ed);
    send(&mut ed, 2160, 4, 7); // "two"
    send(&mut ed, 2469, 0, 0);
    assert_eq!(text_of(&mut ed), "one\ntwotwo");
    send(&mut ed, 2176, 0, 0); // Undo undoes the whole duplicate as one step
    assert_eq!(text_of(&mut ed), "one\ntwo");
    send(&mut ed, 2011, 0, 0); // Redo
    assert_eq!(text_of(&mut ed), "one\ntwotwo");
}
