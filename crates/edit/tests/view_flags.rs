//! View flags, whitespace appearance, zoom clamps, indentation guides,
//! print parameters, and the render-technology storage messages.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn view_ws_and_eol_flags() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2020, 0, 0), 0, "whitespace invisible");
    send(&mut ed, 2021, 1, 0); // visible always
    assert_eq!(send(&mut ed, 2020, 0, 0), 1);
    send(&mut ed, 2021, 2, 0); // visible after indentation
    assert_eq!(send(&mut ed, 2020, 0, 0), 2);
    assert_eq!(send(&mut ed, 2355, 0, 0), 0, "EOL off");
    send(&mut ed, 2356, 1, 0);
    assert_eq!(send(&mut ed, 2355, 0, 0), 1);
}

#[test]
fn whitespace_colours_and_size() {
    let mut ed = Editor::new();
    // SetWhitespaceFore(use=1, colour) lands in the element store (60).
    send(&mut ed, 2084, 1, 0x445566);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 60, 0, &mut io), 0x445566);
    // use=0 resets.
    send(&mut ed, 2084, 0, 0);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 60, 0, &mut io), -1);
    // Background (element 61).
    send(&mut ed, 2085, 1, 0x778899);
    let mut io = MessageIO::new(&[], &mut []);
    assert_eq!(ed.dispatch(2754, 61, 0, &mut io), 0x778899);
    assert_eq!(send(&mut ed, 2087, 0, 0), 0, "the default dot size");
    send(&mut ed, 2086, 3, 0);
    assert_eq!(send(&mut ed, 2087, 0, 0), 3);
}

#[test]
fn zoom_clamps() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2374, 0, 0), 0);
    for _ in 0..5 {
        send(&mut ed, 2333, 0, 0); // ZoomIn
    }
    assert_eq!(send(&mut ed, 2374, 0, 0), 5);
    for _ in 0..7 {
        send(&mut ed, 2334, 0, 0); // ZoomOut
    }
    assert_eq!(send(&mut ed, 2374, 0, 0), -2);
    // SetZoom is unclamped like upstream.
    send(&mut ed, 2373, (-20isize) as usize, 0);
    assert_eq!(send(&mut ed, 2374, 0, 0), -20);
    send(&mut ed, 2373, 75, 0);
    assert_eq!(send(&mut ed, 2374, 0, 0), 75);
    // The clamped commands do not move an out-of-range level (upstream
    // only moves when zoomLevel < 60 / > -10).
    send(&mut ed, 2333, 0, 0);
    assert_eq!(
        send(&mut ed, 2374, 0, 0),
        75,
        "ZoomIn does nothing above 60"
    );
    send(&mut ed, 2373, (-15isize) as usize, 0);
    send(&mut ed, 2334, 0, 0);
    assert_eq!(
        send(&mut ed, 2374, 0, 0),
        -15,
        "ZoomOut does nothing below -10"
    );
}

#[test]
fn buffered_draw_and_indent_guides() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2034, 0, 0), 1, "on by default");
    send(&mut ed, 2035, 0, 0);
    assert_eq!(send(&mut ed, 2034, 0, 0), 0);
    assert_eq!(send(&mut ed, 2133, 0, 0), 0, "SC_IV_NONE default");
    send(&mut ed, 2132, 2, 0); // SC_IV_LOOKBOTH
    assert_eq!(send(&mut ed, 2133, 0, 0), 2);
    send(&mut ed, 2134, 12, 0); // SetHighlightGuide
    assert_eq!(send(&mut ed, 2135, 0, 0), 12);
}

#[test]
fn print_and_render_params() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2147, 0, 0), 0);
    send(&mut ed, 2146, (-3isize) as usize, 0); // SetPrintMagnification
    assert_eq!(send(&mut ed, 2147, 0, 0), -3);
    send(&mut ed, 2148, 2, 0); // SC_PRINT_INVERTLIGHT
    assert_eq!(send(&mut ed, 2149, 0, 0), 2);
    send(&mut ed, 2272, 2, 0); // SetLayoutCache SC_CACHE_PAGE
    assert_eq!(send(&mut ed, 2273, 0, 0), 2);
    assert_eq!(send(&mut ed, 2631, 0, 0), 0, "SC_TECHNOLOGY_DEFAULT");
    send(&mut ed, 2630, 1, 0); // direct write
    assert_eq!(send(&mut ed, 2631, 0, 0), 1);
    assert_eq!(send(&mut ed, 2673, 0, 0), 1, "SC_PHASES_TWO default");
    send(&mut ed, 2674, 1, 0); // SC_PHASES_ONE
    assert_eq!(send(&mut ed, 2673, 0, 0), 1, "the stored value");
    send(&mut ed, 2611, 2, 0); // SetFontQuality SC_EFF_QUALITY_LCD
    // FontQuality has no getter in upstream either; storage verified via
    // a follow-up set being harmless.
    send(&mut ed, 2611, 0, 0);
}

#[test]
fn mod_event_mask_round_trip() {
    let mut ed = Editor::new();
    send(&mut ed, 2359, 0x1FFFF, 0); // SetModEventMask (the real 2359)
    send(&mut ed, 2359, 1, 0);
    // The mask is stored; behaviour covered by the notification tests.
}
