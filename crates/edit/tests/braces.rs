//! Brace matching: the depth-walk algorithm (forward for openers,
//! backward for closers), style gating, nesting, BraceMatchNext
//! resumption, and the highlight/bad-light indicator state.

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

#[test]
fn brace_match_pairs_both_ways() {
    let mut ed = Editor::new();
    setup(&mut ed, b"(a)");
    // '(' at 0 matches ')' at 2, and vice versa.
    assert_eq!(send(&mut ed, 2353, 0, 0), 2);
    assert_eq!(send(&mut ed, 2353, 2, 0), 0);
    // Non-brace: -1.
    assert_eq!(send(&mut ed, 2353, 1, 0), -1);
    // Out of range: -1.
    assert_eq!(send(&mut ed, 2353, 99, 0), -1);
}

#[test]
fn brace_match_nesting_and_all_pairs() {
    let mut ed = Editor::new();
    setup(&mut ed, b"((a))");
    assert_eq!(send(&mut ed, 2353, 0, 0), 4, "outer pair");
    assert_eq!(send(&mut ed, 2353, 1, 0), 3, "inner pair");
    assert_eq!(send(&mut ed, 2353, 4, 0), 0);
    // Square and curly braces too.
    let mut ed = Editor::new();
    setup(&mut ed, b"{[x]}");
    assert_eq!(send(&mut ed, 2353, 0, 0), 4);
    assert_eq!(send(&mut ed, 2353, 1, 0), 3);
    // Unbalanced: -1.
    let mut ed = Editor::new();
    setup(&mut ed, b"((a)");
    assert_eq!(send(&mut ed, 2353, 0, 0), -1, "no closer");
    // Nested mismatched direction: closer without opener.
    let mut ed = Editor::new();
    setup(&mut ed, b")");
    assert_eq!(send(&mut ed, 2353, 0, 0), -1);
}

#[test]
fn brace_match_next_resumes() {
    let mut ed = Editor::new();
    // "{}{}": match from 0 gives 1; BraceMatchNext(pos 1, start 2) finds
    // nothing past... upstream signature is (position, startPos): the
    // walk starts AT startPos.
    setup(&mut ed, b"{}{}");
    assert_eq!(send(&mut ed, 2353, 0, 0), 1);
    // BraceMatchNext(pos 1, start 2): the '{' at 1 resuming its walk
    // at position 2 finds the '}' there — the correct upstream resume.
    assert_eq!(send(&mut ed, 2369, 1, 2), 2);
    // But resuming past the end of the doc finds nothing.
    assert_eq!(send(&mut ed, 2369, 1, 4), -1, "walks off the document");
    // A real resume case: "{ {}" — bytes are '{', ' ', '{', '}'. The
    // outer '{' at 0 has no closing brace anywhere.
    let mut ed = Editor::new();
    setup(&mut ed, b"{ {}");
    assert_eq!(send(&mut ed, 2353, 0, 0), -1, "unbalanced overall");
    // The inner '{' at 2 matches the '}' at 3 normally.
    assert_eq!(send(&mut ed, 2353, 2, 0), 3);
    // BraceMatchNext(pos 2, start 3): the walk starts AT startPos.
    assert_eq!(send(&mut ed, 2369, 2, 3), 3);
    // The '}' at 3 walking backward from 2 finds the inner '{' at 2.
    assert_eq!(send(&mut ed, 2369, 3, 2), 2);
}

#[test]
fn brace_highlight_state_and_indicators() {
    let mut ed = Editor::new();
    // Highlight/bad-light storage (no renderer: no observable change via
    // messages, but indicator selection validates bounds).
    send(&mut ed, 2351, 0, 4); // BraceHighlight(0, 4)
    send(&mut ed, 2352, 2, 0); // BraceBadLight(2)
    // Indicator selection: in-bounds 0..=43 stores; out-of-bounds ignored.
    send(&mut ed, 2498, 1, 10);
    send(&mut ed, 2499, 1, 43);
    send(&mut ed, 2498, 1, 44); // ignored (above max)
    send(&mut ed, 2499, 1, -1); // ignored (negative)
    // No getters upstream: state survives; the API is exercised.
}

#[test]
fn brace_match_respects_styles() {
    let mut ed = Editor::new();
    setup(&mut ed, b"(x)");
    // Style the doc: '(' style 0, ')' style 5. The walk must skip the
    // differently-styled ')'.
    send(&mut ed, 2032, 0, 0); // StartStyling(0)
    send(&mut ed, 2033, 1, 1); // SetStyling(1 byte, style 1): pos 0
    send(&mut ed, 2033, 1, 2); // pos 1 style 2
    send(&mut ed, 2033, 1, 5); // pos 2 style 5
    // Now '(' (style 1) sees ')' (style 5): no match.
    assert_eq!(
        send(&mut ed, 2353, 0, 0),
        -1,
        "the style-gated walk skips other-style braces"
    );
}
