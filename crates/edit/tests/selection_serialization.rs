//! Selection serialization: the upstream wire format (mode prefix,
//! main index, ranges with virtual space) and its parser, plus
//! ReplaceRectangular and ReplaceTargetMinimal.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn setup(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(2181, 0, 0, &mut io);
}

fn serialized(editor: &mut Editor) -> String {
    let mut out = [0u8; 256];
    let mut io = MessageIO::new(&[], &mut out);
    let n = editor.dispatch(2785, 0, 0, &mut io) as usize;
    String::from_utf8_lossy(&out[..n]).into_owned()
}

#[test]
fn stream_selection_serializes_positions() {
    let mut ed = Editor::new();
    setup(&mut ed, b"abcdef");
    send(&mut ed, 2160, 5, 2); // SetSel(start 5, end 2)
    assert_eq!(serialized(&mut ed), "5-2", "anchor then caret");
    // Empty selection: one number.
    send(&mut ed, 2160, 3, 3);
    assert_eq!(serialized(&mut ed), "3");
    // Multi-selection with the main index.
    send(&mut ed, 2573, 1, 2); // AddSelection(1, 2)
    send(&mut ed, 2568, 1, 0); // SetMainSelection(1)
    let text = serialized(&mut ed);
    assert!(text.starts_with("#1,"), "main index first: got {text}");
}

#[test]
fn set_selection_serialized_round_trip() {
    let mut ed = Editor::new();
    setup(&mut ed, b"abcdef");
    // Set from serialized text.
    let mut io = MessageIO::new(b"1-4\0", &mut []);
    ed.dispatch(2784, 0, 0, &mut io);
    assert_eq!(send(&mut ed, 2008, 0, 0), 4, "caret");
    assert_eq!(send(&mut ed, 2009, 0, 0), 1, "anchor");
    // Round trip: what we get back re-sets identically.
    let text = serialized(&mut ed);
    let payload = format!("{text}\0");
    let mut io = MessageIO::new(payload.as_bytes(), &mut []);
    ed.dispatch(2784, 0, 0, &mut io);
    assert_eq!(serialized(&mut ed), text, "stable round trip");
    // Malformed: resets to an empty selection at 0.
    let mut io = MessageIO::new(b"xyz\0", &mut []);
    ed.dispatch(2784, 0, 0, &mut io);
    assert_eq!(serialized(&mut ed), "0");
    // Multi-range with main index round-trips.
    let mut io = MessageIO::new(b"#1,0-1,2-3\0", &mut []);
    ed.dispatch(2784, 0, 0, &mut io);
    let text = serialized(&mut ed);
    assert_eq!(text, "#1,0-1,2-3");
    assert_eq!(send(&mut ed, 2570, 0, 0), 2, "two selections");
    assert_eq!(
        send(&mut ed, 2008, 0, 0),
        3,
        "main caret is the second range"
    );
}

#[test]
fn rectangular_serialization() {
    let mut ed = Editor::new();
    setup(&mut ed, b"ab\ncd\nef");
    // Enter rectangle mode with corners at (0,0) and (2,2).
    send(&mut ed, 2659, 1, 0); // ChangeSelectionMode(rectangle)
    send(&mut ed, 2590, 0, 0); // SetRectangularSelectionAnchor(0)
    send(&mut ed, 2588, 2, 0); // SetRectangularSelectionCaret(2)
    let text = serialized(&mut ed);
    assert!(text.starts_with('R'), "rectangle prefix: got {text}");
    assert!(text.contains("0-2"), "the base range: got {text}");
    // Parse back: still a rectangle.
    let payload = format!("{text}\0");
    let mut io = MessageIO::new(payload.as_bytes(), &mut []);
    ed.dispatch(2784, 0, 0, &mut io);
    assert_eq!(send(&mut ed, 2372, 0, 0), 1, "still rectangular");
}

#[test]
fn replace_rectangular() {
    let mut ed = Editor::new();
    setup(&mut ed, b"ab\ncd\nef");
    // Caret at (0,0); replace with a 3-line rectangle "XY".
    send(&mut ed, 2160, 0, 0);
    let payload = b"XY\nZW\nQW";
    let mut io = MessageIO::new(payload, &mut []);
    ed.dispatch(2771, payload.len(), 0, &mut io);
    // Each line received its fragment at column 0.
    let mut out = [0u8; 32];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2153, 0, 0, &mut io) as usize; // GetLine(0)
    assert_eq!(&out[..n], b"XYab\n", "line 0 (SetText keeps LF)");
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2153, 1, 0, &mut io) as usize;
    assert_eq!(&out[..n], b"ZWcd\n", "line 1");
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2153, 2, 0, &mut io) as usize;
    assert_eq!(&out[..n], b"QWef", "last line has no terminator");
}

#[test]
fn replace_target_minimal_and_replaces_target() {
    let mut ed = Editor::new();
    setup(&mut ed, b"hello world");
    send(&mut ed, 2686, 6, 11); // SetTargetRange(6, 11)
    let mut io = MessageIO::new(b"there\0", &mut []);
    let n = ed.dispatch(2779, usize::MAX, 0, &mut io);
    assert_eq!(n, 5, "5 bytes written");
    let mut out = [0u8; 32];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2182, 31, 0, &mut io) as usize; // GetText(31)
    assert_eq!(&out[..n], b"hello there");
    // Target end moved to start + 5.
    assert_eq!(send(&mut ed, 2191, 0, 0), 6, "target start kept");
}
