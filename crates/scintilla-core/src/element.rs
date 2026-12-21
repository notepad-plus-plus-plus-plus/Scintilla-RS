//! The element-colour store (`SCI_SETELEMENTCOLOUR` family, upstream
//! `ViewStyle::elementColours`).
//!
//! Elements are `ScintillaTypes.h` `Element` values; this engine keeps the
//! exact wire numbers so hosts pass them straight through. `SetSelFore` /
//! `SetSelBack` / `SetCaretFore` write these entries too, exactly like
//! upstream dispatch.

use std::collections::HashMap;

/// `Element::SelectionText`.
pub const ELEMENT_SELECTION_TEXT: i32 = 10;
/// `Element::SelectionBack`.
pub const ELEMENT_SELECTION_BACK: i32 = 11;
/// `Element::SelectionAdditionalText`.
pub const ELEMENT_SELECTION_ADDITIONAL_TEXT: i32 = 12;
/// `Element::SelectionAdditionalBack`.
pub const ELEMENT_SELECTION_ADDITIONAL_BACK: i32 = 13;
/// `Element::Caret`.
pub const ELEMENT_CARET: i32 = 40;
/// `Element::CaretAdditional`.
pub const ELEMENT_ADDITIONAL_CARET: i32 = 41;
/// `Element::CaretLineBack`.
pub const ELEMENT_CARET_LINE_BACK: i32 = 50;
/// `Element::WhiteSpace`.
pub const ELEMENT_WHITE_SPACE: i32 = 60;
/// `Element::WhiteSpaceBack`.
pub const ELEMENT_WHITE_SPACE_BACK: i32 = 61;
/// `Element::HotSpotActive`.
pub const ELEMENT_HOTSPOT_ACTIVE: i32 = 70;
/// `Element::HotSpotActiveBack`.
pub const ELEMENT_HOTSPOT_ACTIVE_BACK: i32 = 71;
/// `Element::FoldLine`.
pub const ELEMENT_FOLD_LINE: i32 = 80;

/// One element entry (upstream `OptionalColour`: an RGBA colour with an
/// "is set" flag).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ElementColour {
    /// `0xAABBGGRR` as `SCI_SETELEMENTCOLOUR` takes it (alpha included).
    pub colour: u32,
    /// Whether a host has set the entry (`GetElementIsSet`).
    pub is_set: bool,
}

/// The element-colour map keyed by upstream `Element` numbers.
#[derive(Debug, Clone, Default)]
pub struct ElementColours {
    entries: HashMap<i32, ElementColour>,
}

impl ElementColours {
    /// `SCI_SETELEMENTCOLOUR`.
    pub fn set(&mut self, element: i32, colour: u32) {
        self.entries.insert(
            element,
            ElementColour {
                colour,
                is_set: true,
            },
        );
    }

    /// `SCI_GETELEMENTCOLOUR`: the stored colour, or `-1` when unset.
    pub fn get(&self, element: i32) -> isize {
        match self.entries.get(&element) {
            Some(entry) if entry.is_set => entry.colour as isize,
            _ => -1,
        }
    }

    /// `SCI_GETELEMENTISSET`.
    pub fn is_set(&self, element: i32) -> bool {
        self.entries.get(&element).is_some_and(|e| e.is_set)
    }

    /// `SCI_RESETELEMENTCOLOUR`.
    pub fn reset(&mut self, element: i32) {
        self.entries.remove(&element);
    }

    /// The stored colour without the "unset" convention, for internal
    /// readers that fall back to a default (`ElementColourForced`-shaped).
    pub fn forced(&self, element: i32, default: u32) -> u32 {
        self.entries
            .get(&element)
            .filter(|e| e.is_set)
            .map_or(default, |e| e.colour & 0x00FF_FFFF)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_reset_cycle() {
        let mut map = ElementColours::default();
        assert_eq!(map.get(ELEMENT_CARET), -1);
        assert!(!map.is_set(ELEMENT_CARET));
        map.set(ELEMENT_CARET, 0x11223344);
        assert_eq!(map.get(ELEMENT_CARET), 0x11223344);
        assert!(map.is_set(ELEMENT_CARET));
        map.reset(ELEMENT_CARET);
        assert_eq!(map.get(ELEMENT_CARET), -1);
        assert!(!map.is_set(ELEMENT_CARET));
    }

    #[test]
    fn forced_falls_back_and_strips_alpha() {
        let mut map = ElementColours::default();
        assert_eq!(map.forced(ELEMENT_CARET, 0x0), 0x0);
        // Full alpha 0xFF over colour 0xFF0000: forced() reads the RGB.
        map.set(ELEMENT_CARET, 0xFFFF0000);
        assert_eq!(map.forced(ELEMENT_CARET, 0x0), 0xFF0000);
    }
}
