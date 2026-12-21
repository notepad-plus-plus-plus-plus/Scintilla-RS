//! Document-model integration tests: edits, UTF-8 boundaries, line
//! terminators, styling across edits, and whole-document operations.

use notepadrust_edit::{Document, EolMode, Error};

fn text(doc: &Document) -> String {
    String::from_utf8(doc.slice_copy(0..doc.len()).unwrap()).unwrap()
}

#[test]
fn insert_and_retrieve_text() {
    let mut doc = Document::new();
    doc.insert_str(0, "hello").unwrap();
    doc.insert_str(5, " world").unwrap();
    assert_eq!(text(&doc), "hello world");
    assert_eq!(doc.len(), 11);
    doc.delete_range(5..11).unwrap();
    assert_eq!(text(&doc), "hello");
    doc.insert_bytes(5, b"!").unwrap();
    assert_eq!(text(&doc), "hello!");
}

#[test]
fn edits_reject_non_char_boundaries() {
    let mut doc = Document::new();
    doc.insert_str(0, "héllo").unwrap();
    // 'é' is two bytes; position 2 is mid-character.
    assert_eq!(
        doc.insert_str(2, "x"),
        Err(Error::NotCharBoundary { pos: 2 })
    );
    assert_eq!(text(&doc), "héllo");
    assert_eq!(
        doc.delete_range(1..2),
        Err(Error::NotCharBoundaryRange { start: 1, end: 2 })
    );
    // Boundary positions are fine.
    doc.insert_str(3, "X").unwrap();
    assert_eq!(text(&doc), "héXllo");
}

#[test]
fn insert_rejects_invalid_utf8_bytes() {
    let mut doc = Document::new();
    assert_eq!(doc.insert_bytes(0, &[0xFF, 0xFE]), Err(Error::InvalidUtf8));
    assert!(doc.is_empty());
}

#[test]
fn line_tracking_with_mixed_endings() {
    let mut doc = Document::new();
    doc.insert_str(0, "alpha\r\nbeta\rgamma\ndelta").unwrap();
    assert_eq!(doc.line_count(), 4);
    // Any of CR, LF, CRLF terminates a line.
    assert_eq!(doc.line_start(1).unwrap(), 7); // "beta"
    assert_eq!(doc.line_start(2).unwrap(), 12); // "gamma"
    assert_eq!(doc.line_start(3).unwrap(), 18); // "delta"
    assert_eq!(doc.line_from_position(0), 0);
    assert_eq!(doc.line_from_position(7), 1);
    assert_eq!(doc.line_from_position(11), 1);
    assert_eq!(doc.line_from_position(12), 2);
    // Line end excludes the terminator.
    assert_eq!(doc.line_end_position(0).unwrap(), 5);
    assert_eq!(doc.line_end_position(1).unwrap(), 11);
    assert_eq!(doc.line_end_position(3).unwrap(), doc.len());
    // LineLength includes the terminator.
    assert_eq!(doc.line_length(0).unwrap(), 7); // "alpha\r\n"
    assert_eq!(doc.line_length(1).unwrap(), 5); // "beta\r"
    let line2 = doc.line_bytes(2).unwrap();
    assert_eq!(line2, b"gamma\n");
}

#[test]
fn line_index_stays_correct_through_edits() {
    let mut doc = Document::new();
    doc.insert_str(0, "one\ntwo\nthree").unwrap();
    assert_eq!(doc.line_count(), 3);

    // Insert a line end in the middle of line 2.
    doc.insert_str(5, "X\nY").unwrap(); // "one\ntX\nYwo\nthree"
    assert_eq!(text(&doc), "one\ntX\nYwo\nthree");
    assert_eq!(doc.line_count(), 4);
    assert_eq!(doc.line_bytes(1).unwrap(), b"tX\n");
    assert_eq!(doc.line_bytes(2).unwrap(), b"Ywo\n");

    // Insert at a line start: the line keeps starting at the same offset.
    doc.insert_str(7, "Z").unwrap(); // "Z" before "Ywo"
    assert_eq!(text(&doc), "one\ntX\nZYwo\nthree");
    assert_eq!(doc.line_start(2).unwrap(), 7);
    assert_eq!(doc.line_count(), 4);

    // Delete a line end: the middle line disappears.
    doc.delete_range(4..7).unwrap(); // remove "tX\n" -> "one\nZYwo\nthree"
    assert_eq!(text(&doc), "one\nZYwo\nthree");
    assert_eq!(doc.line_count(), 3);
    assert_eq!(doc.line_bytes(0).unwrap(), b"one\n");
    assert_eq!(doc.line_bytes(1).unwrap(), b"ZYwo\n");
}

#[test]
fn deleting_terminator_merges_lines() {
    let mut doc = Document::new();
    doc.insert_str(0, "ab\ncd").unwrap();
    assert_eq!(doc.line_count(), 2);
    // Delete exactly "ab\n": the second line start must vanish, not wrap to 0.
    doc.delete_range(0..3).unwrap();
    assert_eq!(text(&doc), "cd");
    assert_eq!(doc.line_count(), 1);
    assert_eq!(doc.line_start(0).unwrap(), 0);
}

