//! Character classification: the SCI_SETWHITESPACECHARS/SETPUNCTUATIONCHARS
//! family over the CharClassify port, SetCharsDefault, the ascent/descent
//! extras, bidirectional storage, and the font locale.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// Reads a class list: the returned count is authoritative (byte 0 is a
/// legitimate space-class member upstream, so NUL scanning would lie).
fn get_class(editor: &mut Editor, msg: u32) -> usize {
    let mut out = [0u8; 300];
    let mut io = MessageIO::new(&[], &mut out);
    editor.dispatch(msg, 0, 0, &mut io) as usize
}

/// Membership check via the count: re-reads and looks for the byte.
fn class_contains(editor: &mut Editor, msg: u32, needle: u8) -> bool {
    let count = get_class(editor, msg);
    let mut out = vec![0u8; count.max(1)];
    let mut io = MessageIO::new(&[], &mut out);
    editor.dispatch(msg, 0, 0, &mut io);
    io.output.iter().take(count).any(|&b| b == needle)
}

#[test]
fn whitespace_chars_round_trip() {
    let mut ed = Editor::new();
    // Default whitespace: space + controls (not \r\n, which is newLine).
    assert!(class_contains(&mut ed, 2647, b' '));
    assert!(class_contains(&mut ed, 2647, b'\t'));
    assert!(
        !class_contains(&mut ed, 2647, b'\r'),
        "CR is newLine, not space"
    );
    // Set a custom whitespace set; CR keeps its newLine class.
    let mut io = MessageIO::new(b" \t.\0", &mut []);
    ed.dispatch(2443, 0, 0, &mut io);
    assert!(class_contains(&mut ed, 2647, b' '));
    assert!(class_contains(&mut ed, 2647, b'\t'));
    assert!(class_contains(&mut ed, 2647, b'.'), "the custom byte");
    assert!(!class_contains(&mut ed, 2647, b'\r'));
}

#[test]
fn punctuation_chars_round_trip() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"ab!\0", &mut []);
    ed.dispatch(2648, 0, 0, &mut io); // SetPunctuationChars("ab!")
    assert!(class_contains(&mut ed, 2649, b'a'), "moved to punctuation");
    assert!(class_contains(&mut ed, 2649, b'!'));
    // 'c' stays a word byte, so it must not appear as punctuation.
    assert!(!class_contains(&mut ed, 2649, b'c'));
}

#[test]
fn word_chars_migration_onto_classify() {
    let mut ed = Editor::new();
    // SetWordChars now REPLACES the word set (upstream contract).
    let mut io = MessageIO::new(b"abz\0", &mut []);
    ed.dispatch(2077, 0, 0, &mut io);
    let words = get_class(&mut ed, 2646);
    assert_eq!(words, 3, "exactly the three set bytes");
    assert!(class_contains(&mut ed, 2646, b'a'));
    assert!(
        !class_contains(&mut ed, 2646, b'c'),
        "replaced, not unioned"
    );
    // CharsDefault restores the full default word set.
    send(&mut ed, 2444, 0, 0);
    assert!(class_contains(&mut ed, 2646, b'a'));
    assert!(class_contains(&mut ed, 2646, b'_'));
    assert!(class_contains(&mut ed, 2646, b'9'));
    assert!(class_contains(&mut ed, 2646, 0x80), "high bytes word again");
}

#[test]
fn extra_ascent_descent_and_bidirectional() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2526, 0, 0), 0);
    send(&mut ed, 2525, 3, 0); // SetExtraAscent
    assert_eq!(send(&mut ed, 2526, 0, 0), 3);
    send(&mut ed, 2527, 2, 0); // SetExtraDescent
    assert_eq!(send(&mut ed, 2528, 0, 0), 2);
    assert_eq!(send(&mut ed, 2708, 0, 0), 0, "disabled by default");
    send(&mut ed, 2709, 1, 0); // SC_BIDIRECTIONAL_LTR
    assert_eq!(send(&mut ed, 2708, 0, 0), 1);
}

#[test]
fn font_locale_round_trip() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"zh-CN\0", &mut []);
    ed.dispatch(2760, 0, 0, &mut io);
    let mut out = [0u8; 32];
    let mut io = MessageIO::new(&[], &mut out);
    ed.dispatch(2761, 0, 0, &mut io);
    let n = io.output.iter().position(|&b| b == 0).unwrap_or(0);
    assert_eq!(&out[..n], b"zh-CN");
}
