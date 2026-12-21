//! UTF-16 code unit counting and encoding conversions (`SCI_*CODEUNITS`,
//! `SCI_TARGETASUTF8`, `SCI_ENCODEDFROMUTF8`).

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_query(
    editor: &mut Editor,
    msg: u32,
    wparam: usize,
    lparam: isize,
    out: &mut [u8],
) -> (isize, Vec<u8>) {
    let mut io = MessageIO::new(&[], out);
    let result = editor.dispatch(msg, wparam, lparam, &mut io);
    let n = result.max(0) as usize;
    (result, out[..n.min(out.len())].to_vec())
}

#[test]
fn count_code_units_counts_non_bmp_twice() {
    let mut ed = Editor::new();
    // "a" + U+00E9 (2 bytes, 1 unit) + "b" + U+1F600 (4 bytes, 2 units)
    send_text(&mut ed, 2181, 0, 0, b"a\xC3\xA9b\xF0\x9F\x98\x80\0");
    // Whole document: a(1) + é(1) + b(1) + emoji(2) = 5 units, 8 bytes.
    assert_eq!(send(&mut ed, 2715, 0, 8), 5);
    // ASCII only: units equal bytes.
    assert_eq!(send(&mut ed, 2715, 0, 2), 2);
    // Just the emoji: 2 units (the end snaps up to the next boundary).
    assert_eq!(send(&mut ed, 2715, 4, 8), 2);
    // An end inside the emoji snaps up to cover it: b (1) + emoji (2).
    assert_eq!(send(&mut ed, 2715, 3, 5), 3);
    // Positions snap to character boundaries like upstream CountUTF16.
    assert_eq!(send(&mut ed, 2715, 1, 2), 1);
}

#[test]
fn position_relative_code_units_walks_and_clamps() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\xC3\xA9\xF0\x9F\x98\x80z\0");
    // a(0) é(1..3) emoji(3..7) z(7..8); units: a=1, é=1, emoji=2, z=1.
    // +1 unit from 0 -> é at byte 1; +1 more -> emoji at byte 3;
    // +2 more -> past the emoji to z at byte 7.
    assert_eq!(send(&mut ed, 2716, 0, 1), 1);
    assert_eq!(send(&mut ed, 2716, 1, 1), 3);
    assert_eq!(send(&mut ed, 2716, 3, 2), 7);
    // A delta that would land inside the emoji overshoots to the document
    // edge; upstream reports invalidPosition, clamped to 0.
    assert_eq!(send(&mut ed, 2716, 0, 3), 0);
    // Backwards by whole units: emoji (2) + é (1) = 3 units -> byte 1.
    assert_eq!(send(&mut ed, 2716, 7, -3), 1);
    // One unit back from z lands inside the emoji -> invalid -> 0.
    assert_eq!(send(&mut ed, 2716, 7, -1), 0);
    // Clamped at the ends for misaligned or overshooting deltas.
    assert_eq!(send(&mut ed, 2716, 0, -5), 0);
    assert_eq!(send(&mut ed, 2716, 0, 100), 0);
}

#[test]
fn target_as_utf8_and_encoded_from_utf8_are_identity() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"plain \xF0\x9F\x98\x80 text\0");
    send(&mut ed, 2190, 0, 0); // SetTargetStart 0
    send(&mut ed, 2192, 15, 0); // SetTargetEnd 15
    // SCI_TARGETASUTF8: the target text, already UTF-8.
    let (n, bytes) = send_query(&mut ed, 2447, 0, 0, &mut [0u8; 32]);
    assert_eq!(n, 15);
    assert_eq!(bytes, b"plain \xF0\x9F\x98\x80 text");
    // SCI_ENCODEDFROMUTF8: identity for a UTF-8 document. The input comes
    // through the I/O adapter's input buffer (wParam = its length).
    let input = b"abc \xC3\xA9";
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(input, &mut out);
    let n = ed.dispatch(2449, input.len(), 0, &mut io).max(0) as usize;
    assert_eq!(n, 6, "abc + a two-byte é = 6 bytes");
    assert_eq!(&out[..n], b"abc \xC3\xA9");
}
