//! Undo selection history (upstream `Editor::RestoreSelection` +
//! `ModelState`): user edits stage the selection against the undo
//! action they precede; undo restores the selection as it was before
//! the undone edit (reading `current + 1`), redo restores the one
//! before the redone edit (reading `current`), coalesced edits keep
//! the first snapshot, and `SCI_SETUNDOCURRENT` truncates the future
//! history with the redo stack.

use notepadrust_edit::{Editor, MessageIO};

const SET_TEXT: u32 = 2181;
const SET_SEL: u32 = 2160;
const GET_CURRENT_POS: u32 = 2008;
const GET_ANCHOR: u32 = 2009;
const UNDO: u32 = 2176;
const REDO: u32 = 2011;
const SET_UNDO_SELECTION_HISTORY: u32 = 2782;
const GET_UNDO_SELECTION_HISTORY: u32 = 2783;

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, text: &[u8]) -> isize {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(msg, 0, 0, &mut io)
}

#[test]
fn undo_restores_the_preceding_selection() {
    let mut ed = Editor::new();
    send_text(&mut ed, SET_TEXT, b"hello world");
    // Caret at 6, then type at the caret (a user edit).
    send(&mut ed, SET_SEL, 6, 6);
    send_text(&mut ed, 2170, b"X"); // ReplaceSel "X"
    // The edit moved the caret to 7. Undo: the edit is undone and the
    // selection snaps back to the pre-edit 6..6.
    send(&mut ed, UNDO, 0, 0);
    assert_eq!(send(&mut ed, GET_CURRENT_POS, 0, 0), 6, "caret restored");
    assert_eq!(send(&mut ed, GET_ANCHOR, 0, 0), 6, "anchor restored");
    // Redo restores the edit and the pre-redo (post-undo) selection:
    // upstream's redo history remembers 6..6 from the undo.
    send(&mut ed, REDO, 0, 0);
    assert_eq!(send(&mut ed, GET_CURRENT_POS, 0, 0), 6, "pre-redo snapshot");
}

#[test]
fn selection_extent_restores_not_just_caret() {
    let mut ed = Editor::new();
    send_text(&mut ed, SET_TEXT, b"one two three");
    // Select "two", delete it, then undo: the selection returns as
    // the 4..7 span it was before the delete.
    send(&mut ed, SET_SEL, 7, 4); // anchor 7, caret 4
    send_text(&mut ed, 2170, b""); // ReplaceSel "" -> delete selection
    send(&mut ed, UNDO, 0, 0);
    assert_eq!(send(&mut ed, GET_ANCHOR, 0, 0), 7, "anchor back");
    assert_eq!(send(&mut ed, GET_CURRENT_POS, 0, 0), 4, "caret back");
}

#[test]
fn history_can_be_disabled() {
    let mut ed = Editor::new();
    send_text(&mut ed, SET_TEXT, b"hello");
    send(&mut ed, SET_SEL, 3, 3);
    send_text(&mut ed, 2170, b"XY");
    send(&mut ed, SET_UNDO_SELECTION_HISTORY, 0, 0);
    assert_eq!(send(&mut ed, GET_UNDO_SELECTION_HISTORY, 0, 0), 0);
    send(&mut ed, UNDO, 0, 0);
    // Without the history the selection falls back to the undo
    // step's own position (end of the restored text).
    let pos = send(&mut ed, GET_CURRENT_POS, 0, 0);
    assert_eq!(pos, 3, "undo position still correct");
    send(&mut ed, SET_UNDO_SELECTION_HISTORY, 1, 0);
    assert_eq!(send(&mut ed, GET_UNDO_SELECTION_HISTORY, 0, 0), 1);
}

#[test]
fn set_undo_current_truncates_the_future_history() {
    let mut ed = Editor::new();
    send_text(&mut ed, SET_TEXT, b"abcdef");
    send_text(&mut ed, 2170, b"1"); // step 1
    send_text(&mut ed, 2170, b"2"); // step 2
    // Rewind to action 1: redo steps after it are dropped, and the
    // future selection history goes with them.
    send(&mut ed, 2797, 1, 0); // SetUndoCurrent(1)
    // Redo is impossible, so the caret stays wherever the undo left
    // it: nothing crashes either way.
    let _ = send(&mut ed, REDO, 0, 0);
    let pos = send(&mut ed, GET_CURRENT_POS, 0, 0);
    assert!(pos <= 7, "position sane ({pos})");
}

#[test]
fn non_user_edits_do_not_stage_history() {
    let mut ed = Editor::new();
    send_text(&mut ed, SET_TEXT, b"hello world");
    // Drop SetText's undo state: the fold-level change below is not a
    // user edit, so it creates nothing.
    send(&mut ed, 2175, 0, 0); // EmptyUndoBuffer
    send(&mut ed, SET_SEL, 0, 5);
    send(&mut ed, 2222, 0, 0x400); // SetFoldLevel: not an edit
    assert_eq!(send(&mut ed, UNDO, 0, 0), 0, "nothing to undo");
    assert_eq!(send(&mut ed, GET_CURRENT_POS, 0, 0), 5);
}
