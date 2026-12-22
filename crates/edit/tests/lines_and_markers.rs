//! Integration tests for line metadata (markers, folding, line state),
//! caret navigation, and line commands, driven through the message
//! dispatch exactly like an upstream host would.

use notepadrust_edit::{Editor, FOLD_LEVEL_BASE, FOLD_LEVEL_HEADER_FLAG, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_query(
    editor: &mut Editor,
    msg: u32,
    wparam: usize,
    lparam: isize,
    out: &mut [u8],
) -> (isize, Vec<u8>) {
    let mut io = MessageIO::new(&[], out);
    let result = editor.dispatch(msg, wparam, lparam, &mut io);
    let n = result.max(0) as usize;
    (result, out[..n.min(out.len())].to_vec())
}

fn text_of(editor: &mut Editor) -> String {
    let mut out = [0u8; 256];
    let (_, bytes) = send_query(editor, 2182, 256, 0, &mut out);
    String::from_utf8(bytes).unwrap()
}

#[test]
fn marker_add_get_delete_roundtrip() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\nc\0");
    // SCI_MARKERADD: handles are sequential starting at 1.
    assert_eq!(send(&mut ed, 2043, 0, 1), 1);
    assert_eq!(send(&mut ed, 2043, 1, 1), 2);
    assert_eq!(send(&mut ed, 2043, 1, 2), 3);
    // SCI_MARKERGET returns the bit set.
    assert_eq!(send(&mut ed, 2046, 1, 0), 0b110);
    assert_eq!(send(&mut ed, 2046, 2, 0), 0);
    // SCI_MARKERDELETE removes one instance.
    send(&mut ed, 2044, 1, 1);
    assert_eq!(send(&mut ed, 2046, 1, 0), 0b100);
    // Marker numbers above MARKER_MAX are rejected.
    assert_eq!(send(&mut ed, 2043, 0, 32), -1);
    // Out of range lines are rejected.
    assert_eq!(send(&mut ed, 2043, 99, 1), -1);
}

#[test]
fn marker_search_and_handle_apis() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\nc\nd\0");
    send(&mut ed, 2043, 2, 3); // handle 1, line 2
    send(&mut ed, 2043, 3, 3); // handle 2, line 3
    // SCI_MARKERNEXT / SCI_MARKERPREVIOUS include the start line.
    assert_eq!(send(&mut ed, 2047, 0, 0b1000), 2);
    assert_eq!(send(&mut ed, 2047, 3, 0b1000), 3);
    assert_eq!(send(&mut ed, 2047, 4, 0b1000), -1);
    assert_eq!(send(&mut ed, 2048, 3, 0b1000), 3);
    assert_eq!(send(&mut ed, 2048, 2, 0b1000), 2);
    assert_eq!(send(&mut ed, 2048, 1, 0b1000), -1);
    // Handle queries.
    assert_eq!(send(&mut ed, 2017, 1, 0), 2); // MarkerLineFromHandle
    assert_eq!(send(&mut ed, 2017, 99, 0), -1);
    assert_eq!(send(&mut ed, 2732, 2, 0), 1); // MarkerHandleFromLine
    assert_eq!(send(&mut ed, 2733, 2, 0), 3); // MarkerNumberFromLine
    assert_eq!(send(&mut ed, 2732, 2, 1), -1); // no second marker
    // Delete by handle: line 2 loses its marker, line 3 keeps it.
    send(&mut ed, 2018, 1, 0); // MarkerDeleteHandle 1
    assert_eq!(send(&mut ed, 2046, 2, 0), 0);
    assert_eq!(send(&mut ed, 2046, 3, 0), 0b1000);
    assert_eq!(send(&mut ed, 2017, 1, 0), -1);
    assert_eq!(send(&mut ed, 2017, 2, 0), 3);
    // DeleteAllMarks for one number and for everything.
    send(&mut ed, 2043, 1, 5); // marker 5 on line 1
    send(&mut ed, 2045, 3, 0); // delete all marker-number 3
    assert_eq!(send(&mut ed, 2046, 1, 0), 0b100000, "marker 5 survives");
    assert_eq!(send(&mut ed, 2046, 3, 0), 0);
    send(&mut ed, 2045, usize::MAX, 0); // -1: all markers
    assert_eq!(send(&mut ed, 2046, 1, 0), 0);
}

