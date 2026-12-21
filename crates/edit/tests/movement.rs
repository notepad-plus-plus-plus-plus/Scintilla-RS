//! Movement commands: the extend variants build selections, movement applies
//! to every selection, and vertical movement keeps the byte column.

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
fn char_movement_and_extend() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"abc\n\0");
    send(&mut ed, 2160, 0, 1);
    send(&mut ed, 2306, 0, 0); // CharRight
    assert_eq!(send(&mut ed, 2008, 0, 0), 2);
    send(&mut ed, 2305, 0, 0); // CharLeftExtend
    assert_eq!(send(&mut ed, 2008, 0, 0), 1, "caret moved back");
    assert_eq!(send(&mut ed, 2009, 0, 0), 2, "anchor stayed at 2");
    assert_eq!(send(&mut ed, 2143, 0, 0), 1, "ordered start 1");
    // CharLeft crosses line boundaries; at document start it stops.
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2304, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
    // CharRightExtend builds a selection over "abc".
    send(&mut ed, 2307, 0, 0);
    send(&mut ed, 2307, 0, 0);
    send(&mut ed, 2307, 0, 0);
    assert_eq!(send(&mut ed, 2145, 0, 0), 3, "selection covers abc");
}

#[test]
fn word_and_line_end_extend() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2311, 0, 0); // WordRightExtend
    assert_eq!(send(&mut ed, 2145, 0, 0), 6, "to the next word start");
    send(&mut ed, 2311, 0, 0);
    assert_eq!(send(&mut ed, 2145, 0, 0), 11, "to the third word start");
    send(&mut ed, 2315, 0, 0); // LineEndExtend
    assert_eq!(send(&mut ed, 2145, 0, 0), 16, "to the line end");
    send(&mut ed, 2313, 0, 0); // HomeExtend
    assert_eq!(send(&mut ed, 2145, 0, 0), 0, "back to the line start");
    // Plain movement collapses to an empty range at the destination.
    send(&mut ed, 2314, 0, 0); // LineEnd
    assert_eq!(send(&mut ed, 2008, 0, 0), 16);
    assert_eq!(send(&mut ed, 2143, 0, 0), 16, "anchor follows");
}

#[test]
fn vertical_movement_keeps_the_column() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"abcdef\nxy\nlonger line\0");
    send(&mut ed, 2160, 0, 2); // caret at 2 ("c")
    send(&mut ed, 2300, 0, 0); // LineDown
    assert_eq!(
        send(&mut ed, 2008, 0, 0),
        9,
        "line 1 starts at 7 + column 2"
    );
    send(&mut ed, 2300, 0, 0); // LineDown to "longer line"
    assert_eq!(
        send(&mut ed, 2008, 0, 0),
        12,
        "line 2 starts at 10 + column 2"
    );
    send(&mut ed, 2302, 0, 0); // LineUp
    assert_eq!(send(&mut ed, 2008, 0, 0), 9);
    // Clamped to the destination line's end.
    send(&mut ed, 2160, 0, 5); // column 5 on "abcdef"
    send(&mut ed, 2300, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 9, "clamped to 'xy' end");
    // At the first and last lines the caret stays.
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2302, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
}

#[test]
fn movement_moves_every_selection() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta\0");
    send(&mut ed, 2160, 0, 0);
    send(&mut ed, 2573, 6, 6);
    send(&mut ed, 2311, 0, 0); // WordRightExtend moves both carets
    assert_eq!(send(&mut ed, 2587, 0, 0), 6, "range 0 caret");
    assert_eq!(send(&mut ed, 2587, 1, 0), 10, "range 1 caret");
    // Plain movement collapses each range to its new caret.
    send(&mut ed, 2308, 0, 0); // WordLeft
    assert_eq!(send(&mut ed, 2587, 0, 0), 0);
    assert_eq!(send(&mut ed, 2587, 1, 0), 6);
    assert_eq!(send(&mut ed, 2575, 0, 0), 1, "main unchanged");
}

#[test]
fn document_start_and_end() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\0");
    send(&mut ed, 2318, 0, 0); // DocumentEnd
    assert_eq!(send(&mut ed, 2008, 0, 0), 3);
    send(&mut ed, 2317, 0, 0); // DocumentStartExtend
    assert_eq!(send(&mut ed, 2008, 0, 0), 0, "caret moved to start");
    assert_eq!(send(&mut ed, 2009, 0, 0), 3, "anchor stayed at the end");
    assert_eq!(send(&mut ed, 2143, 0, 0), 0, "ordered start is the caret");
    send(&mut ed, 2316, 0, 0); // DocumentStart plain
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
}
