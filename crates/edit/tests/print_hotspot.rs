//! Print parameters and hotspot appearance: print wrap mode clamp,
//! hotspot underline/single-line flags, and the hotspot colours through
//! the element store.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn print_wrap_mode_clamps_to_word_or_none() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2407, 0, 0), 0, "no wrap by default");
    send(&mut ed, 2406, 1, 0); // SC_WRAP_WORD -> Word
    assert_eq!(send(&mut ed, 2407, 0, 0), 1);
    // Anything else clamps to None (upstream maps only Wrap::Word).
    send(&mut ed, 2406, 2, 0); // SC_WRAP_CHAR
    assert_eq!(send(&mut ed, 2407, 0, 0), 0, "clamped to None");
    send(&mut ed, 2406, 1, 0);
    send(&mut ed, 2406, 3, 0); // SC_WRAP_WHITESPACE
    assert_eq!(send(&mut ed, 2407, 0, 0), 0);
}

#[test]
fn hotspot_flags() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2496, 0, 0), 1, "underline on by default");
    send(&mut ed, 2412, 0, 0);
    assert_eq!(send(&mut ed, 2496, 0, 0), 0);
    assert_eq!(send(&mut ed, 2497, 0, 0), 1, "single line by default");
    send(&mut ed, 2421, 0, 0);
    assert_eq!(send(&mut ed, 2497, 0, 0), 0);
}

#[test]
fn hotspot_colours_via_elements() {
    let mut ed = Editor::new();
    // Set(use=1, colour).
    send(&mut ed, 2410, 1, 0x112233);
    assert_eq!(send(&mut ed, 2494, 0, 0), 0x112233);
    send(&mut ed, 2411, 1, 0x445566);
    assert_eq!(send(&mut ed, 2495, 0, 0), 0x445566);
    // use=0 resets to the platform default (0 here).
    send(&mut ed, 2410, 0, 0);
    assert_eq!(send(&mut ed, 2494, 0, 0), 0);
    // The element store sees the same entries (Element 70/71).
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 70, 0, &mut io), -1, "reset clears");
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 71, 0, &mut io), 0x445566);
}
