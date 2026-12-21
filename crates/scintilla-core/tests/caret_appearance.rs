//! Caret and selection appearance messages: colours through the element
//! store, alpha, EOL-filled, caret line, layers, sticky, width, style,
//! blink, and SetEmptySelection.

use scintilla_core::element::ELEMENT_CARET;
use scintilla_core::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn selection_colours_through_elements() {
    let mut ed = Editor::new();
    // SetSelBack(use=1, colour): stored in the element map.
    send(&mut ed, 2068, 1, 0x123456);
    let mut io = MessageIO::new(&[], &mut []);
    // Direct element read (SCI_GETELEMENTCOLOUR = 2754, Element 11).
    let r = ed.dispatch(2754, 11, 0, &mut io);
    assert_eq!(r, 0x123456);
    // SetSelBack(0): resets.
    send(&mut ed, 2068, 0, 0);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 11, 0, &mut io), -1);
    // SetSelFore uses lParam as the colour too.
    send(&mut ed, 2067, 1, 0xAABBCC);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 10, 0, &mut io), 0xAABBCC);
}

#[test]
fn sel_alpha_and_eol_filled() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2477, 0, 0), 256, "SC_ALPHA_NOALPHA default");
    send(&mut ed, 2478, 0, 128);
    assert_eq!(send(&mut ed, 2477, 0, 0), 128);
    assert_eq!(send(&mut ed, 2479, 0, 0), 0);
    send(&mut ed, 2480, 1, 0);
    assert_eq!(send(&mut ed, 2479, 0, 0), 1);
}

#[test]
fn caret_colour_period_width_style() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2138, 0, 0), 0, "unset caret colour default");
    send(&mut ed, 2069, 0x00FF00, 0); // SetCaretFore
    assert_eq!(send(&mut ed, 2138, 0, 0), 0x00FF00);
    assert_eq!(send(&mut ed, 2075, 0, 0), 500, "the default blink period");
    send(&mut ed, 2076, 250, 0);
    assert_eq!(send(&mut ed, 2075, 0, 0), 250);
    send(&mut ed, 2076, 0, 0);
    assert_eq!(send(&mut ed, 2075, 0, 0), 0, "blinking off");
    assert_eq!(send(&mut ed, 2189, 0, 0), 1, "the default width");
    send(&mut ed, 2188, 3, 0);
    assert_eq!(send(&mut ed, 2189, 0, 0), 3);
    send(&mut ed, 2188, 99, 0);
    assert_eq!(send(&mut ed, 2189, 0, 0), 20, "clamped to 20");
    send(&mut ed, 2188, 0, 0);
    assert_eq!(send(&mut ed, 2189, 0, 0), 0);
    assert_eq!(send(&mut ed, 2513, 0, 0), 1, "CaretStyle::Line default");
    send(&mut ed, 2512, 2, 0); // Block
    assert_eq!(send(&mut ed, 2513, 0, 0), 2);
    send(&mut ed, 2512, 0x1000, 0); // invalid: falls back to Line
    assert_eq!(send(&mut ed, 2513, 0, 0), 1);
    // Blink flag.
    assert_eq!(send(&mut ed, 2767, 0, 0), 1, "blinking on by default");
    send(&mut ed, 2766, 0, 0);
    assert_eq!(send(&mut ed, 2767, 0, 0), 0);
}

#[test]
fn caret_line_appearance() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2095, 0, 0), 0, "hidden by default");
    send(&mut ed, 2096, 1, 0);
    assert_eq!(send(&mut ed, 2095, 0, 0), 1);
    send(&mut ed, 2098, 0x00FFFF, 0); // SetCaretLineBack
    assert_eq!(send(&mut ed, 2097, 0, 0), 0x00FFFF);
    send(&mut ed, 2705, 2, 0); // SetCaretLineFrame
    assert_eq!(send(&mut ed, 2704, 0, 0), 2);
    send(&mut ed, 2765, 2, 0); // SetCaretLineLayer over text
    assert_eq!(send(&mut ed, 2764, 0, 0), 2);
    send(&mut ed, 2774, 1, 0); // highlight subline only
    assert_eq!(send(&mut ed, 2773, 0, 0), 1);
}

#[test]
fn caret_sticky_clamps() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2457, 0, 0), 0, "CaretSticky::Off default");
    send(&mut ed, 2458, 2, 0); // WhiteSpace
    assert_eq!(send(&mut ed, 2457, 0, 0), 2);
    send(&mut ed, 2458, 5, 0); // out of range: ignored
    assert_eq!(send(&mut ed, 2457, 0, 0), 2);
}

#[test]
fn set_empty_selection_moves_caret() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"hello\0", &mut []);
    ed.dispatch(2003, 0, 0, &mut io); // InsertText "hello"
    send(&mut ed, 2556, 3, 0); // SetEmptySelection(3)
    assert_eq!(
        send(&mut ed, 2143, 0, 0),
        3,
        "GetSelectionStart follows the caret"
    );
    assert_eq!(send(&mut ed, 2143, 0, 0), 3, "GetSelEnd");
    // Out-of-range positions clamp.
    send(&mut ed, 2556, 99, 0);
    assert_eq!(send(&mut ed, 2143, 0, 0), 5, "clamped to the document end");
}

#[test]
fn selection_layer_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2762, 0, 0), 0);
    send(&mut ed, 2763, 1, 0); // under text
    assert_eq!(send(&mut ed, 2762, 0, 0), 1);
}

#[test]
fn element_store_semantics() {
    let mut ed = Editor::new();
    // SetElementColour(40 Caret) = 2753.
    send(&mut ed, 2753, 40, 0x11223344);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 40, 0, &mut io), 0x11223344);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2756, 40, 0, &mut io), 1, "GetElementIsSet");
    send(&mut ed, 2755, 40, 0); // ResetElementColour
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2756, 40, 0, &mut io), 0);
    let _ = ELEMENT_CARET;
}
