//! Multiple selections through the `SCI_*SELECTION*` messages: ranges, main
//! index, edit shifts for additional ranges, rotation, and flag storage.

use scintilla_core::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn add_query_and_clear_ranges() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    // SCI_SETSEL collapses to one range: anchor 0, caret 5.
    send(&mut ed, 2160, 0, 5);
    assert_eq!(send(&mut ed, 2570, 0, 0), 1, "GetSelections");
    assert_eq!(send(&mut ed, 2650, 0, 0), 0, "not empty");
    // SCI_ADDSELECTION: caret = wParam, anchor = lParam.
    send(&mut ed, 2573, 11, 6);
    assert_eq!(send(&mut ed, 2570, 0, 0), 2);
    assert_eq!(send(&mut ed, 2575, 0, 0), 1, "AddSelection makes it main");
    assert_eq!(send(&mut ed, 2577, 1, 0), 11, "GetSelectionNCaret");
    assert_eq!(send(&mut ed, 2579, 1, 0), 6, "GetSelectionNAnchor");
    assert_eq!(send(&mut ed, 2585, 1, 0), 6, "GetSelectionNStart");
    assert_eq!(send(&mut ed, 2587, 1, 0), 11, "GetSelectionNEnd");
    assert_eq!(send(&mut ed, 2585, 0, 0), 0);
    assert_eq!(send(&mut ed, 2587, 0, 0), 5);
    // SCI_SETMAINSELECTION returns to the first range.
    send(&mut ed, 2574, 0, 0);
    assert_eq!(send(&mut ed, 2575, 0, 0), 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 5, "caret of the main range");
    // Out-of-bounds SetSelectionN* is ignored.
    send(&mut ed, 2576, 7, 3);
    assert_eq!(send(&mut ed, 2577, 0, 0), 5, "main untouched");
    // SCI_CLEARSELECTIONS collapses to one empty range at 0.
    send(&mut ed, 2571, 0, 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 1);
    assert_eq!(send(&mut ed, 2650, 0, 0), 1, "empty");
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
}

#[test]
fn additional_ranges_follow_edits() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one two three\0");
    send(&mut ed, 2160, 0, 3); // main range
    send(&mut ed, 2573, 12, 8); // additional range over "three"
    // Insert "X" at 4 (between the ranges): the additional range shifts.
    send_text(&mut ed, 2003, 4, 0, b"X\0");
    assert_eq!(send(&mut ed, 2585, 1, 0), 9);
    assert_eq!(send(&mut ed, 2587, 1, 0), 13);
    // Insert INSIDE the additional range: it grows (upstream rule).
    send_text(&mut ed, 2003, 10, 0, b"YY\0");
    assert_eq!(send(&mut ed, 2585, 1, 0), 9);
    assert_eq!(send(&mut ed, 2587, 1, 0), 15);
    // Delete a span overlapping the range start: clamped (upstream rule).
    send(&mut ed, 2190, 8, 0); // SetTargetStart 8
    send(&mut ed, 2192, 12, 0); // SetTargetEnd 12
    send_text(&mut ed, 2194, 0, 0, b"\0"); // ReplaceTarget with nothing
    assert_eq!(
        send(&mut ed, 2585, 1, 0),
        8,
        "start clamped to the delete start"
    );
    assert_eq!(send(&mut ed, 2587, 1, 0), 11);
}

#[test]
fn rotate_swap_and_flags() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a b c\0");
    send(&mut ed, 2160, 0, 1);
    send(&mut ed, 2573, 4, 2);
    send(&mut ed, 2573, 5, 5);
    // SCI_ROTATESELECTION cycles the main index.
    send(&mut ed, 2574, 2, 0); // SetMainSelection 2
    send(&mut ed, 2606, 0, 0); // RotateSelection -> wraps to 0
    assert_eq!(send(&mut ed, 2575, 0, 0), 0);
    // SCI_SWAPMAINANCHORCARET swaps the main range's ends: the old anchor
    // (0) becomes the caret.
    send(&mut ed, 2607, 0, 0);
    assert_eq!(send(&mut ed, 2577, 0, 0), 0);
    assert_eq!(send(&mut ed, 2579, 0, 0), 1);
    // Flags roundtrip with upstream defaults.
    assert_eq!(send(&mut ed, 2564, 0, 0), 0, "GetMultipleSelection");
    send(&mut ed, 2563, 1, 0);
    assert_eq!(send(&mut ed, 2564, 0, 0), 1);
    assert_eq!(send(&mut ed, 2566, 0, 0), 0, "GetAdditionalSelectionTyping");
    send(&mut ed, 2565, 1, 0);
    assert_eq!(send(&mut ed, 2566, 0, 0), 1);
    send(&mut ed, 2614, 1, 0); // SetMultiPaste Each
    assert_eq!(send(&mut ed, 2615, 0, 0), 1);
    send(&mut ed, 2596, 2, 0); // SetVirtualSpaceOptions
    assert_eq!(send(&mut ed, 2597, 0, 0), 2);
    send(&mut ed, 2598, 4, 0); // SetRectangularSelectionModifier
    assert_eq!(send(&mut ed, 2599, 0, 0), 4);
    // Virtual space positions are always zero.
    assert_eq!(send(&mut ed, 2581, 0, 0), 0);
    assert_eq!(send(&mut ed, 2583, 0, 0), 0);
    send(&mut ed, 2580, 0, 3); // SetSelectionNCaretVirtualSpace ignored
    assert_eq!(send(&mut ed, 2581, 0, 0), 0);
}
