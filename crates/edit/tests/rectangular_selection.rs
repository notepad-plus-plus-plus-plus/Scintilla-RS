//! Rectangular selections: `SCI_SETSELECTIONMODE`, the virtual per-line
//! ranges, the rectangle-extend movement family, and typing into a rectangle.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn text_of(editor: &mut Editor) -> String {
    let len = send(editor, 2006, 0, 0).max(0) as usize;
    let mut out = vec![0u8; len + 1];
    let mut io = MessageIO::new(&[], &mut out);
    let n = editor.dispatch(2182, len + 1, 0, &mut io).max(0) as usize;
    String::from_utf8_lossy(&out[..n])
        .trim_end_matches('\0')
        .to_string()
}

/// "alpha\nbeta\ngamma\n" with LF ends: lines start at 0, 6, 11.
fn setup(editor: &mut Editor) {
    send_text(editor, 2181, 0, 0, b"alpha\nbeta\ngamma\n\0");
    send(editor, 2031, 2, 0); // LF line ends
}

#[test]
fn set_selection_mode_rectangle_materializes_lines() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Base: anchor at line 0 column 1, caret at line 1 column 4.
    send(&mut ed, 2160, 1, 10); // SetSel(anchor 1, caret 10)
    send(&mut ed, 2422, 1, 0); // SetSelectionMode rectangle
    assert_eq!(send(&mut ed, 2423, 0, 0), 1, "GetSelectionMode");
    assert_eq!(send(&mut ed, 2570, 0, 0), 2, "two virtual ranges");
    // Line 0: "alpha" columns 1..4 = "lph"; line 1: "beta" columns 1..4 = "eta".
    assert_eq!(send(&mut ed, 2585, 0, 0), 1, "range 0 start");
    assert_eq!(send(&mut ed, 2587, 0, 0), 4, "range 0 end");
    assert_eq!(send(&mut ed, 2585, 1, 0), 7, "range 1 start");
    assert_eq!(send(&mut ed, 2587, 1, 0), 10, "range 1 end");
    // The caret-side line is the main range.
    assert_eq!(send(&mut ed, 2575, 0, 0), 1, "main is range 1");
    // The rectangle accessors expose the base corners.
    assert_eq!(send(&mut ed, 2589, 0, 0), 10, "rect caret");
    assert_eq!(send(&mut ed, 2591, 0, 0), 1, "rect anchor");
}

#[test]
fn rectangle_clamps_to_line_content() {
    let mut ed = Editor::new();
    setup(&mut ed); // "beta" is 4 chars; "gamma" is 5
    // Columns 2..5 from line 0 to line 2: every line clamps to its end.
    send(&mut ed, 2160, 16, 2); // anchor (0,2) caret (2,5)
    send(&mut ed, 2422, 1, 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 3, "three lines");
    // Line 0 "alpha" (5 chars): col 2..5 (clamped at the line end).
    assert_eq!(send(&mut ed, 2585, 0, 0), 2);
    assert_eq!(send(&mut ed, 2587, 0, 0), 5, "clamped to the line end");
    // Line 1 "beta" (4 chars): col 2..4.
    assert_eq!(send(&mut ed, 2587, 1, 0), 10, "clamped to the line end");
}

#[test]
fn rect_extend_grows_by_line_and_column() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2160, 2, 2); // caret at column 2 of line 0
    send(&mut ed, 2426, 0, 0); // LineDownRectExtend
    assert_eq!(send(&mut ed, 2570, 0, 0), 2, "two lines now");
    assert_eq!(send(&mut ed, 2589, 0, 0), 8, "caret moved to line 1 col 2");
    assert_eq!(send(&mut ed, 2591, 0, 0), 2, "anchor stayed");
    send(&mut ed, 2429, 0, 0); // CharRightRectExtend
    assert_eq!(send(&mut ed, 2589, 0, 0), 9);
    assert_eq!(send(&mut ed, 2587, 1, 0), 9, "line 1 end moved");
    send(&mut ed, 2427, 0, 0); // LineUpRectExtend
    assert_eq!(send(&mut ed, 2570, 0, 0), 1, "back to one line");
    assert_eq!(send(&mut ed, 2589, 0, 0), 3);
    send(&mut ed, 2432, 0, 0); // LineEndRectExtend
    assert_eq!(send(&mut ed, 2589, 0, 0), 5, "to line 0's end");
    send(&mut ed, 2430, 0, 0); // HomeRectExtend
    assert_eq!(send(&mut ed, 2589, 0, 0), 0);
}

#[test]
fn typing_into_a_rectangle_edits_every_line() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Column 2..4 over lines 0..=1, replace with "X".
    send(&mut ed, 2160, 10, 2); // anchor (0,2) caret (1,4)
    send(&mut ed, 2422, 1, 0);
    send_text(&mut ed, 2170, 0, 0, b"X\0"); // ReplaceSel
    assert_eq!(text_of(&mut ed), "alXa\nbeX\ngamma\n");
    // Typing converts the rectangle to multiple stream selections.
    assert_eq!(send(&mut ed, 2423, 0, 0), 0, "back to stream");
    assert_eq!(send(&mut ed, 2570, 0, 0), 2, "two selections");
    // One undo step reverts the whole rectangle edit.
    send(&mut ed, 2176, 0, 0);
    assert_eq!(text_of(&mut ed), "alpha\nbeta\ngamma\n");
}

#[test]
fn stream_mode_restores_plain_selections() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2160, 1, 10);
    send(&mut ed, 2422, 1, 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 2);
    send(&mut ed, 2422, 0, 0); // back to stream
    assert_eq!(send(&mut ed, 2423, 0, 0), 0);
    assert_eq!(send(&mut ed, 2570, 0, 0), 1);
    assert_eq!(send(&mut ed, 2585, 0, 0), 1, "original range kept");
    assert_eq!(send(&mut ed, 2587, 0, 0), 10);
}

#[test]
fn lines_mode_extends_to_whole_lines() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Select columns 2..4 of line 0, then switch to lines mode.
    send(&mut ed, 2160, 4, 2);
    send(&mut ed, 2422, 2, 0);
    assert_eq!(send(&mut ed, 2423, 0, 0), 2);
    assert_eq!(send(&mut ed, 2585, 0, 0), 0, "line start");
    assert_eq!(send(&mut ed, 2587, 0, 0), 6, "next line start");
}
