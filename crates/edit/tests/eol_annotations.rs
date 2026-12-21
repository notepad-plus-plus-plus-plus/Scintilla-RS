//! EOL annotations: per-line text + style, the BytesResult convention,
//! visibility mode, style offset, clear-all, and line-shift survival.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn eol_annotation_round_trip() {
    let mut ed = Editor::new();
    // SetText "a\nb\nc\n"; EOL annotation on line 1.
    let mut io = MessageIO::new(b"a\nb\nc\n\0", &mut []);
    ed.dispatch(2181, 0, 0, &mut io);
    let mut io = MessageIO::new(b"# note\0", &mut []);
    ed.dispatch(2740, 1, 0, &mut io); // EolAnnotationSetText(1, "# note")
    // Length query (empty buffer) then bytes.
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2741, 1, 0, &mut io), 6);
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    ed.dispatch(2741, 1, 0, &mut io);
    assert_eq!(&out[..7], b"# note\0");
    // Style.
    send(&mut ed, 2742, 1, 3); // SetStyle(1, 3)
    assert_eq!(send(&mut ed, 2743, 1, 0), 3);
    assert_eq!(send(&mut ed, 2743, 2, 0), 0, "unset line styles to 0");
}

#[test]
fn eol_annotation_visible_and_offset() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2746, 0, 0), 0, "hidden by default");
    send(&mut ed, 2745, 1, 0); // EOLANNOTATIONVISIBLE_DRAWNINAROW?
    assert_eq!(send(&mut ed, 2746, 0, 0), 1);
    assert_eq!(send(&mut ed, 2748, 0, 0), 0);
    send(&mut ed, 2747, 64, 0);
    assert_eq!(send(&mut ed, 2748, 0, 0), 64);
}

#[test]
fn eol_annotation_clear_all_and_empty_set() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"one\0", &mut []);
    ed.dispatch(2740, 0, 0, &mut io);
    let mut io = MessageIO::new(b"two\0", &mut []);
    ed.dispatch(2740, 1, 0, &mut io);
    send(&mut ed, 2744, 0, 0); // ClearAll
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2741, 0, 0, &mut io), 0, "cleared");
    // Setting empty text clears the entry (upstream removes it).
    let mut io = MessageIO::new(b"three\0", &mut []);
    ed.dispatch(2740, 2, 0, &mut io);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2741, 2, 0, &mut io), 5);
    let mut io = MessageIO::new(b"\0", &mut []);
    ed.dispatch(2740, 2, 0, &mut io); // empty slice (NUL only)
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2741, 2, 0, &mut io), 0, "empty text clears");
}

#[test]
fn eol_annotation_follows_line_edits() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"a\nb\nc\n\0", &mut []);
    ed.dispatch(2181, 0, 0, &mut io);
    let mut io = MessageIO::new(b"ann\0", &mut []);
    ed.dispatch(2740, 2, 0, &mut io); // annotation on line 2
    // Insert two lines at position 2 (start of line 1).
    let mut io = MessageIO::new(b"x\ny\n\0", &mut []);
    ed.dispatch(2003, 2, 0, &mut io);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2741, 4, 0, &mut io), 3, "shifted to line 4");
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2741, 2, 0, &mut io), 0, "line 2 is new");
    // Delete shift: select "b\n" on a fresh editor and clear it.
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"a\nb\nc\n\0", &mut []);
    ed.dispatch(2181, 0, 0, &mut io);
    let mut io = MessageIO::new(b"ann\0", &mut []);
    ed.dispatch(2740, 2, 0, &mut io);
    // Select "b\n" (positions 2..4) and delete: line 2 shifts down to
    // line 1, annotation follows.
    send(&mut ed, 2160, 4, 2); // SetSel(caret=4, anchor=2)
    send(&mut ed, 2180, 0, 0); // Clear
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2741, 1, 0, &mut io), 3, "shifted to line 1");
}
