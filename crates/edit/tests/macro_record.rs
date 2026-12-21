//! Macro recording (upstream `Editor::NotifyMacroRecord` behind
//! `SCI_STARTRECORD`/`SCI_STOPRECORD`): the allow-listed messages
//! surface as `SCN_MACRORECORD` steps with their parameters, text
//! messages carry their string parameter, display/scroll messages are
//! filtered out, and `SCI_NEWLINE` is re-recorded as `SCI_REPLACESEL`.

use notepadrust_edit::{Editor, MessageIO};

const ADD_TEXT: u32 = 2001;
const INSERT_TEXT: u32 = 2003;
const CLEAR_ALL: u32 = 2004;
const GOTO_LINE: u32 = 2024;
const SET_TEXT: u32 = 2181;
const REPLACE_SEL: u32 = 2170;
const SET_SEL: u32 = 2160;
const CHAR_RIGHT: u32 = 2306;
const WORD_LEFT: u32 = 2308;
const NEW_LINE: u32 = 2329;
const LINE_SCROLL_DOWN: u32 = 2342;
const SCROLL_TO_START: u32 = 2628;
const SCROLL_TO_END: u32 = 2629;
const SET_X_CARET_POLICY: u32 = 2402;
const CUT: u32 = 2177;
const PASTE: u32 = 2179;
const START_RECORD: u32 = 3001;
const STOP_RECORD: u32 = 3002;

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(SET_TEXT, 0, 0, &mut io);
}

#[test]
fn records_allow_listed_editing_messages() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"alpha beta");
    send(&mut ed, START_RECORD, 0, 0);
    send(&mut ed, SET_SEL, 0, 5); // select "alpha"
    send(&mut ed, CUT, 0, 0);
    send(&mut ed, PASTE, 0, 0);
    send(&mut ed, CLEAR_ALL, 0, 0);
    let steps = ed.take_macro_records();
    assert_eq!(steps.len(), 3, "Cut, Paste, ClearAll");
    assert_eq!(steps[0].message, CUT);
    assert_eq!(steps[1].message, PASTE);
    assert_eq!(steps[2].message, CLEAR_ALL);
    assert!(
        steps.iter().all(|s| s.text.is_none()),
        "commands carry no text"
    );
}

#[test]
fn records_movement_commands_with_positions() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"one two");
    send(&mut ed, START_RECORD, 0, 0);
    send(&mut ed, CHAR_RIGHT, 0, 0);
    send(&mut ed, WORD_LEFT, 0, 0);
    send(&mut ed, GOTO_LINE, 4, 0);
    let steps = ed.take_macro_records();
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0].message, CHAR_RIGHT);
    assert_eq!(steps[1].message, WORD_LEFT);
    assert_eq!(steps[2].message, GOTO_LINE);
    assert_eq!(steps[2].wparam, 4, "parameters survive");
}

#[test]
fn scroll_commands_record_and_policy_filters() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"one\ntwo");
    send(&mut ed, START_RECORD, 0, 0);
    // Upstream's allow-list includes the scroll-by-line commands
    // (their switch cases break to the record call).
    send(&mut ed, LINE_SCROLL_DOWN, 0, 0);
    send(&mut ed, SCROLL_TO_START, 0, 0);
    send(&mut ed, SCROLL_TO_END, 0, 0);
    // Anything not in the switch — SetXCaretPolicy — hits `default:`
    // and is filtered out.
    send(&mut ed, SET_X_CARET_POLICY, 0, 1);
    let steps = ed.take_macro_records();
    assert_eq!(steps.len(), 3, "the three scroll commands recorded");
    assert_eq!(steps[0].message, LINE_SCROLL_DOWN);
    assert_eq!(steps[1].message, SCROLL_TO_START);
    assert_eq!(steps[2].message, SCROLL_TO_END);
}

#[test]
fn text_messages_capture_their_parameter() {
    let mut ed = Editor::new();
    send(&mut ed, START_RECORD, 0, 0);
    send_text(&mut ed, ADD_TEXT, 5, 0, b"hello");
    send_text(&mut ed, REPLACE_SEL, 0, 0, b"world\0");
    send_text(&mut ed, INSERT_TEXT, 0, 0, b"x\0");
    send_text(&mut ed, APPEND_TEXT, 1, 0, b"z");
    let steps = ed.take_macro_records();
    assert_eq!(steps.len(), 4);
    assert_eq!(steps[0].message, ADD_TEXT);
    assert_eq!(steps[0].wparam, 5);
    assert_eq!(steps[0].text.as_deref(), Some(b"hello".as_slice()));
    assert_eq!(steps[1].message, REPLACE_SEL);
    assert_eq!(steps[1].text.as_deref(), Some(b"world".as_slice()));
    assert_eq!(steps[2].message, INSERT_TEXT);
    assert_eq!(steps[2].text.as_deref(), Some(b"x".as_slice()));
    assert_eq!(steps[3].message, APPEND_TEXT);
    assert_eq!(steps[3].text.as_deref(), Some(b"z".as_slice()));
}

const APPEND_TEXT: u32 = 2282;

#[test]
fn newline_rerecords_as_replace_sel() {
    let mut ed = Editor::new();
    send(&mut ed, START_RECORD, 0, 0);
    send(&mut ed, NEW_LINE, 0, 0);
    let steps = ed.take_macro_records();
    // NewLine itself is filtered; the record comes from the eol
    // insert as ReplaceSel with the terminator as text.
    assert_eq!(steps.len(), 1, "one ReplaceSel for the terminator");
    assert_eq!(steps[0].message, REPLACE_SEL, "SCI_REPLACESEL");
    let eol = steps[0].text.clone().unwrap_or_default();
    assert!(
        eol == b"\r\n" || eol == b"\n",
        "the terminator is the recorded text, got {eol:?}"
    );
}

#[test]
fn stop_record_halts_capture_and_drain_clears() {
    let mut ed = Editor::new();
    send(&mut ed, START_RECORD, 0, 0);
    send_text(&mut ed, REPLACE_SEL, 0, 0, b"a\0");
    send(&mut ed, STOP_RECORD, 0, 0);
    send_text(&mut ed, REPLACE_SEL, 0, 0, b"b\0");
    let steps = ed.take_macro_records();
    assert_eq!(steps.len(), 1, "only the pre-stop step is captured");
    assert_eq!(steps[0].text.as_deref(), Some(b"a".as_slice()));
    assert_eq!(ed.take_macro_records().len(), 0, "draining clears");
    assert_eq!(ed.macro_records().len(), 0, "non-draining view agrees");
}
