//! Exhaustive verification of the deletion CRLF straddle matrix: for every
//! possible deletion range over documents with mixed LF / CRLF / CR endings
//! (including half-pair deletions, adjacent terminators, and `\r\r`
//! sequences), the engine's incremental line-start bookkeeping must agree
//! with an independent scan of the resulting text. This closes the README's
//! "full straddle matrix not yet verified" caveat with evidence.

use notepadrust_edit::{Editor, MessageIO};

/// Sends a message with both buffers; returns the `sptr_t` result.
fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// Sends a message carrying text input.
fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// Sends a message with an output buffer; returns (result, bytes written).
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

/// Ground-truth line-start model: a fresh left-to-right scan of `text`.
/// A terminator is `\n`, or `\r` not immediately followed by `\n`; a CRLF
/// pair is one terminator. Line starts are 0 and each terminator's end.
fn oracle_starts(text: &[u8]) -> Vec<usize> {
    let mut starts = vec![0usize];
    let mut i = 0;
    while i < text.len() {
        match text[i] {
            b'\r' => {
                if i + 1 < text.len() && text[i + 1] == b'\n' {
                    starts.push(i + 2);
                    i += 2;
                } else {
                    starts.push(i + 1);
                    i += 1;
                }
            }
            b'\n' => {
                starts.push(i + 1);
                i += 1;
            }
            _ => i += 1,
        }
    }
    starts
}

/// Queries the engine's line model: per-line start positions and lengths.
fn engine_lines(editor: &mut Editor) -> (isize, Vec<(usize, usize)>) {
    let count = send(editor, 2154, 0, 0); // GetLineCount
    let len = send(editor, 2006, 0, 0); // GetLength (defines the last line's end)
    let mut lines = Vec::new();
    if count > 0 {
        for line in 0..count as usize {
            let start = send(editor, 2167, line, 0); // PositionFromLine
            let length = send(editor, 2350, line, 0); // LineLength
            let _ = len; // reserved: last-line end cross-check
            lines.push((start.max(0) as usize, length.max(0) as usize));
        }
    }
    (count, lines)
}

/// Asserts the engine's line model matches the oracle for the current text.
fn assert_lines_match(editor: &mut Editor, text: &[u8], case: &str) {
    let starts = oracle_starts(text);
    let expected: Vec<(usize, usize)> = starts
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let e = if i + 1 < starts.len() {
                starts[i + 1]
            } else {
                text.len()
            };
            (s, e - s)
        })
        .collect();
    let (count, lines) = engine_lines(editor);
    assert_eq!(
        count as usize,
        starts.len(),
        "{case}: line count {} vs oracle {}",
        count,
        starts.len()
    );
    assert_eq!(
        lines, expected,
        "{case}: starts/lengths disagree with oracle"
    );
}

fn document_bytes(editor: &mut Editor) -> Vec<u8> {
    let len = send(editor, 2006, 0, 0) as usize;
    let mut out = vec![0u8; len + 1];
    let (n, bytes) = send_query(editor, 2182, len + 1, 0, &mut out); // GetText
    assert_eq!(n as usize, len);
    bytes[..len.min(bytes.len())].to_vec()
}

/// Documents chosen to exercise every straddle case: CRLF pairs adjacent to
/// each other and to lone terminators, `\r\r`, `\n\r`, and line breaks at
/// both document edges.
fn straddle_documents() -> Vec<&'static [u8]> {
    vec![
        b"A\r\nB\r\nC",
        b"A\r\nB\r\nC\r\n",
        b"\r\nA\r\n\r\nB\n",
        b"A\r\rB\r\n\rC\n\rD",
        b"\r\n\r\n\r\n",
        b"A\rB\nC\r\nD\rE",
    ]
}

#[test]
fn deletion_straddle_matrix_matches_scan_model() {
    for doc in straddle_documents() {
        let len = doc.len();
        for start in 0..len {
            for end in start + 1..=len {
                let case = format!(
                    "delete {}..{} of {:?}",
                    start,
                    end,
                    String::from_utf8_lossy(doc)
                );
                let mut ed = Editor::new();
                let mut nul = doc.to_vec();
                nul.push(0);
                send_text(&mut ed, 2181, 0, 0, &nul); // SetText

                send(&mut ed, 2645, start, (end - start) as isize); // DeleteRange
                let mut expected_text: Vec<u8> = doc[..start].to_vec();
                let tail = &doc[end..];
                expected_text.extend_from_slice(tail);
                let got = document_bytes(&mut ed);
                assert_eq!(got, expected_text, "{case}: text after deletion");
                assert_lines_match(&mut ed, &got, &case);

                // Undo restores the original text and line model exactly.
                send(&mut ed, 2176, 0, 0); // Undo
                let restored = document_bytes(&mut ed);
                assert_eq!(restored, doc, "{case}: undo text");
                assert_lines_match(&mut ed, doc, &case);
            }
        }
    }
}

#[test]
fn insert_between_crlf_halves_keeps_line_model() {
    // Inserting at the seam of a CRLF pair (between \r and \n) and
    // inserting terminator fragments at seams must stay consistent with
    // the scan model too; the deletion matrix above plus this insert
    // matrix covers the edit-side seam space.
    for doc in straddle_documents() {
        for pos in 0..=doc.len() {
            for frag in [
                b"x".as_slice(),
                b"\r".as_slice(),
                b"\n".as_slice(),
                b"\r\n".as_slice(),
            ] {
                let case = format!(
                    "insert {:?} at {} of {:?}",
                    String::from_utf8_lossy(frag),
                    pos,
                    String::from_utf8_lossy(doc)
                );
                let mut ed = Editor::new();
                let mut nul = doc.to_vec();
                nul.push(0);
                send_text(&mut ed, 2181, 0, 0, &nul);

                send_text(&mut ed, 2003, pos, 0, frag); // InsertText
                let mut expected_text: Vec<u8> = doc[..pos].to_vec();
                expected_text.extend_from_slice(frag);
                expected_text.extend_from_slice(&doc[pos..]);
                let got = document_bytes(&mut ed);
                assert_eq!(got, expected_text, "{case}: text after insert");
                assert_lines_match(&mut ed, &got, &case);

                send(&mut ed, 2176, 0, 0); // Undo
                let restored = document_bytes(&mut ed);
                assert_eq!(restored, doc, "{case}: undo text");
                assert_lines_match(&mut ed, doc, &case);
            }
        }
    }
}
