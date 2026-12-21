//! Modification notifications mirroring the upstream `DocModification`.
//!
//! The engine records events in a queue instead of calling host callbacks:
//! a callback that touches the editor during notification delivery would
//! re-enter a borrowed object. Hosts drain the queue through
//! [`Editor::take_notifications`](crate::Editor::take_notifications) after
//! driving the editor.
//!
//! Flag values are the upstream `ModificationFlags` bits and are locked by
//! `tests/compatibility.rs`.

/// Upstream `ModificationFlags` bit values (`ScintillaTypes.h`).
pub mod modification_flags {
    pub const NONE: u32 = 0x0;
    pub const INSERT_TEXT: u32 = 0x1;
    pub const DELETE_TEXT: u32 = 0x2;
    pub const CHANGE_STYLE: u32 = 0x4;
    pub const CHANGE_FOLD: u32 = 0x8;
    pub const USER: u32 = 0x10;
    pub const UNDO: u32 = 0x20;
    pub const REDO: u32 = 0x40;
    pub const MULTI_STEP_UNDO_REDO: u32 = 0x80;
    pub const LAST_STEP_IN_UNDO_REDO: u32 = 0x100;
    pub const CHANGE_MARKER: u32 = 0x200;
    pub const BEFORE_INSERT: u32 = 0x400;
    pub const BEFORE_DELETE: u32 = 0x800;
    pub const MULTILINE_UNDO_REDO: u32 = 0x1000;
    pub const START_ACTION: u32 = 0x2000;
    pub const CHANGE_INDICATOR: u32 = 0x4000;
    pub const CHANGE_LINE_STATE: u32 = 0x8000;
    pub const EVENT_MASK_ALL: u32 = 0x7FFFFF;
}

/// `SCNotification` type codes for the AutoComplete family
/// (upstream `Notification` values in `ScintillaTypes.h`).
pub mod autoc_codes {
    pub const USERLISTSELECTION: i32 = 2014;
    pub const AUTOCSELECTION: i32 = 2022;
    pub const AUTOCCANCELLED: i32 = 2025;
    pub const AUTOCCOMPLETED: i32 = 2030;
    pub const AUTOCSELECTIONCHANGE: i32 = 2032;
}

/// `SCN_MACRORECORD` (2009).
pub const MACRORECORD: i32 = 2009;

/// One recorded macro step (upstream `SCN_MACRORECORD`: a message and
/// its parameters, emitted for each allow-listed message the host
/// sends while `SCI_STARTRECORD` is active). The `text` field carries
/// the string parameter for the text-taking messages (`AddText`,
/// `InsertText`, `AppendText`, `ReplaceSel`); it is absent for pure
/// command steps so a host replaying the macro re-sends the message
/// with `wparam`/`lparam` as recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroRecordNotification {
    /// The recorded message number (`SCN_MACRORECORD`'s `message`).
    pub message: u32,
    /// `wParam` as recorded.
    pub wparam: usize,
    /// `lParam` as recorded (a byte length or position; string
    /// parameters also land here through `text`).
    pub lparam: isize,
    /// The string parameter when the recorded message takes one.
    pub text: Option<Vec<u8>>,
}

/// An AutoComplete-family notification (upstream the `SCN_AUTOC*` and
/// `SCN_USERLISTSELECTION` variants of `SCNotification`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoCNotification {
    /// `Notification` code (`autoc_codes`).
    pub code: i32,
    /// The selected or completed item's text.
    pub text: String,
    /// The position the completion applies to.
    pub position: usize,
    /// The list type passed to `SCI_USERLISTSHOW`.
    pub list_type: i32,
}

/// One recorded document change (upstream `DocModification`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modification {
    /// `ModificationFlags` bit set.
    pub modification_type: u32,
    /// Byte position the change applies to.
    pub position: usize,
    /// Length of the inserted or removed text in bytes.
    pub length: usize,
    /// Lines added; negative when lines were removed.
    pub lines_added: isize,
    /// The inserted or removed text; absent for non-text changes.
    pub text: Option<Vec<u8>>,
    /// Line the change relates to (marker, fold, and line-state events).
    pub line: isize,
    /// Fold level after the change (`SCI_SETFOLDLEVEL` events).
    pub fold_level_now: i32,
    /// Fold level before the change (`SCI_SETFOLDLEVEL` events).
    pub fold_level_prev: i32,
    /// Reasonable new caret position after undo or redo; -1 when unused.
    pub new_position: isize,
}

impl Modification {
    pub fn new(modification_type: u32) -> Self {
        Self {
            modification_type,
            position: 0,
            length: 0,
            lines_added: 0,
            text: None,
            line: 0,
            fold_level_now: 0,
            fold_level_prev: 0,
            new_position: -1,
        }
    }

    /// Builds a text-change event (upstream `DocModification` carrying text).
    pub fn text_event(
        modification_type: u32,
        position: usize,
        length: usize,
        lines_added: isize,
        text: &[u8],
    ) -> Self {
        Self {
            modification_type,
            position,
            length,
            lines_added,
            text: Some(text.to_vec()),
            ..Self::new(modification_type)
        }
    }

    /// True when any bit of `flags` is set.
    pub fn has(&self, flags: u32) -> bool {
        self.modification_type & flags != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_bits_match_upstream() {
        assert_eq!(modification_flags::INSERT_TEXT, 0x1);
        assert_eq!(modification_flags::DELETE_TEXT, 0x2);
        assert_eq!(modification_flags::CHANGE_FOLD, 0x8);
        assert_eq!(modification_flags::USER, 0x10);
        assert_eq!(modification_flags::UNDO, 0x20);
        assert_eq!(modification_flags::REDO, 0x40);
        assert_eq!(modification_flags::MULTI_STEP_UNDO_REDO, 0x80);
        assert_eq!(modification_flags::LAST_STEP_IN_UNDO_REDO, 0x100);
        assert_eq!(modification_flags::CHANGE_MARKER, 0x200);
        assert_eq!(modification_flags::BEFORE_INSERT, 0x400);
        assert_eq!(modification_flags::BEFORE_DELETE, 0x800);
        assert_eq!(modification_flags::MULTILINE_UNDO_REDO, 0x1000);
        assert_eq!(modification_flags::START_ACTION, 0x2000);
        assert_eq!(modification_flags::CHANGE_INDICATOR, 0x4000);
        assert_eq!(modification_flags::CHANGE_LINE_STATE, 0x8000);
    }

    #[test]
    fn has_checks_bits() {
        let m = Modification::new(modification_flags::INSERT_TEXT | modification_flags::USER);
        assert!(m.has(modification_flags::INSERT_TEXT));
        assert!(m.has(modification_flags::USER));
        assert!(!m.has(modification_flags::DELETE_TEXT));
        assert_eq!(m.new_position, -1);
    }
}
