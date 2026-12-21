//! Folding commands and visibility (issue #1): toggle semantics on nested
//! headers, fold-all/toggle-all, hidden-line touches (needshown), fold-state
//! survival across edits and undo, and GetLastChild/GetFoldParent edges.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// "fn a()\n    code1\n    code2\nfn b()\n    code3\n" — lines 0..5,
/// headers at 0 (level 1) and 3 (level 1).
fn setup(editor: &mut Editor) {
    send_text(
        editor,
        2181,
        0,
        0,
        b"fn a()\n    code1\n    code2\nfn b()\n    code3\n\0",
    );
    send(editor, 2031, 2, 0); // LF
    send(editor, 2222, 0, 0x2000 | 0x400); // top-level header (base level)
    send(editor, 2222, 1, 0x401);
    send(editor, 2222, 2, 0x401);
    send(editor, 2222, 3, 0x2000 | 0x400); // top-level header
    send(editor, 2222, 4, 0x401);
    send(editor, 2222, 5, 0x400);
}

#[test]
fn toggle_contracts_and_expands_children() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(send(&mut ed, 2223, 0, 0), 0x2000 | 0x400, "GetFoldLevel");
    send(&mut ed, 2231, 0, 0); // ToggleFold on header line 0
    assert_eq!(send(&mut ed, 2230, 0, 0), 0, "GetFoldExpanded false");
    assert_eq!(send(&mut ed, 2228, 1, 0), 0, "line 1 hidden");
    assert_eq!(send(&mut ed, 2228, 2, 0), 0, "line 2 hidden");
    assert_eq!(send(&mut ed, 2228, 3, 0), 1, "line 3 visible");
    assert_eq!(send(&mut ed, 2231, 0, 0), 0, "toggle back");
    assert_eq!(send(&mut ed, 2230, 0, 0), 1);
    assert_eq!(send(&mut ed, 2228, 1, 0), 1, "line 1 visible again");
}

#[test]
fn toggle_on_a_child_folds_its_parent() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2231, 2, 0); // ToggleFold on line 2 (inside fold 0)
    assert_eq!(send(&mut ed, 2230, 0, 0), 0, "the parent contracted");
    assert_eq!(send(&mut ed, 2228, 1, 0), 0);
}

#[test]
fn fold_line_contract_and_expand_actions() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2237, 3, 0); // FoldLine(3, CONTRACT)
    assert_eq!(send(&mut ed, 2230, 3, 0), 0);
    assert_eq!(send(&mut ed, 2228, 4, 0), 0, "child hidden");
    send(&mut ed, 2237, 3, 1); // FoldLine(3, EXPAND)
    assert_eq!(send(&mut ed, 2230, 3, 0), 1);
    assert_eq!(send(&mut ed, 2228, 4, 0), 1);
}

#[test]
fn nested_headers_toggle_independently() {
    let mut ed = Editor::new();
    // Line 0: level-1 header; line 1: level-2 header; lines 2-3: level 3.
    send_text(&mut ed, 2181, 0, 0, b"outer\ninner\nleaf1\nleaf2\nend\n\0");
    send(&mut ed, 2031, 2, 0);
    send(&mut ed, 2222, 0, 0x2000 | 0x400);
    send(&mut ed, 2222, 1, 0x2000 | 0x401);
    send(&mut ed, 2222, 2, 0x402);
    send(&mut ed, 2222, 3, 0x402);
    send(&mut ed, 2222, 4, 0x400);
    send(&mut ed, 2231, 1, 0); // contract the inner fold
    assert_eq!(send(&mut ed, 2228, 2, 0), 0);
    assert_eq!(send(&mut ed, 2228, 3, 0), 0);
    assert_eq!(send(&mut ed, 2228, 4, 0), 1, "outside the inner fold");
    send(&mut ed, 2231, 0, 0); // contract the outer fold as well
    assert_eq!(send(&mut ed, 2228, 1, 0), 0);
    send(&mut ed, 2231, 0, 0); // expand the outer — the inner stays contracted
    assert_eq!(send(&mut ed, 2228, 1, 0), 1);
    assert_eq!(send(&mut ed, 2228, 2, 0), 0, "inner still contracted");
}

