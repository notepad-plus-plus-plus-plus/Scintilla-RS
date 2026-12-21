//! The undo-actions inspection API (SCI_GETUNDOACTIONS family,
//! 2790–2804): action counts, types with coalesce bits, positions, texts,
//! container actions, the detach/tentative markers, and SetUndoCurrent.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// "hello world" — one insertion per keystroke run.
fn setup(editor: &mut Editor) {
    send_text(editor, 2003, 0, 0, b"hello world\0"); // SetText
}

#[test]
fn sequence_depth_tracks_undo_groups() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2799, 0, 0), 0);
    send(&mut ed, 2078, 0, 0); // BeginUndoAction
    assert_eq!(send(&mut ed, 2799, 0, 0), 1);
    send(&mut ed, 2079, 0, 0); // EndUndoAction
    assert_eq!(send(&mut ed, 2799, 0, 0), 0, "group closed and recorded");
}

#[test]
fn action_counts_types_positions_texts() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2798, 0, 0), 1, "one action recorded");
    assert_eq!(send(&mut ed, 2790, 0, 0), 1);
    assert_eq!(send(&mut ed, 2802, 0, 0), 0, "an insert");
    // Deletes carry remove|coalesceFlag: 1 | 0x100 = 257.
    send(&mut ed, 2160, 0, 5); // select "hello"
    send(&mut ed, 2180, 0, 0); // Clear
    assert_eq!(send(&mut ed, 2790, 0, 0), 2);
    assert_eq!(send(&mut ed, 2802, 1, 0), 257, "remove | coalesceFlag");
    assert_eq!(send(&mut ed, 2803, 1, 0), 0, "the delete position");
    // GetUndoActionText with an empty output buffer: the byte length.
    assert_eq!(send(&mut ed, 2804, 1, 0), 5, "the removed 'hello'");
    // Out of range: type and position -1, text 0.
    assert_eq!(send(&mut ed, 2802, 9, 0), -1);
    assert_eq!(send(&mut ed, 2803, 9, 0), -1);
    assert_eq!(send(&mut ed, 2804, 9, 0), 0);
}

#[test]
fn container_actions_push_and_inspect() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // PushUndoActionType(container=2, position 5), no coalesce bit.
    send(&mut ed, 2800, 2, 5);
    assert_eq!(send(&mut ed, 2790, 0, 0), 2);
    assert_eq!(send(&mut ed, 2802, 1, 0), 2, "a container action");
    assert_eq!(send(&mut ed, 2803, 1, 0), 5);
    // ChangeLastUndoActionText attaches the text.
    send_text(&mut ed, 2801, 3, 0, b"abc");
    assert_eq!(send(&mut ed, 2804, 1, 0), 3, "the attached text length");
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(&[], &mut out);
    ed.dispatch(2804, 1, 0, &mut io);
    assert_eq!(&out[..4], b"abc\0");
    // ChangeLastUndoActionText on a recorded insert action fails.
    send_text(&mut ed, 2801, 3, 0, b"xyz");
    // The last action is still the container; text replaced.
    let mut out2 = [0u8; 8];
    let mut io = MessageIO::new(&[], &mut out2);
    ed.dispatch(2804, 1, 0, &mut io);
    assert_eq!(&out2[..4], b"xyz\0");
}

#[test]
fn undo_past_container_reports_both_actions() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2800, 2, 5); // container marker
    // Container actions carry no text: undoing runs back through them.
    assert_eq!(send(&mut ed, 2798, 0, 0), 2);
    assert_eq!(send(&mut ed, 2174, 0, 0), 1, "CanUndo");
    send(&mut ed, 2176, 0, 0); // Undo: rewinds to the container boundary
    assert_eq!(send(&mut ed, 2798, 0, 0), 1, "the container boundary");
    assert_eq!(send(&mut ed, 2174, 0, 0), 1, "the insert is still undoable");
}

#[test]
fn detach_and_tentative_markers() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2792, 0, 0), 0, "the initial save point");
    assert_eq!(send(&mut ed, 2794, 0, 0), -1, "no detach yet");
    assert_eq!(send(&mut ed, 2796, 0, 0), -1, "no tentative yet");
    send(&mut ed, 2793, 0, 0); // SetUndoDetach(0)
    assert_eq!(send(&mut ed, 2794, 0, 0), 0);
    send(&mut ed, 2795, 1, 0); // SetUndoTentative(1)
    assert_eq!(send(&mut ed, 2796, 0, 0), 1);
    // -1 clears both markers.
    send(&mut ed, 2793, usize::MAX, -1); // -1 as the wparam
    assert_eq!(send(&mut ed, 2794, 0, 0), -1);
    send(&mut ed, 2795, usize::MAX, -1);
    assert_eq!(send(&mut ed, 2796, 0, 0), -1);
}

#[test]
fn set_undo_current_rewinds_history() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send_text(&mut ed, 2003, 0, 0, b"second\0");
    assert_eq!(send(&mut ed, 2790, 0, 0), 2);
    assert_eq!(send(&mut ed, 2798, 0, 0), 2);
    // Rewind to action 0: redo content is dropped.
    send(&mut ed, 2797, 0, 0);
    assert_eq!(send(&mut ed, 2798, 0, 0), 0);
    assert_eq!(send(&mut ed, 2790, 0, 0), 2, "actions kept for inspection");
    // The document text is unchanged (SetUndoCurrent does not edit).
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    ed.dispatch(2182, 15, 0, &mut io);
    assert_eq!(&out[..6], b"second");
    // At the rewound position everything is redoable, nothing undoable.
    assert_eq!(send(&mut ed, 2174, 0, 0), 0, "nothing to undo at action 0");
    assert_eq!(send(&mut ed, 2016, 0, 0), 1, "CanRedo");
    send(&mut ed, 2011, 0, 0); // Redo: applies the first action again
    assert_eq!(send(&mut ed, 2798, 0, 0), 1);
}

#[test]
fn save_point_action_round_trip() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2792, 0, 0), 0);
    send_text(&mut ed, 2003, 0, 0, b"more\0");
    assert_eq!(send(&mut ed, 2792, 0, 0), 0, "unchanged by edits");
    send(&mut ed, 2791, 1, 0); // SetUndoSavePoint(1)
    assert_eq!(send(&mut ed, 2792, 0, 0), 1);
    // -1 clears it.
    send(&mut ed, 2791, usize::MAX, -1);
    assert_eq!(send(&mut ed, 2792, 0, 0), -1);
}
