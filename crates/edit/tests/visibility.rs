//! Line visibility: ShowLines/HideLines ranges (inclusive last line),
//! display<->doc line mapping, and WrapCount (headless: 1).

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn setup(editor: &mut Editor) {
    let mut io = MessageIO::new(b"a\nb\nc\nd\ne\n\0", &mut []);
    editor.dispatch(2181, 0, 0, &mut io); // SetText: 5 lines
}

#[test]
fn hide_and_show_lines() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // HideLines(1, 3): lines 1..=3 hidden (lParam is the inclusive last).
    send(&mut ed, 2227, 1, 3);
    assert_eq!(send(&mut ed, 2228, 0, 0), 1, "line 0 visible");
    assert_eq!(send(&mut ed, 2228, 1, 0), 0, "line 1 hidden");
    assert_eq!(send(&mut ed, 2228, 2, 0), 0);
    assert_eq!(send(&mut ed, 2228, 3, 0), 0);
    assert_eq!(send(&mut ed, 2228, 4, 0), 1, "line 4 still visible");
    // GetAllLinesVisible: 0 now.
    assert_eq!(send(&mut ed, 2236, 0, 0), 0);
    // ShowLines(1, 3) restores.
    send(&mut ed, 2226, 1, 3);
    assert_eq!(send(&mut ed, 2228, 2, 0), 1);
    assert_eq!(send(&mut ed, 2236, 0, 0), 1, "all visible again");
}

#[test]
fn display_doc_line_mapping() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Identity mapping when nothing is hidden.
    assert_eq!(send(&mut ed, 2220, 0, 0), 0);
    assert_eq!(send(&mut ed, 2220, 4, 0), 4);
    assert_eq!(send(&mut ed, 2221, 3, 0), 3);
    // Hide lines 1-3: doc 4 maps to display 1.
    send(&mut ed, 2227, 1, 3);
    assert_eq!(send(&mut ed, 2220, 4, 0), 1, "line 4 is the 2nd visible");
    assert_eq!(send(&mut ed, 2221, 1, 0), 4, "display 1 is doc 4");
    assert_eq!(send(&mut ed, 2221, 0, 0), 0);
    // Out-of-range display: clamps to the last visible line (line 5 is
    // the trailing empty line of the 6-line document).
    assert_eq!(send(&mut ed, 2221, 9, 0), 5);
}

#[test]
fn fold_hide_and_display_agree() {
    let mut ed = Editor::new();
    // Fold hierarchy: line 0 header (level 0x400), body 1-2 at 0x401,
    // line 3 header again.
    let mut io = MessageIO::new(b"h1\nb1\nb2\nh2\n\0", &mut []);
    ed.dispatch(2181, 0, 0, &mut io);
    send(&mut ed, 2222, 0, 0x2000 | 0x400); // header (base level)
    send(&mut ed, 2222, 1, 0x401);
    send(&mut ed, 2222, 2, 0x401);
    send(&mut ed, 2222, 3, 0x2000 | 0x400);
    send(&mut ed, 2237, 0, 0); // FoldLine(0, CONTRACT)
    assert_eq!(send(&mut ed, 2228, 1, 0), 0, "fold hides the body");
    // Display mapping agrees: doc 3 is display 1.
    assert_eq!(send(&mut ed, 2220, 3, 0), 1);
    // ShowLines through the folded region expands the ancestor.
    send(&mut ed, 2226, 1, 2);
    assert_eq!(send(&mut ed, 2228, 1, 0), 1, "show forces the fold open");
}

#[test]
fn wrap_count_headless() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2235, 0, 0), 1, "no wrap layout: one segment");
    assert_eq!(send(&mut ed, 2235, 4, 0), 1);
}

#[test]
fn bulk_insert_into_an_unfolded_document_needs_no_shown() {
    use notepadrust_edit::Document as EngineDocument;

    // A fresh document has no fold levels allocated and no hidden lines, so
    // a bulk multi-line insert must skip the per-line visibility walk: no
    // NeedShown events can exist, and the load path stays linear.
    let mut document = EngineDocument::new();
    document.set_undo_collection(false);
    let text = "line\n".repeat(20_000);
    document
        .insert_bytes(0, text.as_bytes())
        .expect("valid UTF-8");
    assert_eq!(document.line_count(), 20_001);
    assert!(document.take_need_shown().is_empty());
    // The fast path answers visibility without fold state.
    assert!(document.line_visible(19_999));
}
