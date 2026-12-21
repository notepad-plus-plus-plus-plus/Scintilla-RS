//! Autocomplete option messages: list style, options bits, drop-rest-of-
//! word, registered images, type separator, max width/height, image
//! scale, multi-autocomplete, and case-insensitive behaviour.

use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn style_and_options_bits() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2120, 0, 0), 33, "STYLE_DEFAULT list style");
    send(&mut ed, 2109, 5, 0);
    assert_eq!(send(&mut ed, 2120, 0, 0), 5);
    assert_eq!(send(&mut ed, 2639, 0, 0), 0);
    send(&mut ed, 2638, 3, 0); // SC_AUTOC_* bits
    assert_eq!(send(&mut ed, 2639, 0, 0), 3);
}

#[test]
fn drop_rest_of_word_round_trip() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2271, 0, 0), 0);
    send(&mut ed, 2270, 1, 0);
    assert_eq!(send(&mut ed, 2271, 0, 0), 1);
}

#[test]
fn type_separator_and_sizes() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2285, 0, 0), '?' as isize, "the default");
    send(&mut ed, 2286, '!' as usize, 0);
    assert_eq!(send(&mut ed, 2285, 0, 0), '!' as isize);
    assert_eq!(send(&mut ed, 2209, 0, 0), 0, "automatic width");
    send(&mut ed, 2208, 40, 0);
    assert_eq!(send(&mut ed, 2209, 0, 0), 40);
    assert_eq!(send(&mut ed, 2211, 0, 0), 5, "the default height");
    send(&mut ed, 2210, 9, 0);
    assert_eq!(send(&mut ed, 2211, 0, 0), 9);
}

#[test]
fn image_scale_and_multi() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2816, 0, 0), 100, "unscaled default");
    send(&mut ed, 2815, 150, 0);
    assert_eq!(send(&mut ed, 2816, 0, 0), 150);
    assert_eq!(send(&mut ed, 2637, 0, 0), 0, "SC_MULTIAUTO_ONCE");
    send(&mut ed, 2636, 1, 0); // SC_MULTIAUTO_EACH
    assert_eq!(send(&mut ed, 2637, 0, 0), 1);
}

#[test]
fn case_insensitive_behaviour() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, 2635, 0, 0), 0);
    send(&mut ed, 2634, 1, 0); // SC_CASEINSENSITIVEBEHAVIOUR_IGNORECASE
    assert_eq!(send(&mut ed, 2635, 0, 0), 1);
}

#[test]
fn register_and_clear_images() {
    let mut ed = Editor::new();
    // RegisterImage(type, "name"): the input carries the XPM data and
    // wParam the type per upstream (RegisterImage(type, name, xpm)).
    let mut io = MessageIO::new(b"/* XPM */\0", &mut []);
    let _ = ed.dispatch(2405, 1, 0, &mut io);
    // Registered images have no upstream getter; clearing is a no-op path.
    send(&mut ed, 2408, 0, 0);
    // Re-registering after clear works.
    let mut io = MessageIO::new(b"/* XPM */\0", &mut []);
    let r = ed.dispatch(2405, 2, 0, &mut io);
    assert_eq!(r, 0);
}
