//! Wire-format struct messages: `SCI_GETTEXTRANGE`/`FULL` (2162/2039) and
//! `SCI_FINDTEXT`/`FULL` (2150/2196) with the little-endian struct layout
//! from `structs.rs`.

use notepadrust_edit::{Editor, MessageIO};

fn dispatch(
    editor: &mut Editor,
    msg: u32,
    wparam: usize,
    lparam: isize,
    input: &[u8],
    output: &mut [u8],
) -> isize {
    let mut io = MessageIO::new(input, output);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn setup(editor: &mut Editor) {
    let mut io = MessageIO::new(b"alpha beta gamma\0", &mut []);
    editor.dispatch(2181, 16, 0, &mut io); // AddText
}

#[test]
fn get_text_range_32bit() {
    let mut ed = Editor::new();
    setup(&mut ed);
    let mut input = [0u8; 8];
    input[0..4].copy_from_slice(&6i32.to_le_bytes()); // cpMin
    input[4..8].copy_from_slice(&10i32.to_le_bytes()); // cpMax
    let mut out = [0u8; 16];
    let n = dispatch(&mut ed, 2162, 0, 0, &input, &mut out);
    assert_eq!(n, 4, "the byte count returned");
    assert_eq!(&out[..5], b"beta\0", "NUL-terminated text in output");
}

#[test]
fn get_text_range_full_64bit() {
    let mut ed = Editor::new();
    setup(&mut ed);
    let mut input = [0u8; 16];
    input[0..8].copy_from_slice(&6i64.to_le_bytes());
    input[8..16].copy_from_slice(&(-1i64).to_le_bytes()); // cpMax = -1: to the end
    let mut out = [0u8; 32];
    let n = dispatch(&mut ed, 2039, 0, 0, &input, &mut out);
    assert_eq!(n, 10, "beta gamma");
    assert_eq!(&out[..11], b"beta gamma\0");
}

#[test]
fn get_text_range_out_of_order_returns_zero() {
    let mut ed = Editor::new();
    setup(&mut ed);
    let mut input = [0u8; 8];
    input[0..4].copy_from_slice(&10i32.to_le_bytes());
    input[4..8].copy_from_slice(&6i32.to_le_bytes());
    let mut out = [0u8; 16];
    assert_eq!(dispatch(&mut ed, 2162, 0, 0, &input, &mut out), 0);
}

#[test]
fn find_text_32bit_forward() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Sci_TextToFind wire: [cpMin i32][cpMax i32][pattern NUL-terminated]
    let mut input = Vec::new();
    input.extend_from_slice(&0i32.to_le_bytes());
    input.extend_from_slice(&16i32.to_le_bytes());
    input.extend_from_slice(b"beta\0");
    let mut out = [0u8; 8];
    let found = dispatch(&mut ed, 2150, 0, 0, &input, &mut out); // flags = 0
    assert_eq!(found, 6, "the match start returned");
    // chrgText = [6, 10] little-endian i32 pair.
    assert_eq!(&out[..4], &6i32.to_le_bytes());
    assert_eq!(&out[4..8], &10i32.to_le_bytes());
}

#[test]
fn find_text_full_64bit_backwards() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // cpMin > cpMax searches backwards: find "a" from 6 down to 0.
    let mut input = Vec::new();
    input.extend_from_slice(&6i64.to_le_bytes());
    input.extend_from_slice(&0i64.to_le_bytes());
    input.extend_from_slice(b"a\0");
    let mut out = [0u8; 16];
    let found = dispatch(&mut ed, 2196, 0, 0, &input, &mut out);
    assert_eq!(found, 4, "the last 'a' inside alpha");
    assert_eq!(&out[0..8], &4i64.to_le_bytes());
    assert_eq!(&out[8..16], &5i64.to_le_bytes());
}

#[test]
fn find_text_respects_flags() {
    let mut ed = Editor::new();
    setup(&mut ed);
    let mut input = Vec::new();
    input.extend_from_slice(&0i32.to_le_bytes());
    input.extend_from_slice(&16i32.to_le_bytes());
    input.extend_from_slice(b"BETA\0");
    let mut out = [0u8; 8];
    // SCFIND_MATCH_CASE = 4: no match for "BETA".
    assert_eq!(dispatch(&mut ed, 2150, 4, 0, &input, &mut out), -1);
    // Without the flag: matches "beta" at 6.
    assert_eq!(dispatch(&mut ed, 2150, 0, 0, &input, &mut out), 6);
    // Whole word "a" (SCFIND_WHOLE_WORD = 2): "a" is not a whole word.
    let mut input2 = Vec::new();
    input2.extend_from_slice(&0i32.to_le_bytes());
    input2.extend_from_slice(&16i32.to_le_bytes());
    input2.extend_from_slice(b"a\0");
    assert_eq!(dispatch(&mut ed, 2150, 2, 0, &input2, &mut out), -1);
}

#[test]
fn find_text_regex_and_empty_pattern() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // SCFIND_REGEXP = 0x00200000: "\b.beta" matches at 6.
    let mut input = Vec::new();
    input.extend_from_slice(&0i32.to_le_bytes());
    input.extend_from_slice(&16i32.to_le_bytes());
    input.extend_from_slice(b"b.ta\0");
    let mut out = [0u8; 8];
    assert_eq!(dispatch(&mut ed, 2150, 0x00200000, 0, &input, &mut out), 6);
    // An empty pattern is not found.
    let mut empty = Vec::new();
    empty.extend_from_slice(&0i32.to_le_bytes());
    empty.extend_from_slice(&16i32.to_le_bytes());
    assert_eq!(dispatch(&mut ed, 2150, 0, 0, &empty, &mut out), -1);
}

#[test]
fn find_text_leaves_target_alone() {
    let mut ed = Editor::new();
    setup(&mut ed);
    // Set a known target: SetTargetStart/End (2190/2192).
    dispatch(&mut ed, 2190, 0, 0, &[], &mut []);
    dispatch(&mut ed, 2192, 16, 0, &[], &mut []);
    let mut input = Vec::new();
    input.extend_from_slice(&6i32.to_le_bytes());
    input.extend_from_slice(&10i32.to_le_bytes());
    input.extend_from_slice(b"beta\0");
    let mut out = [0u8; 8];
    assert_eq!(dispatch(&mut ed, 2150, 0, 0, &input, &mut out), 6);
    // The target is unchanged by FINDTEXT.
    assert_eq!(
        dispatch(&mut ed, 2191, 0, 0, &[], &mut []),
        0,
        "GetTargetStart"
    );
    assert_eq!(
        dispatch(&mut ed, 2193, 0, 0, &[], &mut []),
        16,
        "GetTargetEnd"
    );
}
