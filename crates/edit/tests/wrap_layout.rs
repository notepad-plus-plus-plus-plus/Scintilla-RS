//! Wrap arithmetic through the message layer (upstream
//! `Editor::WrapCount` / `EditView::LayoutLine` + `LineLayout::WrapLine`):
//! `SCI_TEXTWIDTH` and `SCI_WRAPCOUNT` keep their no-metrics defaults
//! (0 and 1) until the host supplies font metrics through
//! `Editor::set_char_width_table` / `set_wrap_width`, then compute real
//! widths: tab-expanded text measurement and space-boundary word
//! wrapping.

use notepadrust_edit::{Editor, MessageIO, WidthTable};

const SET_TEXT: u32 = 2181;
const SET_WRAP_MODE: u32 = 2268;
const GET_CURRENT_POS: u32 = 2008;
const TEXT_WIDTH: u32 = 2276;
const WRAP_COUNT: u32 = 2235;
const WRAP_NONE: i32 = 0;
const WRAP_WORD: i32 = 1;

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, text: &[u8]) -> isize {
    let mut t = text.to_vec();
    if msg == SET_TEXT {
        t.push(0);
    }
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(msg, wparam, 0, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    send_text(editor, SET_TEXT, 0, text);
}

#[test]
fn no_metrics_defaults_hold() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"aaa bbb ccc");
    // Without host metrics: TextWidth 0, every line one display line.
    assert_eq!(send_text(&mut ed, TEXT_WIDTH, 32, b"hello"), 0);
    assert_eq!(send(&mut ed, WRAP_COUNT, 0, 0), 1);
    // Wrap mode alone does not fabricate layout either.
    send(&mut ed, SET_WRAP_MODE, WRAP_WORD as usize, 0);
    assert_eq!(send(&mut ed, WRAP_COUNT, 0, 0), 1);
}

#[test]
fn text_width_measures_with_host_metrics() {
    let mut ed = Editor::new();
    // A uniform 10px font.
    ed.set_char_width_table(WidthTable::uniform(10));
    assert_eq!(send_text(&mut ed, TEXT_WIDTH, 32, b"hello"), 50);
    assert_eq!(send_text(&mut ed, TEXT_WIDTH, 32, b""), 0);
    // A tab expands to the next default stop (8): from column 0 the
    // tab is 8 characters wide = 80px.
    assert_eq!(send_text(&mut ed, TEXT_WIDTH, 32, b"\t"), 80);
    // "a" (1 col) then a tab to stop 8: 7 columns of tab = 70px.
    assert_eq!(send_text(&mut ed, TEXT_WIDTH, 32, b"a\t"), 80);
}

#[test]
fn wrap_count_matches_the_layout_algorithm() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_wrap_width(160);
    send(&mut ed, SET_WRAP_MODE, WRAP_WORD as usize, 0);
    // 15 chars = 150px < 160px: one display line.
    set_text(&mut ed, b"aaa bbb ccc ddd\nsecond");
    assert_eq!(send(&mut ed, WRAP_COUNT, 0, 0), 1);
    assert_eq!(send(&mut ed, WRAP_COUNT, 1, 0), 1);
    // Narrow the window: line 0 wraps into 3 display lines (verified
    // against the upstream break rules by hand).
    ed.set_wrap_width(100);
    assert_eq!(send(&mut ed, WRAP_COUNT, 0, 0), 3);
    // Line 1 (6 chars, 60px) still fits.
    assert_eq!(send(&mut ed, WRAP_COUNT, 1, 0), 1);
    // Wrap off: everything is one line regardless of width.
    send(&mut ed, SET_WRAP_MODE, WRAP_NONE as usize, 0);
    assert_eq!(send(&mut ed, WRAP_COUNT, 0, 0), 1);
}

#[test]
fn wrap_count_handles_tabs_and_short_lines() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_wrap_width(100);
    send(&mut ed, SET_WRAP_MODE, WRAP_WORD as usize, 0);
    // A tab-indented line: "\tcode" measures 8*10 + 4*10 = 120px > 100
    // so it wraps; the break lands inside the code word.
    set_text(&mut ed, b"\tcode\nx");
    assert!(send(&mut ed, WRAP_COUNT, 0, 0) >= 2, "tab line wraps");
    assert_eq!(send(&mut ed, WRAP_COUNT, 1, 0), 1);
    // An out-of-range line reports 1 like an unwrapped line.
    assert_eq!(send(&mut ed, WRAP_COUNT, 99, 0), 1);
}

#[test]
fn set_text_keeps_caret_at_zero() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"hello world");
    assert_eq!(send(&mut ed, GET_CURRENT_POS, 0, 0), 0);
}