#[test]
fn markers_follow_edits() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\nc\0");
    send(&mut ed, 2043, 1, 1); // bookmark on line 1
    // Insert a line above: the bookmark shifts down.
    send_text(&mut ed, 2003, 0, 0, b"x\n\0"); // InsertText at 0
    assert_eq!(send(&mut ed, 2017, 1, 0), 2);
    // Delete the line above: it shifts back. LineDelete works on the
    // caret line, so move the caret to line 0 first.
    send(&mut ed, 2024, 0, 0); // GotoLine 0
    send(&mut ed, 2338, 0, 0); // LineDelete
    assert_eq!(send(&mut ed, 2017, 1, 0), 1);
    // Delete the marked line itself: the marker merges into the line above.
    send(&mut ed, 2024, 1, 0); // GotoLine 1 ("b")
    send(&mut ed, 2338, 0, 0); // LineDelete
    assert_eq!(send(&mut ed, 2046, 0, 0), 0b10, "marker merged upward");
    assert_eq!(text_of(&mut ed), "a\nc");
}

#[test]
fn fold_levels_last_child_and_parent() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"h1\na\nb\nh2\nc\0");
    // Lines: h1(0) a(1) b(2) h2(3) c(4).
    let header1 = FOLD_LEVEL_BASE | 1 | FOLD_LEVEL_HEADER_FLAG;
    let body1 = FOLD_LEVEL_BASE | 2;
    let header2 = FOLD_LEVEL_BASE | 1 | FOLD_LEVEL_HEADER_FLAG;
    assert_eq!(
        send(&mut ed, 2222, 0, header1 as isize),
        FOLD_LEVEL_BASE as isize
    );
    send(&mut ed, 2222, 1, body1 as isize);
    send(&mut ed, 2222, 2, body1 as isize);
    send(&mut ed, 2222, 3, header2 as isize);
    send(&mut ed, 2222, 4, body1 as isize);
    // SCI_GETFOLDLEVEL reports what was set.
    assert_eq!(send(&mut ed, 2223, 2, 0), body1 as isize);
    // SCI_GETLASTCHILD: children of h1 are lines 1..=2.
    assert_eq!(send(&mut ed, 2224, 0, -1), 2);
    assert_eq!(send(&mut ed, 2224, 3, -1), 4);
    // A body line is its own last child.
    assert_eq!(send(&mut ed, 2224, 1, -1), 1);
    // SCI_GETFOLDPARENT.
    assert_eq!(send(&mut ed, 2225, 1, 0), 0);
    assert_eq!(send(&mut ed, 2225, 4, 0), 3);
    assert_eq!(send(&mut ed, 2225, 0, 0), -1);
}

#[test]
fn fold_expansion_controls_visibility() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"h1\na\nb\nh2\nc\0");
    let header = FOLD_LEVEL_BASE | 1 | FOLD_LEVEL_HEADER_FLAG;
    let body = FOLD_LEVEL_BASE | 2;
    send(&mut ed, 2222, 0, header as isize);
    send(&mut ed, 2222, 1, body as isize);
    send(&mut ed, 2222, 2, body as isize);
    send(&mut ed, 2222, 3, header as isize);
    send(&mut ed, 2222, 4, body as isize);
    // Everything expanded: all lines visible.
    for line in 0..5 {
        assert_eq!(send(&mut ed, 2228, line, 0), 1, "line {line} visible");
    }
    // Collapse h1: its children hide, h2 and its child stay visible.
    send(&mut ed, 2229, 0, 0); // SetFoldExpanded(h1, false)
    assert_eq!(send(&mut ed, 2228, 0, 0), 1);
    assert_eq!(send(&mut ed, 2228, 1, 0), 0);
    assert_eq!(send(&mut ed, 2228, 2, 0), 0);
    assert_eq!(send(&mut ed, 2228, 3, 0), 1);
    assert_eq!(send(&mut ed, 2228, 4, 0), 1);
    assert_eq!(send(&mut ed, 2230, 0, 0), 0); // GetFoldExpanded
    send(&mut ed, 2229, 3, 0);
    assert_eq!(send(&mut ed, 2228, 4, 0), 0);
    // Re-expand h1: children reappear.
    send(&mut ed, 2229, 0, 1);
    assert_eq!(send(&mut ed, 2228, 2, 0), 1);
}

