//! Small-surface fidelity batch: `SCI_ADDUNDOACTION` carries the
//! `MayCoalesce` flag through to the container step, `SCI_GETFONTQUALITY`
//! reports the stored value, and `SCI_CREATEDOCUMENT` stores the
//! `DocumentOption` bits for `SCI_GETDOCUMENTOPTIONS` (upstream
//! `pdoc->Options()`).

use notepadrust_edit::{Editor, MessageIO};

const GET_FONT_QUALITY: u32 = 2612;
const SET_FONT_QUALITY: u32 = 2611;
const ADD_UNDO_ACTION: u32 = 2560;
const GET_UNDO_ACTION_POSITION: u32 = 2803;
const GET_UNDO_ACTION_TYPE: u32 = 2802;
const GET_DOCUMENT_OPTIONS: u32 = 2379;
const CREATE_DOCUMENT: u32 = 2375;
const GET_LENGTH: u32 = 2006;

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn font_quality_round_trips() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, GET_FONT_QUALITY, 0, 0), 0, "default");
    // SC_EFF_QUALITY_LCD = 3 round-trips.
    send(&mut ed, SET_FONT_QUALITY, 3, 0);
    assert_eq!(send(&mut ed, GET_FONT_QUALITY, 0, 0), 3);
}

#[test]
fn add_undo_action_keeps_token_and_flag() {
    let mut ed = Editor::new();
    // A container action with the token position 7 and MayCoalesce.
    send(&mut ed, ADD_UNDO_ACTION, 7, 1);
    // The action is index 0 (the first in the history): its type is
    // the container value (2) with the coalesce bit, and its
    // position the opaque token.
    assert_eq!(
        send(&mut ed, GET_UNDO_ACTION_TYPE, 0, 0),
        2 | 0x100,
        "container type with coalesce"
    );
    assert_eq!(
        send(&mut ed, GET_UNDO_ACTION_POSITION, 0, 0),
        7,
        "token kept"
    );
    // Without the flag the step still records the container type.
    send(&mut ed, ADD_UNDO_ACTION, 9, 0);
    assert_eq!(send(&mut ed, GET_UNDO_ACTION_POSITION, 1, 0), 9);
    assert_eq!(send(&mut ed, GET_UNDO_ACTION_TYPE, 1, 0), 2);
}

#[test]
fn create_document_stores_options() {
    let mut ed = Editor::new();
    assert_eq!(send(&mut ed, GET_DOCUMENT_OPTIONS, 0, 0), 0, "default");
    // SC_DOCUMENTOPTION_TEXT_LARGE (0x100) | STYLES_NONE (0x1).
    send(&mut ed, CREATE_DOCUMENT, 0x101, 0);
    assert_eq!(send(&mut ed, GET_DOCUMENT_OPTIONS, 0, 0), 0x101);
    // Sanity: the engine is single-document; nothing else changed.
    assert_eq!(send(&mut ed, GET_LENGTH, 0, 0), 0);
}
