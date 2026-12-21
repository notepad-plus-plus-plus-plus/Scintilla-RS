//! Undo integration through `Document`: round-trips, groups, collection
//! toggling, save points, and styling restoration on delete.

use notepadrust_edit::{Document, EolMode};

fn text(doc: &Document) -> String {
    String::from_utf8(doc.slice_copy(0..doc.len()).unwrap()).unwrap()
}

#[test]
fn insert_undo_redo_roundtrip() {
    let mut doc = Document::new();
    doc.insert_str(0, "abc").unwrap();
    // Contiguous inserts coalesce like one typing run: the second insert
    // lands at the end of the first, so one undo removes both. Inserting
    // elsewhere starts a separate step.
    doc.insert_str(1, "X").unwrap();
    assert_eq!(text(&doc), "aXbc");
    assert!(doc.undo());
    assert_eq!(text(&doc), "abc");
    assert!(doc.undo());
    assert!(text(&doc).is_empty());
    assert!(!doc.can_undo());
    assert!(doc.redo());
    assert_eq!(text(&doc), "abc");
    assert!(doc.redo());
    assert_eq!(text(&doc), "aXbc");
    assert!(!doc.can_redo());
}

#[test]
fn contiguous_inserts_undo_as_one_run() {
    let mut doc = Document::new();
    doc.insert_str(0, "abc").unwrap();
    doc.insert_str(3, "def").unwrap();
    assert_eq!(text(&doc), "abcdef");
    assert!(doc.undo());
    assert!(text(&doc).is_empty(), "the typed run undoes as one step");
    assert!(doc.redo());
    assert_eq!(text(&doc), "abcdef");
}

#[test]
fn delete_undo_restores_bytes_and_styles() {
    let mut doc = Document::new();
    doc.insert_str(0, "abcdef").unwrap();
    doc.start_styling(3);
    doc.set_styling(3, 5);
    doc.delete_range(3..6).unwrap();
    assert_eq!(text(&doc), "abc");
    doc.undo();
    assert_eq!(text(&doc), "abcdef");
    // The removed bytes come back with their styles.
    assert_eq!(doc.style_at(3), 5);
    assert_eq!(doc.style_at(4), 5);
    assert_eq!(doc.style_at(5), 5);
    assert_eq!(doc.style_at(0), 0);
}

#[test]
fn typing_coalesces_into_one_step() {
    let mut doc = Document::new();
    for (i, ch) in ["a", "b", "c"].iter().enumerate() {
        doc.insert_str(i, ch).unwrap();
    }
    // One undo returns to the empty document.
    assert!(doc.undo());
    assert!(text(&doc).is_empty());
    assert!(!doc.can_undo());
    // A different insertion position starts a new step.
    doc.insert_str(0, "x").unwrap();
    doc.insert_str(0, "y").unwrap();
    assert!(doc.can_undo());
    doc.undo();
    doc.undo();
    assert!(text(&doc).is_empty());
}

#[test]
fn groups_undo_atomically() {
    let mut doc = Document::new();
    doc.insert_str(0, "base").unwrap();
    doc.begin_undo_action();
    doc.insert_str(4, " one").unwrap();
    doc.insert_str(8, " two").unwrap();
    doc.end_undo_action();
    assert_eq!(text(&doc), "base one two");
    doc.undo();
    assert_eq!(text(&doc), "base", "the group undoes as a single step");
    assert!(doc.can_undo(), "the earlier base insert is a separate step");
    doc.undo();
    assert!(text(&doc).is_empty());
    doc.redo();
    doc.redo();
    assert_eq!(text(&doc), "base one two");
}

#[test]
fn partial_group_undo_redo_ordering() {
    let mut doc = Document::new();
    doc.begin_undo_action();
    doc.insert_str(0, "ab").unwrap();
    doc.insert_str(2, "cd").unwrap();
    doc.end_undo_action();
    doc.insert_str(4, "ef").unwrap();
    assert_eq!(text(&doc), "abcdef");
    doc.undo(); // undoes "ef" only
    assert_eq!(text(&doc), "abcd");
    doc.undo(); // undoes the whole group
    assert!(text(&doc).is_empty());
    doc.redo(); // replays the whole group
    assert_eq!(text(&doc), "abcd");
    doc.redo();
    assert_eq!(text(&doc), "abcdef");
}

#[test]
fn editing_discards_redo_history() {
    let mut doc = Document::new();
    doc.insert_str(0, "abc").unwrap();
    doc.undo();
    assert!(doc.can_redo());
    doc.insert_str(0, "x").unwrap();
    assert!(!doc.can_redo(), "new edit invalidates redo");
    assert_eq!(text(&doc), "x");
}

#[test]
fn save_point_tracks_modification() {
    let mut doc = Document::new();
    assert!(!doc.is_modified());
    doc.insert_str(0, "saved").unwrap();
    doc.set_save_point();
    assert!(!doc.is_modified());
    doc.insert_str(5, "+1").unwrap();
    assert!(doc.is_modified());
    doc.undo();
    assert!(!doc.is_modified(), "undoing back to the save point");
    doc.redo();
    assert!(doc.is_modified());
}

#[test]
fn undo_collection_off_skips_recording() {
    let mut doc = Document::new();
    doc.insert_str(0, "keep").unwrap();
    doc.set_undo_collection(false);
    assert!(!doc.is_collecting_undo());
    doc.insert_str(4, "drop").unwrap();
    assert_eq!(text(&doc), "keepdrop");
    assert!(
        doc.can_undo(),
        "history recorded before the toggle stays undoable;          the collection-off edit added no step (next undo removes \"keep\")"
    );
    doc.undo();
    assert_eq!(
        text(&doc),
        "drop",
        "undo removes the last recorded edit (the collection-off edit is unknown to history)"
    );
}

#[test]
fn empty_undo_buffer_clears_history() {
    let mut doc = Document::new();
    doc.insert_str(0, "abc").unwrap();
    doc.set_save_point();
    doc.insert_str(3, "def").unwrap();
    doc.empty_undo_buffer();
    assert!(!doc.can_undo());
    assert!(
        doc.is_modified(),
        "unsaved edits cannot return to save point"
    );
    assert_eq!(text(&doc), "abcdef");
}

#[test]
fn undo_works_while_read_only() {
    let mut doc = Document::new();
    doc.insert_str(0, "abc").unwrap();
    doc.set_read_only(true);
    assert!(doc.undo(), "read-only does not block undo");
    assert!(text(&doc).is_empty());
    assert!(doc.redo());
    assert_eq!(text(&doc), "abc");
}

#[test]
fn undo_roundtrip_after_convert_eols() {
    let mut doc = Document::new();
    doc.set_eol_mode(EolMode::Lf);
    doc.insert_str(0, "a\r\nb").unwrap();
    doc.convert_eols(EolMode::Lf).unwrap();
    assert_eq!(text(&doc), "a\nb");
    // ConvertEOLs is a grouped delete+insert; one undo restores the original.
    doc.undo();
    assert_eq!(text(&doc), "a\r\nb");
}
