//! Scroll and position state: top line, x offset, scroll width and its
//! tracking flag, end-at-last-line, and the LineScroll family arithmetic.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn top_line_and_x_offset() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2152, 0, 0), 0);
    send(&mut ed, 2613, 4, 0); // SetFirstVisibleLine(4)
    assert_eq!(send(&mut ed, 2152, 0, 0), 4);
    assert_eq!(send(&mut ed, 2398, 0, 0), 0);
    send(&mut ed, 2397, 30, 0); // SetXOffset(30)
    assert_eq!(send(&mut ed, 2398, 0, 0), 30);
}

#[test]
fn line_scroll_moves_both_axes() {
    let mut ed = Editor::new();
    // LineScroll(dx=10 pixels, dy=3 lines) returns 1 like upstream.
    assert_eq!(send(&mut ed, 2168, 10, 3), 1);
    assert_eq!(send(&mut ed, 2152, 0, 0), 3);
    assert_eq!(send(&mut ed, 2398, 0, 0), 10);
    // Negative deltas work.
    assert_eq!(send(&mut ed, 2168, (-4isize) as usize, -1), 1);
    assert_eq!(send(&mut ed, 2152, 0, 0), 2);
    assert_eq!(send(&mut ed, 2398, 0, 0), 6);
    // LineScrollUp/Down step by one line.
    send(&mut ed, 2342, 0, 0); // LineScrollDown
    assert_eq!(send(&mut ed, 2152, 0, 0), 3);
    send(&mut ed, 2343, 0, 0); // LineScrollUp
    assert_eq!(send(&mut ed, 2152, 0, 0), 2);
}

#[test]
fn scroll_width_and_end_at_last_line() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2275, 0, 0), 0);
    send(&mut ed, 2274, 500, 0); // SetScrollWidth
    assert_eq!(send(&mut ed, 2275, 0, 0), 500);
    assert_eq!(send(&mut ed, 2517, 0, 0), 0, "tracking off");
    send(&mut ed, 2516, 1, 0);
    assert_eq!(send(&mut ed, 2517, 0, 0), 1);
    assert_eq!(send(&mut ed, 2278, 0, 0), 1, "end-at-last-line default on");
    send(&mut ed, 2277, 0, 0);
    assert_eq!(send(&mut ed, 2278, 0, 0), 0);
}

#[test]
fn headless_view_queries() {
    let mut ed = Editor::new();
    // No rendering surface: zero lines on screen, scrolls are no-ops.
    assert_eq!(send(&mut ed, 2370, 0, 0), 0);
    send(&mut ed, 2169, 0, 0); // ScrollCaret
    send(&mut ed, 2569, 0, 5); // ScrollRange
}
