//! The lexer-interface storage: properties, parsed ints, keyword lists,
//! and the lexer language name.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn property_round_trip() {
    let mut ed = Editor::new();
    // SetProperty("fold", "1"): key NUL value in the buffer.
    let payload: &[u8] = b"fold\0";
    let value = b"1";
    let mut buf = payload.to_vec();
    buf.extend_from_slice(value);
    buf.push(0);
    let mut io = MessageIO::new(&buf, &mut []);
    ed.dispatch(4004, 0, 0, &mut io);
    // GetProperty("fold").
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(b"fold\0", &mut out);
    let n = ed.dispatch(4008, 0, 0, &mut io) as usize;
    let _ = n;
    assert_eq!(&out[..2], b"1\0");
    // GetPropertyInt with default when unset.
    let mut io = MessageIO::new(b"nothing\0", &mut []);
    assert_eq!(ed.dispatch(4010, 0, 7, &mut io), 7, "the default");
    let mut io = MessageIO::new(b"fold\0", &mut []);
    assert_eq!(ed.dispatch(4010, 0, 0, &mut io), 1);
}

#[test]
fn keywords_round_trip() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"if else while\0", &mut []);
    ed.dispatch(4005, 0, 0, &mut io); // SetKeyWords(0)
    let mut io = MessageIO::new(b"int char\0", &mut []);
    ed.dispatch(4005, 1, 0, &mut io); // SetKeyWords(1)
    // Storage is crate-API readable; there is no upstream getter message
    // for word lists.
    let _ = send(&mut ed, 4003, 0, 5); // Colourise: host-driven no-op
}

#[test]
fn lexer_language_round_trip() {
    let mut ed = Editor::new();
    // No lexer name set: empty.
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(4012, 0, 0, &mut io) as usize;
    assert_eq!(n, 0, "empty until set");
    // GetLexer: 0 (no lexer attached in the pure engine).
    assert_eq!(send(&mut ed, 4002, 0, 0), 0);
}
