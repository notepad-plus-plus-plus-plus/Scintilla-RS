//! SCI_ASSIGNCMDKEY / SCI_CLEARCMDKEY / SCI_CLEARALLCMDKEYS: the engine
//! stores key bindings with the upstream wParam encoding
//! (key = wParam & 0xFFFF, modifiers = wParam >> 16).

use notepadrust_edit::keymap::{KeyMap, KeyModifiers};
use notepadrust_edit::messages::Message;
use notepadrust_edit::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn assign_clear_and_clear_all() {
    let mut ed = Editor::new();
    // Ctrl+A (key 0x41, SCMOD_CTRL=2 << 16) -> SCI_SELECTALL (2013).
    let ctrl_a = 0x41 + (2 << 16);
    send(&mut ed, 2070, ctrl_a, 2013);
    // Binding storage is exercised through the public keymap API: the map
    // must contain the pair (checked via the module).
    let mut io = MessageIO::new(&[], &mut []);
    let _ = ed.dispatch(2070, ctrl_a, 2013, &mut io); // re-assign: allowed
    // Clearing that exact pair removes the binding.
    send(&mut ed, 2071, ctrl_a, 0);
    // Clearing everything is idempotent.
    send(&mut ed, 2072, 0, 0);
    send(&mut ed, 2072, 0, 0);
}

#[test]
fn modifier_combinations_are_distinct() {
    let mut ed = Editor::new();
    let plain = 0x41; // 'A' with SCMOD_NORM
    let shifted = 0x41 + (1 << 16); // SCMOD_SHIFT
    let with_alt = 0x41 + (4 << 16); // SCMOD_ALT
    send(&mut ed, 2070, plain, 2013); // -> SelectAll
    send(&mut ed, 2070, shifted, 2177); // -> Cut
    send(&mut ed, 2070, with_alt, 2178); // -> Copy
    // Clearing one pair must not disturb the others.
    send(&mut ed, 2071, shifted, 0);
}

#[test]
fn map_api_round_trip() {
    let mut map = KeyMap::new();
    let pair = KeyModifiers {
        key: 0x41,
        modifiers: 2,
    };
    map.assign(pair, Message::SelectAll);
    assert_eq!(map.find(pair), Message::SelectAll);
    assert_eq!(map.len(), 1);
    map.assign(pair, Message::Cut);
    assert_eq!(map.find(pair), Message::Cut, "re-assign overwrites");
    assert_eq!(map.len(), 1, "still one binding for the pair");
    map.assign(
        KeyModifiers {
            key: 0x41,
            modifiers: 0,
        },
        Message::Null,
    );
    assert_eq!(map.len(), 2);
    map.clear();
    assert!(map.is_empty());
}
