//! Display representations for control characters
//! (`SCI_SETREPRESENTATION` family, upstream `SpecialRepresentations`).

use std::collections::BTreeMap;

/// `RepresentationAppearance::Blob` (the only non-plain appearance this
/// engine distinguishes in storage).
pub const APPEARANCE_BLOB: i32 = 0x10;

/// One representation entry (upstream `Representation`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Representation {
    /// The display string bytes.
    pub string_rep: Vec<u8>,
    /// `RepresentationAppearance` bits.
    pub appearance: i32,
    /// Colour as `0xRRGGBB` (`SCI_SETREPRESENTATIONCOLOUR`).
    pub colour: u32,
}

/// The representation map keyed by the encoded character bytes
/// (upstream keys by `EncodedCharacter`).
#[derive(Debug, Clone, Default)]
pub struct Representations {
    entries: BTreeMap<Vec<u8>, Representation>,
}

impl Representations {
    /// `SCI_SETREPRESENTATION(encodedCharacter, representation)`.
    pub fn set(&mut self, encoded: &[u8], string_rep: &[u8]) {
        self.entries.insert(
            encoded.to_vec(),
            Representation {
                string_rep: string_rep.to_vec(),
                appearance: 0,
                colour: 0,
            },
        );
    }

    /// `SCI_GETREPRESENTATION`: the stored string, or `None`.
    pub fn get(&self, encoded: &[u8]) -> Option<&Representation> {
        self.entries.get(encoded)
    }

    /// `SCI_CLEARREPRESENTATION`.
    pub fn clear(&mut self, encoded: &[u8]) {
        self.entries.remove(encoded);
    }

    /// `SCI_CLEARALLREPRESENTATIONS`.
    pub fn clear_all(&mut self) {
        self.entries.clear();
    }

    /// `SCI_SETREPRESENTATIONAPPEARANCE` / `COLOUR` on an existing entry.
    pub fn set_appearance(&mut self, encoded: &[u8], appearance: i32) -> bool {
        self.entries
            .get_mut(encoded)
            .map(|r| r.appearance = appearance)
            .is_some()
    }

    pub fn set_colour(&mut self, encoded: &[u8], colour: u32) -> bool {
        self.entries
            .get_mut(encoded)
            .map(|r| r.colour = colour)
            .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_clear() {
        let mut map = Representations::default();
        assert!(map.get(b"\x00").is_none());
        map.set(b"\x00", b"NUL");
        assert_eq!(map.get(b"\x00").unwrap().string_rep, b"NUL");
        map.set(b"\x00", b"nul");
        assert_eq!(map.get(b"\x00").unwrap().string_rep, b"nul", "overwrites");
        map.clear(b"\x00");
        assert!(map.get(b"\x00").is_none());
    }

    #[test]
    fn appearance_and_colour_require_entry() {
        let mut map = Representations::default();
        assert!(!map.set_appearance(b"\t", APPEARANCE_BLOB));
        assert!(!map.set_colour(b"\t", 0xFF0000));
        map.set(b"\t", b"TAB");
        assert!(map.set_appearance(b"\t", APPEARANCE_BLOB));
        assert!(map.set_colour(b"\t", 0xFF0000));
        let r = map.get(b"\t").unwrap();
        assert_eq!(r.appearance, APPEARANCE_BLOB);
        assert_eq!(r.colour, 0xFF0000);
        map.clear_all();
        assert!(map.get(b"\t").is_none());
    }
}
