//! Explicit tab stops, RGBA image plumbing, margin padding, scrollbar
//! visibility, and AddStyledText's alternating byte format.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn tab_stops_round_trip() {
    let mut ed = Editor::new();
    // No stops: GetNextTabStop returns 0.
    assert_eq!(send(&mut ed, 2677, 5, 0), 0);
    send(&mut ed, 2676, 5, 20); // AddTabStop(5, 20)
    send(&mut ed, 2676, 5, 44);
    assert_eq!(send(&mut ed, 2677, 5, 0), 20);
    assert_eq!(send(&mut ed, 2677, 5, 20), 44);
    assert_eq!(send(&mut ed, 2677, 5, 44), 0, "none after the last");
    assert_eq!(send(&mut ed, 2677, 4, 0), 0, "other line untouched");
    // ClearTabStops resets.
    send(&mut ed, 2675, 5, 0);
    assert_eq!(send(&mut ed, 2677, 5, 0), 0);
}

#[test]
fn rgba_image_dimensions_and_markers() {
    let mut ed = Editor::new();
    // Pending dimensions then a marker image.
    send(&mut ed, 2624, 16, 0); // width
    send(&mut ed, 2625, 16, 0); // height
    send(&mut ed, 2651, 200, 0); // scale 200%
    let mut io = MessageIO::new(&[1u8; 16 * 16 * 4], &mut []);
    ed.dispatch(2626, 2, 0, &mut io); // MarkerDefineRGBAImage(2)
    // The pixels were accepted; nothing observable through messages
    // (rendering reads the crate API), so also exercise Register.
    let mut io = MessageIO::new(&[2u8; 16 * 16 * 4], &mut []);
    ed.dispatch(2627, 5, 0, &mut io); // RegisterRGBAImage(5)
}

#[test]
fn margins_scrollbars_and_options() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2156, 0, 0), 0, "no left padding default");
    send(&mut ed, 2155, 0, 3); // SetMarginLeft(3)
    assert_eq!(send(&mut ed, 2156, 0, 0), 3);
    assert_eq!(send(&mut ed, 2158, 0, 0), 0);
    send(&mut ed, 2157, 0, 5); // SetMarginRight(5)
    assert_eq!(send(&mut ed, 2158, 0, 0), 5);
    // Scrollbars visible by default.
    assert_eq!(send(&mut ed, 2131, 0, 0), 1);
    assert_eq!(send(&mut ed, 2281, 0, 0), 1);
    send(&mut ed, 2130, 0, 0);
    assert_eq!(send(&mut ed, 2131, 0, 0), 0);
    send(&mut ed, 2280, 0, 0);
    assert_eq!(send(&mut ed, 2281, 0, 0), 0);
    // Margin options.
    assert_eq!(send(&mut ed, 2557, 0, 0), 0);
    send(&mut ed, 2539, 2, 0); // SC_MARGINOPTION_SUBLINESELECT
    assert_eq!(send(&mut ed, 2557, 0, 0), 2);
}

#[test]
fn add_styled_text_inserts_text_and_styles() {
    let mut ed = Editor::new();
    let t = b"ab\0".to_vec();
    let mut io = MessageIO::new(&t, &mut []);
    ed.dispatch(2181, 0, 0, &mut io); // SetText "ab"
    // Caret at 2 (end); AddStyledText: "xy" with styles 1,2.
    send(&mut ed, 2160, 2, 2);
    let payload: &[u8] = &[b'x', 1, b'y', 2];
    let mut io = MessageIO::new(payload, &mut []);
    ed.dispatch(2002, payload.len(), 0, &mut io);
    assert_eq!(send(&mut ed, 2006, 0, 0), 4, "xy appended");
    assert_eq!(send(&mut ed, 2007, 2, 0), b'x' as isize, "char at 2");
    assert_eq!(send(&mut ed, 2038, 2, 0), 1, "style of x = 1");
    assert_eq!(send(&mut ed, 2038, 3, 0), 2, "style of y = 2");
    assert_eq!(send(&mut ed, 2008, 0, 0), 4, "caret after the insert");
    // AllocateLines: capacity reservation, no text change.
    send(&mut ed, 2089, 1000, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 4);
}
