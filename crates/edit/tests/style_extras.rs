//! Style extras: visibility, changeability, stretch, character set, and
//! the invisible representation.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn visible_and_changeable_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2491, 3, 0), 1, "visible by default");
    send(&mut ed, 2074, 3, 0); // hide style 3
    assert_eq!(send(&mut ed, 2491, 3, 0), 0);
    assert_eq!(send(&mut ed, 2492, 3, 0), 1, "changeable by default");
    send(&mut ed, 2099, 3, 0);
    assert_eq!(send(&mut ed, 2492, 3, 0), 0);
    // Other styles untouched.
    assert_eq!(send(&mut ed, 2491, 4, 0), 1);
    assert_eq!(send(&mut ed, 2492, 4, 0), 1);
}

#[test]
fn stretch_and_charset() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2259, 2, 0), 0, "default stretch");
    send(&mut ed, 2258, 2, 5); // condensed
    assert_eq!(send(&mut ed, 2259, 2, 0), 5);
    assert_eq!(send(&mut ed, 2490, 2, 0), 0, "charset 0 default");
    // SetCharacterSet (2066) then read it back.
    send(&mut ed, 2066, 2, 204); // SC_CHARSET_SHIFTJIS
    assert_eq!(send(&mut ed, 2490, 2, 0), 204);
}

#[test]
fn invisible_representation() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"...\0", &mut []);
    ed.dispatch(2256, 7, 0, &mut io); // set on style 7
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2257, 7, 0, &mut io) as usize;
    assert_eq!(&out[..n], b"...");
    // Style 8 still empty.
    let mut out = [0u8; 4];
    let mut io = MessageIO::new(&[], &mut out);
    assert_eq!(ed.dispatch(2257, 8, 0, &mut io), 0);
}
