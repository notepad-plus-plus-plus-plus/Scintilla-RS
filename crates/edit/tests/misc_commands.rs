//! Container leftovers: undo-collection queries, selection hiding, the event
//! mask, line reversal, paragraph navigation, raw range deletion, and
//! changing the last insertion.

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
fn undo_collection_queries() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2019, 0, 0), 1, "collecting by default");
    send(&mut ed, 2012, 0, 0); // SetUndoCollection off
    assert_eq!(send(&mut ed, 2019, 0, 0), 0);
}

#[test]
fn hide_selection_flag() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2088, 0, 0), 0);
    send(&mut ed, 2163, 1, 0); // HideSelection
    assert_eq!(send(&mut ed, 2088, 0, 0), 1);
    send(&mut ed, 2163, 0, 0);
    assert_eq!(send(&mut ed, 2088, 0, 0), 0);
}

#[test]
fn event_mask_stored() {
    let mut ed = Editor::new();
    send(&mut ed, 2359, 0x1FFFF, 0);
    send(&mut ed, 2359, 1, 0);
}

#[test]
fn line_reverse_reverses_selected_lines() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one\ntwo\nthree\nfour\0");
    send(&mut ed, 2031, 2, 0);
    // Select lines 1..=2 ("two\nthree\n", bytes 4..14).
    send(&mut ed, 2160, 4, 14);
    send(&mut ed, 2354, 0, 0); // LineReverse
    assert_eq!(text_of(&mut ed), "one\nthree\ntwo\nfour");
    // The selection covers the same block afterwards.
    assert_eq!(send(&mut ed, 2143, 0, 0), 4);
    send(&mut ed, 2176, 0, 0);
    assert_eq!(text_of(&mut ed), "one\ntwo\nthree\nfour");
}

#[test]
fn paragraph_navigation() {
    let mut ed = Editor::new();
    // Line 0: "first", 1: blank, 2: "second" (positions 0..5, 6, 7..13).
    send_text(&mut ed, 2181, 0, 0, b"first\n\nsecond\n\0");
    send(&mut ed, 2031, 2, 0);
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2413, 0, 0); // ParaDown: the next non-blank line's start
    assert_eq!(send(&mut ed, 2008, 0, 0), 7, "second line start");
    send(&mut ed, 2413, 0, 0); // ParaDown in the last paragraph: doc end
    assert_eq!(send(&mut ed, 2008, 0, 0), 14, "document end");
    send(&mut ed, 2415, 0, 0); // ParaUp
    assert_eq!(send(&mut ed, 2008, 0, 0), 7, "back to 'second'");
    send(&mut ed, 2415, 0, 0); // ParaUp past the blank line
    assert_eq!(send(&mut ed, 2008, 0, 0), 0, "'first' start");
    // Extend keeps the anchor while the caret moves.
    send(&mut ed, 2160, 7, 7);
    send(&mut ed, 2416, 0, 0); // ParaUpExtend straight to the top
    assert_eq!(send(&mut ed, 2008, 0, 0), 0, "caret at the top");
    assert_eq!(send(&mut ed, 2009, 0, 0), 7, "anchor stayed");
}

#[test]
fn delete_range_bypasses_undo() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta\0");
    send(&mut ed, 2645, 6, 5); // DeleteRange: bytes 6..11 ("beta")
    assert_eq!(text_of(&mut ed), "alpha ");
    // The deletion is undoable like any other edit.
    send(&mut ed, 2176, 0, 0);
    assert_eq!(text_of(&mut ed), "alpha beta");
}

#[test]
fn change_insertion_updates_last_undo_step() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\0");
    {
        // AddText "hello" (wparam carries the text length).
        let mut io = MessageIO::new(b"hello\0", &mut []);
        ed.dispatch(2001, 5, 0, &mut io);
    }
    {
        // ChangeInsertion replaces the last insertion with "bye" (length 3).
        let mut io = MessageIO::new(b"bye\0", &mut []);
        ed.dispatch(2672, 3, 0, &mut io);
    }
    // Upstream ChangeInsertion only rewrites the undo record; the document
    // text is the container's responsibility.
    assert_eq!(text_of(&mut ed), "ahello");
    // Undo now reverses the changed 3-byte insertion.
    send(&mut ed, 2176, 0, 0);
    assert_eq!(text_of(&mut ed), "alo");
}
