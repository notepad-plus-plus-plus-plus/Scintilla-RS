//! Message-dispatch integration: hosts drive the editor exactly the way an
//! upstream Scintilla host would, including buffer and NUL semantics.

use notepadrust_edit::{Editor, MessageIO, find_option};

/// Sends a message with both buffers; returns the `sptr_t` result.
fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// Sends a message carrying NUL-terminated text input.
fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// Sends a message with an output buffer; returns (result, bytes written).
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

#[test]
fn text_roundtrip_messages() {
    let mut ed = Editor::new();
    // SCI_SETTEXT with a NUL-terminated string.
    assert_eq!(send_text(&mut ed, 2181, 0, 0, b"hello\0"), 0);
    let mut out = [0u8; 32];
    // SCI_GETTEXTLENGTH.
    assert_eq!(send(&mut ed, 2183, 0, 0), 5);
    // SCI_GETTEXT: full buffer.
    let (n, bytes) = send_query(&mut ed, 2182, 32, 0, &mut out);
    assert_eq!(n, 5);
    assert_eq!(&out[..6], b"hello\0");
    assert_eq!(bytes, b"hello");
    // SCI_GETTEXT with a too-small buffer truncates and NUL-terminates.
    let mut small = [0u8; 4];
    let (n, _) = send_query(&mut ed, 2182, 4, 0, &mut small);
    assert_eq!(n, 3, "room for 3 bytes plus NUL");
    assert_eq!(&small, b"hel\0");
    // SCI_GETTEXT with wparam == 0 returns the document length.
    assert_eq!(send(&mut ed, 2182, 0, 0), 5);
    // SCI_GETLENGTH agrees.
    assert_eq!(send(&mut ed, 2006, 0, 0), 5);
}

#[test]
fn add_insert_append_messages() {
    let mut ed = Editor::new();
    // SCI_ADDTEXT appends at the end: wParam is the length.
    assert_eq!(send_text(&mut ed, 2001, 5, 0, b"alpha"), 5);
    assert_eq!(send(&mut ed, 2006, 0, 0), 5);
    // SCI_APPENDTEXT does the same with a length.
    assert_eq!(send_text(&mut ed, 2282, 3, 0, b"bet"), 3);
    assert_eq!(send(&mut ed, 2006, 0, 0), 8);
    // SCI_INSERTTEXT at a position (wParam = position, NUL-terminated text).
    assert_eq!(send_text(&mut ed, 2003, 5, 0, b"-\0"), 1);
    assert_eq!(send(&mut ed, 2006, 0, 0), 9);
    let mut out = [0u8; 32];
    let (_, bytes) = send_query(&mut ed, 2182, 32, 0, &mut out);
    assert_eq!(bytes, b"alpha-bet");
    // InsertText with a negative position inserts at the caret.
    send_text(&mut ed, 2181, 0, 0, b"0123456789\0");
    send(&mut ed, 2025, 3, 0); // GotoPos 3
    send_text(&mut ed, 2003, usize::MAX, 0, b"X\0");
    let (_, bytes) = send_query(&mut ed, 2182, 32, 0, &mut out);
    assert_eq!(bytes, b"012X3456789");
}

#[test]
fn line_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\r\nbeta\0");
    // SCI_GETLINECOUNT.
    assert_eq!(send(&mut ed, 2154, 0, 0), 2);
    // SCI_LINELENGTH includes the terminator.
    assert_eq!(send(&mut ed, 2350, 0, 0), 7);
    // SCI_GETLINE copies the line including its terminator, NUL-terminated.
    let mut out = [0u8; 32];
    let (n, _) = send_query(&mut ed, 2153, 0, 0, &mut out);
    assert_eq!(n, 7);
    assert_eq!(&out[..8], b"alpha\r\n\0");
    // SCI_GETLINEENDPOSITION excludes it.
    assert_eq!(send(&mut ed, 2136, 0, 0), 5);
    // SCI_GETCURLINE returns the caret offset within its line.
    send(&mut ed, 2025, 8, 0); // GotoPos 8 -> line 1, offset 1
    let mut out2 = [0u8; 32];
    let mut io = MessageIO::new(&[], &mut out2);
    let caret_offset = ed.dispatch(2027, 32, 0, &mut io);
    assert_eq!(caret_offset, 1);
    assert_eq!(&out2[..5], b"beta\0");
    // SCI_POSITIONFROMLINE / SCI_LINEFROMPOSITION.
    assert_eq!(send(&mut ed, 2167, 1, 0), 7);
    assert_eq!(send(&mut ed, 2166, 9, 0), 1);
}

