//! Navigation and edit commands: paging (headless page = 1 line),
//! DeleteBack and DeleteBackNotLine, overtype toggle, cancel, FormFeed,
//! LineCut/LineCopy, display/wrap navigation (document-line equivalents).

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

fn caret(editor: &mut Editor) -> usize {
    send(editor, 2008, 0, 0) as usize // GetCurPos
}

#[test]
fn page_moves_one_line_headless() {
    let mut ed = Editor::new();
    setup(&mut ed, b"a\nb\nc\nd");
    send(&mut ed, 2160, 2, 2); // SetSel caret at line 1 start
    send(&mut ed, 2322, 0, 0); // PageDown: one line (headless)
    assert_eq!(caret(&mut ed), 4, "line 2 starts at 4");
    send(&mut ed, 2320, 0, 0); // PageUp back to line 1
    assert_eq!(caret(&mut ed), 2);
    // Extend variants move the caret but keep the anchor.
    send(&mut ed, 2323, 0, 0); // PageDownExtend
    let anchor = send(&mut ed, 2009, 0, 0); // GetAnchor
    assert_eq!(anchor, 2, "anchor kept");
    assert_eq!(caret(&mut ed), 4);
    // Stuttered variants behave like plain paging headless.
    send(&mut ed, 2437, 0, 0); // StutteredPageDown
    assert_eq!(caret(&mut ed), 6);
}

#[test]
fn delete_back_variants() {
    let mut ed = Editor::new();
    setup(&mut ed, b"ab\ncd");
    send(&mut ed, 2160, 3, 3); // caret at line 1 start ("cd")
    // DeleteBackNotLine: at line start, nothing happens.
    send(&mut ed, 2344, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 5, "doc unchanged");
    assert_eq!(caret(&mut ed), 3);
    // DeleteBack: deletes the line break.
    send(&mut ed, 2326, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 4);
    assert_eq!(caret(&mut ed), 2);
    // Mid-line: both delete one byte.
    setup(&mut ed, b"xy");
    send(&mut ed, 2160, 2, 2);
    send(&mut ed, 2344, 0, 0); // NotLine variant still deletes mid-line
    assert_eq!(send(&mut ed, 2006, 0, 0), 1);
    assert_eq!(caret(&mut ed), 1);
    // Selection: DeleteBack clears the selection contents.
    setup(&mut ed, b"abc");
    send(&mut ed, 2160, 3, 1); // caret 3 anchor 1
    send(&mut ed, 2326, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 1);
    assert_eq!(caret(&mut ed), 1);
}

#[test]
fn overtype_and_cancel() {
    let mut ed = Editor::new();
    setup(&mut ed, b"ab");
    send(&mut ed, 2324, 0, 0); // toggle overtype
    // Cancel: unselect and drop additional selections.
    send(&mut ed, 2573, 1, 2); // AddSelection
    assert_eq!(send(&mut ed, 2570, 0, 0), 2);
    send(&mut ed, 2325, 0, 0); // Cancel
    assert_eq!(send(&mut ed, 2570, 0, 0), 1, "back to one selection");
}

#[test]
fn form_feed_inserts() {
    let mut ed = Editor::new();
    setup(&mut ed, b"ab");
    send(&mut ed, 2160, 1, 1);
    send(&mut ed, 2330, 0, 0); // FormFeed
    assert_eq!(send(&mut ed, 2006, 0, 0), 3);
    assert_eq!(send(&mut ed, 2007, 1, 0), 0x0c, "form feed byte at 1");
    assert_eq!(caret(&mut ed), 2);
}

#[test]
fn line_cut_and_copy() {
    let mut ed = Editor::new();
    setup(&mut ed, b"a\nb\nc");
    send(&mut ed, 2160, 2, 3); // select "b" on line 1
    send(&mut ed, 2337, 0, 0); // LineCut: whole line 1 ("b\n")
    assert_eq!(send(&mut ed, 2006, 0, 0), 3, "a\\nc remains");
    // Paste it back: the doc's EOL mode is CRLF, so paste conversion
    // rewrites the lone LF to CRLF (upstream PasteConvertEndings).
    send(&mut ed, 2179, 0, 0); // Paste
    assert_eq!(send(&mut ed, 2006, 0, 0), 6, "b\\r\\n (converted)");
    // LineCopy copies the caret's line including the terminator.
    let mut ed = Editor::new();
    setup(&mut ed, b"a\nb\nc");
    send(&mut ed, 2160, 2, 2); // caret at line 1
    send(&mut ed, 2455, 0, 0); // LineCopy
    send(&mut ed, 2160, 5, 5); // caret at doc end
    send(&mut ed, 2179, 0, 0); // Paste: "b\\n" converted to "b\\r\\n"
    assert_eq!(send(&mut ed, 2006, 0, 0), 8, "b\\r\\n appended");
}

#[test]
fn display_wrap_navigation() {
    let mut ed = Editor::new();
    setup(&mut ed, b"  hello world");
    send(&mut ed, 2160, 9, 9); // caret mid-line
    send(&mut ed, 2345, 0, 0); // HomeDisplay -> line start
    assert_eq!(caret(&mut ed), 0);
    send(&mut ed, 2347, 0, 0); // LineEndDisplay -> line end
    assert_eq!(caret(&mut ed), 13);
    send(&mut ed, 2652, 0, 0); // VCHomeDisplay -> first non-whitespace
    assert_eq!(caret(&mut ed), 2);
    // Wrap variants are document-line equivalents headless.
    send(&mut ed, 2349, 0, 0); // HomeWrap
    assert_eq!(caret(&mut ed), 0);
    send(&mut ed, 2451, 0, 0); // LineEndWrap
    assert_eq!(caret(&mut ed), 13);
    send(&mut ed, 2453, 0, 0); // VCHomeWrap
    assert_eq!(caret(&mut ed), 2);
    // Upstream VCHome is two-stage: from the indent position it targets
    // the line start (first press indent, second press column 0).
    send(&mut ed, 2454, 0, 0); // VCHomeWrapExtend from caret 2: -> 0
    assert_eq!(caret(&mut ed), 0);
    assert_eq!(send(&mut ed, 2009, 0, 0), 2, "anchor kept at 2");
    // A real extend from mid-line: caret at line end (13), the extend
    // moves the caret to the indent (2) while the anchor stays at 13.
    send(&mut ed, 2451, 0, 0); // LineEndWrap -> caret 13
    send(&mut ed, 2454, 0, 0); // VCHomeWrapExtend
    assert_eq!(caret(&mut ed), 2);
    assert_eq!(
        send(&mut ed, 2009, 0, 0),
        13,
        "anchor from before the extend"
    );
}

#[test]
fn scroll_to_start_end_and_view_noops() {
    let mut ed = Editor::new();
    setup(&mut ed, b"a\nb\nc");
    send(&mut ed, 2629, 0, 0); // ScrollToEnd
    assert_eq!(send(&mut ed, 2152, 0, 0), 2, "top line at the last");
    send(&mut ed, 2628, 0, 0); // ScrollToStart
    assert_eq!(send(&mut ed, 2152, 0, 0), 0);
    send(&mut ed, 2619, 0, 0); // VerticalCentreCaret: no-op
    send(&mut ed, 2401, 0, 0); // MoveCaretInsideView: no-op
    send(&mut ed, 2400, 0, 0); // GrabFocus: no-op
}
