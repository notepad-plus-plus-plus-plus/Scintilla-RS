//! Notification integration: the engine queues `SCN_MODIFIED`-shaped events
//! while hosts drive it through messages.

use notepadrust_edit::{Editor, MessageIO, modification_flags as mf};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn insert_emits_before_and_after_events() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2001, 5, 0, b"hello"); // AddText
    let events = ed.take_notifications();
    assert_eq!(events.len(), 2, "before-insert and insert events");
    let before = &events[0];
    assert_eq!(
        before.modification_type,
        mf::BEFORE_INSERT | mf::USER,
        "BeforeInsert | User"
    );
    assert_eq!(before.position, 0);
    assert_eq!(before.length, 5);
    assert!(before.text.is_some());
    let after = &events[1];
    assert_eq!(
        after.modification_type,
        mf::INSERT_TEXT | mf::USER | mf::START_ACTION,
        "new undo step carries StartAction"
    );
    assert_eq!(after.position, 0);
    assert_eq!(after.length, 5);
    assert_eq!(after.lines_added, 0);
    assert_eq!(after.text.as_deref(), Some(b"hello".as_slice()));
}

#[test]
fn delete_reports_negative_lines_added() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one\ntwo\nthree\0"); // SetText
    ed.take_notifications();
    send(&mut ed, 2338, 0, 0); // LineDelete removes "one\n"
    let events = ed.take_notifications();
    let after = events
        .iter()
        .find(|e| e.has(mf::DELETE_TEXT))
        .expect("DeleteText event");
    assert_eq!(after.position, 0);
    assert_eq!(after.length, 4);
    assert_eq!(after.lines_added, -1, "one line removed");
    assert_eq!(after.text.as_deref(), Some(b"one\n".as_slice()));
}

#[test]
fn multiline_insert_reports_lines_added() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one\ntwo\0");
    ed.take_notifications();
    send_text(&mut ed, 2003, 4, 0, b"X\nY\0"); // InsertText at line end
    let events = ed.take_notifications();
    let after = events
        .iter()
        .find(|e| e.has(mf::INSERT_TEXT))
        .expect("InsertText event");
    assert_eq!(after.lines_added, 1);
    assert_eq!(after.text.as_deref(), Some(b"X\nY".as_slice()));
}

#[test]
fn coalesced_typing_has_start_action_once() {
    let mut ed = Editor::new();
    // Three contiguous inserts coalesce into one undo step.
    send_text(&mut ed, 2003, 0, 0, b"a\0");
    send_text(&mut ed, 2003, 1, 0, b"b\0");
    send_text(&mut ed, 2003, 2, 0, b"c\0");
    let events = ed.take_notifications();
    let starts = events.iter().filter(|e| e.has(mf::START_ACTION)).count();
    assert_eq!(starts, 1, "one coalesced run = one StartAction");
    assert!(events.len() >= 6, "before + after per insert");
}

#[test]
fn undo_emits_undo_flavoured_events() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"abc\ndef\0");
    ed.take_notifications();
    send(&mut ed, 2176, 0, 0); // Undo: SetText was one group, so all text goes
    let events = ed.take_notifications();
    let after = events
        .iter()
        .find(|e| e.has(mf::DELETE_TEXT))
        .expect("DeleteText event for the undo of the inserted text");
    assert_eq!(
        after.modification_type,
        mf::DELETE_TEXT | mf::UNDO | mf::LAST_STEP_IN_UNDO_REDO | mf::MULTILINE_UNDO_REDO,
        "the grouped SetText changed the line count"
    );
    assert_eq!(after.length, 7);
    assert_eq!(after.lines_added, -1);
    assert_eq!(after.new_position, 0);
    let before = events
        .iter()
        .find(|e| e.has(mf::BEFORE_INSERT))
        .expect("undoing an insert announces the restored text");
    assert_eq!(before.modification_type, mf::BEFORE_INSERT | mf::UNDO);
}