#[test]
fn line_state_tracks_and_shifts() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\nc\0");
    assert_eq!(send(&mut ed, 2093, 1, 0), 0); // GetLineState default
    assert_eq!(send(&mut ed, 2092, 1, 42), 0); // SetLineState returns prev
    assert_eq!(send(&mut ed, 2093, 1, 0), 42);
    assert_eq!(send(&mut ed, 2094, 0, 0), 3); // GetMaxLineState
    // Inserting a line above shifts the state down.
    send_text(&mut ed, 2003, 0, 0, b"x\n\0");
    assert_eq!(send(&mut ed, 2093, 2, 0), 42);
    // The new line inherits the state of the line it was split from.
    send_text(&mut ed, 2003, 0, 0, b"y\0"); // split line 0
    assert_eq!(send(&mut ed, 2093, 1, 0), 0);
}

#[test]
fn word_navigation_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    // SCI_WORDRIGHT from 0 lands on the start of "beta".
    send(&mut ed, 2310, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 6);
    // Again: start of "gamma".
    send(&mut ed, 2310, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 11);
    // SCI_WORDLEFT from the document end: start of "gamma", then "beta".
    send(&mut ed, 2318, 0, 0); // DocumentEnd
    send(&mut ed, 2308, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 11);
    send(&mut ed, 2308, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 6);
    // SCI_WORDRIGHTEND from 6: end of "beta" (5 -> 10).
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    send(&mut ed, 2025, 6, 0); // GotoPos 6
    send(&mut ed, 2441, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 10);
    // SCI_WORDLEFTEND from 10: back over "beta" and its preceding space
    // (upstream NextWordEnd crosses trailing whitespace), then over "alpha".
    send(&mut ed, 2439, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 5);
    send(&mut ed, 2439, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
    // SCI_DOCUMENTSTART / SCI_DOCUMENTEND.
    send(&mut ed, 2316, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
    send(&mut ed, 2318, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 16);
}

#[test]
fn home_line_end_and_vchome() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"    indented code\0");
    // SCI_LINEEND from 3.
    send(&mut ed, 2025, 3, 0);
    send(&mut ed, 2314, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 17);
    // SCI_VCHOME from the end: first non-blank column (4).
    send(&mut ed, 2331, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 4);
    // SCI_VCHOME again (already at text start): line start (0).
    send(&mut ed, 2331, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
    // SCI_HOME.
    send(&mut ed, 2025, 10, 0);
    send(&mut ed, 2312, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
}

#[test]
fn word_part_navigation_camel_case() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"camelCase one_two\0");
    // SCI_WORDPARTRIGHT from 0: hump at 5 ('C'), end of word at 9.
    send(&mut ed, 2392, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 5);
    send(&mut ed, 2392, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 9);
    // From the space: skip spaces forward, land on "one".
    send(&mut ed, 2392, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 10);
    // Lowercase run stops at the '_' separator.
    send(&mut ed, 2392, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 13);
    // From the separator, the "two" run continues to the word end.
    send(&mut ed, 2392, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 17);
    // SCI_WORDPARTLEFT from the end: the character-based walk steps
    // 17 -> 14 (start of "two") -> 10 (start of "one": the '_' run is
    // crossed by the separator-skip loop, which continues into the
    // previous word run) -> 9 (the space) -> 5 (the hump) -> 0.
    send(&mut ed, 2390, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 14);
    send(&mut ed, 2390, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 10);
    send(&mut ed, 2390, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 9);
    // Back over the space, then to the hump and the word start.
    send(&mut ed, 2390, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 5);
    send(&mut ed, 2390, 0, 0);
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
}

