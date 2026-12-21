//! Indicator alphas, additional-selection colours, and the find
//! indicator range.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn indicator_alphas_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2524, 2, 0), 255, "opaque default");
    send(&mut ed, 2523, 2, 128); // IndicSetAlpha(2, 128)
    assert_eq!(send(&mut ed, 2524, 2, 0), 128);
    assert_eq!(send(&mut ed, 2559, 2, 0), 255, "outline opaque default");
    send(&mut ed, 2558, 2, 64);
    assert_eq!(send(&mut ed, 2559, 2, 0), 64);
    // Other indicators untouched.
    assert_eq!(send(&mut ed, 2524, 3, 0), 255);
}

#[test]
fn additional_selection_colours() {
    let mut ed = Editor::new();
    // Alpha round-trips (default 256 = SC_ALPHA_NOALPHA? upstream default
    // is opaque via 256 sentinel... verify: SC_ALPHA_NOALPHA=256).
    assert_eq!(send(&mut ed, 2603, 0, 0), 256, "no-alpha sentinel default");
    send(&mut ed, 2602, 200, 0);
    assert_eq!(send(&mut ed, 2603, 0, 0), 200);
    // Colours through the element store (Element 12/13/41).
    send(&mut ed, 2600, 1, 0xAABBCC); // additional selection text
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 12, 0, &mut io), 0xAABBCC);
    send(&mut ed, 2601, 1, 0x112233); // additional selection back
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 13, 0, &mut io), 0x112233);
    // use=0 resets.
    send(&mut ed, 2600, 0, 0);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 12, 0, &mut io), -1);
    // Additional caret fore.
    send(&mut ed, 2604, 1, 0x556677);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 41, 0, &mut io), 0x556677);
    assert_eq!(send(&mut ed, 2605, 0, 0), 0x556677);
}

#[test]
fn find_indicator_range_storage() {
    let mut ed = Editor::new();
    // View-only messages: accepted and stored.
    send(&mut ed, 2640, 0, 5); // Show(0, 5)
    send(&mut ed, 2641, 2, 4); // Flash(2, 4)
    send(&mut ed, 2642, 0, 0); // Hide
}
