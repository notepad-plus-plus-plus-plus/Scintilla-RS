//! UTF-8 document storage with line indexing, styling, and undo.
//!
//! Text bytes and style bytes are stored in parallel gap buffers, mirroring
//! the architecture of the upstream editing component. Positions are byte
//! offsets; positions may only start or end edits on UTF-8 character
//! boundaries.

use crate::gapvec::GapVec;
use crate::undo::{Step, UndoStack};
use thiserror::Error;

/// Line ending mode. Values match the upstream constants
/// (`SC_EOL_CRLF = 0`, `SC_EOL_CR = 1`, `SC_EOL_LF = 2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum EolMode {
    /// `\r\n`
    #[default]
    Crlf = 0,
    /// `\r`
    Cr = 1,
    /// `\n`
    Lf = 2,
}

impl EolMode {
    pub fn from_u32(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Crlf),
            1 => Some(Self::Cr),
            2 => Some(Self::Lf),
            _ => None,
        }
    }

    /// The terminating bytes this mode writes during conversion.
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Crlf => b"\r\n",
            Self::Cr => b"\r",
            Self::Lf => b"\n",
        }
    }
}

/// Everything that can go wrong in a document operation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    #[error("position {pos} is not on a UTF-8 character boundary")]
    NotCharBoundary { pos: usize },
    #[error("range {start}..{end} is not on UTF-8 character boundaries")]
    NotCharBoundaryRange { start: usize, end: usize },
    #[error("position {pos} is out of bounds (length {len})")]
    OutOfBounds { pos: usize, len: usize },
    #[error("range {start}..{end} is out of bounds (length {len})")]
    OutOfBoundsRange {
        start: usize,
        end: usize,
        len: usize,
    },
    #[error("inserted text is not valid UTF-8")]
    InvalidUtf8,
    #[error("document is read-only")]
    ReadOnly,
    #[error("line {line} is out of range ({lines} lines)")]
    LineOutOfRange { line: usize, lines: usize },
}

/// A stored edit range kept for undo application.
#[derive(Debug, Clone)]
struct Removed {
    bytes: Vec<u8>,
    styles: Vec<u8>,
}

