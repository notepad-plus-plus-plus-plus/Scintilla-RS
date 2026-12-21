//! Sub-style allocations: the allocate/start/length contract, style
//! mapping through to base styles, identifier words, the secondary-
//! style distance, sub-style bases, and FreeSubStyles. Without a lexer
//! attached, allocations are refused exactly like upstream's empty
//! LexState.

use scintilla_core::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn setup_lexer(editor: &mut Editor) {
    // Attach a lexer language so allocations are allowed (the engine
    // mirrors upstream's "no lexer -> -1" contract). There is no
    // SCI_SETLEXERLANGUAGE message on this surface; the Lexilla-RS
    // instance sets the language through the crate API.
    editor.lex_state_mut().set_lexer_language("rust");
}

#[test]
fn allocation_refused_without_lexer() {
    let mut ed = Editor::new();
    // No lexer language set: allocation returns -1 (upstream LexState
    // with no instance).
    assert_eq!(send(&mut ed, 4020, 11, 5), -1);
    assert_eq!(send(&mut ed, 4021, 11, 0), -1);
    assert_eq!(send(&mut ed, 4022, 11, 0), 0);
}

#[test]
fn allocate_and_query_round_trip() {
    let mut ed = Editor::new();
    setup_lexer(&mut ed);
    // Allocate 5 styles refining base style 11 (SCE_C_IDENTIFIER-ish).
    let first = send(&mut ed, 4020, 11, 5);
    assert!(first >= 128, "sub-styles start past the base styles");
    assert_eq!(send(&mut ed, 4021, 11, 0), first);
    assert_eq!(send(&mut ed, 4022, 11, 0), 5);
    // StyleFromSubStyle maps every slot to the base; outside maps to
    // itself.
    assert_eq!(send(&mut ed, 4027, first as usize, 0), 11);
    assert_eq!(send(&mut ed, 4027, (first + 4) as usize, 0), 11);
    assert_eq!(
        send(&mut ed, 4027, (first + 5) as usize, 0),
        first + 5,
        "past the block"
    );
    assert_eq!(
        send(&mut ed, 4027, 3, 0),
        3,
        "base styles map to themselves"
    );
    // PrimaryStyleFromStyle: the identity without secondary styles.
    assert_eq!(send(&mut ed, 4028, first as usize, 0), 11);
    // Sub style bases lists the base style once.
    let mut out = [0u8; 32];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(4026, 0, 0, &mut io) as usize;
    assert_eq!(&out[..n], b"11");
    // Named styles: 5 allocated.
    assert_eq!(send(&mut ed, 4029, 0, 0), 5);
    // Identifiers accepted for the block start.
    let mut io = MessageIO::new(b"alpha beta gamma\0", &mut []);
    ed.dispatch(4024, first as usize, 0, &mut io);
    // A second allocation for the same base extends the count.
    let second = send(&mut ed, 4020, 11, 3);
    assert!(second > first, "allocated after the first block");
    assert_eq!(send(&mut ed, 4029, 0, 0), 8, "5 + 3 styles");
    // The first block is still found.
    assert_eq!(
        send(&mut ed, 4021, 11, 0),
        first,
        "first allocation wins the lookup"
    );
}

#[test]
fn free_and_secondary_distance() {
    let mut ed = Editor::new();
    setup_lexer(&mut ed);
    send(&mut ed, 4020, 11, 5);
    assert_eq!(send(&mut ed, 4029, 0, 0), 5);
    send(&mut ed, 4023, 0, 0); // FreeSubStyles
    assert_eq!(send(&mut ed, 4029, 0, 0), 0, "all freed");
    assert_eq!(send(&mut ed, 4021, 11, 0), -1);
    // Secondary distance defaults to 0 (no lexer support headless).
    assert_eq!(send(&mut ed, 4025, 0, 0), 0);
}

#[test]
fn describe_surface_defaults() {
    let mut ed = Editor::new();
    // Without a lexer instance: empty describe strings and 0 property
    // type, matching upstream's null LexState.
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(&[], &mut out);
    assert_eq!(ed.dispatch(4014, 0, 0, &mut io), 0, "no property names");
    assert_eq!(send(&mut ed, 4015, 0, 0), 0, "property type 0");
    let mut io = MessageIO::new(&[], &mut out);
    assert_eq!(ed.dispatch(4016, 0, 0, &mut io), 0, "no description");
    let mut io = MessageIO::new(&[], &mut out);
    assert_eq!(ed.dispatch(4017, 0, 0, &mut io), 0, "no word set names");
    // Style metadata strings: empty without a lexer.
    let mut io = MessageIO::new(&[], &mut out);
    assert_eq!(ed.dispatch(4030, 11, 0, &mut io), 0, "no style name");
    let mut io = MessageIO::new(&[], &mut out);
    assert_eq!(ed.dispatch(4031, 11, 0, &mut io), 0, "no style tags");
    let mut io = MessageIO::new(&[], &mut out);
    assert_eq!(ed.dispatch(4032, 11, 0, &mut io), 0, "no style description");
    // SetILexer: accepted and ignored (C-ABI pointer stays behind the
    // boundary).
    send(&mut ed, 4033, 0, 0);
}
