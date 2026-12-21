//! Call tips: show/cancel lifecycle, the start position, highlight
//! range, colours, tab size, and the above/below flag.

use scintilla_core::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn call_tip_lifecycle() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2202, 0, 0), 0, "not active");
    let mut io = MessageIO::new(b"int foo(int)\0", &mut []);
    ed.dispatch(2200, 5, 0, &mut io); // CallTipShow at 5
    assert_eq!(send(&mut ed, 2202, 0, 0), 1, "active now");
    assert_eq!(send(&mut ed, 2203, 0, 0), 5, "start position");
    // SetPosStart overrides.
    send(&mut ed, 2214, 7, 0);
    assert_eq!(send(&mut ed, 2203, 0, 0), 7);
    // Cancel deactivates.
    send(&mut ed, 2201, 0, 0);
    assert_eq!(send(&mut ed, 2202, 0, 0), 0);
}

#[test]
fn call_tip_appearance_state() {
    let mut ed = Editor::new();
    // Colours (no getters upstream; exercised for coverage).
    send(&mut ed, 2205, 0x808080, 0); // back
    send(&mut ed, 2206, 0x101010, 0); // fore
    send(&mut ed, 2207, 0xFF0000, 0); // highlighted fore
    // Highlight range and tab size and position flag.
    send(&mut ed, 2204, 2, 6); // SetHlt(2, 6)
    send(&mut ed, 2212, 8, 0); // UseStyle tab size 8
    send(&mut ed, 2213, 1, 0); // above the line
}