/// The document: text bytes, style bytes, line index, EOL mode, and undo.
#[derive(Debug)]
pub struct Document {
    text: GapVec<u8>,
    styles: GapVec<u8>,
    /// Start offset of every line; always begins with `0` and is sorted.
    line_starts: Vec<usize>,
    eol_mode: EolMode,
    read_only: bool,
    undo: UndoStack,
    /// Start position of the styling cursor (`SCI_STARTSTYLING`).
    styling_pos: usize,
    /// Position up to which the document has been styled.
    end_styled: usize,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        Self {
            text: GapVec::new(),
            styles: GapVec::new(),
            line_starts: vec![0],
            eol_mode: EolMode::default(),
            read_only: false,
            undo: UndoStack::new(),
            styling_pos: 0,
            end_styled: 0,
        }
    }

    // ------------------------------------------------------------------
    // Basic state
    // ------------------------------------------------------------------

    /// Document length in bytes.
    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn eol_mode(&self) -> EolMode {
        self.eol_mode
    }

    pub fn set_eol_mode(&mut self, mode: EolMode) {
        self.eol_mode = mode;
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    // ------------------------------------------------------------------
    // Validation helpers
    // ------------------------------------------------------------------

    fn check_pos(&self, pos: usize) -> Result<(), Error> {
        if pos > self.len() {
            return Err(Error::OutOfBounds {
                pos,
                len: self.len(),
            });
        }
        if !self.is_char_boundary(pos) {
            return Err(Error::NotCharBoundary { pos });
        }
        Ok(())
    }

    fn check_range(&self, start: usize, end: usize) -> Result<(), Error> {
        if end > self.len() {
            return Err(Error::OutOfBoundsRange {
                start,
                end,
                len: self.len(),
            });
        }
        if start > end {
            return Err(Error::OutOfBoundsRange {
                start,
                end,
                len: self.len(),
            });
        }
        if !self.is_char_boundary(start) || !self.is_char_boundary(end) {
            return Err(Error::NotCharBoundaryRange { start, end });
        }
        Ok(())
    }

    /// True when `pos` is 0, the end, or not inside a multi-byte sequence.
    pub fn is_char_boundary(&self, pos: usize) -> bool {
        if pos == 0 || pos >= self.len() {
            return true;
        }
        // Continuation bytes are 0b10xxxxxx.
        self.text
            .get(pos)
            .is_none_or(|b| b & 0b1100_0000 != 0b1000_0000)
    }

    // ------------------------------------------------------------------
    // Text access
    // ------------------------------------------------------------------

    /// The byte at `pos`, or `0` past the end (upstream `SCI_GETCHARAT`).
    pub fn byte_at(&self, pos: usize) -> u8 {
        self.text.get(pos).unwrap_or(0)
    }

    /// Style byte at `pos`, or `0` past the end (`SCI_GETSTYLEAT`).
    pub fn style_at(&self, pos: usize) -> u8 {
        self.styles.get(pos).unwrap_or(0)
    }

    /// Copies bytes in `range` out of the document.
    pub fn slice_copy(&self, range: std::ops::Range<usize>) -> Result<Vec<u8>, Error> {
        self.check_range(range.start, range.end)?;
        Ok(self.text.slice_copy(range))
    }

    /// Copies the range and validates it as UTF-8, returning owned text.
    pub fn slice_str(&self, range: std::ops::Range<usize>) -> Result<String, Error> {
        self.check_range(range.start, range.end)?;
        String::from_utf8(self.text.slice_copy(range)).map_err(|_| Error::InvalidUtf8)
    }

    /// Number of lines; an empty document has one line.
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Start offset of `line`.
    pub fn line_start(&self, line: usize) -> Result<usize, Error> {
        self.line_starts
            .get(line)
            .copied()
            .ok_or(Error::LineOutOfRange {
                line,
                lines: self.line_count(),
            })
    }

    /// Line containing byte position `pos`.
    pub fn line_from_position(&self, pos: usize) -> usize {
        let pos = pos.min(self.len());
        // Last line start <= pos.
        let idx = self.line_starts.partition_point(|&start| start <= pos);
        idx.saturating_sub(1)
    }

    /// Start offset of the line containing `pos`.
    pub fn position_from_line(&self, line: usize) -> usize {
        self.line_starts
            .get(line)
            .copied()
            .unwrap_or_else(|| self.line_starts[self.line_count() - 1])
    }

    /// End of `line` excluding its line terminator, or the document length
    /// for the last line (`SCI_GETLINEENDPOSITION`).
    pub fn line_end_position(&self, line: usize) -> Result<usize, Error> {
        if line >= self.line_count() {
            return Err(Error::LineOutOfRange {
                line,
                lines: self.line_count(),
            });
        }
        let next_start = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or_else(|| self.len());
        let mut end = next_start;
        if end > 0 {
            match self.byte_at(end - 1) {
                b'\n' => {
                    end -= 1;
                    if end > 0 && self.byte_at(end - 1) == b'\r' {
                        end -= 1;
                    }
                }
                b'\r' => end -= 1,
                _ => {}
            }
        }
        Ok(end)
    }

    /// Length of `line` including its terminator (`SCI_LINELENGTH`).
    pub fn line_length(&self, line: usize) -> Result<usize, Error> {
        if line >= self.line_count() {
            return Err(Error::LineOutOfRange {
                line,
                lines: self.line_count(),
            });
        }
        let start = self.line_starts[line];
        let next_start = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or_else(|| self.len());
        Ok(next_start - start)
    }

    /// Text of `line` including its terminator.
    pub fn line_bytes(&self, line: usize) -> Result<Vec<u8>, Error> {
        let start = self.line_start(line)?;
        let len = self.line_length(line)?;
        Ok(self.text.slice_copy(start..start + len))
    }

    /// Previous character-boundary position before `pos`.
    pub fn position_before(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.len());
        if pos == 0 {
            return 0;
        }
        pos -= 1;
        while pos > 0 && !self.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }

    /// Next character-boundary position after `pos`.
    pub fn position_after(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.len());
        if pos >= self.len() {
            return self.len();
        }
        pos += 1;
        while pos < self.len() && !self.is_char_boundary(pos) {
            pos += 1;
        }
        pos
    }

    // ------------------------------------------------------------------
    // Editing (public, undo-recording)
    // ------------------------------------------------------------------

    /// Inserts validated UTF-8 text at `pos`.
    pub fn insert_str(&mut self, pos: usize, text: &str) -> Result<(), Error> {
        self.check_editable()?;
        self.check_pos(pos)?;
        self.apply_insert(pos, text.as_bytes(), None, true);
        Ok(())
    }

    /// Inserts raw bytes, which must be valid UTF-8, at `pos`.
    pub fn insert_bytes(&mut self, pos: usize, bytes: &[u8]) -> Result<(), Error> {
        self.check_editable()?;
        self.check_pos(pos)?;
        if std::str::from_utf8(bytes).is_err() {
            return Err(Error::InvalidUtf8);
        }
        self.apply_insert(pos, bytes, None, true);
        Ok(())
    }

    /// Replaces `range` with `text`.
    pub fn replace_range(
        &mut self,
        range: std::ops::Range<usize>,
        text: &str,
    ) -> Result<(), Error> {
        self.check_editable()?;
        self.check_range(range.start, range.end)?;
        if range.start < range.end {
            self.apply_delete(range.start, range.end, true);
        }
        self.apply_insert(range.start, text.as_bytes(), None, true);
        Ok(())
    }

    /// Deletes `range`.
    pub fn delete_range(&mut self, range: std::ops::Range<usize>) -> Result<(), Error> {
        self.check_editable()?;
        self.check_range(range.start, range.end)?;
        if range.start < range.end {
            self.apply_delete(range.start, range.end, true);
        }
        Ok(())
    }

    fn check_editable(&self) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Editing primitives (also used by undo; no validation, no recording)
    // ------------------------------------------------------------------

    fn apply_insert(&mut self, pos: usize, bytes: &[u8], styles: Option<&[u8]>, record: bool) {
        if record {
            self.undo.record(Step::Insert {
                pos,
                bytes: bytes.to_vec(),
            });
        }
        self.text.insert(pos, bytes);
        let style_fill: Vec<u8> = match styles {
            Some(s) => s.to_vec(),
            None => vec![0u8; bytes.len()],
        };
        self.styles.insert(pos, &style_fill);
        self.update_line_starts_insert(pos, bytes);
        self.adjust_styling_after_insert(pos, bytes.len());
    }

    fn apply_delete(&mut self, start: usize, end: usize, record: bool) {
        let removed = Removed {
            bytes: self.text.slice_copy(start..end),
            styles: self.styles.slice_copy(start..end),
        };
        if record {
            self.undo.record(Step::Delete {
                pos: start,
                bytes: removed.bytes,
                styles: removed.styles,
            });
        }
        self.text.remove(start..end);
        self.styles.remove(start..end);
        self.update_line_starts_delete(start, end);
        self.adjust_styling_after_delete(start, end);
    }

    // ------------------------------------------------------------------
    // Line index maintenance
    // ------------------------------------------------------------------

    fn update_line_starts_insert(&mut self, pos: usize, bytes: &[u8]) {
        // Existing line starts at or before `pos` are untouched; starts after
        // `pos` shift by the inserted length. Line ends inside the inserted
        // bytes contribute new starts.
        let i0 = self.line_starts.partition_point(|&s| s <= pos);
        let mut new_starts: Vec<usize> = Vec::new();
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'\n' || b == b'\r' {
                // A CRLF pair contributes one line start (at the LF).
                if b == b'\r' && bytes.get(idx + 1) == Some(&b'\n') {
                    continue;
                }
                new_starts.push(pos + idx + 1);
            }
        }
        self.line_starts.splice(i0..i0, new_starts.iter().copied());
        let shift_from = i0 + new_starts.len();
        for start in &mut self.line_starts[shift_from..] {
            *start += bytes.len();
        }
    }

    fn update_line_starts_delete(&mut self, start: usize, end: usize) {
        // Entries in (start, end] vanish: a line fully inside the removed
        // range is gone, and the line that started exactly at `end` merges
        // into the line that contains (or starts at) `start`.
        let i0 = self.line_starts.partition_point(|&s| s <= start);
        let i1 = self.line_starts.partition_point(|&s| s <= end);
        self.line_starts.drain(i0..i1);
        for s in &mut self.line_starts[i0..] {
            *s -= end - start;
        }
    }

    fn adjust_styling_after_insert(&mut self, pos: usize, len: usize) {
        if self.styling_pos > pos {
            self.styling_pos += len;
        }
        if self.end_styled > pos {
            self.end_styled += len;
        }
        self.end_styled = self.end_styled.min(self.len());
        self.styling_pos = self.styling_pos.min(self.len());
    }

    fn adjust_styling_after_delete(&mut self, start: usize, end: usize) {
        match (self.styling_pos, self.end_styled) {
            (sp, es) if sp >= end && es >= end => {
                self.styling_pos = sp - (end - start);
                self.end_styled = es - (end - start);
            }
            (sp, es) => {
                if sp > start {
                    self.styling_pos = start;
                }
                if es > start {
                    self.end_styled = start;
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Styling
    // ------------------------------------------------------------------

    /// Sets the styling cursor (`SCI_STARTSTYLING`).
    pub fn start_styling(&mut self, pos: usize) {
        self.styling_pos = pos.min(self.len());
    }

    /// Applies `style` to `length` bytes from the styling cursor
    /// (`SCI_SETSTYLING`).
    pub fn set_styling(&mut self, length: usize, style: u8) {
        let length = length.min(self.len().saturating_sub(self.styling_pos));
        if length > 0 {
            self.styles
                .fill(self.styling_pos..self.styling_pos + length, style);
            self.styling_pos += length;
            self.end_styled = self.styling_pos;
        }
    }

    /// Clears all style bytes to 0 and resets the styling cursor
    /// (`SCI_CLEARDOCUMENTSTYLE`).
    pub fn clear_document_style(&mut self) {
        let len = self.len();
        if len > 0 {
            self.styles.fill(0..len, 0);
        }
        self.styling_pos = 0;
        self.end_styled = 0;
    }

    pub fn end_styled(&self) -> usize {
        self.end_styled
    }

    // ------------------------------------------------------------------
    // Undo
    // ------------------------------------------------------------------

    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.undo().cloned() else {
            return false;
        };
        self.apply_step(&step, false);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(step) = self.undo.redo().cloned() else {
            return false;
        };
        self.apply_step(&step, true);
        true
    }

    /// Applies one recorded step to the buffers. `redo == false` undoes it,
    /// true replays it. Groups recurse (reverse order when undoing).
    fn apply_step(&mut self, step: &Step, redo: bool) {
        match step {
            Step::Insert { pos, bytes } => {
                if redo {
                    self.apply_insert(*pos, bytes, None, false);
                } else {
                    self.apply_delete(*pos, *pos + bytes.len(), false);
                }
            }
            Step::Delete { pos, bytes, styles } => {
                if redo {
                    self.apply_delete(*pos, *pos + bytes.len(), false);
                } else {
                    self.apply_insert(*pos, bytes, Some(styles), false);
                }
            }
            Step::Group(inner) => {
                if redo {
                    for s in inner {
                        self.apply_step(s, true);
                    }
                } else {
                    for s in inner.iter().rev() {
                        self.apply_step(s, false);
                    }
                }
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    pub fn is_modified(&self) -> bool {
        self.undo.is_modified()
    }

    pub fn set_save_point(&mut self) {
        self.undo.set_save_point();
    }

    pub fn set_undo_collection(&mut self, collect: bool) {
        self.undo.set_collecting(collect);
    }

    pub fn is_collecting_undo(&self) -> bool {
        self.undo.is_collecting()
    }

    pub fn begin_undo_action(&mut self) {
        self.undo.begin_group();
    }

    pub fn end_undo_action(&mut self) {
        self.undo.end_group();
    }

    pub fn empty_undo_buffer(&mut self) {
        self.undo.clear();
    }

    // ------------------------------------------------------------------
    // Whole-document operations
    // ------------------------------------------------------------------

    /// Replaces all text with `text` as one undoable step.
    pub fn set_text(&mut self, text: &str) -> Result<(), Error> {
        self.check_editable()?;
        self.begin_undo_action();
        let old_len = self.len();
        if old_len > 0 {
            self.apply_delete(0, old_len, true);
        }
        self.apply_insert(0, text.as_bytes(), None, true);
        self.end_undo_action();
        Ok(())
    }

    /// Removes all text and resets styling and undo history.
    pub fn clear_all(&mut self) {
        let len = self.len();
        if len > 0 {
            self.text.remove(0..len);
            self.styles.remove(0..len);
        }
        self.line_starts = vec![0];
        self.styling_pos = 0;
        self.end_styled = 0;
        self.undo.clear();
    }

    /// Converts every line terminator to the document's EOL mode
    /// (`SCI_CONVERTEOLS`).
    pub fn convert_eols(&mut self, mode: EolMode) -> Result<(), Error> {
        self.check_editable()?;
        let bytes = self.text.slice_copy(0..self.len());
        if !bytes.iter().any(|&b| b == b'\r' || b == b'\n') {
            self.eol_mode = mode;
            return Ok(());
        }
        // Parse line structure, then re-emit with the requested terminator.
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'\r' {
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                out.extend_from_slice(mode.bytes());
            } else if b == b'\n' {
                out.extend_from_slice(mode.bytes());
            } else {
                out.push(b);
            }
            i += 1;
        }
        self.begin_undo_action();
        let old_len = self.len();
        if old_len > 0 {
            self.apply_delete(0, old_len, true);
        }
        self.apply_insert(0, &out, None, true);
        self.end_undo_action();
        self.eol_mode = mode;
        Ok(())
    }
}
