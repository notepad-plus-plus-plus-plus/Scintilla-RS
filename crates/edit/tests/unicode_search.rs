//! Unicode case folding in search: non-ASCII literal searches fold
//! through the full upstream case tables (ß == ss, µ == μ, Ö == ö),
//! while ASCII-only searches keep the fast byte path.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(2181, 0, 0, &mut io);
}

fn editor_len(editor: &mut Editor) -> usize {
    send(editor, 2007, 0, 0) as usize
}

/// SearchInTarget (2197) over the whole document.
fn search_target(editor: &mut Editor, pattern: &[u8]) -> isize {
    let len = editor_len(editor);
    send(editor, 2686, 0, len as isize); // SetTargetRange(0, len)
    let mut p = pattern.to_vec();
    p.push(0);
    let mut io = MessageIO::new(&p, &mut []);
    editor.dispatch(2197, pattern.len(), 0, &mut io)
}

#[test]
fn ascii_folding_still_works() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"Hello World");
    assert_eq!(search_target(&mut ed, b"hello"), 0);
    assert_eq!(search_target(&mut ed, b"WORLD"), 6);
    assert_eq!(search_target(&mut ed, b"zorro"), -1);
}

#[test]
fn latin1_folding_matches() {
    let mut ed = Editor::new();
    set_text(&mut ed, "Gr\u{f6}\u{df}e".as_bytes()); // Größe
    // Ö (uppercase) found case-insensitively at the ö (position 2).
    assert_eq!(search_target(&mut ed, "\u{d6}".as_bytes()), 2);
    // The sharp s: ß folds to ss, so "ss" matches inside "Größe"
    // (the ß starts at position 4).
    assert_eq!(search_target(&mut ed, b"ss"), 4);
    // And ß as a pattern finds the ß.
    assert_eq!(search_target(&mut ed, "\u{df}".as_bytes()), 4);
}

#[test]
fn micro_sign_matches_greek_mu() {
    let mut ed = Editor::new();
    set_text(&mut ed, "\u{3bc}meter".as_bytes()); // μmeter
    // µ (micro sign) folds to μ.
    assert_eq!(search_target(&mut ed, "\u{b5}".as_bytes()), 0);
    // Greek capital Mu matches through the fold.
    assert_eq!(search_target(&mut ed, "\u{39c}".as_bytes()), 0);
}

#[test]
fn cyrillic_and_greek_ranges_fold() {
    let mut ed = Editor::new();
    set_text(&mut ed, "\u{414}\u{43e}\u{442}".as_bytes()); // ДОМ
    assert_eq!(
        search_target(&mut ed, "\u{434}\u{43e}\u{442}".as_bytes()),
        0
    ); // дом
    set_text(&mut ed, "x\u{3a3}y".as_bytes()); // xΣy
    assert_eq!(
        search_target(&mut ed, "\u{3c3}".as_bytes()),
        1,
        "σ matches Σ"
    );
    // Final sigma folds to σ as well.
    assert_eq!(search_target(&mut ed, "\u{3c2}".as_bytes()), 1);
}

#[test]
fn match_case_stays_exact() {
    let mut ed = Editor::new();
    set_text(&mut ed, "Gr\u{f6}\u{df}e".as_bytes()); // Größe
    send(&mut ed, 2198, 4, 0); // SetSearchFlags(SCFIND_MATCHCASE)
    let len = editor_len(&mut ed);
    send(&mut ed, 2686, 0, len as isize);
    let mut p = "\u{d6}".as_bytes().to_vec(); // Ö
    p.push(0);
    let mut io = MessageIO::new(&p, &mut []);
    assert_eq!(ed.dispatch(2197, 2, 0, &mut io), -1, "Ö not in Größe");
}