#[test]
fn selection_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"hello world\0");
    // SCI_SETSEL: anchor 0, caret 5.
    send(&mut ed, 2160, 0, 5);
    assert_eq!(send(&mut ed, 2143, 0, 0), 0, "selection start");
    assert_eq!(send(&mut ed, 2145, 0, 0), 5, "selection end");
    assert_eq!(send(&mut ed, 2008, 0, 0), 5, "caret");
    // SCI_GETSELTEXT (no length parameter upstream; buffer holds the text).
    let mut out = [0u8; 32];
    let (n, bytes) = send_query(&mut ed, 2161, 0, 0, &mut out);
    assert_eq!(n, 5);
    assert_eq!(bytes, b"hello");
    // SCI_REPLACESEL replaces the selection and moves the caret.
    send_text(&mut ed, 2170, 0, 0, b"howdy\0");
    let mut out2 = [0u8; 32];
    let (_, bytes) = send_query(&mut ed, 2182, 32, 0, &mut out2);
    assert_eq!(bytes, b"howdy world");
    assert_eq!(send(&mut ed, 2008, 0, 0), 5, "caret after replacement");
    // SCI_SELECTALL.
    send(&mut ed, 2013, 0, 0);
    assert_eq!(send(&mut ed, 2143, 0, 0), 0);
    assert_eq!(send(&mut ed, 2145, 0, 0), 11);
    // SCI_SELECTALL with reversed SetSel still reports ordered selection.
    send(&mut ed, 2160, 8, 2);
    assert_eq!(send(&mut ed, 2143, 0, 0), 2);
    assert_eq!(send(&mut ed, 2145, 0, 0), 8);
}

#[test]
fn read_only_blocks_edits_silently() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"locked\0");
    send(&mut ed, 2171, 1, 0); // SetReadOnly true
    assert_eq!(send(&mut ed, 2140, 0, 0), 1);
    let before = send(&mut ed, 2006, 0, 0);
    send_text(&mut ed, 2001, 2, 0, b"xx");
    send_text(&mut ed, 2170, 0, 0, b"y\0");
    assert_eq!(send(&mut ed, 2006, 0, 0), before, "no edit happened");
    send(&mut ed, 2171, 0, 0); // SetReadOnly false
    send_text(&mut ed, 2282, 1, 0, b"!");
    assert_eq!(send(&mut ed, 2006, 0, 0), before + 1);
}

#[test]
fn undo_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"abc\0");
    assert_eq!(send(&mut ed, 2174, 0, 0), 1, "can undo");
    assert_eq!(send(&mut ed, 2159, 0, 0), 1, "modified");
    send(&mut ed, 2176, 0, 0); // Undo
    assert_eq!(send(&mut ed, 2006, 0, 0), 0);
    assert_eq!(send(&mut ed, 2174, 0, 0), 0, "nothing left to undo");
    assert_eq!(send(&mut ed, 2016, 0, 0), 1, "can redo");
    send(&mut ed, 2011, 0, 0); // Redo
    assert_eq!(send(&mut ed, 2006, 0, 0), 3);
    // SetSavePoint + GetModify.
    send(&mut ed, 2014, 0, 0);
    assert_eq!(send(&mut ed, 2159, 0, 0), 0, "at save point");
    send_text(&mut ed, 2282, 1, 0, b"d");
    assert_eq!(send(&mut ed, 2159, 0, 0), 1);
    send(&mut ed, 2175, 0, 0); // EmptyUndoBuffer
    assert_eq!(send(&mut ed, 2174, 0, 0), 0);
    // Undo groups via messages.
    send(&mut ed, 2078, 0, 0); // BeginUndoAction
    send_text(&mut ed, 2003, 4, 0, b"e\0");
    send_text(&mut ed, 2003, 5, 0, b"f\0");
    send(&mut ed, 2079, 0, 0); // EndUndoAction
    assert_eq!(send(&mut ed, 2006, 0, 0), 6);
    send(&mut ed, 2176, 0, 0); // Undo removes the whole group
    assert_eq!(send(&mut ed, 2006, 0, 0), 4);
}

#[test]
fn styling_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"abcdef\0");
    send(&mut ed, 2032, 2, 0); // StartStyling at 2
    send(&mut ed, 2033, 2, 7); // SetStyling 2 bytes, style 7
    assert_eq!(send(&mut ed, 2010, 2, 0), 7); // GetStyleAt
    assert_eq!(send(&mut ed, 2010, 3, 0), 7);
    assert_eq!(send(&mut ed, 2010, 0, 0), 0);
    assert_eq!(send(&mut ed, 2028, 0, 0), 4, "end styled");
    // Styling beyond the document clamps.
    send(&mut ed, 2032, 4, 0);
    send(&mut ed, 2033, 100, 3);
    assert_eq!(send(&mut ed, 2028, 0, 0), 6);
    // ClearDocumentStyle resets.
    send(&mut ed, 2005, 0, 0);
    assert_eq!(send(&mut ed, 2010, 2, 0), 0);
    assert_eq!(send(&mut ed, 2028, 0, 0), 0);
}

