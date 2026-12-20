//! Indentation and editing commands: GetColumn, line indentation,
//! SCI_TAB/BACKTAB/NEWLINE/LINEINDENT/LINEDEDENT, word positions,
//! FindColumn, and the edge line state.

use scintilla_core::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// "abc def\n\tfoo bar\n\n": 18 bytes; line 0 = 0..7 ("abc def"), line 1 =
/// 8..15 ("\tfoo bar"), line 2 = 16..16, line 3 = 17. Tab width 4, LF.
fn setup(editor: &mut Editor) {
    send_text(editor, 2181, 0, 0, b"abc def\n\tfoo bar\n\n\0");
    send(editor, 2031, 2, 0); // LF
    send(editor, 2153, 2, 0); // SetEOLMode LF
    send(editor, 2036, 4, 0); // SetTabWidth 4
}

#[test]
fn get_column_expands_tabs() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2129, 4, 0), 4, "inside 'abc '");
    // Line 1 starts at 8 with a tab: it expands to column 4, so position
    // 9 (the first text byte) has column 4.
    assert_eq!(send(&mut ed, 2129, 9, 0), 4, "after the tab");
    assert_eq!(send(&mut ed, 2129, 10, 0), 5);
}

#[test]
fn line_indentation_round_trip() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2127, 0, 0), 0, "line 0 has no indent");
    assert_eq!(send(&mut ed, 2127, 1, 0), 4, "line 1: one tab at width 4");
    assert_eq!(send(&mut ed, 2128, 1, 0), 9, "the first non-space byte");
    // SetLineIndentation(1, 8) with useTabs: two tabs replace the one tab.
    send(&mut ed, 2124, 1, 0); // SetUseTabs on
    let pos = send(&mut ed, 2126, 1, 8);
    assert_eq!(pos, 10, "two tabs then 'foo'");
    assert_eq!(send(&mut ed, 2006, 0, 0), 19, "one extra byte inserted");
    assert_eq!(send(&mut ed, 2127, 1, 0), 8);
    // Spaces-only indentation with useTabs off: 2 tabs -> 6 spaces.
    send(&mut ed, 2124, 0, 0);
    send(&mut ed, 2126, 1, 6);
    assert_eq!(send(&mut ed, 2127, 1, 0), 6);
    assert_eq!(send(&mut ed, 2006, 0, 0), 23, "19 - 2 tabs + 6 spaces");
}

#[test]
fn indent_setting_defaults_to_tab_size() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2124, 0, 0); // spaces
    assert_eq!(send(&mut ed, 2123, 0, 0), 0);
    // SCI_SETINDENT 6: the indent step becomes 6.
    send(&mut ed, 2122, 6, 0);
    send(&mut ed, 2813, 0, 0); // LineIndent on the caret's line
    assert_eq!(send(&mut ed, 2127, 0, 0), 6, "six spaces inserted");
    // Back to "use the tab size" with tabs on: a single tab of width 4.
    send(&mut ed, 2122, 0, 0);
    send(&mut ed, 2124, 1, 0);
    send(&mut ed, 2126, 0, 0);
    send(&mut ed, 2813, 0, 0);
    assert_eq!(send(&mut ed, 2127, 0, 0), 4, "a single tab at width 4");
}

#[test]
fn tab_indents_inside_indentation() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Caret inside the indent of line 1 (position 9, column 4) with
    // tabIndents on: the indent grows one step.
    send(&mut ed, 2260, 1, 0); // SetTabIndents
    send(&mut ed, 2160, 9, 9); // SetSel
    send(&mut ed, 2327, 0, 0); // Tab
    assert_eq!(send(&mut ed, 2127, 1, 0), 8, "the indent grew one step");
    // BackTab takes it back out.
    send(&mut ed, 2328, 0, 0); // BackTab
    assert_eq!(send(&mut ed, 2127, 1, 0), 4);
}

