//! Undo, target, and selection extras: target range + text, the line
//! selection portions, SetSelection, search anchor, AddUndoAction, and
//! the stored policy pairs.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn setup(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(2181, 0, 0, &mut io);
}

#[test]
fn target_range_and_text() {
    let mut ed = Editor::new();
    setup(&mut ed, b"hello world");
    // SetTargetRange(6, 11) then GetTargetText.
    send(&mut ed, 2686, 6, 11);
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2687, 0, 0, &mut io) as usize;
    assert_eq!(&out[..n], b"world");
    // Target start/end getters agree.
    assert_eq!(send(&mut ed, 2191, 0, 0), 6, "GetTargetStart");
    assert_eq!(send(&mut ed, 2193, 0, 0), 11, "GetTargetEnd");
    // Reversed range still reads correctly.
    send(&mut ed, 2686, 11, 6);
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2687, 0, 0, &mut io) as usize;
    assert_eq!(&out[..n], b"world", "ordered read");
}

#[test]
fn line_selection_portions() {
    let mut ed = Editor::new();
    setup(&mut ed, b"aaa\nbbb\nccc");
    // Select "bb" on line 1 (positions 4..6).
    send(&mut ed, 2160, 6, 4); // SetSel(caret 6, anchor 4)
    assert_eq!(send(&mut ed, 2424, 1, 0), 4, "portion start");
    assert_eq!(send(&mut ed, 2425, 1, 0), 6, "portion end");
    // Clipped to the line bounds: the selection extends past the line.
    send(&mut ed, 2160, 8, 4);
    assert_eq!(send(&mut ed, 2425, 1, 0), 7, "end clipped to the line end");
    // A line with no selection: -1.
    assert_eq!(send(&mut ed, 2424, 2, 0), -1);
    assert_eq!(send(&mut ed, 2425, 0, 0), -1);
}

#[test]
fn set_selection_and_mode() {
    let mut ed = Editor::new();
    setup(&mut ed, b"abcdef");
    // SetSelection(caret, anchor): both set explicitly.
    send(&mut ed, 2572, 5, 2);
    assert_eq!(send(&mut ed, 2008, 0, 0), 5, "caret");
    assert_eq!(send(&mut ed, 2009, 0, 0), 2, "anchor");
    // ChangeSelectionMode: only the mode flips.
    send(&mut ed, 2659, 1, 0); // rectangle
    assert_eq!(send(&mut ed, 2372, 0, 0), 1, "rectangle now");
    assert_eq!(send(&mut ed, 2008, 0, 0), 5, "caret unchanged");
    assert_eq!(send(&mut ed, 2009, 0, 0), 2, "anchor unchanged");
}

#[test]
fn search_anchor_and_move_extends() {
    let mut ed = Editor::new();
    setup(&mut ed, b"cat cat cat");
    // Put the caret at 4 and anchor there.
    send(&mut ed, 2160, 4, 4);
    send(&mut ed, 2366, 0, 0); // SearchAnchor
    // SearchNext from the anchor finds the next "cat" at 4.
    let mut io = MessageIO::new(b"cat\0", &mut []);
    assert_eq!(ed.dispatch(2367, 0, 0, &mut io), 4);
    // MoveExtendsSelection round-trips.
    assert_eq!(send(&mut ed, 2706, 0, 0), 0);
    send(&mut ed, 2719, 1, 0);
    assert_eq!(send(&mut ed, 2706, 0, 0), 1);
}

#[test]
fn add_undo_action_round_trips_through_undo() {
    let mut ed = Editor::new();
    // SetText resets undo history; build the doc with AddText so the
    // insert is a real undoable step.
    let mut io = MessageIO::new(b"ab\0", &mut []);
    ed.dispatch(2001, 2, 0, &mut io);
    let mut io = MessageIO::new(b"c\0", &mut []);
    ed.dispatch(2003, 2, 0, &mut io);
    assert_eq!(send(&mut ed, 2174, 0, 0), 1, "steps are undoable");
    send(&mut ed, 2560, 3, 1); // AddUndoAction(pos 3, MayCoalesce)
    // First undo consumes the container action only: text unchanged.
    send(&mut ed, 2176, 0, 0); // Undo
    assert_eq!(send(&mut ed, 2006, 0, 0), 3, "text still there");
    // The AddText and the adjacent InsertText coalesced into one insert
    // step (upstream MayCoalesce), so the next undo removes all of it.
    send(&mut ed, 2176, 0, 0); // Undo again
    assert_eq!(send(&mut ed, 2006, 0, 0), 0, "coalesced insert reverted");
    // Redo: the coalescable container is skipped and the insert is
    // restored in one action (upstream coalesces MayCoalesce containers
    // with the following redo).
    send(&mut ed, 2011, 1, 0); // Redo
    assert_eq!(send(&mut ed, 2006, 0, 0), 3, "insert redone");
}

#[test]
fn policies_sticky_encode_and_pointer_stubs() {
    let mut ed = Editor::new();
    send(&mut ed, 2402, 1, 5); // SetXCaretPolicy
    send(&mut ed, 2403, 2, 6); // SetYCaretPolicy
    send(&mut ed, 2394, 3, 7); // SetVisiblePolicy
    // Caret sticky toggles Off <-> On.
    assert_eq!(send(&mut ed, 2457, 0, 0), 0, "Off by default");
    send(&mut ed, 2459, 0, 0); // toggle
    assert_eq!(send(&mut ed, 2457, 0, 0), 1, "GetCaretSticky now On");
    send(&mut ed, 2459, 0, 0); // toggle back
    assert_eq!(send(&mut ed, 2457, 0, 0), 0, "Off again");
    // SetLengthForEncode clamps.
    send(&mut ed, 2448, 9999, 0);
    // Pointer messages are 0 in the safe engine.
    send(&mut ed, 2520, 0, 0);
    send(&mut ed, 2643, 0, 4);
    // The doc in this test is empty (len 0): gap position 0.
    assert_eq!(send(&mut ed, 2644, 0, 0), 0, "gap at doc end");
    // Extended styles: no-op passthroughs.
    send(&mut ed, 2552, 0, 0);
    send(&mut ed, 2553, 10, 0);
}

#[test]
fn margin_style_getter_and_clear_all() {
    let mut ed = Editor::new();
    setup(&mut ed, b"x\ny");
    // No margin text: style 0.
    assert_eq!(send(&mut ed, 2533, 0, 0), 0);
    let mut io = MessageIO::new(b"L1\0", &mut []);
    ed.dispatch(2530, 0, 0, &mut io); // MarginSetText(0)
    send(&mut ed, 2532, 0, 5); // MarginSetStyle(0, 5)
    assert_eq!(send(&mut ed, 2533, 0, 0), 5);
    // ClearAll wipes the text.
    send(&mut ed, 2536, 0, 0);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2531, 0, 0, &mut io), 0, "text gone");
}
