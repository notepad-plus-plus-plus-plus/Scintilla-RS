//! Word-wrap state and fold-margin colours: the wrap family stores the
//! layout state the future renderer reads; fold margin colours use the
//! upstream OptionalColour convention (use=0 resets).

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn wrap_mode_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2269, 0, 0), 0, "SC_WRAP_NONE default");
    send(&mut ed, 2268, 1, 0); // SC_WRAP_WORD
    assert_eq!(send(&mut ed, 2269, 0, 0), 1);
    send(&mut ed, 2268, 2, 0); // SC_WRAP_CHAR
    assert_eq!(send(&mut ed, 2269, 0, 0), 2);
    send(&mut ed, 2268, 3, 0); // SC_WRAP_WHITESPACE
    assert_eq!(send(&mut ed, 2269, 0, 0), 3);
}

#[test]
fn wrap_indent_modes_and_flags() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2473, 0, 0), 0, "fixed indent default");
    send(&mut ed, 2472, 1, 0); // same as indent
    assert_eq!(send(&mut ed, 2473, 0, 0), 1);
    assert_eq!(send(&mut ed, 2465, 0, 0), 4, "the upstream default");
    send(&mut ed, 2464, 8, 0);
    assert_eq!(send(&mut ed, 2465, 0, 0), 8);
    assert_eq!(send(&mut ed, 2461, 0, 0), 0);
    send(&mut ed, 2460, 0x3, 0); // end + start markers
    assert_eq!(send(&mut ed, 2461, 0, 0), 0x3);
    assert_eq!(send(&mut ed, 2463, 0, 0), 0);
    send(&mut ed, 2462, 0x1, 0); // by text
    assert_eq!(send(&mut ed, 2463, 0, 0), 0x1);
}

#[test]
fn fold_margin_colours_optional_convention() {
    let mut ed = Editor::new();
    // Storage-only messages: no upstream getters. Set with use=1, reset
    // with use=0; repeated sets overwrite.
    send(&mut ed, 2290, 1, 0x334455);
    send(&mut ed, 2291, 1, 0x667788);
    send(&mut ed, 2290, 0, 0); // reset the low colour
    send(&mut ed, 2290, 1, 0x99AABB); // set again
}
