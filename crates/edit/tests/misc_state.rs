//! Miscellaneous state: focus, cursor, control-char symbol, IME,
//! position cache, accessibility, command events, undo selection
//! history, layout threads, scale technique, popup flags, recorder,
//! and the UTF-16 line character index.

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
fn focus_cursor_popup_and_symbol() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2381, 0, 0), 0, "no focus by default");
    send(&mut ed, 2380, 1, 0); // SetFocus
    assert_eq!(send(&mut ed, 2381, 0, 0), 1);
    assert_eq!(send(&mut ed, 2387, 0, 0), -1, "CURSORNORMAL default");
    send(&mut ed, 2386, 4, 0); // CURSORWAIT? just a value round-trip
    assert_eq!(send(&mut ed, 2387, 0, 0), 4);
    assert_eq!(send(&mut ed, 2389, 0, 0), 0, "built-in pictures default");
    send(&mut ed, 2388, 0x25BA, 0);
    assert_eq!(send(&mut ed, 2389, 0, 0), 0x25BA);
    send(&mut ed, 2371, 0, 0); // UsePopUp(none)
}

#[test]
fn ime_cache_accessibility_threads() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2678, 0, 0), 0, "windowed default");
    send(&mut ed, 2679, 1, 0); // inline IME
    assert_eq!(send(&mut ed, 2678, 0, 0), 1);
    assert_eq!(send(&mut ed, 2515, 0, 0), 0);
    send(&mut ed, 2514, 200, 0);
    assert_eq!(send(&mut ed, 2515, 0, 0), 200);
    assert_eq!(send(&mut ed, 2703, 0, 0), 0, "disabled default");
    send(&mut ed, 2702, 1, 0);
    assert_eq!(send(&mut ed, 2703, 0, 0), 1);
    assert_eq!(send(&mut ed, 2776, 0, 0), 1, "one layout thread");
    send(&mut ed, 2775, 4, 0);
    assert_eq!(send(&mut ed, 2776, 0, 0), 4);
}

#[test]
fn command_events_and_undo_history() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2718, 0, 0), 1, "command events on default");
    send(&mut ed, 2717, 0, 0);
    assert_eq!(send(&mut ed, 2718, 0, 0), 0);
    assert_eq!(send(&mut ed, 2783, 0, 0), 1, "selection history on");
    send(&mut ed, 2782, 0, 0);
    assert_eq!(send(&mut ed, 2783, 0, 0), 0);
    // Recorder toggles.
    send(&mut ed, 3001, 0, 0);
    send(&mut ed, 3002, 0, 0);
    // Scale technique.
    assert_eq!(send(&mut ed, 2821, 0, 0), 0);
    send(&mut ed, 2820, 1, 0);
    assert_eq!(send(&mut ed, 2821, 0, 0), 1);
}

#[test]
fn utf16_line_character_index() {
    let mut ed = Editor::new();
    // "a\né\n" — line 1 holds a 2-byte UTF-8 char = 1 UTF-16 unit.
    setup(&mut ed, "a\né\n".as_bytes());
    // The UTF-16 index is always active (bit 1).
    assert_eq!(send(&mut ed, 2710, 0, 0), 2);
    // LineFromIndexPosition with type UTF-16 (lparam=2):
    // offset 0 -> line 0; offset 1 -> line 1; offset 2 -> line 2.
    assert_eq!(send(&mut ed, 2713, 0, 2), 0);
    assert_eq!(send(&mut ed, 2713, 1, 2), 1);
    assert_eq!(send(&mut ed, 2713, 2, 2), 2);
    // IndexPositionFromLine: line 2 starts at UTF-16 offset 2.
    assert_eq!(send(&mut ed, 2714, 2, 2), 2);
    assert_eq!(send(&mut ed, 2714, 1, 2), 1);
    // Type 0 (document position index): delegates to byte positions.
    // Byte 2 is the start of line 1.
    assert_eq!(send(&mut ed, 2713, 2, 0), 1);
    // Line 2 (the trailing empty line) starts at byte 5.
    assert_eq!(send(&mut ed, 2714, 2, 0), 5);
    // Allocate/Release are accepted no-ops (computed on demand).
    send(&mut ed, 2711, 2, 0);
    send(&mut ed, 2712, 2, 0);
}

#[test]
fn supports_feature_headless() {
    let mut ed = Editor::new();
    // All optional platform features: 0 headless.
    assert_eq!(send(&mut ed, 2750, 0, 0), 0);
    assert_eq!(send(&mut ed, 2750, 1, 0), 0);
    assert_eq!(send(&mut ed, 2750, 2, 0), 0);
    assert_eq!(send(&mut ed, 2750, 3, 0), 0);
    // Font quality read: 0 (default).
    assert_eq!(send(&mut ed, 2612, 0, 0), 0);
    // ScrollVertical moves the top line.
    send(&mut ed, 2817, 3, 0);
    assert_eq!(send(&mut ed, 2152, 0, 0), 3);
}
