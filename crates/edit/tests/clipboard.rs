//! Clipboard commands: Copy/Cut/Paste/Clear/CopyRange/CopyText/
//! CopyAllowLine/CutAllowLine with the engine-side clipboard store and the
//! paste line-ending conversion.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn doc_text(editor: &mut Editor, out: &mut [u8]) -> isize {
    let len = out.len() - 1;
    let mut io = MessageIO::new(&[], out);
    editor.dispatch(2182, len, 0, &mut io)
}

/// "alpha\nbeta\ngamma\n" — 17 bytes, LF endings.
fn setup(editor: &mut Editor) {
    send_text(editor, 2181, 0, 0, b"alpha\nbeta\ngamma\n\0");
    send(editor, 2031, 2, 0); // LF
}

#[test]
fn copy_paste_round_trip() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2173, 0, 0), 0, "nothing copied yet");
    // Select "beta" (6..10) and copy.
    send(&mut ed, 2160, 6, 10);
    send(&mut ed, 2178, 0, 0); // Copy
    assert_eq!(send(&mut ed, 2173, 0, 0), 1, "CanPaste");
    // Move to the end and paste.
    send(&mut ed, 2160, 17, 17);
    send(&mut ed, 2179, 0, 0); // Paste
    assert_eq!(send(&mut ed, 2006, 0, 0), 21);
    let mut out = [0u8; 32];
    let n = doc_text(&mut ed, &mut out);
    assert_eq!(n, 21);
    assert_eq!(&out[..21], &b"alpha\nbeta\ngamma\nbeta"[..21]);
}

#[test]
fn cut_deletes_and_stores() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2160, 6, 11); // "beta\n"
    send(&mut ed, 2177, 0, 0); // Cut
    assert_eq!(send(&mut ed, 2006, 0, 0), 12, "the line is gone");
    let mut out = [0u8; 24];
    doc_text(&mut ed, &mut out);
    assert_eq!(&out[..12], &b"alpha\ngamma\n"[..12]);
    // Pasting at the start restores it.
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2179, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 17);
    let mut out2 = [0u8; 24];
    doc_text(&mut ed, &mut out2);
    assert_eq!(&out2[..17], &b"beta\nalpha\ngamma\n"[..17]);
}

#[test]
fn clear_deletes_without_store() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2160, 6, 11);
    send(&mut ed, 2180, 0, 0); // Clear
    assert_eq!(send(&mut ed, 2006, 0, 0), 12);
    assert_eq!(send(&mut ed, 2173, 0, 0), 0, "nothing was stored");
}

#[test]
fn copy_range_and_copy_text() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2419, 6, 10); // CopyRange(6, 10) = "beta"
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2179, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 21, "beta pasted at the start");
    send_text(&mut ed, 2420, 3, 0, b"xyz\0"); // CopyText(3, "xyz")
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2179, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 24, "xyz pasted");
}

#[test]
fn copy_allow_line_takes_whole_line_when_empty() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // An empty caret on line 1 (position 7) copies "beta\n" whole.
    send(&mut ed, 2160, 7, 7);
    send(&mut ed, 2519, 0, 0); // CopyAllowLine
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2179, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 22, "the whole line pasted");
    let mut out = [0u8; 32];
    doc_text(&mut ed, &mut out);
    assert_eq!(&out[..9], &b"beta\nalpha"[..9]);
}

#[test]
fn cut_allow_line_removes_the_line() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2160, 7, 7); // caret inside "beta"
    send(&mut ed, 2810, 0, 0); // CutAllowLine
    assert_eq!(send(&mut ed, 2006, 0, 0), 12, "the line removed");
    let mut out = [0u8; 24];
    doc_text(&mut ed, &mut out);
    assert_eq!(&out[..12], &b"alpha\ngamma\n"[..12]);
}

#[test]
fn paste_converts_endings() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // The doc is LF; the clipboard holds CRLF text (CopyText).
    send_text(&mut ed, 2420, 4, 0, b"a\r\nb\0");
    send(&mut ed, 2160, 17, 17);
    send(&mut ed, 2179, 0, 0); // Paste
    assert_eq!(send(&mut ed, 2006, 0, 0), 20, "a\nb -> two LFs");
    let mut out = [0u8; 32];
    let n = doc_text(&mut ed, &mut out);
    assert_eq!(&out[..n as usize], &b"alpha\nbeta\ngamma\na\nb"[..20]);
    assert!(!out[..n as usize].contains(&b'\r'), "CRLF converted to LF");
    // With conversion off the CR bytes survive.
    send_text(&mut ed, 2420, 4, 0, b"a\r\nb\0");
    send(&mut ed, 2467, 0, 0); // SetPasteConvertEndings off
    assert_eq!(send(&mut ed, 2468, 0, 0), 0);
    send(&mut ed, 2160, 20, 20);
    send(&mut ed, 2179, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 24, "the raw CRLF is 4 bytes");
    let mut out2 = [0u8; 40];
    let n2 = doc_text(&mut ed, &mut out2);
    assert!(out2[..n2 as usize].contains(&b'\r'), "raw bytes pasted");
}

#[test]
fn copy_separator_round_trip() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2811, 1, 0, b"|\0"); // SetCopySeparator "|"
    let mut out = [0u8; 4];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2812, 3, 0, &mut io); // GetCopySeparator
    assert_eq!(n, 1);
    assert_eq!(&out[..2], b"|\0");
}