#[test]
fn delete_across_multiple_lines() {
    let mut doc = Document::new();
    doc.insert_str(0, "aa\nbb\ncc\ndd").unwrap();
    // Remove "bb\ncc\n" (bytes 3..9): lines merge to "aa\ndd".
    doc.delete_range(3..9).unwrap();
    assert_eq!(text(&doc), "aa\ndd");
    assert_eq!(doc.line_count(), 2);
    assert_eq!(doc.line_bytes(1).unwrap(), b"dd");
}

#[test]
fn styling_survives_edits() {
    let mut doc = Document::new();
    doc.insert_str(0, "abcdef").unwrap();
    doc.start_styling(2);
    doc.set_styling(2, 7);
    assert_eq!(doc.style_at(2), 7);
    assert_eq!(doc.style_at(3), 7);
    assert_eq!(doc.style_at(1), 0);
    assert_eq!(doc.style_at(4), 0);
    assert_eq!(doc.end_styled(), 4);

    // Insert before styled text shifts the style bytes.
    doc.insert_str(0, "XY").unwrap();
    assert_eq!(doc.style_at(4), 7);
    assert_eq!(doc.style_at(2), 0);

    // Deleting styled text removes its styles.
    doc.delete_range(4..6).unwrap();
    assert_eq!(doc.style_at(4), 0);
    assert_eq!(doc.style_at(5), 0);
}

#[test]
fn clear_document_style_resets() {
    let mut doc = Document::new();
    doc.insert_str(0, "abc").unwrap();
    doc.start_styling(0);
    doc.set_styling(3, 9);
    assert_eq!(doc.style_at(0), 9);
    doc.clear_document_style();
    assert_eq!(doc.style_at(0), 0);
    assert_eq!(doc.end_styled(), 0);
}

#[test]
fn convert_eols_roundtrip() {
    let mut doc = Document::new();
    doc.set_eol_mode(EolMode::Lf);
    doc.insert_str(0, "a\r\nb\rc\nd").unwrap();
    doc.convert_eols(EolMode::Lf).unwrap();
    assert_eq!(text(&doc), "a\nb\nc\nd");
    assert_eq!(doc.eol_mode(), EolMode::Lf);
    doc.convert_eols(EolMode::Crlf).unwrap();
    assert_eq!(text(&doc), "a\r\nb\r\nc\r\nd");
    assert_eq!(doc.line_count(), 4);
    doc.convert_eols(EolMode::Cr).unwrap();
    assert_eq!(text(&doc), "a\rb\rc\rd");
}

#[test]
fn positions_walk_utf8_boundaries() {
    let mut doc = Document::new();
    doc.insert_str(0, "aéz").unwrap(); // 'é' = bytes 1..3
    assert_eq!(doc.position_after(0), 1);
    assert_eq!(doc.position_after(1), 3, "skips the continuation byte");
    assert_eq!(doc.position_after(3), 4);
    assert_eq!(doc.position_after(4), 4, "clamped at end");
    assert_eq!(doc.position_before(3), 1);
    assert_eq!(doc.position_before(1), 0);
    assert_eq!(doc.position_before(0), 0);
    assert_eq!(doc.byte_at(1), 0xC3);
    assert_eq!(doc.byte_at(99), 0, "past end reads 0");
}

#[test]
fn set_text_replaces_as_one_undoable_step() {
    let mut doc = Document::new();
    doc.insert_str(0, "first").unwrap();
    doc.set_text("second").unwrap();
    assert_eq!(text(&doc), "second");
    assert!(doc.can_undo());
    doc.undo();
    assert_eq!(text(&doc), "first");
    doc.redo();
    assert_eq!(text(&doc), "second");
}

#[test]
fn clear_all_empties_everything() {
    let mut doc = Document::new();
    doc.insert_str(0, "a\nb").unwrap();
    doc.start_styling(0);
    doc.set_styling(3, 3);
    doc.clear_all();
    assert!(doc.is_empty());
    assert_eq!(doc.line_count(), 1);
    assert!(!doc.can_undo());
    assert_eq!(doc.style_at(0), 0);
}

#[test]
fn read_only_blocks_edits_but_allows_reading() {
    let mut doc = Document::new();
    doc.insert_str(0, "frozen").unwrap();
    doc.set_read_only(true);
    assert!(doc.is_read_only());
    assert_eq!(doc.insert_str(0, "x"), Err(Error::ReadOnly));
    assert_eq!(doc.delete_range(0..1), Err(Error::ReadOnly));
    assert_eq!(text(&doc), "frozen");
    assert_eq!(doc.slice_str(0..6).unwrap(), "frozen");
    doc.set_read_only(false);
    doc.insert_str(6, "!").unwrap();
    assert_eq!(text(&doc), "frozen!");
}

#[test]
fn out_of_bounds_positions_error() {
    let mut doc = Document::new();
    doc.insert_str(0, "abc").unwrap();
    assert!(matches!(
        doc.insert_str(4, "x"),
        Err(Error::OutOfBounds { pos: 4, len: 3 })
    ));
    assert!(matches!(
        doc.delete_range(0..9),
        Err(Error::OutOfBoundsRange {
            start: 0,
            end: 9,
            len: 3
        })
    ));
    assert!(matches!(
        doc.line_start(99),
        Err(Error::LineOutOfRange { line: 99, lines: 1 })
    ));
}
