//! Mouse state flags and the multi-selection extras: DropSelectionN
//! keeps at least one selection, SelectionIsRectangle reads the mode,
//! and the mouse/drag-drop/dwell/caret-visibility flags round-trip.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn mouse_flags_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2385, 0, 0), 1, "captures on by default");
    send(&mut ed, 2384, 0, 0);
    assert_eq!(send(&mut ed, 2385, 0, 0), 0);
    assert_eq!(send(&mut ed, 2265, 0, 0), 0, "no dwell by default");
    send(&mut ed, 2264, 250, 0); // SetMouseDwellTime(250)
    assert_eq!(send(&mut ed, 2265, 0, 0), 250);
    assert_eq!(send(&mut ed, 2669, 0, 0), 0, "rect switch off");
    send(&mut ed, 2668, 1, 0);
    assert_eq!(send(&mut ed, 2669, 0, 0), 1);
    assert_eq!(send(&mut ed, 2818, 0, 0), 1, "drag-drop on by default");
    send(&mut ed, 2819, 0, 0);
    assert_eq!(send(&mut ed, 2818, 0, 0), 0);
}

#[test]
fn additional_carets_flags() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2568, 0, 0), 1, "blink on by default");
    send(&mut ed, 2567, 0, 0);
    assert_eq!(send(&mut ed, 2568, 0, 0), 0);
    assert_eq!(send(&mut ed, 2609, 0, 0), 1, "visible by default");
    send(&mut ed, 2608, 0, 0);
    assert_eq!(send(&mut ed, 2609, 0, 0), 0);
}

#[test]
fn drop_selection_keeps_at_least_one() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one two three\0"); // SetText
    // Stream mode: not a rectangle.
    assert_eq!(send(&mut ed, 2372, 0, 0), 0);
    // Two selections: AddSelection(caret 4, anchor 7) makes a second.
    send(&mut ed, 2573, 4, 7); // AddSelection
    assert_eq!(send(&mut ed, 2570, 0, 0), 2, "GetSelections");
    // Dropping index 0 moves the main selection.
    send(&mut ed, 2671, 0, 0); // DropSelectionN(0)
    assert_eq!(send(&mut ed, 2570, 0, 0), 1);
    // Dropping again cannot remove the last selection.
    send(&mut ed, 2671, 0, 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 1, "the last one stays");
    // Out-of-range drops are no-ops.
    send(&mut ed, 2671, 9, 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 1);
}

#[test]
fn selection_is_rectangle_follows_mode() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"ab\ncd\n\0");
    assert_eq!(send(&mut ed, 2372, 0, 0), 0);
    send(&mut ed, 2422, 1, 0); // SetSelectionMode(SC_SEL_RECTANGLE)
    assert_eq!(send(&mut ed, 2372, 0, 0), 1, "rectangle mode now");
    send(&mut ed, 2422, 0, 0); // back to stream
    assert_eq!(send(&mut ed, 2372, 0, 0), 0);
}
