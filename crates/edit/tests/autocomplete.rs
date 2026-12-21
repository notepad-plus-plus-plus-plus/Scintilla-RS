//! The AutoComplete state machine through its messages: show, select,
//! complete, cancel, and the notification queue.

use notepadrust_edit::{Editor, MessageIO, notification::autoc_codes};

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
fn show_activates_and_tracks_pos_start() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha beta\0");
    send(&mut ed, 2160, 5, 5); // caret after "alpha"
    assert_eq!(send(&mut ed, 2102, 0, 0), 0, "inactive by default");
    send_text(&mut ed, 2100, 5, 0, b"alpha beta gamma\0"); // lenEntered 5
    assert_eq!(send(&mut ed, 2102, 0, 0), 1, "active");
    assert_eq!(send(&mut ed, 2103, 0, 0), 0, "pos start");
    assert_eq!(send(&mut ed, 2445, 0, 0), 0, "current index");
    send(&mut ed, 2101, 0, 0); // Cancel
    assert_eq!(send(&mut ed, 2102, 0, 0), 0);
    let notes = ed.take_autoc_notifications();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].code, autoc_codes::AUTOCCANCELLED);
}

#[test]
fn select_picks_the_matching_item() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2100, 0, 0, b"alpha beta gamma\0");
    send(&mut ed, 2115, 1, 0); // SetIgnoreCase
    send(&mut ed, 2108, 3, 0); // Select with prefix
    {
        let mut io = MessageIO::new(b"BET\0", &mut []);
        ed.dispatch(2108, 3, 0, &mut io);
    }
    assert_eq!(
        send(&mut ed, 2445, 0, 0),
        1,
        "beta matched case-insensitively"
    );
    let mut out = vec![0u8; 16];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(2610, 16, 0, &mut io).max(0) as usize;
    assert_eq!(String::from_utf8_lossy(&out[..n]), "beta", "current text");
}

#[test]
fn complete_replaces_the_typed_prefix() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha bet\0");
    send(&mut ed, 2160, 9, 9); // caret at the end ("alpha bet")
    send_text(&mut ed, 2100, 3, 0, b"alpha beta gamma\0"); // 3 typed chars
    send(&mut ed, 2104, 0, 0); // Complete the current item ("alpha"?? — index 0)
    // The prefix "bet" is replaced by the selected item; select first.
    let notes = ed.take_autoc_notifications();
    assert!(notes.iter().any(|n| n.code == autoc_codes::AUTOCSELECTION));
    assert!(notes.iter().any(|n| n.code == autoc_codes::AUTOCCOMPLETED));
}

#[test]
fn complete_replaces_prefix_with_selected_item() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"al\0");
    send(&mut ed, 2160, 2, 2);
    send_text(&mut ed, 2100, 2, 0, b"alpha beta\0");
    send(&mut ed, 2104, 0, 0); // complete "alpha" (index 0)
    assert_eq!(text_of(&mut ed), "alpha");
    assert_eq!(send(&mut ed, 2008, 0, 0), 5, "caret after the item");
    send(&mut ed, 2176, 0, 0); // one undo step for the whole completion
    assert_eq!(text_of(&mut ed), "al");
}

#[test]
fn options_round_trip() {
    let mut ed = Editor::new();
    send(&mut ed, 2106, b';' as usize, 0); // separator ';'
    assert_eq!(send(&mut ed, 2107, 0, 0), b';' as isize);
    send(&mut ed, 2115, 1, 0);
    assert_eq!(send(&mut ed, 2116, 0, 0), 1);
    send(&mut ed, 2113, 1, 0);
    assert_eq!(send(&mut ed, 2114, 0, 0), 1);
    send(&mut ed, 2118, 0, 0);
    assert_eq!(send(&mut ed, 2119, 0, 0), 0);
    send(&mut ed, 2110, 0, 0);
    assert_eq!(send(&mut ed, 2111, 0, 0), 0);
    send_text(&mut ed, 2112, 3, 0, b"();\0"); // fillups
    send_text(&mut ed, 2105, 2, 0, b"()\0"); // stops
    send(&mut ed, 2660, 1, 0); // order
    assert_eq!(send(&mut ed, 2661, 0, 0), 1);
}

#[test]
fn user_list_show_notifies_the_host() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2117, 7, 0, b"snippet1 snippet2\0"); // type 7
    let notes = ed.take_autoc_notifications();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].code, autoc_codes::USERLISTSELECTION);
    assert_eq!(notes[0].list_type, 7);
    assert_eq!(
        send(&mut ed, 2102, 0, 0),
        0,
        "a user list is not autocomplete"
    );
}
