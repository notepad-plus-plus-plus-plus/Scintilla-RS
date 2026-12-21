//! Styled text retrieval: SCI_GETSTYLEDTEXT/FULL (interleaved byte/style
//! pairs), SCI_GETSTYLEINDEXAT, SCI_SETSTYLINGEX, and the line-end type
//! storage messages.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// "abc" with styles 1,2,3.
fn setup(editor: &mut Editor) {
    let mut io = MessageIO::new(b"abc\0", &mut []);
    editor.dispatch(2003, 0, 0, &mut io); // InsertText
    send(editor, 2032, 0, 0); // StartStyling(0)
    send(editor, 2033, 1, 1); // SetStyling(1, style 1)
    send(editor, 2033, 1, 2);
    send(editor, 2033, 1, 3);
}

#[test]
fn get_styled_text_interleaves_bytes_and_styles() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // 32-bit Sci_TextRange: cpMin 0, cpMax 3.
    let mut input = [0u8; 8];
    input[0..4].copy_from_slice(&0i32.to_le_bytes());
    input[4..8].copy_from_slice(&3i32.to_le_bytes());
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&input, &mut out);
    let n = ed.dispatch(2015, 0, 0, &mut io);
    assert_eq!(n, 6, "three byte/style pairs");
    assert_eq!(
        &out[..6],
        &[b'a', 1, b'b', 2, b'c', 3],
        "byte,style interleaved"
    );
    // The doubled NUL terminator follows.
    assert_eq!(&out[6..8], &[0, 0]);
}

#[test]
fn get_styled_text_full_64bit() {
    let mut ed = Editor::new();
    setup(&mut ed);
    let mut input = [0u8; 16];
    input[0..8].copy_from_slice(&1i64.to_le_bytes()); // cpMin 1
    input[8..16].copy_from_slice(&(-1i64).to_le_bytes()); // to the end
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&input, &mut out);
    let n = ed.dispatch(2778, 0, 0, &mut io);
    assert_eq!(n, 4, "two pairs: 'b',2,'c',3");
    assert_eq!(&out[..4], &[b'b', 2, b'c', 3]);
}

#[test]
fn style_index_at_bounds() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2038, 1, 0), 2, "the style of 'b'");
    assert_eq!(send(&mut ed, 2038, 2, 0), 3);
    // At or past the end: 0.
    assert_eq!(send(&mut ed, 2038, 3, 0), 0);
    assert_eq!(send(&mut ed, 2038, 99, 0), 0);
}

#[test]
fn set_styling_ex_applies_a_buffer() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"abcdef\0", &mut []);
    ed.dispatch(2003, 0, 0, &mut io);
    send(&mut ed, 2032, 0, 0); // StartStyling(0)
    let mut io = MessageIO::new(&[7u8, 8, 9], &mut []);
    ed.dispatch(2073, 3, 0, &mut io); // SetStylingEx(3, [7,8,9])
    assert_eq!(send(&mut ed, 2038, 0, 0), 7);
    assert_eq!(send(&mut ed, 2038, 1, 0), 8);
    assert_eq!(send(&mut ed, 2038, 2, 0), 9);
    assert_eq!(send(&mut ed, 2038, 3, 0), 0, "beyond the buffer");
}

#[test]
fn line_end_types_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2657, 0, 0), 0);
    send(&mut ed, 2656, 1, 0); // allow Unicode line ends
    assert_eq!(send(&mut ed, 2657, 0, 0), 1);
    // This UTF-8 engine supports no Unicode line-end conversions.
    assert_eq!(send(&mut ed, 4018, 0, 0), 0);
}
