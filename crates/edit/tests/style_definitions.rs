//! Style, margin, and marker definition tables: SCI_STYLESET*/GET*,
//! SCI_MARKERDEFINE, and the SCI_SETMARGIN*N family.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn style_properties_round_trip() {
    let mut ed = Editor::new();
    send(&mut ed, 2051, 5, 0x11AA22); // StyleSetFore(5)
    assert_eq!(send(&mut ed, 2481, 5, 0), 0x11AA22);
    send(&mut ed, 2052, 5, 0x003344); // StyleSetBack
    assert_eq!(send(&mut ed, 2482, 5, 0), 0x003344);
    send(&mut ed, 2053, 5, 1); // StyleSetBold
    assert_eq!(send(&mut ed, 2483, 5, 0), 1);
    // Setting bold also sets the weight, like upstream.
    assert_eq!(send(&mut ed, 2064, 5, 0), 700, "SC_WEIGHT_BOLD");
    send(&mut ed, 2054, 5, 1); // StyleSetItalic
    assert_eq!(send(&mut ed, 2484, 5, 0), 1);
    send(&mut ed, 2057, 5, 1); // StyleSetEOLFilled
    assert_eq!(send(&mut ed, 2487, 5, 0), 1);
    send(&mut ed, 2059, 5, 1); // StyleSetUnderline
    assert_eq!(send(&mut ed, 2488, 5, 0), 1);
    send(&mut ed, 2060, 5, 1); // StyleSetCase UPPER
    assert_eq!(send(&mut ed, 2489, 5, 0), 1);
    send(&mut ed, 2409, 5, 1); // StyleSetHotSpot
    assert_eq!(send(&mut ed, 2493, 5, 0), 1);
    send(&mut ed, 2254, 5, 1); // StyleSetCheckMonospaced
    assert_eq!(send(&mut ed, 2255, 5, 0), 1);
    send(&mut ed, 2066, 5, 128); // StyleSetCharacterSet
    send(&mut ed, 2061, 5, 1050); // StyleSetSizeFractional 10.5
    assert_eq!(send(&mut ed, 2062, 5, 0), 1050);
    assert_eq!(send(&mut ed, 2485, 5, 0), 10, "rounded size");
    send(&mut ed, 2063, 5, 600); // StyleSetWeight
    assert_eq!(send(&mut ed, 2064, 5, 0), 600);
}

#[test]
fn style_font_round_trip() {
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"Consolas\0", &mut []);
    ed.dispatch(2056, 7, 0, &mut io); // StyleSetFont(7, "Consolas")
    // wParam is the style; an empty output buffer asks for the length.
    let mut out = [0u8; 16];
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2486, 7, 0, &mut io), 8, "the font length");
    let mut io = MessageIO::new(&[], &mut out);
    ed.dispatch(2486, 7, 0, &mut io);
    assert_eq!(&out[..9], b"Consolas\0");
}

#[test]
fn style_clear_all_and_reset_default() {
    let mut ed = Editor::new();
    send(&mut ed, 2051, 32, 0xABCDEF); // the default style's fore
    send(&mut ed, 2050, 0, 0); // StyleClearAll
    assert_eq!(send(&mut ed, 2481, 200, 0), 0xABCDEF, "copied everywhere");
    send(&mut ed, 2058, 0, 0); // StyleResetDefault
    assert_eq!(send(&mut ed, 2481, 32, 0), 0, "default restored");
}

#[test]
fn marker_definitions_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2529, 3, 0), 2, "the default SC_MARK_CIRCLE");
    send(&mut ed, 2040, 3, 20); // MarkerDefine(3, SC_MARK_SHORTARROW)
    assert_eq!(send(&mut ed, 2529, 3, 0), 20);
    send(&mut ed, 2041, 3, 0xFF0000); // MarkerSetFore
    send(&mut ed, 2042, 3, 0x0000FF); // MarkerSetBack
    // Marker colours are stored; symbol queries stay authoritative.
    assert_eq!(send(&mut ed, 2529, 3, 0), 20);
}

#[test]
fn margin_family_round_trips() {
    let mut ed = Editor::new();
    // Defaults: symbol type, zero width, the folder mask, not sensitive.
    assert_eq!(send(&mut ed, 2241, 1, 0), 0);
    assert_eq!(send(&mut ed, 2243, 1, 0), 0);
    assert_eq!(send(&mut ed, 2245, 1, 0), 0xFE00000, "SC_MASK_FOLDERS");
    assert_eq!(send(&mut ed, 2247, 1, 0), 0);
    send(&mut ed, 2240, 1, 1); // SetMarginTypeN(1, NUMBER)
    assert_eq!(send(&mut ed, 2241, 1, 0), 1);
    send(&mut ed, 2242, 1, 24); // SetMarginWidthN(1, 24)
    assert_eq!(send(&mut ed, 2243, 1, 0), 24);
    send(&mut ed, 2244, 1, 0xFF); // SetMarginMaskN
    assert_eq!(send(&mut ed, 2245, 1, 0), 0xFF);
    send(&mut ed, 2246, 1, 1); // SetMarginSensitiveN
    assert_eq!(send(&mut ed, 2247, 1, 0), 1);
    send(&mut ed, 2248, 1, 2); // SetMarginCursorN
    assert_eq!(send(&mut ed, 2249, 1, 0), 2);
    send(&mut ed, 2250, 1, 0x202020); // SetMarginBackN
    assert_eq!(send(&mut ed, 2251, 1, 0), 0x202020);
    assert_eq!(send(&mut ed, 2253, 0, 0), 1, "one margin has width");
    send(&mut ed, 2252, 3, 0); // SetMargins(3)
    assert_eq!(send(&mut ed, 2253, 0, 0), 3);
}