#[test]
fn fold_all_contract_expand_and_toggle() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2662, 0, 0); // FoldAll CONTRACT
    assert_eq!(send(&mut ed, 2230, 0, 0), 0);
    assert_eq!(send(&mut ed, 2230, 3, 0), 0);
    assert_eq!(send(&mut ed, 2236, 0, 0), 0, "GetAllLinesVisible 0");
    send(&mut ed, 2662, 1, 0); // FoldAll EXPAND
    assert_eq!(send(&mut ed, 2230, 0, 0), 1);
    assert_eq!(send(&mut ed, 2236, 0, 0), 1, "all visible");
    send(&mut ed, 2662, 2, 0); // FoldAll TOGGLE — everything expanded → contract
    assert_eq!(send(&mut ed, 2230, 0, 0), 0);
    send(&mut ed, 2662, 2, 0); // TOGGLE again → expand
    assert_eq!(send(&mut ed, 2230, 0, 0), 1);
}

#[test]
fn fold_children_contracts_sub_folds() {
    let mut ed = Editor::new();
    // outer / inner / leaves — contracting the outer's children contracts
    // the inner header too, but not the outer itself.
    send_text(&mut ed, 2181, 0, 0, b"outer\ninner\nleaf1\nleaf2\nend\n\0");
    send(&mut ed, 2031, 2, 0);
    send(&mut ed, 2222, 0, 0x2000 | 0x400);
    send(&mut ed, 2222, 1, 0x2000 | 0x401);
    send(&mut ed, 2222, 2, 0x402);
    send(&mut ed, 2222, 3, 0x402);
    send(&mut ed, 2222, 4, 0x400);
    send(&mut ed, 2238, 0, 0); // FoldChildren(0, CONTRACT)
    // Upstream FoldExpand contracts the line itself and flattens every
    // nested header inside the block to contracted.
    assert_eq!(send(&mut ed, 2230, 0, 0), 0, "the outer contracted");
    assert_eq!(send(&mut ed, 2230, 1, 0), 0, "the inner contracted");
    assert_eq!(send(&mut ed, 2228, 1, 0), 0);
    assert_eq!(send(&mut ed, 2228, 2, 0), 0);
    assert_eq!(send(&mut ed, 2228, 4, 0), 1, "'end' is outside the fold");
    send(&mut ed, 2239, 0, -1); // ExpandChildren(0)
    assert_eq!(send(&mut ed, 2230, 1, 0), 1);
    assert_eq!(send(&mut ed, 2228, 2, 0), 1);
}

#[test]
fn ensure_visible_expands_ancestors() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2662, 0, 0); // FoldAll CONTRACT
    assert_eq!(send(&mut ed, 2228, 1, 0), 0);
    send(&mut ed, 2232, 1, 0); // EnsureVisible(1)
    assert_eq!(send(&mut ed, 2228, 1, 0), 1, "line 1 visible");
    assert_eq!(send(&mut ed, 2230, 0, 0), 1, "the fold opened");
}

#[test]
fn contracted_fold_next_walks_headers() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2237, 0, 0); // contract fold 0
    send(&mut ed, 2237, 3, 0); // contract fold 3
    assert_eq!(send(&mut ed, 2618, 0, 0), 0, "the first contracted header");
    assert_eq!(send(&mut ed, 2618, 1, 0), 3, "the next one");
    assert_eq!(send(&mut ed, 2618, 4, 0), -1, "none after line 3");
}

#[test]
fn needshown_fires_when_editing_hidden_lines() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2237, 0, 0); // contract fold 0 (lines 1-2 hidden)
    send(&mut ed, 2160, 8, 8); // caret inside the hidden block (line 1)
    send_text(&mut ed, 2170, 0, 0, b"X\0"); // ReplaceSel inside the hidden block
    let shown = ed.take_need_shown();
    assert_eq!(shown.len(), 1, "NeedShown fired");
    assert_eq!(shown[0].0, 1, "first hidden line touched");
}