#[test]
fn tab_inserts_tab_or_spaces_mid_line() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Caret at position 3 (inside 'abc', column 3), useTabs on: a tab byte.
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2327, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 19, "one tab inserted");
    // useTabs off: spaces to the next tab stop (column 3 -> 4 spaces).
    let mut ed2 = Editor::new();
    setup(&mut ed2);
    send(&mut ed2, 2124, 0, 0); // spaces
    send(&mut ed2, 2160, 3, 3);
    send(&mut ed2, 2327, 0, 0);
    // Upstream pads to the NEXT tab stop: column 3 -> column 4 is one space.
    assert_eq!(send(&mut ed2, 2006, 0, 0), 19, "one space inserted");
}

#[test]
fn backtab_moves_to_previous_tab_stop() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Caret at column 3 of line 0 (position 3); tabIndents off: the caret
    // moves back to the previous tab stop (column 0).
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2328, 0, 0); // BackTab
    assert_eq!(send(&mut ed, 2140, 0, 0), 0, "GetSelStart");
}

#[test]
fn line_indent_and_dedent_multi_line() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2124, 0, 0); // spaces for readable counts
    // Select across lines 0-1 (positions 0..15: line 1 ends at 15).
    send(&mut ed, 2160, 0, 15);
    send(&mut ed, 2813, 0, 0); // LineIndent
    assert_eq!(send(&mut ed, 2127, 0, 0), 4, "line 0 indented");
    assert_eq!(send(&mut ed, 2127, 1, 0), 8, "line 1: 4 (tab) + 4 more");
    send(&mut ed, 2814, 0, 0); // LineDedent
    assert_eq!(send(&mut ed, 2127, 0, 0), 0, "line 0 dedented to zero");
}

#[test]
fn newline_inserts_eol_and_replaces_selection() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Empty selection at position 3: LF inserted (set by setup).
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2329, 0, 0); // NewLine
    assert_eq!(send(&mut ed, 2006, 0, 0), 19, "one LF added");
    // A non-empty selection is replaced by the terminator.
    send(&mut ed, 2160, 0, 3);
    send(&mut ed, 2329, 0, 0);
    assert_eq!(send(&mut ed, 2006, 0, 0), 17, "3 bytes replaced by 1");
}

#[test]
fn word_positions_extend_by_class() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // "abc def": WordEndPosition(0, true) walks 'abc' to 3.
    assert_eq!(send(&mut ed, 2267, 0, 1), 3);
    assert_eq!(send(&mut ed, 2266, 3, 1), 0, "back to the word start");
    assert_eq!(send(&mut ed, 2267, 4, 1), 7, "'def' ends at 7");
    // onlyWordCharacters=false from inside whitespace walks the space run.
    assert_eq!(send(&mut ed, 2266, 4, 0), 3);
}

#[test]
fn find_column_maps_columns_to_positions() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Line 1 = "\tfoo bar" (bytes 8..16): columns 0..3 are inside the tab
    // (width 4), 'f' at column 4, 'r' at column 10.
    assert_eq!(send(&mut ed, 2456, 1, 2), 8, "inside the tab: the tab byte");
    assert_eq!(send(&mut ed, 2456, 1, 4), 9, "the first text column");
    assert_eq!(send(&mut ed, 2456, 1, 11), 16, "one past the line end");
}

#[test]
fn edge_state_round_trips() {
    let mut ed = Editor::new();
    send(&mut ed, 2361, 100, 0); // SetEdgeColumn
    assert_eq!(send(&mut ed, 2360, 0, 0), 100);
    send(&mut ed, 2363, 1, 0); // SetEdgeMode
    assert_eq!(send(&mut ed, 2362, 0, 0), 1);
    send(&mut ed, 2365, 0xC0C0C0, 0); // SetEdgeColour
    assert_eq!(send(&mut ed, 2364, 0, 0), 0xC0C0C0);
    assert_eq!(send(&mut ed, 2749, 5, 0), -1, "no multi-edge entry yet");
    send(&mut ed, 2694, 40, 80); // MultiEdgeAddLine(line 40, column 80)
    assert_eq!(send(&mut ed, 2749, 40, 0), 80, "found for line 40");
    assert_eq!(send(&mut ed, 2749, 41, 0), -1, "not for line 41");
}
