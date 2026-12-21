//! Document lifecycle and status: identifier, status codes, allocation
//! capacity, and the refcount-style bookkeeping of the document family in
//! the single-document engine.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn identifier_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2623, 0, 0), 0);
    send(&mut ed, 2622, 42, 0); // SetIdentifier(42)
    assert_eq!(send(&mut ed, 2623, 0, 0), 42);
}

#[test]
fn status_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2383, 0, 0), 0, "SC_STATUS_OK");
    send(&mut ed, 2382, 2, 0); // SC_STATUS_FAILURE
    assert_eq!(send(&mut ed, 2383, 0, 0), 2);
    send(&mut ed, 2382, 0, 0);
    assert_eq!(send(&mut ed, 2383, 0, 0), 0);
}

#[test]
fn document_options_and_allocation() {
    let mut ed = Editor::new();
    // No special options: 0.
    assert_eq!(send(&mut ed, 2379, 0, 0), 0);
    // Allocate capacity; editing still works normally after.
    send(&mut ed, 2446, 1024 * 1024, 0); // Allocate(1 MiB)
    let mut io = MessageIO::new(b"allocated\0", &mut []);
    ed.dispatch(2003, 0, 0, &mut io); // InsertText
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    ed.dispatch(2182, 15, 0, &mut io); // GetTextRange
    let n = io.output.iter().position(|&b| b == 0).unwrap_or(0);
    assert_eq!(&out[..n], b"allocated");
}

#[test]
fn document_counts_and_refs() {
    let mut ed = Editor::new();
    // CreateDocument returns a distinct nonzero handle id each time.
    let h1 = send(&mut ed, 2375, 0, 0);
    let h2 = send(&mut ed, 2375, 0, 0);
    assert_ne!(h1, h2, "distinct ids");
    assert!(h1 > 0);
    // AddRef/Release are counted; the active document never detaches.
    send(&mut ed, 2376, 0, 0); // AddRefDocument
    send(&mut ed, 2377, 0, 0); // ReleaseDocument
    send(&mut ed, 2377, 0, 0); // one extra release: saturates, no crash
    // CreateLoader allocates capacity for a background load.
    let h3 = send(&mut ed, 2632, 4096, 0);
    assert!(h3 > 0);
    // SetDocPointer is a no-op: the document stays attached.
    send(&mut ed, 2358, 0, 0);
    let mut io = MessageIO::new(b"still here\0", &mut []);
    ed.dispatch(2003, 0, 0, &mut io);
    assert_eq!(send(&mut ed, 2006, 0, 0), 10, "GetLength: still attached");
}
