//! The final state surface: mod-event mask getter, caret-line alpha and
//! always-visible, line-end types active, character-category
//! optimization, tab minimum width, the SCI_NULL message, and the
//! pointer stubs.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn mod_event_mask_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2378, 0, 0), 0x7FFFFF, "default: EventMaskAll");
    send(&mut ed, 2359, 0x7, 0); // SetModEventMask
    assert_eq!(send(&mut ed, 2378, 0, 0), 0x7);
}

#[test]
fn caret_line_alpha_and_always() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2471, 0, 0), 256, "SC_ALPHA_NOALPHA default");
    send(&mut ed, 2470, 128, 0);
    assert_eq!(send(&mut ed, 2471, 0, 0), 128);
    // NoAlpha flips the layer to base; SC_ALPHA_OPAQUE keeps it over text.
    send(&mut ed, 2470, 256, 0);
    assert_eq!(send(&mut ed, 2764, 0, 0), 0, "NoAlpha -> base layer");
    send(&mut ed, 2470, 255, 0);
    assert_eq!(send(&mut ed, 2764, 0, 0), 1, "opaque -> over text");
    assert_eq!(send(&mut ed, 2654, 0, 0), 0, "not always by default");
    send(&mut ed, 2655, 1, 0);
    assert_eq!(send(&mut ed, 2654, 0, 0), 1);
}

#[test]
fn line_end_types_and_category_optimization() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2658, 0, 0), 0, "none active by default");
    // Allow line-end types (bit 1 = UTF-16) then read them back active.
    send(&mut ed, 2656, 2, 0); // SetLineEndTypesAllowed
    assert_eq!(send(&mut ed, 2658, 0, 0), 2);
    assert_eq!(send(&mut ed, 2721, 0, 0), 0);
    send(&mut ed, 2720, 8000, 0);
    assert_eq!(send(&mut ed, 2721, 0, 0), 8000);
}

#[test]
fn tab_minimum_width_and_misc() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2725, 0, 0), 0);
    send(&mut ed, 2724, 12, 0);
    assert_eq!(send(&mut ed, 2725, 0, 0), 12);
    // SCI_NULL (2172): the documented no-op message.
    assert_eq!(send(&mut ed, 2172, 0, 0), 0);
    // ChooseCaretX: accepted no-op (the view owns the sticky x).
    send(&mut ed, 2399, 0, 0);
    // GetDocPointer: 0 across the boundary.
    assert_eq!(send(&mut ed, 2357, 0, 0), 0);
    // ChangeLexerState: accepted, nothing to restyle headless.
    send(&mut ed, 2617, 0, 12);
}