#[test]
fn delete_by_word_and_line_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    send(&mut ed, 2025, 6, 0); // caret on "beta" start
    send(&mut ed, 2335, 0, 0); // DelWordLeft
    let (_, bytes) = send_query(&mut ed, 2182, 64, 0, &mut [0u8; 64]);
    assert_eq!(bytes, b"beta gamma");
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
    send(&mut ed, 2336, 0, 0); // DelWordRight
    let (_, bytes) = send_query(&mut ed, 2182, 64, 0, &mut [0u8; 64]);
    assert_eq!(bytes, b"gamma");
    // DelLineLeft / DelLineRight.
    send_text(&mut ed, 2181, 0, 0, b"keep drop tail\0");
    send(&mut ed, 2025, 5, 0);
    send(&mut ed, 2395, 0, 0); // DelLineLeft
    let (_, bytes) = send_query(&mut ed, 2182, 64, 0, &mut [0u8; 64]);
    assert_eq!(bytes, b"drop tail");
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
    send(&mut ed, 2025, 4, 0);
    send(&mut ed, 2396, 0, 0); // DelLineRight
    let (_, bytes) = send_query(&mut ed, 2182, 64, 0, &mut [0u8; 64]);
    assert_eq!(bytes, b"drop");
}

#[test]
fn line_delete_transpose_duplicate() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one\ntwo\nthree\0");
    // SCI_LINETRANSPOSE with caret on line 1 swaps lines 0 and 1.
    send(&mut ed, 2024, 1, 0); // GotoLine 1
    send(&mut ed, 2339, 0, 0);
    assert_eq!(text_of(&mut ed), "two\none\nthree");
    assert_eq!(send(&mut ed, 2008, 0, 0), 4, "caret at swapped line start");
    // Undo removes the whole transposition.
    send(&mut ed, 2176, 0, 0);
    assert_eq!(text_of(&mut ed), "one\ntwo\nthree");
    // SCI_LINEDUPLICATE duplicates the caret line using the document's
    // EOL mode (upstream inserts EOLString). Switch to LF for a clean
    // assertion.
    send(&mut ed, 2031, 2, 0); // SetEOLMode LF
    send(&mut ed, 2024, 0, 0);
    send(&mut ed, 2404, 0, 0);
    assert_eq!(text_of(&mut ed), "one\none\ntwo\nthree");
    // SCI_LINEDELETE removes the line including its terminator.
    send(&mut ed, 2338, 0, 0);
    assert_eq!(text_of(&mut ed), "one\ntwo\nthree");
}

#[test]
fn lines_joins_target_range() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\ngamma\0");
    send(&mut ed, 2190, 0, 0); // SetTargetStart
    send(&mut ed, 2192, 17, 0); // SetTargetEnd
    send(&mut ed, 2288, 0, 0); // LinesJoin
    assert_eq!(text_of(&mut ed), "alpha beta gamma");
}

#[test]
fn target_whole_document() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"some text\0");
    send(&mut ed, 2190, 3, 0);
    send(&mut ed, 2192, 3, 0);
    send(&mut ed, 2690, 0, 0); // TargetWholeDocument
    assert_eq!(send(&mut ed, 2191, 0, 0), 0);
    assert_eq!(send(&mut ed, 2193, 0, 0), 9);
    // SearchInTarget now sees the whole document.
    assert_eq!(send_text(&mut ed, 2197, 4, 0, b"text"), 5);
}
