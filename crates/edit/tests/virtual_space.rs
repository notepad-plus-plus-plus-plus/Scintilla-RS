//! Virtual space: `SCI_SETVIRTUALSPACEOPTIONS`, the VS accessors, and
//! realizing virtual columns as spaces when typing.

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

#[test]
fn options_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2597, 0, 0), 0);
    send(&mut ed, 2596, 3, 0); // RECTANGULARSELECTION | USERACCESSIBLE
    assert_eq!(send(&mut ed, 2597, 0, 0), 3);
}

#[test]
fn selection_vs_accessors_round_trip() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"line\0");
    send(&mut ed, 2160, 4, 4); // caret at the line end
    send(&mut ed, 2581, 0, 3); // GetSelectionNCaretVirtualSpace(0) == 0 first
    assert_eq!(send(&mut ed, 2581, 0, 0), 0, "zero by default");
    send(&mut ed, 2580, 0, 3); // SetSelectionNCaretVirtualSpace(0, 3)
    assert_eq!(send(&mut ed, 2581, 0, 0), 3);
    send(&mut ed, 2582, 0, 1); // anchor VS 1
    assert_eq!(send(&mut ed, 2583, 0, 0), 1);
    assert_eq!(send(&mut ed, 2726, 0, 0), 1, "ordered start VS");
    assert_eq!(send(&mut ed, 2727, 0, 0), 3, "ordered end VS");
}

#[test]
fn typing_realizes_virtual_space_as_spaces() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"line\0");
    send(&mut ed, 2160, 4, 4);
    send(&mut ed, 2580, 0, 2); // the caret sits 2 columns past the end
    send_text(&mut ed, 2170, 0, 0, b"X\0"); // ReplaceSel "X"
    assert_eq!(text_of(&mut ed), "line  X", "two spaces then X");
    assert_eq!(send(&mut ed, 2008, 0, 0), 7);
}

#[test]
fn rectangle_uses_virtual_space_when_enabled() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbe\ngamma\0");
    send(&mut ed, 2031, 2, 0);
    send(&mut ed, 2596, 1, 0); // SCVS_RECTANGULARSELECTION
    // Rectangle columns 2..4 from line 0 to line 1: line 1 ("be") is too
    // short, so its range ends in virtual space.
    send(&mut ed, 2160, 2, 8); // anchor (0,2), caret (1,2)
    send(&mut ed, 2422, 1, 0);
    send(&mut ed, 2592, 2, 0); // caret VS +2 → the right edge is column 4
    assert_eq!(send(&mut ed, 2570, 0, 0), 2);
    assert_eq!(send(&mut ed, 2593, 0, 0), 2, "rect caret VS");
    assert_eq!(send(&mut ed, 2581, 1, 0), 2, "line 1 caret VS = 2");
    assert_eq!(send(&mut ed, 2587, 1, 0), 8, "line 1 position at its end");
    // Typing into the rectangle realizes the VS on the short line.
    send_text(&mut ed, 2170, 0, 0, b"X\0");
    assert_eq!(text_of(&mut ed), "alXa\nbe  X\ngamma");
}

#[test]
fn target_vs_round_trip() {
    let mut ed = Editor::new();
    send(&mut ed, 2728, 0, 2);
    assert_eq!(send(&mut ed, 2729, 0, 0), 2);
    send(&mut ed, 2730, 0, 5);
    assert_eq!(send(&mut ed, 2731, 0, 0), 5);
}
