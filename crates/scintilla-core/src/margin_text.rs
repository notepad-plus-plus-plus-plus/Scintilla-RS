//! Per-line margin text (upstream `Document::MarginSetText` family and
//! `ScintillaBase`'s line-margin display).
//!
//! Upstream stores, per line, a NUL-free text plus a style number and
//! optionally one style byte per character. The five-margin table lives in
//! `styletable.rs`; this store holds the *line margin text* keyed by line
//! number (what the Notepad++++ margin renders).

use std::collections::BTreeMap;

/// One line's margin text entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MarginText {
    /// The displayed bytes (NUL-free, like upstream).
    pub text: Vec<u8>,
    /// `SCI_MARGINSETSTYLE` style number for the whole text.
    pub style: i32,
    /// `SCI_MARGINSETSTYLES` per-byte styles, empty when unset.
    pub styles: Vec<u8>,
}

/// The per-line margin-text store.
#[derive(Debug, Clone, Default)]
pub struct MarginTextStore {
    entries: BTreeMap<usize, MarginText>,
    /// `SCI_MARGINSETSTYLEOFFSET` added to every style when rendering.
    style_offset: i32,
}

impl MarginTextStore {
    /// `SCI_MARGINSETTEXT`.
    pub fn set_text(&mut self, line: usize, text: &[u8]) {
        let text: Vec<u8> = text.iter().copied().take_while(|&b| b != 0).collect();
        self.entries.entry(line).or_default().text = text;
    }

    /// `SCI_MARGINGETTEXT` (the `BytesResult` convention: the caller
    /// passes an empty buffer to learn the length).
    pub fn text(&self, line: usize) -> Option<&[u8]> {
        self.entries.get(&line).map(|e| e.text.as_slice())
    }

    /// `SCI_MARGINSETSTYLE`.
    pub fn set_style(&mut self, line: usize, style: i32) {
        self.entries.entry(line).or_default().style = style;
    }

    /// `SCI_MARGINGETSTYLE`: the whole-text style.
    pub fn style(&self, line: usize) -> Option<i32> {
        self.entries.get(&line).map(|e| e.style)
    }

    /// `SCI_MARGINSETSTYLES`: one style byte per text byte.
    pub fn set_styles(&mut self, line: usize, styles: &[u8]) {
        self.entries.entry(line).or_default().styles = styles.to_vec();
    }

    /// `SCI_MARGINGETSTYLES`.
    pub fn styles(&self, line: usize) -> Option<&[u8]> {
        self.entries.get(&line).map(|e| e.styles.as_slice())
    }

    /// `SCI_MARGINTEXTCLEARALL`: clears every entry.
    pub fn clear_all(&mut self) {
        self.entries.clear();
        self.style_offset = 0;
    }

    /// `SCI_MARGINSETSTYLEOFFSET` / `MARGINGETSTYLEOFFSET`.
    pub fn set_style_offset(&mut self, offset: i32) {
        self.style_offset = offset;
    }

    pub fn style_offset(&self) -> i32 {
        self.style_offset
    }

    /// Deletes the lines `[line, line+count)` and their entries (line
    /// shifts on edits keep keys correct).
    pub fn delete_lines(&mut self, line: usize, count: usize) {
        // Remove the deleted keys, take the tail out, re-insert shifted
        // down: no duplication, key order preserved.
        for i in line..line + count {
            self.entries.remove(&i);
        }
        let tail = self.entries.split_off(&(line + count));
        for (k, v) in tail {
            self.entries.insert(k - count, v);
        }
    }

    /// Inserts `count` empty lines at `line`, shifting later entries up.
    pub fn insert_lines(&mut self, line: usize, count: usize) {
        // Take the entries at or after `line` out, then re-insert them
        // shifted: no duplication, key order preserved.
        let tail = self.entries.split_off(&line);
        for (k, v) in tail {
            self.entries.insert(k + count, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_text_styles() {
        let mut store = MarginTextStore::default();
        assert!(store.text(3).is_none());
        store.set_text(3, b"10\0");
        assert_eq!(store.text(3).unwrap(), b"10", "NUL stripped");
        store.set_style(3, 5);
        store.set_styles(3, &[1, 2]);
        assert_eq!(store.styles(3).unwrap(), &[1, 2]);
    }

    #[test]
    fn offset_and_line_shifts() {
        let mut store = MarginTextStore::default();
        assert_eq!(store.style_offset(), 0);
        store.set_style_offset(128);
        assert_eq!(store.style_offset(), 128);
        store.set_text(2, b"a\0");
        store.set_text(4, b"b\0");
        store.insert_lines(3, 2); // lines 3-4 inserted; old 4 -> 6
        assert!(store.text(2).is_some());
        assert!(store.text(4).is_none(), "shifted out of the way");
        assert!(store.text(6).is_some(), "shifted up");
        store.delete_lines(3, 2);
        assert!(store.text(4).is_some(), "shifted back");
        store.delete_lines(2, 1);
        assert!(store.text(2).is_none(), "deleted");
        assert!(store.text(3).is_some());
    }
}
