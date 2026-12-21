//! Annotation integration through the `SCI_ANNOTATION*` messages.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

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
fn set_get_style_and_lines() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\nc\0");
    // NUL-terminated text, lParam convention: (line = wParam).
    send_text(&mut ed, 2540, 1, 0, b"note\0"); // AnnotationSetText
    let (n, bytes) = send_query(&mut ed, 2541, 1, 0, &mut [0u8; 16]);
    assert_eq!(n, 4);
    assert_eq!(bytes, b"note");
    assert_eq!(send(&mut ed, 2546, 1, 0), 1, "AnnotationGetLines");
    send_text(&mut ed, 2540, 1, 0, b"two\nlines\0");
    assert_eq!(send(&mut ed, 2546, 1, 0), 2);
    // Style roundtrip.
    send(&mut ed, 2542, 1, 9); // AnnotationSetStyle
    assert_eq!(send(&mut ed, 2543, 1, 0), 9);
    // SetText keeps the style, empty text clears the text only.
    send_text(&mut ed, 2540, 1, 0, b"again\0");
    assert_eq!(send(&mut ed, 2543, 1, 0), 9);
    send_text(&mut ed, 2540, 1, 0, b"\0");
    let (n, _bytes) = send_query(&mut ed, 2541, 1, 0, &mut [0u8; 16]);
    assert_eq!(n, 0);
    assert_eq!(send(&mut ed, 2543, 1, 0), 9, "style slot survives");
    // Unset lines report zero.
    assert_eq!(send(&mut ed, 2546, 2, 0), 0);
    assert_eq!(send(&mut ed, 2543, 2, 0), 0);
}

#[test]
fn per_byte_styles_roundtrip() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\0");
    send_text(&mut ed, 2540, 0, 0, b"abc\0");
    send_text(&mut ed, 2544, 0, 0, &[5, 6, 7]); // AnnotationSetStyles
    assert_eq!(send(&mut ed, 2543, 0, 0), 0x100, "IndividualStyles marker");
    let (n, bytes) = send_query(&mut ed, 2545, 0, 0, &mut [0u8; 8]);
    assert_eq!(n, 3);
    assert_eq!(bytes, vec![5, 6, 7]);
    // Single-style mode again.
    send(&mut ed, 2542, 0, 4);
    let (n, _) = send_query(&mut ed, 2545, 0, 0, &mut [0u8; 8]);
    assert_eq!(n, 0, "no per-byte styles in single-style mode");
    assert_eq!(send(&mut ed, 2543, 0, 0), 4);
}

#[test]
fn annotations_follow_edits_and_clear_all() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"a\nb\0");
    send_text(&mut ed, 2540, 1, 0, b"keep\0");
    // Inserting a line above shifts the annotation down.
    send_text(&mut ed, 2003, 0, 0, b"x\n\0");
    let (_, bytes) = send_query(&mut ed, 2541, 2, 0, &mut [0u8; 8]);
    assert_eq!(bytes, b"keep");
    // LineDelete removes the annotated line's annotation.
    send(&mut ed, 2024, 2, 0); // GotoLine 2
    send(&mut ed, 2338, 0, 0); // LineDelete
    let (n, _) = send_query(&mut ed, 2541, 1, 0, &mut [0u8; 8]);
    assert_eq!(n, 0, "annotation dropped with its line");
    // ClearAll empties everything; visible policy is stored.
    send_text(&mut ed, 2540, 0, 0, b"x\0");
    send(&mut ed, 2548, 2, 0); // AnnotationSetVisible Boxed
    assert_eq!(send(&mut ed, 2549, 0, 0), 2);
    send(&mut ed, 2547, 0, 0); // AnnotationClearAll
    let (n, _) = send_query(&mut ed, 2541, 0, 0, &mut [0u8; 8]);
    assert_eq!(n, 0);
    assert_eq!(send(&mut ed, 2549, 0, 0), 2, "policy survives ClearAll");
}
