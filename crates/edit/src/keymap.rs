//! The key-to-command map (`SCI_ASSIGNCMDKEY` family).
//!
//! Upstream `KeyMap` stores `KeyModifiers(key, modifiers) -> Message` in a
//! `std::map`. This engine stores the same pairs in a `BTreeMap`, keeping
//! iteration deterministic and lookups logarithmic. The wire encoding is
//! the upstream one: `key = wParam & 0xFFFF`,
//! `modifiers = wParam >> 16` (`SCMOD_NORM = 0`, `SCMOD_SHIFT = 1`,
//! `SCMOD_CTRL = 2`, `SCMOD_ALT = 4`, `SCMOD_SUPER = 8`, `SCMOD_META = 16`).

use crate::messages::Message;
use std::collections::BTreeMap;

/// The bits of `wParam` holding the key (`KeysFromWParam` mask).
pub const KEYS_MASK: u32 = 0xFFFF;

/// The shift separating modifiers from the key in `wParam`.
pub const KEYMOD_SHIFT: u32 = 16;

/// A key-modifier pair, the map's key (upstream `KeyModifiers`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeyModifiers {
    pub key: u16,
    pub modifiers: u16,
}

/// The key map (upstream `KeyMap`).
#[derive(Debug, Clone)]
pub struct KeyMap {
    kmap: BTreeMap<KeyModifiers, Message>,
}

impl Default for KeyMap {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyMap {
    pub fn new() -> Self {
        Self {
            kmap: BTreeMap::new(),
        }
    }

    /// Splits an `SCI_ASSIGNCMDKEY` wParam into its key and modifiers.
    pub fn split_wparam(wparam: usize) -> KeyModifiers {
        KeyModifiers {
            key: (wparam as u32 & KEYS_MASK) as u16,
            modifiers: ((wparam as u32) >> KEYMOD_SHIFT) as u16,
        }
    }

    /// Upstream `AssignCmdKey`: maps the pair to `msg`. Re-assigning an
    /// already-mapped pair overwrites the binding.
    pub fn assign(&mut self, key: KeyModifiers, msg: Message) {
        self.kmap.insert(key, msg);
    }

    /// Upstream `Find`: the command bound to the pair, or
    /// `Message::Null` (0) when unbound.
    pub fn find(&self, key: KeyModifiers) -> Message {
        self.kmap.get(&key).copied().unwrap_or(Message::None0)
    }

    /// Upstream `Clear`: removes every binding.
    pub fn clear(&mut self) {
        self.kmap.clear();
    }

    /// The number of live bindings (host diagnostics; not an upstream API).
    pub fn len(&self) -> usize {
        self.kmap.len()
    }

    /// Whether the map holds no bindings.
    pub fn is_empty(&self) -> bool {
        self.kmap.is_empty()
    }

    /// Iterates the bindings in deterministic order (host diagnostics).
    pub fn iter(&self) -> impl Iterator<Item = (KeyModifiers, Message)> + '_ {
        self.kmap.iter().map(|(k, v)| (*k, *v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assign_find_clear() {
        let mut map = KeyMap::new();
        let pair = KeyModifiers {
            key: 65,
            modifiers: 2,
        }; // Ctrl+A
        assert_eq!(
            map.find(pair),
            Message::None0,
            "unbound is the zero message"
        );
        map.assign(pair, Message::SelectAll);
        assert_eq!(map.find(pair), Message::SelectAll);
        // A different modifier combination is a different binding.
        assert_eq!(
            map.find(KeyModifiers {
                key: 65,
                modifiers: 0
            }),
            Message::None0
        );
        assert_eq!(map.len(), 1);
        map.clear();
        assert!(map.is_empty());
    }

    #[test]
    fn wparam_split() {
        // Upstream encoding: key 0x41 ('A'), SCMOD_CTRL (2) << 16.
        let wparam = (0x41 + (2 << 16)) as usize;
        let pair = KeyMap::split_wparam(wparam);
        assert_eq!(pair.key, 0x41);
        assert_eq!(pair.modifiers, 2);
    }
}
