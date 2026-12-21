//! Indicator integration: `SCI_INDIC*` messages drive decorations over the
//! document, values follow edits, and fills report `ChangeIndicator` events.

use notepadrust_edit::{Editor, MessageIO, modification_flags as mf};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_query(
    editor: &mut Editor,
    msg: u32,
    wparam: usize,
    lparam: isize,
    out: &mut [u8],
) -> (isize, Vec<u8>) {
    let mut io = MessageIO::new(&[], out);
    let result = editor.dispatch(msg, wparam, lparam, &mut io);
    let n = result.max(0) as usize;
    (result, out[..n.min(out.len())].to_vec())
}

#[test]
fn fill_query_and_clear_roundtrip() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one two three\0");
    ed.take_notifications();
    // SCI_SETINDICATORCURRENT / SCI_SETINDICATORVALUE: value 0 clamps to 1.
    send(&mut ed, 2500, 1, 0);
    send(&mut ed, 2502, 0, 4);
    assert_eq!(send(&mut ed, 2503, 0, 0), 4);
    assert_eq!(send(&mut ed, 2501, 0, 0), 1);
    // SCI_INDICATORFILLRANGE over [4, 7).
    send(&mut ed, 2504, 4, 3);
    assert_eq!(send(&mut ed, 2507, 1, 4), 4, "IndicatorValueAt");
    assert_eq!(send(&mut ed, 2507, 1, 7), 0);
    assert_eq!(send(&mut ed, 2508, 1, 5), 4, "IndicatorStart");
    assert_eq!(send(&mut ed, 2509, 1, 5), 7, "IndicatorEnd");
    // AllOnFor at a position covered by indicator 1 only.
    assert_eq!(send(&mut ed, 2506, 5, 0), 0b10);
    // Filling the current indicator without SetIndicatorValue uses 1:
    // SetIndicatorCurrent resets the value (upstream behaviour).
    send(&mut ed, 2500, 3, 0);
    send(&mut ed, 2504, 8, 5);
    assert_eq!(send(&mut ed, 2507, 3, 9), 1);
    // AllOnFor at a position covered by indicator 3 only.
    assert_eq!(send(&mut ed, 2506, 9, 0), 0b1000);
    // SCI_INDICATORCLEARRANGE removes the first fill (after reselecting it).
    send(&mut ed, 2500, 1, 0);
    send(&mut ed, 2505, 4, 3);
    assert_eq!(send(&mut ed, 2507, 1, 4), 0);
}

#[test]
fn indicator_values_follow_edits() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta\0");
    send(&mut ed, 2500, 0, 0);
    send(&mut ed, 2504, 0, 5); // "alpha" highlighted
    // Insert inside the run: the run extends over the gap.
    send_text(&mut ed, 2003, 3, 0, b"XX\0");
    assert_eq!(send(&mut ed, 2507, 0, 5), 1, "gap inherits the value");
    assert_eq!(send(&mut ed, 2509, 0, 5), 7, "run end moved");
    // Delete two bytes at the start: the run shifts back.
    send(&mut ed, 2190, 0, 0); // SetTargetStart 0
    send(&mut ed, 2192, 2, 0); // SetTargetEnd 2
    send_text(&mut ed, 2194, 0, 0, b"\0"); // ReplaceTarget with nothing
    assert_eq!(send(&mut ed, 2507, 0, 0), 1, "run now starts at 0");
    assert_eq!(send(&mut ed, 2508, 0, 0), 0);
    assert_eq!(send(&mut ed, 2509, 0, 0), 5);
}

