//! Line margin text: set/get per line, styles, style offsets, and the
//! annotation style offset.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn margin_text_round_trip() {
    let mut ed = Editor::new();
    // SetText "ab\ncd\n" then margin text on lines 0 and 1.
    let mut io = MessageIO::new(b"ab\ncd\n\0", &mut []);
    ed.dispatch(2181, 0, 0, &mut io); // SetText
    let mut io = MessageIO::new(b" 12\0", &mut []);
    ed.dispatch(2530, 0, 0, &mut io); // MarginSetText(0, " 12")
    // Length query first (empty output buffer).
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2531, 0, 0, &mut io), 3);
    // Then the bytes.
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    ed.dispatch(2531, 0, 0, &mut io);
    assert_eq!(&out[..4], b" 12\0");
    // Unset line: 0.
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2531, 1, 0, &mut io), 0);
}

#[test]
fn margin_styles_and_offsets() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"xy\0", &mut []);
    ed.dispatch(2530, 2, 0, &mut io); // text on line 2
    send(&mut ed, 2532, 2, 5); // MarginSetStyle(2, 5)
    // MarginSetStyles(2): one byte per text byte from the buffer.
    let mut io = MessageIO::new(&[7u8, 9], &mut []);
    ed.dispatch(2534, 2, 0, &mut io);
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2535, 2, 0, &mut io);
    assert_eq!(n, 2, "two style bytes");
    assert_eq!(&out[..2], &[7, 9]);
    // Style offsets.
    // Both offsets take wParam upstream.
    send(&mut ed, 2537, 64, 0); // MarginSetStyleOffset(64)
    assert_eq!(send(&mut ed, 2538, 0, 0), 64);
    send(&mut ed, 2550, 128, 0); // AnnotationSetStyleOffset(128)
    assert_eq!(send(&mut ed, 2551, 0, 0), 128);
}

#[test]
fn margin_text_survives_line_edits() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"a\nb\nc\n\0", &mut []);
    ed.dispatch(2181, 0, 0, &mut io);
    let mut io = MessageIO::new(b"L2\0", &mut []);
    ed.dispatch(2530, 2, 0, &mut io); // margin text on line 2
    // Insert two lines at position 2 (start of line 1): margin text on
    // line 2 shifts to line 4.
    let mut io = MessageIO::new(b"x\ny\n\0", &mut []);
    ed.dispatch(2003, 2, 0, &mut io); // InsertText(2, "x\ny\n")
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(&[], &mut out);
    assert_eq!(ed.dispatch(2531, 4, 0, &mut io), 2, "shifted to line 4");
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2531, 2, 0, &mut io), 0, "line 2 is new");
}
