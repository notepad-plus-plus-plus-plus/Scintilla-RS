//! Overtype mode (`SCI_SETOVERTYPE`) and the per-selection
//! `SCI_REPLACESEL` behaviour (upstream `ReplaceSelection`).

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn text_of(editor: &mut Editor) -> String {
    let len = send(editor, 2006, 0, 0).max(0) as usize;
    let mut out = vec![0u8; len + 1];
    let mut io = MessageIO::new(&[], &mut out);
    let n = editor.dispatch(2182, len + 1, 0, &mut io).max(0) as usize;
    String::from_utf8_lossy(&out[..n])
        .trim_end_matches('\0')
        .to_string()
}

#[test]
fn overtype_replaces_the_character_at_the_caret() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\0");
    send(&mut ed, 2031, 2, 0); // LF line ends
    assert_eq!(send(&mut ed, 2187, 0, 0), 0, "off by default");
    send(&mut ed, 2186, 1, 0);
    assert_eq!(send(&mut ed, 2187, 0, 0), 1);
    // Caret at 0, typed "X" replaces "a" instead of inserting.
    send(&mut ed, 2160, 0, 0); // SetSel caret 0
    send_text(&mut ed, 2170, 0, 0, b"X\0"); // ReplaceSel
    assert_eq!(text_of(&mut ed), "Xlpha\nbeta");
    assert_eq!(send(&mut ed, 2008, 0, 0), 1, "caret after the typed char");
    // Overtype never eats a line terminator.
    send(&mut ed, 2160, 5, 5); // caret on the \n
    send_text(&mut ed, 2170, 0, 0, b"Y\0");
    assert_eq!(text_of(&mut ed), "XlphaY\nbeta", "inserted before the EOL");
    // Back to insert mode.
    send(&mut ed, 2186, 0, 0);
    send(&mut ed, 2160, 0, 0);
    send_text(&mut ed, 2170, 0, 0, b"Z\0");
    assert_eq!(text_of(&mut ed), "ZXlphaY\nbeta");
}

#[test]
fn replace_sel_types_into_every_selection() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"one two three\0");
    // Three carets after each word: 3, 7, 13.
    send(&mut ed, 2160, 3, 3);
    send(&mut ed, 2573, 7, 7);
    send(&mut ed, 2573, 13, 13);
    assert_eq!(send(&mut ed, 2570, 0, 0), 3, "three selections");
    send_text(&mut ed, 2170, 0, 0, b"|\0");
    assert_eq!(text_of(&mut ed), "one| two| three|");
    // Every caret ends after its typed character (later insertions shift
    // the earlier carets by one each).
    assert_eq!(send(&mut ed, 2577, 0, 0), 4, "caret of range 0");
    assert_eq!(send(&mut ed, 2577, 1, 0), 9, "caret of range 1");
    assert_eq!(send(&mut ed, 2577, 2, 0), 16, "caret of range 2");
}

#[test]
fn replace_sel_deletes_each_selection_then_inserts() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\n\0");
    send(&mut ed, 2031, 2, 0); // LF
    // Select "alpha" and "beta\n", replace both with "word".
    send(&mut ed, 2160, 0, 5); // "alpha"
    send(&mut ed, 2573, 11, 6); // "beta\n" (anchor 6, caret 11)
    send_text(&mut ed, 2170, 0, 0, b"word\0");
    assert_eq!(text_of(&mut ed), "word\nword");
    // Both ranges sit at the ends of their insertions.
    assert_eq!(send(&mut ed, 2587, 0, 0), 4, "range 0 end");
    assert_eq!(send(&mut ed, 2587, 1, 0), 9, "range 1 end");
    // One undo step reverts the whole multi-replacement.
    send(&mut ed, 2176, 0, 0);
    assert_eq!(text_of(&mut ed), "alpha\nbeta\n");
}

#[test]
fn replace_sel_is_one_undo_step() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"hello\0");
    send(&mut ed, 2160, 0, 5);
    send_text(&mut ed, 2170, 0, 0, b"howdy\0");
    assert_eq!(text_of(&mut ed), "howdy");
    send(&mut ed, 2176, 0, 0); // a single undo restores the original
    assert_eq!(text_of(&mut ed), "hello");
}
