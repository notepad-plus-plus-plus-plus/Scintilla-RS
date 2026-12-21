//! AutoComplete engine behaviour (upstream `AutoComplete.cxx`):
//! perform-sort ordering, case-insensitive select with the
//! RespectCase preference, autoHide cancellation (with
//! `SCN_AUTOCCANCELLED`), and the no-autoHide clear-selection path.

use notepadrust_edit::{AutoCNotification, Editor, MessageIO};

const AUTOC_SHOW: u32 = 2100;
const AUTOC_ACTIVE: u32 = 2102;
const AUTOC_SELECT: u32 = 2108;
const AUTOC_SET_IGNORE_CASE: u32 = 2115;
const AUTOC_SET_AUTO_HIDE: u32 = 2118;
const AUTOC_GET_CURRENT: u32 = 2445;
const AUTOC_SET_ORDER: u32 = 2660;
const AUTOC_SET_CASE_BEHAVIOUR: u32 = 2634;
const AUTOC_CANCEL: u32 = 2101;

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn set_doc(editor: &mut Editor, text: &[u8]) {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(2181, 0, 0, &mut io);
}

#[test]
fn perform_sort_orders_the_list() {
    let mut ed = Editor::new();
    set_doc(&mut ed, b"zeta alpha mike");
    send(&mut ed, 2160, 0, 10); // SetSel(0, 10): caret 10, three chars typed
    send(&mut ed, AUTOC_SET_ORDER, 2, 0); // SC_ORDER_PERFORMSORT
    send_text(&mut ed, AUTOC_SHOW, 3, 0, b"mike zeta alpha\0");
    assert_eq!(send(&mut ed, AUTOC_ACTIVE, 0, 0), 1);
    // Sorted: alpha(0), mike(1), zeta(2). Select "m" -> index 1.
    send_text(&mut ed, AUTOC_SELECT, 1, 0, b"m");
    assert_eq!(send(&mut ed, AUTOC_GET_CURRENT, 0, 0), 1);
}

#[test]
fn custom_order_keeps_the_given_order() {
    let mut ed = Editor::new();
    set_doc(&mut ed, b"zeta alpha mike");
    send(&mut ed, 2160, 0, 10);
    send(&mut ed, AUTOC_SET_ORDER, 1, 0); // SC_ORDER_CUSTOM: no sorting
    send_text(&mut ed, AUTOC_SHOW, 3, 0, b"mike zeta alpha\0");
    send_text(&mut ed, AUTOC_SELECT, 1, 0, b"a");
    // The alpha the host listed is third; first-match is index 2.
    assert_eq!(send(&mut ed, AUTOC_GET_CURRENT, 0, 0), 2);
}

#[test]
fn ignore_case_selects_and_respect_case_prefers_exact() {
    let mut ed = Editor::new();
    set_doc(&mut ed, b"mIx");
    send(&mut ed, 2160, 0, 3);
    send(&mut ed, AUTOC_SET_IGNORE_CASE, 1, 0);
    send_text(&mut ed, AUTOC_SHOW, 0, 0, b"MIKE mike\0");
    send_text(&mut ed, AUTOC_SELECT, 1, 0, b"m");
    assert_eq!(send(&mut ed, AUTOC_GET_CURRENT, 0, 0), 0, "first match");
    // RespectCase: an exact-case match wins over an earlier
    // case-insensitive one.
    let mut ed2 = Editor::new();
    set_doc(&mut ed2, b"mIx");
    send(&mut ed2, 2160, 0, 3);
    send(&mut ed2, AUTOC_SET_IGNORE_CASE, 1, 0);
    send(&mut ed2, AUTOC_SET_CASE_BEHAVIOUR, 1, 0); // RESPECTCASE
    send_text(&mut ed2, AUTOC_SHOW, 0, 0, b"mIke mike\0");
    send_text(&mut ed2, AUTOC_SELECT, 1, 0, b"mI");
    assert_eq!(
        send(&mut ed2, AUTOC_GET_CURRENT, 0, 0),
        0,
        "exact-case first"
    );
}

#[test]
fn auto_hide_cancels_on_no_match() {
    let mut ed = Editor::new();
    set_doc(&mut ed, b"xyz");
    send(&mut ed, 2160, 0, 3);
    send_text(&mut ed, AUTOC_SHOW, 0, 0, b"alpha beta\0");
    assert_eq!(send(&mut ed, AUTOC_ACTIVE, 0, 0), 1);
    // No match with the default autoHide=true: the list cancels and
    // the host receives SCN_AUTOCCANCELLED.
    send_text(&mut ed, AUTOC_SELECT, 1, 0, b"z");
    assert_eq!(send(&mut ed, AUTOC_ACTIVE, 0, 0), 0, "auto-hidden");
    let notes = ed.take_autoc_notifications();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].code, 2025, "SCN_AUTOCCANCELLED");
}

#[test]
fn without_auto_hide_selection_clears_but_list_stays() {
    let mut ed = Editor::new();
    set_doc(&mut ed, b"xyz");
    send(&mut ed, 2160, 0, 3);
    send(&mut ed, AUTOC_SET_AUTO_HIDE, 0, 0);
    send_text(&mut ed, AUTOC_SHOW, 0, 0, b"alpha beta\0");
    // No match: selection clears (-1) but the list stays active.
    send_text(&mut ed, AUTOC_SELECT, 1, 0, b"z");
    assert_eq!(send(&mut ed, AUTOC_ACTIVE, 0, 0), 1, "still shown");
    assert_eq!(
        send(&mut ed, AUTOC_GET_CURRENT, 0, 0),
        -1,
        "nothing selected"
    );
    let notes = ed.take_autoc_notifications();
    assert_eq!(notes.len(), 0, "no cancellation");
    // Selecting again works.
    send_text(&mut ed, AUTOC_SELECT, 1, 0, b"b");
    assert_eq!(send(&mut ed, AUTOC_GET_CURRENT, 0, 0), 1);
}

#[test]
fn explicit_cancel_emits_the_notification_once() {
    let mut ed = Editor::new();
    set_doc(&mut ed, b"xyz");
    send(&mut ed, 2160, 0, 3);
    send_text(&mut ed, AUTOC_SHOW, 0, 0, b"alpha\0");
    send(&mut ed, AUTOC_CANCEL, 0, 0);
    assert_eq!(send(&mut ed, AUTOC_ACTIVE, 0, 0), 0);
    let notes: Vec<AutoCNotification> = ed.take_autoc_notifications();
    assert_eq!(notes.len(), 1);
    // Cancelling an already-inactive list emits nothing.
    send(&mut ed, AUTOC_CANCEL, 0, 0);
    assert_eq!(ed.take_autoc_notifications().len(), 0);
}
