//! Per-style font metrics (upstream `vs.styles[style]`'s fonts): the
//! host supplies a width table per style through
//! `Editor::set_style_width_table`; `SCI_TEXTWIDTH` measures with the
//! style's own font, and the line layout gives every byte its own
//! style's advance (point mapping and wrapping follow automatically).

use notepadrust_edit::{Editor, MessageIO, WidthTable};

const SET_TEXT: u32 = 2181;
const TEXT_WIDTH: u32 = 2276;
const GET_LENGTH: u32 = 2006;
const POSITION_FROM_POINT: u32 = 2022;
const POINT_X_FROM_POSITION: u32 = 2164;
const POINT_Y_FROM_POSITION: u32 = 2165;
const START_STYLING: u32 = 2032;
const SET_STYLING: u32 = 2033;
const SET_WRAP_MODE: u32 = 2268;

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, text: &[u8]) -> isize {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(msg, 0, 0, &mut io)
}

fn measure(editor: &mut Editor, style: usize, text: &[u8]) -> isize {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(TEXT_WIDTH, style, 0, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    send_text(editor, SET_TEXT, text);
}

#[test]
fn text_width_uses_the_styles_own_font() {
    let mut ed = Editor::new();
    // Base font: 10px; style 5's font: 20px.
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_style_width_table(5, WidthTable::uniform(20));
    // Measuring with style 5's font: "hello" is 5×20 = 100px.
    assert_eq!(measure(&mut ed, 5, b"hello"), 100);
    // The base style measures 5×10 = 50px.
    assert_eq!(measure(&mut ed, 0, b"hello"), 50);
    // A style with no table of its own falls back to the base.
    assert_eq!(measure(&mut ed, 7, b"hello"), 50);
    // Tabs expand inside the style's own metrics: a tab is 8 cells
    // wide at 20px = 160px.
    assert_eq!(measure(&mut ed, 5, b"\t"), 160);
}

#[test]
fn layout_gives_each_byte_its_own_styles_advance() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_style_width_table(5, WidthTable::uniform(20));
    set_text(&mut ed, b"abcdefgh");
    // Style the second half (bytes 4..8) as style 5.
    send(&mut ed, START_STYLING, 4, 0);
    send(&mut ed, SET_STYLING, 4, 5);
    // The halves: "abcd" 4×10 = 40px, then "efgh" 4×20 = 80px.
    assert_eq!(send(&mut ed, POINT_X_FROM_POSITION, 4, 0), 40);
    assert_eq!(send(&mut ed, POINT_X_FROM_POSITION, 8, 0), 120);
    // Position-from-point agrees on the same geometry.
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 50, 0), 5);
    assert_eq!(send(&mut ed, POSITION_FROM_POINT, 41, 0), 4);
}

#[test]
fn wrap_breaks_follow_styled_widths() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    ed.set_style_width_table(5, WidthTable::uniform(20));
    send(&mut ed, SET_WRAP_MODE, 1, 0); // word wrap
    // 15 bytes = 150px base; styled half doubles part of it.
    ed.set_wrap_width(100);
    set_text(&mut ed, b"aaa bbb ccc ddd");
    send(&mut ed, START_STYLING, 8, 0);
    send(&mut ed, SET_STYLING, 7, 5); // "ccc ddd" at 20px
    // The styled half is 7×20 = 140px alone, well past 100px: the
    // wrap must break inside it. Total before "ccc" is 80px.
    // Everything from byte 8 onward is on a later row.
    assert_eq!(send(&mut ed, POINT_Y_FROM_POSITION, 7, 0), 0);
    assert_eq!(
        send(&mut ed, POINT_Y_FROM_POSITION, 8, 0) / 16,
        1,
        "styled bytes wrap onto later rows"
    );
    // Document length sanity.
    assert_eq!(send(&mut ed, GET_LENGTH, 0, 0), 15);
}

#[test]
fn no_style_tables_keeps_base_geometry() {
    let mut ed = Editor::new();
    ed.set_char_width_table(WidthTable::uniform(10));
    set_text(&mut ed, b"abcdefgh");
    assert_eq!(send(&mut ed, POINT_X_FROM_POSITION, 8, 0), 80);
    // Styling without per-style metrics changes nothing: there is no
    // font for style 5, so the base table still measures.
    send(&mut ed, START_STYLING, 0, 0);
    send(&mut ed, SET_STYLING, 4, 5);
    assert_eq!(send(&mut ed, POINT_X_FROM_POSITION, 8, 0), 80);
}
