//! Change history through `SCI_SETCHANGEHISTORY` / `SCI_GETCHANGEHISTORY`:
//! per-line marker bits track edits, the save point, and undo/redo.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// Marker bit shifts (upstream `MarkerOutline` 21..=24); for insert editions
/// and deletion flags alike, since bit_for(edition) == 1 << (edition-1).
const REVERTED_TO_ORIGIN: u32 = 1 << 21;
const SAVED: u32 = 1 << 22;
const MODIFIED: u32 = 1 << 23;
const REVERTED_TO_CHANGE: u32 = 1 << 24;

fn enable(editor: &mut Editor) {
    send(editor, 2780, 1, 0); // SCI_SETCHANGEHISTORY Enabled
}

fn marks(editor: &Editor, line: usize) -> u32 {
    editor.document().change_history_marks(line)
}

#[test]
fn edits_show_modified_then_saved() {
    let mut ed = Editor::new();
    enable(&mut ed);
    assert_eq!(send(&mut ed, 2781, 0, 0), 1, "GetChangeHistory");
    // SetText replaces everything wholesale and resets history: no marks.
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\n\0");
    assert_eq!(marks(&ed, 0), 0);
    assert_eq!(marks(&ed, 1), 0);
    // A real edit marks its line modified.
    send_text(&mut ed, 2003, 10, 0, b"x\0"); // InsertText inside line 1
    assert_eq!(marks(&ed, 0), 0, "untouched line stays unmarked");
    assert_eq!(marks(&ed, 1), MODIFIED);
    // The save point converts modified to saved.
    send(&mut ed, 2014, 0, 0); // SCI_SETSAVEPOINT
    assert_eq!(marks(&ed, 0), 0);
    assert_eq!(marks(&ed, 1), SAVED);
    // A further edit is modified again.
    send_text(&mut ed, 2003, 11, 0, b"y\0");
    assert_eq!(marks(&ed, 1) & MODIFIED, MODIFIED);
}

#[test]
fn undo_of_an_insert_shows_reverted_to_origin() {
    let mut ed = Editor::new();
    enable(&mut ed);
    send_text(&mut ed, 2181, 0, 0, b"alpha\n\0");
    send_text(&mut ed, 2003, 0, 0, b"X\0"); // InsertText "X" at the top
    assert_eq!(marks(&ed, 0), MODIFIED);
    send(&mut ed, 2176, 0, 0); // SCI_UNDO removes the "X"
    // The reverted insertion leaves a reverted-to-origin deletion marker at
    // the line start.
    assert_eq!(marks(&ed, 0), REVERTED_TO_ORIGIN);
    // Redo re-inserts it as modified and clears the marker.
    send(&mut ed, 2011, 0, 0); // SCI_REDO
    assert_eq!(marks(&ed, 0), MODIFIED);
}

#[test]
fn undoing_a_deletion_restores_history() {
    let mut ed = Editor::new();
    enable(&mut ed);
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\ngamma\0");
    // Delete "beta\n" (bytes 6..11) and undo it.
    send(&mut ed, 2160, 6, 11); // SetSel over "beta\n"
    send_text(&mut ed, 2170, 0, 0, b"\0"); // ReplaceSel with nothing
    // The deletion marker lands on the line that now starts there.
    assert_eq!(marks(&ed, 1), MODIFIED, "line 1 starts at the deletion");
    send(&mut ed, 2176, 0, 0); // SCI_UNDO restores "beta\n"
    // The restored text had no prior edition (SetText cleared history), so
    // it shows reverted-to-origin.
    assert_eq!(marks(&ed, 1), REVERTED_TO_ORIGIN);
}

#[test]
fn undo_of_edited_then_deleted_text_shows_reverted_to_change() {
    let mut ed = Editor::new();
    enable(&mut ed);
    send_text(&mut ed, 2181, 0, 0, b"alpha\n\0");
    // Type "beta" after "alpha" (line 0 now holds edited bytes), delete it
    // back, and undo the deletion: the restored bytes had an edition, so the
    // reversion shows reverted-to-change.
    send_text(&mut ed, 2003, 5, 0, b"XY\0");
    assert_eq!(marks(&ed, 0), MODIFIED);
    send(&mut ed, 2160, 5, 7); // SetSel over "XY"
    send_text(&mut ed, 2170, 0, 0, b"\0"); // ReplaceSel with nothing
    send(&mut ed, 2176, 0, 0); // SCI_UNDO restores "XY"
    assert_eq!(marks(&ed, 0), REVERTED_TO_CHANGE);
}

#[test]
fn deleting_text_leaves_a_deletion_marker() {
    let mut ed = Editor::new();
    enable(&mut ed);
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\0");
    // Delete "alpha" (bytes 0..5): the marker sits at the line start.
    send(&mut ed, 2160, 0, 5);
    send_text(&mut ed, 2170, 0, 0, b"\0");
    assert_eq!(marks(&ed, 0), MODIFIED, "deletion bit at line 0");
}

#[test]
fn disabling_clears_tracking() {
    let mut ed = Editor::new();
    enable(&mut ed);
    send_text(&mut ed, 2181, 0, 0, b"alpha\0");
    assert_eq!(marks(&ed, 0), 0, "SetText resets history");
    send_text(&mut ed, 2003, 5, 0, b"!\0");
    assert_eq!(marks(&ed, 0), MODIFIED);
    send(&mut ed, 2780, 0, 0); // Disabled
    assert_eq!(send(&mut ed, 2781, 0, 0), 0);
    assert_eq!(marks(&ed, 0), 0, "history destroyed");
    // Re-enabling starts empty even though the text is unchanged.
    send(&mut ed, 2780, 1, 0);
    assert_eq!(marks(&ed, 0), 0);
    // New edits are tracked again.
    send_text(&mut ed, 2003, 5, 0, b"?\0");
    assert_eq!(marks(&ed, 0), MODIFIED);
}
