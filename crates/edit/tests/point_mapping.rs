//! Point↔position mapping with host metrics (upstream
//! `EditView::SPositionFromLocation` + `LocationFromPosition` +
//! `LineLayout::FindPositionFromX`/`PointFromPosition`), `SCI_TEXTHEIGHT`,
//! and `SCI_LINESSPLIT` over the wrap layout. Without host metrics the
//! documented defaults hold (0 / -1 for the Close variants, TextHeight 0).

use notepadrust_edit::{Editor, MessageIO, WidthTable};

const SET_TEXT: u32 = 2181;
const GET_TEXT: u32 = 2182;
const GET_LENGTH: u32 = 2006;
const GET_CURRENT_POS: u32 = 2008;
const POSITION_FROM_POINT: u32 = 2022;
const POSITION_FROM_POINT_CLOSE: u32 = 2023;
const POINT_X_FROM_POSITION: u32 = 2164;
const POINT_Y_FROM_POSITION: u32 = 2165;
const TEXT_HEIGHT: u32 = 2279;
const LINES_SPLIT: u32 = 2289;
const SET_TARGET_START: u32 = 2190;
const SET_TARGET_END: u32 = 2192;
const SET_WRAP_MODE: u32 = 2268;
const GET_WRAP_MODE: u32 = 2269;
const WRAP_WORD: isize = 1;
const CHAR_POSITION_FROM_POINT: u32 = 2561;

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(SET_TEXT, 0, 0, &mut io);
}

fn get_text(editor: &mut Editor) -> Vec<u8> {
    let mut out = [0u8; 512];
    let len = out.len();
    let mut io = MessageIO::new(&[], &mut out);
    let n = editor.dispatch(GET_TEXT, len, 0, &mut io) as usize;
    out[..n].to_vec()
}

#[test]
fn no_metrics_defaults_hold() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"hello");
    // No metrics: the documented failures.
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 50, 0), 0);
    assert_eq!(send(&mut ed, POSITION_FROM_POINT_CLOSE, 50, 0), -1);
    assert_eq!(send(&mut ed, CHAR_POSITION_FROM_POINT, 50, 0), 0);
    assert_eq!(send(&mut ed, POINT_X_FROM_POSITION, 2, 0), 0);
    assert_eq!(send(&mut ed, POINT_Y_FROM_POSITION, 2, 0), 0);
    assert_eq!(send(&mut ed, TEXT_HEIGHT, 0, 0), 0);
}

#[test]
fn position_from_point_maps_pixels_to_bytes() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_wrap_width(300);
    set_text(&mut ed, b"hello world\nsecond line here\nend");
    // Row 0 "hello world": the x midpoints sit between characters; x=55
    // is the boundary of byte 5's cell midpoint -> byte 6 ('w').
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 55, 0), 6);
    // Byte 0 is any x in [0, 5).
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 0, 0), 0);
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 4, 0), 0);
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 5, 0), 1, "cell midpoint");
    // Past the line's end clamps to the line end position (11).
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 1000, 0), 11);
    // Row 1 starts at byte 12: x=5 is between 's' and 'e'.
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 5, 16), 13);
    // Row 2 is "end" at 30..33: x=15 lands on 'n' (byte 31).
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 15, 32), 31);
}

#[test]
fn char_position_mode_uses_cell_edges() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_wrap_width(300);
    set_text(&mut ed, b"hello world");
    // Char mode: the whole cell 50..60 belongs to byte 5.
    assert_eq!(send(&mut ed, CHAR_POSITION_FROM_POINT, 50, 0), 5);
    assert_eq!(send(&mut ed, CHAR_POSITION_FROM_POINT, 59, 0), 5);
    assert_eq!(send(&mut ed, CHAR_POSITION_FROM_POINT, 60, 0), 6);
}

#[test]
fn point_from_position_is_the_inverse() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_wrap_width(300);
    set_text(&mut ed, b"hello world\nsecond line here\nend");
    for pos in [0usize, 1, 6, 11, 12, 18, 28, 30, 32] {
        let x = send(&mut ed, POINT_X_FROM_POSITION, pos, 0);
        let y = send(&mut ed, POINT_Y_FROM_POSITION, pos, 0);
        // Round-trip: mapping the point back lands on the same byte
        // (or its neighbour across a midpoint edge — assert exact for
        // midpoints chosen at cell starts).
        assert_eq!(
            send(&mut ed, POSITION_FROM_POINT, x as usize, y),
            pos as isize,
            "round trip for {pos}"
        );
    }
    assert_eq!(send(&mut ed, POINT_X_FROM_POSITION, 6, 0), 60);
    assert_eq!(send(&mut ed, POINT_Y_FROM_POSITION, 13, 0), 16);
    assert_eq!(send(&mut ed, POINT_Y_FROM_POSITION, 31, 0), 32);
}

