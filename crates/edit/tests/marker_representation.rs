//! Marker extras (selected back, translucent colours, stroke width, alpha,
//! layers, pixmap) and the character-representation family.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn marker_appearance_extras() {
    let mut ed = Editor::new();
    // Selected-state background per marker (2529 reads the symbol only, so
    // these exercise storage without a getter; SetAlpha has observable
    // layer behaviour).
    send(&mut ed, 2292, 3, 0x00FF00); // MarkerSetBackSelected(3)
    send(&mut ed, 2294, 3, 0xFF0000); // MarkerSetForeTranslucent
    send(&mut ed, 2295, 3, 0x0000FF); // MarkerSetBackTranslucent
    send(&mut ed, 2296, 3, 0x00FFFF); // BackSelectedTranslucent
    send(&mut ed, 2297, 3, 150); // SetStrokeWidth
    // Alpha: SC_ALPHA_NOALPHA (256) resets alpha + layer to base.
    send(&mut ed, 2735, 3, 2); // MarkerSetLayer(3, over text)
    send(&mut ed, 2476, 3, 128); // SetAlpha 128
    send(&mut ed, 2476, 3, 256); // NoAlpha: back to opaque + base
    // Pixmap definition stores the XPM bytes.
    let mut io = MessageIO::new(b"/* XPM */\0", &mut []);
    ed.dispatch(2049, 3, 0, &mut io); // MarkerDefinePixmap(3)
    // MarkerEnableHighlight applies to every marker.
    send(&mut ed, 2293, 0, 0);
}

#[test]
fn indicator_stroke_width() {
    let mut ed = Editor::new();
    // Default 100 (1px) for untouched indicators; set and read back.
    assert_eq!(send(&mut ed, 2752, 0, 0), 100, "the stored default");
    send(&mut ed, 2751, 0, 200);
    assert_eq!(send(&mut ed, 2752, 0, 0), 200);
    send(&mut ed, 2751, 2, 50);
    assert_eq!(send(&mut ed, 2752, 2, 0), 50);
}

#[test]
fn representation_round_trip() {
    let mut ed = Editor::new();
    // SetRepresentation: input "encoded\0representation". The encoded
    // character is \x01 (SOH) — a realistic control character, never a
    // NUL, which upstream's C strings could not encode either.
    let mut io = MessageIO::new(b"\x01\0SOH\0", &mut []);
    ed.dispatch(2665, 0, 0, &mut io);
    // GetRepresentation with an empty output buffer: the length.
    let mut io = MessageIO::new(b"\x01\0", &mut []);
    assert_eq!(ed.dispatch(2666, 0, 0, &mut io), 3, "the SOH length");
    // With an output buffer: the bytes.
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(b"\x01\0", &mut out);
    ed.dispatch(2666, 0, 0, &mut io);
    assert_eq!(&out[..4], b"SOH\0");
    // Appearance + colour on the entry.
    let mut io = MessageIO::new(b"\x01\0", &mut []);
    ed.dispatch(2766, 0, 0x10, &mut io); // Blob appearance
    let mut io = MessageIO::new(b"\x01\0", &mut []);
    assert_eq!(ed.dispatch(2767, 0, 0, &mut io), 0x10);
    let mut io = MessageIO::new(b"\x01\0", &mut []);
    ed.dispatch(2768, 0, 0xFF00FF, &mut io);
    let mut io = MessageIO::new(b"\x01\0", &mut []);
    assert_eq!(ed.dispatch(2769, 0, 0, &mut io), 0xFF00FF);
    // An unset character reports 0/(-1).
    let mut io = MessageIO::new(b"z\0", &mut []);
    assert_eq!(ed.dispatch(2767, 0, 0, &mut io), 0);
    let mut io = MessageIO::new(b"z\0", &mut []);
    assert_eq!(ed.dispatch(2769, 0, 0, &mut io), -1);
    // Clear one, then all.
    let mut io = MessageIO::new(b"\x01\0", &mut []);
    ed.dispatch(2667, 0, 0, &mut io);
    let mut io = MessageIO::new(b"\x01\0", &mut []);
    assert_eq!(ed.dispatch(2666, 0, 0, &mut io), 0, "cleared");
    let mut io = MessageIO::new(b"\x02\0STX\0", &mut []);
    ed.dispatch(2665, 0, 0, &mut io);
    send(&mut ed, 2770, 0, 0); // ClearAllRepresentations
    let mut io = MessageIO::new(b"\x02\0", &mut []);
    assert_eq!(ed.dispatch(2666, 0, 0, &mut io), 0, "all cleared");
}