#[test]
fn automatic_fold_show_reveals_on_caret_movement() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2237, 0, 0); // contract fold 0
    send(&mut ed, 2663, 1, 0); // SC_AUTOMATICFOLD_SHOW
    send(&mut ed, 2160, 8, 8); // put the caret into the hidden block directly
    send(&mut ed, 2314, 0, 0); // LineDownExpand?? — use a movement: CharRight
    send(&mut ed, 2160, 8, 8);
    send(&mut ed, 2429, 0, 0); // CharRightRectExtend?? — plain: 2180?? use CharRight 2302
    // A plain movement re-shows: CharRight (2302)
    send(&mut ed, 2302, 0, 0);
    assert_eq!(send(&mut ed, 2228, 1, 0), 1, "the fold auto-opened");
}

#[test]
fn fold_state_survives_insert_and_undo() {
    let mut ed = Editor::new();
    setup(&mut ed);
    send(&mut ed, 2237, 0, 0); // contract fold 0 (lines 1-2 hidden)
    // Insert two lines inside the contracted block (line 1 starts at 6).
    send_text(&mut ed, 2003, 7, 0, b"extra1\nextra2\n\0"); // InsertText
    assert_eq!(send(&mut ed, 2006, 0, 0), 58, "length grew");
    assert_eq!(send(&mut ed, 2230, 0, 0), 0, "still contracted");
    assert_eq!(
        send(&mut ed, 2228, 1, 0),
        0,
        "the inserted lines are hidden"
    );
    assert_eq!(send(&mut ed, 2228, 2, 0), 0);
    assert_eq!(send(&mut ed, 2228, 3, 0), 0);
    // Undo the insert; the fold state stays contracted.
    send(&mut ed, 2176, 0, 0);
    assert_eq!(send(&mut ed, 2230, 0, 0), 0, "still contracted after undo");
    assert_eq!(send(&mut ed, 2006, 0, 0), 44, "length restored");
    // Expanding afterwards reveals the original lines again.
    send(&mut ed, 2237, 0, 1);
    assert_eq!(send(&mut ed, 2228, 1, 0), 1);
    assert_eq!(send(&mut ed, 2228, 2, 0), 1);
    assert_eq!(send(&mut ed, 2228, 3, 0), 1);
}

#[test]
fn last_child_and_fold_parent_edges() {
    let mut ed = Editor::new();
    setup(&mut ed);
    assert_eq!(
        send(&mut ed, 2225, 0, 0),
        -1,
        "no parent above the first header"
    );
    assert_eq!(send(&mut ed, 2225, 1, 0), 0, "line 1's parent");
    assert_eq!(send(&mut ed, 2225, 4, 0), 3, "line 4's parent");
    assert_eq!(send(&mut ed, 2224, 0, -1), 2, "GetLastChild(0) = line 2");
    assert_eq!(send(&mut ed, 2224, 3, -1), 4, "GetLastChild(3) = line 4");
    // A header with no children: line 5 as a header.
    send(&mut ed, 2222, 5, 0x2000 | 0x400);
    assert_eq!(send(&mut ed, 2224, 5, -1), 5, "GetLastChild == itself");
    send(&mut ed, 2231, 5, 0); // toggling it is harmless
    assert_eq!(send(&mut ed, 2228, 5, 0), 1, "nothing hidden");
}

#[test]
fn fold_level_notifications_carry_levels() {
    let mut ed = Editor::new();
    setup(&mut ed);
    ed.take_notifications();
    send(&mut ed, 2222, 4, 0x2000 | 0x400); // SetFoldLevel(4, header)
    let events = ed.take_notifications();
    let fold = events
        .iter()
        .find(|e| e.has(notepadrust_edit::modification_flags::CHANGE_FOLD))
        .expect("fold event");
    assert_eq!(fold.line, 4);
    assert_eq!(fold.fold_level_now, 0x2000 | 0x400);
    assert_eq!(fold.fold_level_prev, 0x401);
}