#[test]
fn wrapped_rows_map_through_sub_lines() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    send(&mut ed, SET_WRAP_MODE, WRAP_WORD as usize, 0);
    assert_eq!(send(&mut ed, GET_WRAP_MODE, 0, 0), WRAP_WORD);
    // 200px: "aaa bbb ccc ddd eee fff" (230px) wraps at the last
    // space boundary (byte 16, before "eee"); 200px is also above
    // the wrap-indent fallback threshold (ave*15 = 150).
    ed.set_wrap_width(200);
    set_text(&mut ed, b"aaa bbb ccc ddd eee fff");
    // Byte 5 is before the break (byte 16): row 0.
    assert_eq!(send(&mut ed, POINT_Y_FROM_POSITION, 5, 0), 0);
    assert_eq!(send(&mut ed, POINT_Y_FROM_POSITION, 15, 0), 0);
    // Byte 16 ('e') is on the wrapped row.
    assert_eq!(send(&mut ed, POINT_Y_FROM_POSITION, 16, 0), 16);
    assert_eq!(send(&mut ed, POINT_Y_FROM_POSITION, 22, 0), 16);
    // The row-1 point maps back to the break point.
    let pos = send(&mut ed, POSITION_FROM_POINT, 0, 16);
    assert_eq!(pos, 16, "row 1 starts at the break (byte 16)");
}

#[test]
fn text_height_reports_the_metric() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform_with_height(10, 24));
    assert_eq!(send(&mut ed, TEXT_HEIGHT, 0, 0), 24);
}

#[test]
fn lines_split_inserts_eols_at_wrap_breaks() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    // LF line endings make the inserted terminators one byte each.
    send(&mut ed, 2031, 2, 0); // SetEolMode SC_EOL_LF
    ed.set_wrap_width(100);
    send(&mut ed, SET_WRAP_MODE, WRAP_WORD as usize, 0);
    set_text(&mut ed, b"aaa bbb ccc ddd");
    // Target the whole document.
    send(&mut ed, SET_TARGET_START, 0, 0);
    send(&mut ed, SET_TARGET_END, 15, 0);
    send(&mut ed, LINES_SPLIT, 0, 0);
    // At 100px the layout fills to 90px and backtracks to the space
    // boundary (byte 8, after "aaa bbb "); the remainder breaks before
    // "ddd" (line byte 12), which lands at document byte 13 after the
    // first inserted terminator — upstream's `lengthInsertedTotal`.
    let len = send(&mut ed, GET_LENGTH, 0, 0);
    let text = get_text(&mut ed);
    assert_eq!(len, 17, "two LF terminators inserted (len {len})");
    assert_eq!(&text[..8], b"aaa bbb ");
    assert_eq!(text[8], b'\n', "EOL at the first break");
    assert_eq!(&text[9..13], b"ccc ");
    assert_eq!(
        text[13], b'\n',
        "EOL at the second break (shifted by the first)"
    );
    assert_eq!(&text[14..], b"ddd");
    // Undo returns the original single line (the whole split is one
    // undo action group).
    send(&mut ed, 2176, 0, 0); // Undo
    assert_eq!(send(&mut ed, GET_LENGTH, 0, 0), 15);
}

#[test]
fn caret_stays_sane_across_the_mapping() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_wrap_width(300);
    set_text(&mut ed, "a\u{20AC}z".as_bytes());
    // The € spans bytes 1..4. x=15 falls inside it (cell 10..30):
    // upstream snaps the position outside the character.
    let pos = send(&mut ed, POSITION_FROM_POINT, 15, 0);
    assert!(
        pos == 1 || pos == 4,
        "snapped off the multi-byte char (got {pos})"
    );
    assert_ne!(send(&mut ed, GET_CURRENT_POS, 0, 0), usize::MAX as isize);
}