#[test]
fn document_state_messages() {
    let mut ed = Editor::new();
    // Code page is UTF-8 and cannot be changed away from it.
    assert_eq!(send(&mut ed, 2137, 0, 0), 65001);
    send(&mut ed, 2037, 932, 0);
    assert_eq!(send(&mut ed, 2137, 0, 0), 65001);
    // EOL mode.
    send(&mut ed, 2031, 2, 0); // SetEOLMode LF
    assert_eq!(send(&mut ed, 2030, 0, 0), 2);
    send_text(&mut ed, 2181, 0, 0, b"a\r\nb\0");
    send(&mut ed, 2029, 2, 0); // ConvertEOLs to LF
    let mut out = [0u8; 16];
    let (_, bytes) = send_query(&mut ed, 2182, 16, 0, &mut out);
    assert_eq!(bytes, b"a\nb");
    // Tab width.
    send(&mut ed, 2036, 4, 0);
    assert_eq!(send(&mut ed, 2121, 0, 0), 4);
}

#[test]
fn target_and_search_in_target_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta gamma\0");
    // Target the middle region.
    send(&mut ed, 2190, 6, 0); // SetTargetStart
    send(&mut ed, 2192, 16, 0); // SetTargetEnd
    assert_eq!(send(&mut ed, 2191, 0, 0), 6);
    assert_eq!(send(&mut ed, 2193, 0, 0), 16);
    // Literal SearchInTarget.
    assert_eq!(send_text(&mut ed, 2197, 4, 0, b"beta"), 6, "match start");
    assert_eq!(send(&mut ed, 2191, 0, 0), 6, "target start updated");
    assert_eq!(send(&mut ed, 2193, 0, 0), 10, "target end updated");
    // SearchInTarget with no match returns -1.
    assert_eq!(send_text(&mut ed, 2197, 2, 0, b"zzz"), -1);
    // ReplaceTarget replaces the target range.
    send(&mut ed, 2190, 6, 0);
    send(&mut ed, 2192, 10, 0);
    assert_eq!(
        send_text(&mut ed, 2194, 4, 0, b"BETA"),
        4,
        "replacement length"
    );
    let mut out = [0u8; 32];
    let (_, bytes) = send_query(&mut ed, 2182, 32, 0, &mut out);
    assert_eq!(bytes, b"alpha BETA gamma");
    assert_eq!(
        send(&mut ed, 2193, 0, 0),
        10,
        "target end tracks replacement"
    );
}

#[test]
fn target_replace_collapses_the_selection_like_upstream() {
    // The plugin conformance scenario: select 0..5, then replace the
    // target 0..5 with the same-length text. Upstream moves the
    // selection only through `MoveForInsertDelete` (no explicit
    // placement like `SCI_REPLACESEL`), so the selection collapses to
    // the target start instead of moving to the replacement end.
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"hello world\0");
    send(&mut ed, 2160, 0, 5); // SetSel: anchor 0, caret 5.
    assert_eq!(send(&mut ed, 2008, 0, 0), 5, "caret before the replace");
    send(&mut ed, 2190, 0, 0); // SetTargetStart
    send(&mut ed, 2192, 5, 0); // SetTargetEnd
    assert_eq!(send_text(&mut ed, 2194, usize::MAX, 0, b"HELLO\0"), 5);
    let mut out = [0u8; 32];
    let (_, bytes) = send_query(&mut ed, 2182, 32, 0, &mut out);
    assert_eq!(bytes, b"HELLO world");
    assert_eq!(
        send(&mut ed, 2008, 0, 0),
        0,
        "the selection collapsed to the target start"
    );
    assert_eq!(send(&mut ed, 2009, 0, 0), 0, "anchor collapsed with it");
}

#[test]
fn regex_replace_target_re_expands_groups() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"user@host other@place\0");
    send(&mut ed, 2190, 0, 0);
    send(&mut ed, 2192, 9, 0);
    send(&mut ed, 2198, find_option::REG_EXP as usize, 0); // SetSearchFlags
    assert_eq!(send(&mut ed, 2199, 0, 0), find_option::REG_EXP as isize);
    assert_eq!(
        send_text(&mut ed, 2197, 12, 0, b"(\\w+)@(\\w+)"),
        0,
        "match at 0"
    );
    // SCI_REPLACETARGETRE with \2:\1.
    assert_eq!(
        send_text(&mut ed, 2195, usize::MAX, 0, b"\\2:\\1\0"),
        9,
        "expanded length"
    );
    let mut out = [0u8; 32];
    let (_, bytes) = send_query(&mut ed, 2182, 32, 0, &mut out);
    assert_eq!(bytes, b"host:user other@place");
    // Without a preceding regex SearchInTarget, ReplaceTargetRE is a no-op.
    let mut ed2 = Editor::new();
    send_text(&mut ed2, 2181, 0, 0, b"text\0");
    send(&mut ed2, 2190, 0, 0);
    send(&mut ed2, 2192, 4, 0);
    assert_eq!(send_text(&mut ed2, 2195, usize::MAX, 0, b"x\0"), 0);
}

