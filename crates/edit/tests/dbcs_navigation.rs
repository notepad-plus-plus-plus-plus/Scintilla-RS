//! Code-page model and multi-byte navigation (upstream
//! `Document::SetDBCSCodePage`, `MovePositionOutsideChar`, and the
//! `UTF8Classify`-driven character widths):
//! `SCI_SETCODEPAGE` accepts UTF-8 (and the 8-bit default 0) and
//! rejects DBCS pages; navigation walks whole UTF-8 characters and
//! never lands inside one; `SCI_POSITIONBEFORE`/`AFTER` step by
//! character, not byte.

use notepadrust_edit::{Editor, MessageIO};

const SET_CODE_PAGE: u32 = 2037;
const GET_CODE_PAGE: u32 = 2137;
const SET_TEXT: u32 = 2181;
const CHAR_LEFT: u32 = 2304;
const CHAR_RIGHT: u32 = 2306;
const GET_LENGTH: u32 = 2006;
const GET_CURRENT_POS: u32 = 2008;
const POSITION_BEFORE: u32 = 2417;
const POSITION_AFTER: u32 = 2418;

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(SET_TEXT, 0, 0, &mut io);
}

#[test]
fn code_page_set_get_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(
        send(&mut ed, GET_CODE_PAGE, 0, 0),
        65001,
        "default SC_CP_UTF8"
    );
    // Setting UTF-8 again succeeds.
    assert_eq!(send(&mut ed, SET_CODE_PAGE, 65001, 0), 1);
    // The 8-bit single-byte value 0 is accepted.
    assert_eq!(send(&mut ed, SET_CODE_PAGE, 0, 0), 1);
    assert_eq!(send(&mut ed, GET_CODE_PAGE, 0, 0), 0);
    // Back to UTF-8.
    assert_eq!(send(&mut ed, SET_CODE_PAGE, 65001, 0), 1);
    assert_eq!(send(&mut ed, GET_CODE_PAGE, 0, 0), 65001);
}

#[test]
fn dbcs_code_pages_are_rejected() {
    let mut ed = Editor::new();
    // Shift-JIS (932), GBK (936), EUC-KR (949), Big5 (950): the engine
    // stores validated UTF-8 and cannot represent DBCS documents.
    for page in [932, 936, 949, 950, 1252] {
        assert_eq!(
            send(&mut ed, SET_CODE_PAGE, page as usize, 0),
            0,
            "page {page}"
        );
    }
    assert_eq!(send(&mut ed, GET_CODE_PAGE, 0, 0), 65001, "unchanged");
}

#[test]
fn caret_moves_by_character_not_byte() {
    let mut ed = Editor::new();
    // a € z: the € is three bytes at 1..4.
    set_text(&mut ed, "a\u{20AC}z".as_bytes());
    // The caret starts on 'a': one step to the €'s lead byte.
    assert_eq!(send(&mut ed, CHAR_RIGHT, 0, 0), 0, "command result");
    assert_eq!(send(&mut ed, GET_CURRENT_POS, 0, 0), 1);
    // The next step crosses the whole three-byte €, not one byte.
    send(&mut ed, CHAR_RIGHT, 0, 0);
    assert_eq!(
        send(&mut ed, GET_CURRENT_POS, 0, 0),
        4,
        "crossed the whole character"
    );
    // And back: CharLeft crosses the € in one step too.
    send(&mut ed, CHAR_LEFT, 0, 0);
    assert_eq!(send(&mut ed, GET_CURRENT_POS, 0, 0), 1);
    send(&mut ed, CHAR_LEFT, 0, 0);
    assert_eq!(send(&mut ed, GET_CURRENT_POS, 0, 0), 0);
}

#[test]
fn position_before_after_step_characters() {
    let mut ed = Editor::new();
    // 😀 is four bytes at 0..4, then z.
    set_text(&mut ed, "\u{1F600}z".as_bytes());
    let probe = |ed: &mut Editor, msg: u32, w: usize, what: &str| {
        let mut io = MessageIO::new(&[], &mut []);
        let r = ed.dispatch(msg, w, 0, &mut io);
        println!("{what} -> {r}");
        r
    };
    assert_eq!(
        probe(&mut ed, POSITION_AFTER, 0, "after(0)"),
        4,
        "whole emoji"
    );
    assert_eq!(probe(&mut ed, POSITION_AFTER, 4, "after(4)"), 5);
    assert_eq!(
        probe(&mut ed, POSITION_BEFORE, 4, "before(4)"),
        0,
        "back over emoji"
    );
    assert_eq!(probe(&mut ed, POSITION_BEFORE, 1, "before(1)"), 0);
    assert_eq!(probe(&mut ed, POSITION_BEFORE, 2, "before(2)"), 0);
    assert_eq!(probe(&mut ed, POSITION_BEFORE, 5, "before(5)"), 4);
    assert_eq!(probe(&mut ed, POSITION_AFTER, 99, "after(99)"), 5);
    assert_eq!(probe(&mut ed, POSITION_BEFORE, 99, "before(99)"), 5);
}

#[test]
fn position_queries_clamp_to_document_range() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"abc");
    let probe = |ed: &mut Editor, msg: u32, w: usize, what: &str| {
        let mut io = MessageIO::new(&[], &mut []);
        let r = ed.dispatch(msg, w, 0, &mut io);
        println!("{what} -> {r}");
        r
    };
    assert_eq!(probe(&mut ed, GET_LENGTH, 0, "len"), 3);
    assert_eq!(probe(&mut ed, POSITION_AFTER, 99, "after(99)"), 3);
    assert_eq!(probe(&mut ed, POSITION_BEFORE, 99, "before(99)"), 3);
    assert_eq!(probe(&mut ed, POSITION_BEFORE, 0, "before(0)"), 0);
    assert_eq!(probe(&mut ed, POSITION_AFTER, 3, "after(3)"), 3);
}