#[test]
fn deletion_takes_value_from_the_runs_end() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"aaa bbb ccc\0");
    send(&mut ed, 2500, 0, 0);
    send(&mut ed, 2504, 4, 3); // "bbb"
    send(&mut ed, 2500, 1, 0);
    send(&mut ed, 2504, 8, 3); // "ccc"
    // Delete "aaa " (0..4) through the target.
    send(&mut ed, 2190, 0, 0); // SetTargetStart 0
    send(&mut ed, 2192, 4, 0); // SetTargetEnd 4
    send_text(&mut ed, 2194, 0, 0, b"\0"); // ReplaceTarget with nothing
    assert_eq!(send(&mut ed, 2507, 0, 0), 1, "bbb run now starts at 0");
    assert_eq!(send(&mut ed, 2508, 0, 0), 0);
    assert_eq!(send(&mut ed, 2509, 0, 0), 3);
    assert_eq!(send(&mut ed, 2507, 1, 4), 1);
}

#[test]
fn fills_emit_change_indicator_events() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"target text\0");
    ed.take_notifications();
    send(&mut ed, 2500, 2, 0);
    send(&mut ed, 2504, 0, 6);
    let events = ed.take_notifications();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.modification_type, mf::CHANGE_INDICATOR | mf::USER);
    assert_eq!(event.position, 0);
    assert_eq!(event.length, 6);
    // Clearing emits once more, then silence when nothing changes.
    send(&mut ed, 2505, 0, 6);
    assert_eq!(ed.take_notifications().len(), 1);
    send(&mut ed, 2505, 0, 6);
    assert!(ed.take_notifications().is_empty(), "already cleared");
}

#[test]
fn indicator_attributes_roundtrip() {
    let mut ed = Editor::new();
    // Defaults: Plain style, black, not under.
    assert_eq!(send(&mut ed, 2081, 3, 0), 0);
    assert_eq!(send(&mut ed, 2083, 3, 0), 0);
    assert_eq!(send(&mut ed, 2511, 3, 0), 0);
    send(&mut ed, 2080, 3, 2); // IndicSetStyle Squiggle
    send(&mut ed, 2082, 3, 0x00FF00);
    send(&mut ed, 2510, 3, 1);
    assert_eq!(send(&mut ed, 2081, 3, 0), 2);
    assert_eq!(send(&mut ed, 2083, 3, 0), 0x00FF00);
    assert_eq!(send(&mut ed, 2511, 3, 0), 1);
}

#[test]
fn target_from_selection_and_get_tag() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"key: value\0");
    send(&mut ed, 2190, 0, 0); // SetTargetStart 0
    send(&mut ed, 2192, 10, 0); // SetTargetEnd 10
    send(&mut ed, 2198, 0x200000, 0); // SetSearchFlags: REG_EXP
    let pattern = b"(\\w+): (\\w+)";
    let found = send_text(&mut ed, 2197, pattern.len(), 0, pattern); // SearchInTarget
    assert_eq!(found, 0, "regex search found at 0");
    // SCI_TARGETFROMSELECTION picks up the selection as the target.
    send(&mut ed, 2160, 0, 10); // SetSel over the whole match
    send(&mut ed, 2287, 0, 0);
    assert_eq!(send(&mut ed, 2191, 0, 0), 0);
    assert_eq!(send(&mut ed, 2193, 0, 0), 10);
    // SCI_GETTAG: group 1 = "key", group 2 = "value".
    let (n, bytes) = send_query(&mut ed, 2616, 1, 0, &mut [0u8; 16]);
    assert_eq!(n, 3);
    assert_eq!(bytes, b"key");
    let (n, bytes) = send_query(&mut ed, 2616, 2, 0, &mut [0u8; 16]);
    assert_eq!(n, 5);
    assert_eq!(bytes, b"value");
}

#[test]
fn position_relative_walks_characters() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\xC3\xA9z abc\0");
    // The é occupies two bytes; +1 from 1 lands on the next character.
    assert_eq!(send(&mut ed, 2670, 1, 1), 3);
    assert_eq!(send(&mut ed, 2670, 3, -1), 1);
    // Clamped at both document ends (the document is 8 bytes long).
    assert_eq!(send(&mut ed, 2670, 1, -10), 0);
    assert_eq!(send(&mut ed, 2670, 1, 100), 8);
}