#[test]
fn search_next_prev_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"cat catalog cat\0");
    // Upstream semantics: SearchNext/SearchPrev search from the
    // *anchor* set by SCI_SEARCHANCHOR (which pins it to the
    // selection start), so the host re-anchors between searches.
    let flags = find_option::WHOLE_WORD as usize;
    // Anchor at 0 (SearchAnchor pins the selection start).
    send(&mut ed, 2366, 0, 0);
    assert_eq!(send_text(&mut ed, 2367, flags, 0, b"cat\0"), 0, "first cat");
    assert_eq!(send(&mut ed, 2008, 0, 0), 3, "caret at match end");
    // Without re-anchoring, the same first match is found again.
    assert_eq!(
        send_text(&mut ed, 2367, flags, 0, b"cat\0"),
        0,
        "anchor did not move"
    );
    // Re-anchor at the caret, then continue.
    send(&mut ed, 2366, 0, 0);
    assert_eq!(
        send_text(&mut ed, 2367, flags, 0, b"cat\0"),
        12,
        "second cat after re-anchor"
    );
    send(&mut ed, 2366, 0, 0);
    assert_eq!(send_text(&mut ed, 2367, flags, 0, b"cat\0"), -1, "no more");
    // SCI_SEARCHPREV: anchor at the document end.
    send(&mut ed, 2025, 15, 0); // GotoPos end
    send(&mut ed, 2366, 0, 0); // SearchAnchor pins it
    assert_eq!(
        send_text(&mut ed, 2368, flags, 0, b"cat\0"),
        12,
        "previous cat"
    );
    assert_eq!(send(&mut ed, 2008, 0, 0), 12, "caret at match start");
    // Re-anchor at the selection start (12) and walk back once more.
    send(&mut ed, 2366, 0, 0);
    assert_eq!(
        send_text(&mut ed, 2368, flags, 0, b"cat\0"),
        0,
        "first cat again"
    );
    send(&mut ed, 2366, 0, 0);
    assert_eq!(send_text(&mut ed, 2368, flags, 0, b"cat\0"), -1);
}

#[test]
fn word_chars_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one two\0");
    // Default (upstream CharClassify): alphanumerics, `_`, and bytes
    // >= 0x80 are the word class: 26 + 26 + 10 + 1 + 128 = 191 members.
    let mut out = [0u8; 256];
    let (n, _) = send_query(&mut ed, 2646, 0, 0, &mut out);
    assert_eq!(n, 191);
    // SetWordChars REPLACES the word set (upstream contract).
    send_text(&mut ed, 2077, 0, 0, b"abcdefghijklmnop\0");
    let mut out2 = [0u8; 64];
    let (n2, chars) = send_query(&mut ed, 2646, 0, 0, &mut out2);
    assert_eq!(n2, 16);
    assert_eq!(&chars[..16], b"abcdefghijklmnop");
}

#[test]
fn clear_and_navigation_messages() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one\ntwo\0");
    send(&mut ed, 2024, 1, 0); // GotoLine 1
    assert_eq!(send(&mut ed, 2008, 0, 0), 4, "caret at line 1 start");
    assert_eq!(send(&mut ed, 2009, 0, 0), 4, "anchor follows");
    send(&mut ed, 2025, 2, 0); // GotoPos 2
    assert_eq!(send(&mut ed, 2008, 0, 0), 2);
    // PositionBefore/After walk UTF-8 boundaries.
    send_text(&mut ed, 2181, 0, 0, b"a\xc3\xa9z\0");
    assert_eq!(
        send(&mut ed, 2418, 1, 0),
        3,
        "PositionAfter skips continuation"
    );
    assert_eq!(
        send(&mut ed, 2417, 3, 0),
        1,
        "PositionBefore skips continuation"
    );
    // ClearAll resets everything.
    send(&mut ed, 2004, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 0);
    assert_eq!(send(&mut ed, 2154, 0, 0), 1);
    assert_eq!(send(&mut ed, 2008, 0, 0), 0);
    assert_eq!(send(&mut ed, 2174, 0, 0), 0, "history cleared");
}