#[test]
fn redo_emits_redo_flavoured_events() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"abc\0");
    send(&mut ed, 2176, 0, 0); // Undo
    ed.take_notifications();
    send(&mut ed, 2011, 0, 0); // Redo re-inserts "abc"
    let events = ed.take_notifications();
    let after = events
        .iter()
        .find(|e| e.has(mf::INSERT_TEXT))
        .expect("InsertText event");
    assert_eq!(
        after.modification_type,
        mf::INSERT_TEXT | mf::REDO | mf::LAST_STEP_IN_UNDO_REDO
    );
    assert_eq!(after.text.as_deref(), Some(b"abc".as_slice()));
    assert_eq!(after.new_position, 3);
}

#[test]
fn grouped_undo_reports_multistep_and_multiline() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"base\0");
    ed.take_notifications();
    // "base\nX\nY", caret still at 0.
    send_text(&mut ed, 2003, 4, 0, b"\nX\nY\0");
    ed.take_notifications();
    send(&mut ed, 2025, 5, 0); // GotoPos 5: start of line 1 ("X")
    // The group holds two steps: an insert and a line deletion.
    send(&mut ed, 2078, 0, 0); // BeginUndoAction
    send_text(&mut ed, 2003, 5, 0, b"Q\0"); // "base\nQX\nY"
    send(&mut ed, 2338, 0, 0); // LineDelete of the caret line
    send(&mut ed, 2079, 0, 0); // EndUndoAction
    ed.take_notifications();
    send(&mut ed, 2176, 0, 0); // Undo the whole group atomically
    let events = ed.take_notifications();
    let steps = events
        .iter()
        .filter(|e| e.has(mf::UNDO) && e.has(mf::INSERT_TEXT | mf::DELETE_TEXT))
        .count();
    assert_eq!(steps, 2, "two steps, each with one after-event");
    let multi = events
        .iter()
        .filter(|e| e.has(mf::MULTI_STEP_UNDO_REDO))
        .count();
    assert_eq!(multi, 2, "both steps report MultiStepUndoRedo");
    let last = events.last().expect("events");
    assert!(
        last.has(mf::LAST_STEP_IN_UNDO_REDO) && last.has(mf::MULTILINE_UNDO_REDO),
        "the final event closes the undo and reports the line change"
    );
    assert!(last.has(mf::UNDO));
}

#[test]
fn marker_events_report_line() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\0");
    ed.take_notifications();
    send(&mut ed, 2043, 1, 3); // MarkerAdd line 1
    let events = ed.take_notifications();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.modification_type, mf::CHANGE_MARKER);
    assert_eq!(event.line, 1);
    assert_eq!(event.position, 2, "line start of line 1");
    // DeleteAllMarks reports the sweep with line -1.
    send(&mut ed, 2045, -1i64 as usize, 0);
    let events = ed.take_notifications();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].line, -1);
    assert_eq!(events[0].modification_type, mf::CHANGE_MARKER);
}

#[test]
fn fold_and_line_state_events() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\0");
    ed.take_notifications();
    // SCI_SETFOLDLEVEL emits ChangeFold | ChangeMarker with levels.
    send(&mut ed, 2222, 0, 0x2001);
    let events = ed.take_notifications();
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].modification_type,
        mf::CHANGE_FOLD | mf::CHANGE_MARKER
    );
    assert_eq!(events[0].fold_level_now, 0x2001);
    assert_eq!(events[0].fold_level_prev, 0x400);
    assert_eq!(events[0].line, 0);
    // Setting the same level again emits nothing.
    send(&mut ed, 2222, 0, 0x2001);
    assert!(ed.take_notifications().is_empty());
    // SCI_SETLINESTATE emits ChangeLineState on change only.
    send(&mut ed, 2092, 1, 7);
    let events = ed.take_notifications();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].modification_type, mf::CHANGE_LINE_STATE);
    assert_eq!(events[0].line, 1);
    send(&mut ed, 2092, 1, 7);
    assert!(ed.take_notifications().is_empty());
}

#[test]
fn read_only_edits_emit_nothing() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"locked\0");
    send(&mut ed, 2171, 1, 0); // SetReadOnly
    ed.take_notifications();
    send_text(&mut ed, 2001, 2, 0, b"xx");
    assert!(
        ed.take_notifications().is_empty(),
        "blocked edits are silent"
    );
}
