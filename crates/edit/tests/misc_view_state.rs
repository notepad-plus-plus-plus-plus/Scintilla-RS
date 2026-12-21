//! Indicator hover attributes, word-range checks, and stored view state:
//! idle styling, multi-edge lines, mouse wheel captures, tab draw mode.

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
fn indicator_hover_and_flags_round_trip() {
    let mut ed = Editor::new();
    send(&mut ed, 2680, 2, 8); // IndicSetHoverStyle(2, 8)
    assert_eq!(send(&mut ed, 2681, 2, 0), 8);
    send(&mut ed, 2682, 2, 0x00FF7F); // IndicSetHoverFore(2, colour)
    assert_eq!(send(&mut ed, 2683, 2, 0), 0x00FF7F);
    send(&mut ed, 2684, 2, 3); // IndicSetFlags(2, 3)
    assert_eq!(send(&mut ed, 2685, 2, 0), 3);
    assert_eq!(send(&mut ed, 2681, 5, 0), 0, "untouched indicator default");
}

#[test]
fn is_range_word_checks_boundaries() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    // "beta" spans bytes 6..10.
    assert_eq!(send(&mut ed, 2691, 6, 10), 1, "a full word");
    assert_eq!(send(&mut ed, 2691, 5, 10), 0, "starts in whitespace");
    assert_eq!(send(&mut ed, 2691, 6, 11), 0, "ends inside the next word");
    assert_eq!(
        send(&mut ed, 2691, 7, 9),
        0,
        "a partial word with word neighbours"
    );
}

#[test]
fn stored_view_state_round_trips() {
    let mut ed = Editor::new();
    send(&mut ed, 2692, 1, 0); // SetIdleStyling
    assert_eq!(send(&mut ed, 2693, 0, 0), 1);
    send(&mut ed, 2694, 40, 80); // MultiEdgeAddLine(line 40, column 80)
    send(&mut ed, 2694, 80, 100);
    send(&mut ed, 2695, 0, 0); // MultiEdgeClearAll
    send(&mut ed, 2696, 0, 0); // SetMouseWheelCaptures off
    assert_eq!(send(&mut ed, 2697, 0, 0), 0);
    send(&mut ed, 2699, 2, 0); // SetTabDrawMode
    assert_eq!(send(&mut ed, 2698, 0, 0), 2);
}
