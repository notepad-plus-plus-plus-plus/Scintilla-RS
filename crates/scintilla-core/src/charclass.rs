//! Per-byte character classification (upstream `CharClassify`).
//!
//! Upstream classifies every byte 0..255 into one of four classes and the
//! `SCI_SETWORDCHARS` / `SETWHITESPACECHARS` / `SETPUNCTUATIONCHARS`
//! family edits that table. Word navigation, word-boundary searches, and
//! `SCI_ISRANGEWORD` all read it. This is a faithful port of
//! `CharClassify.cxx`.

/// `CharacterClass::space`.
pub const CLASS_SPACE: u8 = 0;
/// `CharacterClass::newLine`.
pub const CLASS_NEW_LINE: u8 = 1;
/// `CharacterClass::word`.
pub const CLASS_WORD: u8 = 2;
/// `CharacterClass::punctuation`.
pub const CLASS_PUNCTUATION: u8 = 3;

/// The per-byte class table (upstream `CharClassify`).
#[derive(Debug, Clone)]
pub struct CharClassify {
    char_class: [u8; 256],
}

impl Default for CharClassify {
    fn default() -> Self {
        Self::new()
    }
}

impl CharClassify {
    /// The default table, word class included (upstream
    /// `SetDefaultCharClasses(true)`).
    pub fn new() -> Self {
        Self {
            char_class: [CLASS_PUNCTUATION; 256],
        }
    }

    /// The table as upstream ships it: defaults with the word class
    /// included.
    pub fn default_with_word() -> Self {
        let mut cc = Self::new();
        cc.set_default(true);
        cc
    }

    /// Upstream `SetDefaultCharClasses`: `\r`/`\n` are newLine, other
    /// controls and space are space, bytes >= 0x80 plus ASCII
    /// alphanumerics and `_` are word (when `include_word_class`), the
    /// rest punctuation.
    pub fn set_default(&mut self, include_word_class: bool) {
        for ch in 0..=255u8 {
            self.char_class[ch as usize] = if ch == b'\r' || ch == b'\n' {
                CLASS_NEW_LINE
            } else if ch.is_ascii_control() || ch == b' ' {
                CLASS_SPACE
            } else if include_word_class && (ch >= 0x80 || ch.is_ascii_alphanumeric() || ch == b'_')
            {
                CLASS_WORD
            } else {
                CLASS_PUNCTUATION
            };
        }
    }

    /// Upstream `SetCharClasses`: every byte of `chars` (a NUL-free list)
    /// moves to `class`.
    pub fn set_chars(&mut self, chars: &[u8], class: u8) {
        for &b in chars {
            self.char_class[b as usize] = class;
        }
    }

    /// Upstream `GetCharsOfClass`: the bytes of `class`, ascending.
    pub fn chars_of_class(&self, class: u8) -> Vec<u8> {
        (0u16..256)
            .map(|b| b as u8)
            .filter(|&b| self.char_class[b as usize] == class)
            .collect()
    }

    /// The class of one byte.
    pub fn class_of(&self, b: u8) -> u8 {
        self.char_class[b as usize]
    }

    /// Whether the byte is in the word class.
    pub fn is_word(&self, b: u8) -> bool {
        self.char_class[b as usize] == CLASS_WORD
    }

    /// The word-membership table the search helpers take.
    pub fn word_table(&self) -> [bool; 256] {
        let mut table = [false; 256];
        for (i, slot) in table.iter_mut().enumerate() {
            *slot = self.char_class[i] == CLASS_WORD;
        }
        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_upstream() {
        let mut cc = CharClassify::new();
        cc.set_default(true);
        assert_eq!(cc.class_of(b'\r'), CLASS_NEW_LINE);
        assert_eq!(cc.class_of(b'\n'), CLASS_NEW_LINE);
        assert_eq!(cc.class_of(b' '), CLASS_SPACE);
        assert_eq!(cc.class_of(0), CLASS_SPACE, "NUL is a control");
        assert_eq!(cc.class_of(b'a'), CLASS_WORD);
        assert_eq!(cc.class_of(b'Z'), CLASS_WORD);
        assert_eq!(cc.class_of(b'9'), CLASS_WORD);
        assert_eq!(cc.class_of(b'_'), CLASS_WORD);
        assert_eq!(cc.class_of(0x80), CLASS_WORD, "high bytes are word");
        assert_eq!(cc.class_of(b'!'), CLASS_PUNCTUATION);
        // Without the word class everything non-space/newline is punct.
        cc.set_default(false);
        assert_eq!(cc.class_of(b'a'), CLASS_PUNCTUATION);
        assert_eq!(cc.class_of(0x80), CLASS_PUNCTUATION);
        assert_eq!(cc.class_of(b' '), CLASS_SPACE);
    }

    #[test]
    fn set_and_get_classes() {
        let mut cc = CharClassify::new();
        cc.set_default(true);
        cc.set_chars(b" \t", CLASS_SPACE);
        assert_eq!(cc.class_of(b'\t'), CLASS_SPACE);
        cc.set_chars(b"+-", CLASS_WORD);
        assert!(cc.is_word(b'+'));
        // '+' was added to word above; '!' stays punctuation.
        assert_eq!(cc.class_of(b'!'), CLASS_PUNCTUATION);
        let words = cc.chars_of_class(CLASS_WORD);
        assert!(words.contains(&b'+'));
        assert!(!words.contains(&b'!'));
    }
}
