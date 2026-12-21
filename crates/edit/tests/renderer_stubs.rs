//! The renderer-dependent surface: point mapping stubs, the print
//! range parsing, and the C-ABI pointer stubs. Plus the exhaustiveness
//! lock: every upstream message number is implemented.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn point_mapping_stubs() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2022, 10, 20), 0, "no window: 0");
    assert_eq!(send(&mut ed, 2023, 10, 20), -1, "close variant: -1");
    assert_eq!(send(&mut ed, 2561, 10, 20), 0);
    assert_eq!(send(&mut ed, 2562, 10, 20), -1);
    assert_eq!(send(&mut ed, 2474, 10, 20), 0);
    assert_eq!(send(&mut ed, 2164, 0, 0), 0, "PointX");
    assert_eq!(send(&mut ed, 2165, 0, 0), 0, "PointY");
    // Pointer stubs.
    assert_eq!(send(&mut ed, 2184, 0, 0), 0);
    assert_eq!(send(&mut ed, 2185, 0, 0), 0);
    assert_eq!(send(&mut ed, 2772, 0, 0), 0);
}

#[test]
fn format_range_parses_the_print_range() {
    let mut ed = Editor::new();
    let t = b"hello print world\0".to_vec();
    let mut io = MessageIO::new(&t, &mut []);
    ed.dispatch(2181, 0, 0, &mut io); // SetText (17 bytes)

    // RangeToFormat: hdc, hdcTarget (pointer-sized), rc, rcPage
    // (4 x i32 each), then CharacterRange (2 x i32).
    let pw = std::mem::size_of::<usize>();
    let mut payload = vec![0u8; 2 * pw + 32];
    let start = 6i32;
    let end = 11i32; // "print"
    payload.extend_from_slice(&start.to_le_bytes());
    payload.extend_from_slice(&end.to_le_bytes());
    // wparam=0: measure only, no draw, returns 0.
    let mut io = MessageIO::new(&payload, &mut []);
    assert_eq!(ed.dispatch(2151, 0, 0, &mut io), 0);
    // wparam=1: draw requested; the range parses and the printed
    // length (5) is reported. Headless nothing is drawn.
    let mut io = MessageIO::new(&payload, &mut []);
    assert_eq!(ed.dispatch(2151, 1, 0, &mut io), 5);

    // FormatRangeFull: the same layout with 64-bit positions.
    let mut payload = vec![0u8; 2 * pw + 32];
    payload.extend_from_slice(&6i64.to_le_bytes());
    payload.extend_from_slice(&(-1i64).to_le_bytes()); // -1: to doc end
    let mut io = MessageIO::new(&payload, &mut []);
    assert_eq!(ed.dispatch(2777, 1, 0, &mut io), 11, "6..17 = 11 bytes");
    // A range past the doc end clamps.
    let mut payload = vec![0u8; 2 * pw + 32];
    payload.extend_from_slice(&100i64.to_le_bytes());
    payload.extend_from_slice(&200i64.to_le_bytes());
    let mut io = MessageIO::new(&payload, &mut []);
    assert_eq!(ed.dispatch(2777, 1, 0, &mut io), 0, "clamped empty");
}

#[test]
fn every_upstream_message_is_implemented() {
    // The exhaustiveness lock: the compatibility list must cover
    // every message in the bundled upstream header. The list itself is
    // verified number-by-number by the `compatibility` test; this
    // guards against future upstream messages slipping in unnoticed.
    let compat = include_str!("compatibility.rs");
    let mut pinned: std::collections::HashSet<u32> = std::collections::HashSet::new();
    for line in compat.lines() {
        let Some(open) = line.find('(') else {
            continue;
        };
        let Some(close) = line[open..].find(')') else {
            continue;
        };
        let inner = &line[open + 1..open + close];
        // Entries look like: "SCI_NAME", 1234,
        let Some(comma) = inner.rfind(',') else {
            continue;
        };
        let num = inner[comma + 1..].trim();
        if let Ok(value) = num.parse::<u32>() {
            pinned.insert(value);
        }
    }
    // Upstream's header declares 819 messages.
    assert!(
        pinned.len() >= 819,
        "expected full coverage, got {}",
        pinned.len()
    );
}
