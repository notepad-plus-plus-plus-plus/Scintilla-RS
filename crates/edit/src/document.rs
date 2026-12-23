//! UTF-8 document storage with line indexing, styling, and undo.
//!
//! Text bytes and style bytes are stored in parallel gap buffers, mirroring
//! the architecture of the upstream editing component. Positions are byte
//! offsets; positions may only start or end edits on UTF-8 character
//! boundaries.

use crate::change_history::ChangeHistory;
use crate::charclass::{CLASS_PUNCTUATION, CLASS_SPACE, CLASS_WORD, CharClassify};
use crate::decorations::Decorations;
use crate::gapvec::GapVec;
use crate::notification::{Modification, modification_flags};
use crate::perline::Annotations;
use crate::perline::{
    FOLD_LEVEL_BASE, FoldExpanded, FoldLevels, LineMarkers, LineStates, is_subordinate,
    level_is_header, level_is_whitespace, level_number,
};
use crate::runstyles::FillResult;
use crate::undo::{RecordOutcome, Step, UndoStack};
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

/// Counts the line slots removed by deleting `bytes` at `start`, mirroring
/// the upstream `CellBuffer::DeleteChars` line bookkeeping: one slot per
/// terminator sequence fully inside the range, the skip when a deleted
/// `\r` is followed by a surviving `\n` (half of a CRLF pair), the
/// ignoreNL skip when the range begins by deleting the `\n` of a pair,
/// and the fixup when the deletion fuses a surviving `\r` directly
/// before the range with a surviving `\n` directly after it.
///
/// `start_at_line_start` says the range begins exactly at a line start;
/// the anchor selects the line that merges away: the deleted-from line
/// itself for whole-line ranges (upstream `RemoveLine` keeps its marker
/// merge-up behaviour pinned in the tests), otherwise the line that
/// started after the first removed terminator sequence. Returns the
/// anchor position and the count.
fn removed_line_slots(
    bytes: &[u8],
    start: usize,
    ch_before: u8,
    ch_after: u8,
    start_at_line_start: bool,
) -> (usize, usize) {
    let mut count = 0usize;
    let mut first_anchor: Option<usize> = None;
    let mut anchor = |pos: usize| {
        if first_anchor.is_none() {
            first_anchor = Some(pos);
        }
    };
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                // Upstream skips the removal when the deleted `\r` is
                // followed by a surviving `\n` (half of a CRLF pair).
                let partner = if i + 1 < bytes.len() {
                    Some(bytes[i + 1])
                } else {
                    Some(ch_after)
                };
                if partner != Some(b'\n') {
                    count += 1;
                    anchor(if start_at_line_start {
                        start + i
                    } else {
                        start + i + 1
                    });
                }
            }
            b'\n' => {
                // Upstream ignoreNL: a leading `\n` whose preceding byte is
                // the `\r` of a pair is not a removal on its own.
                if !(i == 0 && ch_before == b'\r') {
                    count += 1;
                    // Mid-line ranges merge away the line that starts after
                    // the terminator (a pair's LF ends there too).
                    anchor(if start_at_line_start {
                        start + i
                    } else {
                        start + i + 1
                    });
                }
            }
            _ => {}
        }
        i += 1;
    }
    // Upstream fixup: a surviving `\r` directly before the range and a
    // surviving `\n` directly after it fuse into one CRLF pair when the
    // range between them disappears, so the line that began at the seam
    // merges into the pair. When the range begins by deleting the `\n`
    // of the `\r`'s own pair (the ignoreNL case), it is the pair's old
    // start at `start + 1` that merges instead.
    if ch_before == b'\r' && ch_after == b'\n' {
        let fusion_pos = if bytes.first() == Some(&b'\n') {
            start + 1
        } else {
            start
        };
        count += 1;
        if first_anchor.is_none_or(|t| fusion_pos < t) {
            first_anchor = Some(fusion_pos);
        }
    }
    match first_anchor {
        Some(pos) => (pos, count),
        None => (0, 0),
    }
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
    /// Not-yet-drained modification notifications.
    pending: Vec<Modification>,
    /// Indicator decorations (upstream `decorationList`).
    decorations: Decorations,
    /// Line annotations (upstream `LineAnnotation`).
    annotations: Annotations,
    eol_annotations: crate::perline::EolAnnotations,
    hidden_lines: std::collections::BTreeSet<usize>,
    margin_text: crate::margin_text::MarginTextStore,
    /// `SCI_SETCODEPAGE` value (upstream `dbcsCodePage`): the engine
    /// stores validated UTF-8, so 0 and `SC_CP_UTF8` are meaningful and
    /// everything else is rejected at the message layer.
    code_page: i32,
    /// Annotation display policy (upstream `AnnotationVisible`).
    annotation_visible: i32,
    /// Hidden-line touch events queued for the host (`SCN_NEEDSHOWN`).
    pending_need_shown: Vec<(usize, usize)>,
    /// Per-line metadata: markers, fold levels, line states, expansion.
    markers: LineMarkers,
    fold_levels: FoldLevels,
    line_states: LineStates,
    fold_expanded: FoldExpanded,
    eol_mode: EolMode,
    /// `SCI_SETLINEENDTYPESALLOWED` bits (stored; Unicode line ends are
    /// not supported by this UTF-8 engine).
    line_end_types_allowed: u32,
    /// Per-position change history (upstream `ChangeHistory`), tracked only
    /// while enabled.
    change_history: ChangeHistory,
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
            code_page: crate::dbcs::CP_UTF8,
            styles: GapVec::new(),
            line_starts: vec![0],
            pending: Vec::new(),
            decorations: Decorations::new(),
            annotations: Annotations::new(),
            eol_annotations: crate::perline::EolAnnotations::new(),
            hidden_lines: std::collections::BTreeSet::new(),
            margin_text: crate::margin_text::MarginTextStore::default(),
            annotation_visible: 0,
            markers: LineMarkers::new(),
            fold_levels: FoldLevels::new(),
            line_states: LineStates::new(),
            fold_expanded: FoldExpanded::new(),
            pending_need_shown: Vec::new(),
            eol_mode: EolMode::default(),
            line_end_types_allowed: 0,
            change_history: ChangeHistory::default(),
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
    /// Snaps `pos` down to the nearest character boundary.
    fn char_floor(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.len());
        while pos > 0 && !self.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }

    /// Snaps `pos` up to the nearest character boundary.
    fn char_ceil(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.len());
        while pos < self.len() && !self.is_char_boundary(pos) {
            pos += 1;
        }
        pos
    }

    /// The byte width of the character at `pos`.
    fn char_width_at(&self, pos: usize) -> usize {
        let mut end = pos + 1;
        while end < self.len() && !self.is_char_boundary(end) {
            end += 1;
        }
        end - pos
    }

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
    /// The document's code page (upstream `Document::dbcsCodePage`).
    pub fn code_page(&self) -> i32 {
        self.code_page
    }

    /// Sets the code page when the value is 0, `SC_CP_UTF8`, or a
    /// known DBCS page (upstream accepts what its tables cover and
    /// returns false otherwise; the engine is UTF-8-only, so only the
    /// UTF-8 and 8-bit-Latin values are accepted).
    pub fn set_code_page(&mut self, code_page: i32) -> bool {
        match code_page {
            0 | crate::dbcs::CP_UTF8 => {
                self.code_page = code_page;
                true
            }
            _ => false,
        }
    }

    pub fn byte_at(&self, pos: usize) -> u8 {
        self.text.get(pos).unwrap_or(0)
    }

    /// The byte at `pos`, or `None` past the end — the UTF-8 decoder
    /// uses the difference to detect truncated sequences.
    pub fn byte_at_opt(&self, pos: usize) -> Option<u8> {
        if pos < self.text.len() {
            self.text.get(pos)
        } else {
            None
        }
    }

    /// Style byte at `pos`, or `0` past the end (`SCI_GETSTYLEAT`).
    pub fn style_at(&self, pos: usize) -> u8 {
        self.styles.get(pos).unwrap_or(0)
    }

    /// Sets the style byte at `pos` (used by lexer instances during
    /// `Lex`; the position must be inside the document).
    pub fn set_style_at(&mut self, pos: usize, style: u8) {
        if pos < self.len() {
            self.styles.fill(pos..pos + 1, style);
        }
    }

    /// Upstream `Document::MovePositionOutsideChar`: snap `pos` off
    /// the middle of a multi-byte character (forward with the CRLF
    /// fusing check, backward without it here — the callers pass the
    /// direction they need through `forward`).
    pub fn move_position_outside_char(&self, pos: usize, forward: bool) -> usize {
        let len = self.len();
        if len == 0 {
            return 0;
        }
        // A window that covers any 4-byte character around pos.
        let start = pos.saturating_sub(crate::dbcs::UTF8_MAX_BYTES);
        let end = (pos + crate::dbcs::UTF8_MAX_BYTES + 1).min(len);
        let bytes = self.text.slice_copy(start..end);
        let snapped =
            crate::dbcs::move_position_outside_char(&bytes, pos.min(len) - start, forward, false);
        (snapped + start).min(len)
    }

    /// The bytes of `[start, start + len)` (clamped to the document);
    /// lexer instances read their input through this.
    pub fn bytes_range(&self, start: usize, len: usize) -> Vec<u8> {
        let end = (start + len).min(self.len());
        if start >= end {
            return Vec::new();
        }
        self.text.slice_copy(start..end)
    }

    /// Borrow the document bytes from `from` to the end contiguously,
    /// moving the internal gap to `from` (no copy).
    pub fn bytes_from(&mut self, from: usize) -> &[u8] {
        self.text.slice_from(from)
    }

    /// Borrow the document bytes from the start to `to` contiguously,
    /// moving the internal gap to `to` (no copy).
    pub fn bytes_to(&mut self, to: usize) -> &[u8] {
        self.text.slice_to(to)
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
    /// `SCI_ALLOCATE` / upstream `Document::Allocate`: reserve line-start
    /// capacity for a document of `bytes` (an estimate — one line per
    /// 64 bytes, upstream keeps at least one).
    pub fn allocate(&mut self, bytes: usize) {
        let estimated_lines = (bytes / 64).max(1);
        self.line_starts.reserve(estimated_lines);
    }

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

    /// Previous character-boundary position before `pos` (upstream
    /// `Document::NextPosition(pos, -1)`): step back one byte; a trail
    /// byte inside a good UTF-8 sequence snaps back to the sequence
    /// start, an isolated trail byte is its own single character.
    pub fn position_before(&self, pos: usize) -> usize {
        // Upstream `NextPosition(pos, -1)`: positions at or beyond the
        // length return the length without stepping (the early
        // range check fires before the decrement); 0 stays 0.
        if pos == 0 {
            return 0;
        }
        if pos.saturating_sub(1) >= self.len() {
            return self.len();
        }
        let mut pos = pos - 1;
        if self.code_page != 0 {
            let ch = self.byte_at(pos);
            if crate::dbcs::is_trail_pub(ch) {
                // The window must span the whole candidate character:
                // back to the possible lead, forward through the
                // lead's trail bytes (upstream examines
                // `start + width` bytes from the buffer).
                let start_window = pos.saturating_sub(crate::dbcs::UTF8_MAX_BYTES);
                let end_window = (pos + crate::dbcs::UTF8_MAX_BYTES).min(self.len());
                let bytes = self.text.slice_copy(start_window..end_window);
                if let Some((start, _)) = crate::dbcs::in_good_utf8_pub(&bytes, pos - start_window)
                {
                    pos = start_window + start;
                }
                // Else invalid UTF-8: the isolated trail byte at
                // `pos` is a single character; position stays.
            }
        }
        pos
    }

    /// Next character-boundary position after `pos` (upstream
    /// `Document::NextPosition(pos, +1)`): ASCII and invalid lead
    /// bytes advance 1; a well-formed multi-byte character advances
    /// its full width.
    pub fn position_after(&self, pos: usize) -> usize {
        let len = self.len();
        if pos >= len {
            return len;
        }
        if pos.saturating_add(1) >= len {
            return len;
        }
        if self.code_page != 0 {
            let lead = self.byte_at(pos);
            if crate::dbcs::is_lead_pub(lead) {
                // Copy the candidate character (at most 4 bytes plus
                // slack) and classify.
                let window_end = (pos + 4).min(len);
                let bytes = self.text.slice_copy(pos..window_end);
                let (width, valid) = crate::dbcs::classify_pub(&bytes);
                if valid {
                    return pos + width;
                }
            }
        }
        pos + 1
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

    /// Mutation without undo recording or notification emission; the undo
    /// and redo paths use it while they emit their own `Undo` / `Redo`
    /// flavoured events.
    fn apply_insert_raw(&mut self, pos: usize, bytes: &[u8], styles: Option<&[u8]>) {
        self.text.insert(pos, bytes);
        let style_fill: Vec<u8> = match styles {
            Some(s) => s.to_vec(),
            None => vec![0u8; bytes.len()],
        };
        self.styles.insert(pos, &style_fill);
        self.decorations.insert_space(pos, bytes.len());
        self.update_line_starts_insert(pos, bytes);
        self.adjust_styling_after_insert(pos, bytes.len());
    }

    fn apply_insert(&mut self, pos: usize, bytes: &[u8], styles: Option<&[u8]>, record: bool) {
        if bytes.is_empty() {
            // Upstream skips zero-length edits entirely: no undo step, no
            // events, no change-history entry.
            return;
        }
        let outcome = if record {
            Some(self.undo.record(Step::Insert {
                pos,
                bytes: bytes.to_vec(),
            }))
        } else {
            None
        };
        let start_action = matches!(outcome, Some(RecordOutcome::NewStep));
        let before = modification_flags::BEFORE_INSERT | modification_flags::USER;
        self.pending
            .push(Modification::text_event(before, pos, bytes.len(), 0, bytes));
        if record && self.change_history.is_enabled() {
            self.change_history.insert(pos, bytes.len());
        }
        let prev_lines = self.line_count() as isize;
        self.apply_insert_raw(pos, bytes, styles);
        let mut flags = modification_flags::INSERT_TEXT | modification_flags::USER;
        if start_action {
            flags |= modification_flags::START_ACTION;
        }
        let lines_added = self.line_count() as isize - prev_lines;
        self.pending.push(Modification::text_event(
            flags,
            pos,
            bytes.len(),
            lines_added,
            bytes,
        ));
        // Upstream `NotifyNeedShown`: an edit touching hidden lines asks the
        // container to reveal them. Without allocated fold levels or
        // explicitly hidden lines nothing can be hidden, so the per-line
        // visibility scan is skipped — a bulk insert into a document that
        // never folded must not walk its lines.
        if self.fold_levels.is_tracked() || !self.hidden_lines.is_empty() {
            let end = pos + bytes.len();
            let first_line = self.line_from_position(pos);
            let last_line = self.line_from_position(end.min(self.len()));
            let hidden: Vec<usize> = (first_line..=last_line)
                .filter(|line| !self.line_visible(*line))
                .collect();
            if let Some(first) = hidden.first() {
                self.pending_need_shown.push((*first, hidden.len()));
            }
        }
    }

    pub fn apply_delete_raw(&mut self, start: usize, end: usize) {
        let removed_bytes = self.text.slice_copy(start..end);
        // Line-structure bookkeeping runs on the original text: it needs the
        // terminator that follows the range and the byte before it.
        let ch_before = if start > 0 {
            self.byte_at(start - 1)
        } else {
            0
        };
        let ch_after = self.byte_at(end);
        let starts_on_line = self.line_starts.binary_search(&start).is_ok();
        let removal =
            removed_line_slots(&removed_bytes, start, ch_before, ch_after, starts_on_line);
        // The first removed slot is the line containing the first removed
        // terminator.
        let removal = match removal {
            (pos, count) if count > 0 => (self.line_from_position(pos), count),
            _ => (0, 0),
        };
        self.text.remove(start..end);
        self.styles.remove(start..end);
        self.decorations.delete_range(start, end - start);
        self.update_line_starts_delete(start, end, removal);
        self.adjust_styling_after_delete(start, end);
    }

    fn apply_delete(&mut self, start: usize, end: usize, record: bool) {
        if start >= end {
            // Upstream skips zero-length deletions entirely.
            return;
        }
        let removed = Removed {
            bytes: self.text.slice_copy(start..end),
            styles: self.styles.slice_copy(start..end),
        };
        // Line-structure bookkeeping runs on the original text: it needs the
        // terminator that follows the range and the byte before it.
        let ch_before = if start > 0 {
            self.byte_at(start - 1)
        } else {
            0
        };
        let ch_after = self.byte_at(end);
        let starts_on_line = self.line_starts.binary_search(&start).is_ok();
        let removal =
            removed_line_slots(&removed.bytes, start, ch_before, ch_after, starts_on_line);
        // The first removed slot is the line containing the first removed
        // terminator.
        let removal = match removal {
            (pos, count) if count > 0 => (self.line_from_position(pos), count),
            _ => (0, 0),
        };
        let outcome = if record {
            Some(self.undo.record(Step::Delete {
                pos: start,
                bytes: removed.bytes.clone(),
                styles: removed.styles.clone(),
            }))
        } else {
            None
        };
        let start_action = matches!(outcome, Some(RecordOutcome::NewStep));
        let before = modification_flags::BEFORE_DELETE | modification_flags::USER;
        self.pending
            .push(Modification::text_event(before, start, end - start, 0, &[]));
        let history_saved: Vec<i32> = if record && self.change_history.is_enabled() {
            (start..end)
                .map(|p| self.change_history.edition_at(p))
                .collect()
        } else {
            Vec::new()
        };
        let prev_lines = self.line_count() as isize;
        self.text.remove(start..end);
        self.styles.remove(start..end);
        self.decorations.delete_range(start, end - start);
        self.update_line_starts_delete(start, end, removal);
        self.adjust_styling_after_delete(start, end);
        if record && self.change_history.is_enabled() {
            self.change_history
                .delete(start, end - start, history_saved);
        }
        let mut flags = modification_flags::DELETE_TEXT | modification_flags::USER;
        if start_action {
            flags |= modification_flags::START_ACTION;
        }
        let lines_added = self.line_count() as isize - prev_lines;
        self.pending.push(Modification::text_event(
            flags,
            start,
            end - start,
            lines_added,
            &removed.bytes,
        ));
    }

    // ------------------------------------------------------------------
    // Line index maintenance
    // ------------------------------------------------------------------

    fn update_line_starts_insert(&mut self, pos: usize, bytes: &[u8]) {
        // Runs after the text is in place, so the byte before the seam is
        // unchanged and the byte that was at `pos` has moved to
        // `pos + bytes.len()`.
        let ch_before = if pos > 0 { self.byte_at(pos - 1) } else { 0 };
        let ch_at = self.byte_at(pos + bytes.len());
        // Upstream seam fixup: inserting inside a CRLF pair without a
        // leading `\n` re-pairing it leaves the `\r` a lone terminator,
        // so the pair's line splits and a new start appears at `pos`.
        let split_pair = ch_before == b'\r' && ch_at == b'\n' && bytes.first() != Some(&b'\n');
        // Upstream merge: a lone `\r` directly before the seam pairs with
        // a leading `\n` in the inserted bytes (upstream SetLineStart);
        // the line that began at `pos` then begins after the inserted
        // `\n` instead, with no line-count change.
        let merge_pair = ch_before == b'\r' && ch_at != b'\n' && bytes.first() == Some(&b'\n');
        let mut new_starts: Vec<usize> = Vec::new();
        if split_pair {
            new_starts.push(pos);
        }
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'\n' || b == b'\r' {
                if merge_pair && idx == 0 {
                    // The leading `\n` only pairs the preceding `\r`;
                    // it moves the stale start at `pos` (fixed below).
                    continue;
                }
                // A `\r` pairs forward when followed by an `\n` inside the
                // inserted bytes or by the surviving `\n` at the far seam;
                // a CRLF pair contributes one line start (at the LF).
                let pairs_forward = b == b'\r'
                    && (bytes.get(idx + 1) == Some(&b'\n')
                        || (idx + 1 == bytes.len() && ch_at == b'\n'));
                if !pairs_forward {
                    new_starts.push(pos + idx + 1);
                }
            }
        }
        let i0 = self.line_starts.partition_point(|&s| s <= pos);
        let inherit_line = self.line_from_position(pos);
        // New lines inherit the metadata of the line they were split from.
        self.markers.insert_lines(i0, new_starts.len());
        self.fold_levels
            .insert_lines(i0, new_starts.len(), inherit_line);
        self.line_states
            .insert_lines(i0, new_starts.len(), inherit_line);
        self.annotations.insert_lines(i0, new_starts.len());
        self.eol_annotations.insert_lines(i0, new_starts.len());
        self.margin_text.insert_lines(i0, new_starts.len());
        self.fold_expanded.insert_lines(i0, new_starts.len());
        self.line_starts.splice(i0..i0, new_starts.iter().copied());
        let shift_from = i0 + new_starts.len();
        for start in &mut self.line_starts[shift_from..] {
            *start += bytes.len();
        }
        if merge_pair {
            // The stale start at `pos` survived the shift untouched (it is
            // at or before `pos`); it now belongs after the inserted `\n`.
            let stale = self.line_starts.partition_point(|&s| s < pos);
            if self.line_starts.get(stale) == Some(&pos) {
                self.line_starts[stale] = pos + 1;
            }
        }
    }

    fn update_line_starts_delete(&mut self, start: usize, end: usize, removal: (usize, usize)) {
        let (first_slot, count) = removal;
        if count > 0 {
            // The slots of the removed lines merge upward or shift, mirroring
            // the upstream RemoveLine behaviour.
            self.markers.remove_lines(first_slot, count);
            self.fold_levels.remove_lines(first_slot, count);
            self.line_states.remove_lines(first_slot, count);
            self.annotations.remove_lines(first_slot, count);
            self.eol_annotations.remove_lines(first_slot, count);
            self.margin_text.delete_lines(first_slot, count);
            self.fold_expanded.remove_lines(first_slot, count);
            self.line_starts.drain(first_slot..first_slot + count);
        }
        // Surviving entries map like the upstream line-start partition:
        // entries at or before `start` stay, entries at or after `end` shift
        // by the deleted length, and an entry inside the deleted range (the
        // last line start when everything is deleted) collapses to `start`.
        let delta = end - start;
        let i0 = self.line_starts.partition_point(|&s| s <= start);
        for s in &mut self.line_starts[i0..] {
            *s = if *s >= end { *s - delta } else { start };
        }
        if let Some(first) = self.line_starts.first_mut() {
            *first = 0;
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
    /// `SCI_SETSTYLINGEX`: applies a byte-per-position style buffer from
    /// the current styling position (upstream `Document::SetStyles`).
    pub fn set_styling_ex(&mut self, styles: &[u8]) {
        let length = styles
            .len()
            .min(self.len().saturating_sub(self.styling_pos));
        for &style in styles.iter().take(length) {
            self.set_styling(1, style);
        }
    }

    /// `SCI_SETLINEENDTYPESALLOWED` (stored; only UTF-8 here, so no
    /// line-end conversions happen).
    pub fn set_line_end_types_allowed(&mut self, types: u32) {
        self.line_end_types_allowed = types;
    }

    /// `SCI_GETLINEENDTYPESACTIVE`: the line-end types currently
    /// recognised in the document (the allowed set is stored; a pure
    /// UTF-8 document reports it straight back).
    pub fn line_end_types_active(&self) -> u32 {
        self.line_end_types_allowed
    }

    /// `SCI_GETLINEENDTYPESALLOWED`.
    pub fn line_end_types_allowed(&self) -> u32 {
        self.line_end_types_allowed
    }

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

    /// Marks the document modified at `pos` (upstream
    /// `Document::ModifiedAt`): the styled-to position moves back to
    /// `pos` so styling restarts from there. Lexers return the first
    /// position their styling becomes invalid from
    /// (`WordListSet`/`PropertySet`); upstream `LexState` feeds that
    /// value to this method.
    pub fn modified_at(&mut self, pos: usize) {
        self.end_styled = self.end_styled.min(pos);
    }

    // ------------------------------------------------------------------
    // Undo
    // ------------------------------------------------------------------

    /// `SCI_GETUNDOSEQUENCE`: the open undo group nesting depth.
    pub fn undo_sequence_depth(&self) -> isize {
        self.undo.sequence_depth()
    }

    /// `SCI_GETUNDOACTIONS`: the number of recorded actions.
    pub fn undo_action_count(&self) -> isize {
        self.undo.action_count()
    }

    /// `SCI_GETUNDOACTIONTYPE` with `coalesceFlag`.
    pub fn undo_action_type(&self, action: isize) -> isize {
        self.undo.action_type(action)
    }

    /// `SCI_GETUNDOACTIONPOSITION`.
    pub fn undo_action_position(&self, action: isize) -> isize {
        self.undo.action_position(action)
    }

    /// `SCI_GETUNDOACTIONTEXT`.
    pub fn undo_action_text(&self, action: isize) -> Option<&[u8]> {
        self.undo.action_text(action)
    }

    /// `SCI_PUSHUNDOACTIONTYPE`.
    pub fn push_undo_action(&mut self, atype: u32, pos: usize) {
        self.undo.push_container_action(
            (atype & crate::undo::BYTE_MASK) as u8,
            atype & crate::undo::COALESCE_FLAG != 0,
            pos,
        );
    }

    /// `SCI_CHANGELASTUNDOACTIONTEXT`.
    pub fn change_last_undo_action_text(&mut self, bytes: &[u8]) -> bool {
        self.undo.set_last_container_text(bytes)
    }

    /// `SCI_SETUNDOCURRENT`: rewinds the history to `action` — the redo
    /// steps after it are dropped, and the save point is clamped.
    pub fn set_undo_current(&mut self, action: isize) {
        self.undo.set_current(action);
    }

    /// `SCI_GETUNDOCURRENT`: the current action index.
    pub fn undo_current(&self) -> isize {
        self.undo.current_index()
    }

    /// `SCI_SETUNDOSAVEPOINT` / `SCI_GETUNDOSAVEPOINT`.
    pub fn set_undo_save_point_action(&mut self, action: isize) {
        self.undo.set_save_point_action(action)
    }

    pub fn undo_save_point_action(&self) -> isize {
        self.undo.save_point_action()
    }

    /// `SCI_SETUNDODETACH` / `SCI_GETUNDODETACH`.
    pub fn set_undo_detach(&mut self, action: isize) {
        self.undo.set_detach(action)
    }

    pub fn undo_detach(&self) -> isize {
        self.undo.detach()
    }

    /// `SCI_SETUNDOTENTATIVE` / `SCI_GETUNDOTENTATIVE`.
    pub fn set_undo_tentative(&mut self, action: isize) {
        self.undo.set_tentative(action)
    }

    pub fn undo_tentative(&self) -> isize {
        self.undo.tentative()
    }

    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.undo().cloned() else {
            return false;
        };
        // Undoing an insert removes the text; undoing a delete restores it.
        let steps: Vec<Step> = match &step {
            Step::Group(inner) => inner.iter().rev().cloned().collect(),
            s => vec![s.clone()],
        };
        let steps_len = steps.len();
        let mut multi_line = false;
        for (i, st) in steps.iter().enumerate() {
            let is_last = i + 1 == steps_len;
            match st {
                Step::Insert { pos, bytes } => {
                    self.pending.push(Modification::text_event(
                        modification_flags::BEFORE_INSERT | modification_flags::UNDO,
                        *pos,
                        bytes.len(),
                        0,
                        bytes,
                    ));
                    let prev_lines = self.line_count() as isize;
                    self.apply_delete_raw(*pos, *pos + bytes.len());
                    self.change_history.undo_insert(*pos, bytes.len());
                    self.emit_undo_redo_step(
                        modification_flags::UNDO,
                        modification_flags::DELETE_TEXT,
                        *pos,
                        bytes.len(),
                        prev_lines,
                        Some(bytes.clone()),
                        *pos as isize,
                        is_last,
                        steps_len,
                        &mut multi_line,
                    );
                }
                Step::Delete { pos, bytes, styles } => {
                    self.pending.push(Modification::text_event(
                        modification_flags::BEFORE_INSERT | modification_flags::UNDO,
                        *pos,
                        bytes.len(),
                        0,
                        bytes,
                    ));
                    self.change_history.undo_delete(*pos, bytes.len());
                    let prev_lines = self.line_count() as isize;
                    self.apply_insert_raw(*pos, bytes, Some(styles));
                    self.emit_undo_redo_step(
                        modification_flags::UNDO,
                        modification_flags::INSERT_TEXT,
                        *pos,
                        bytes.len(),
                        prev_lines,
                        Some(bytes.clone()),
                        (*pos + bytes.len()) as isize,
                        is_last,
                        steps_len,
                        &mut multi_line,
                    );
                }
                Step::Group(_) => unreachable!("groups are flattened when recorded"),
                Step::Container { .. } => {
                    // Container actions carry no text; they only mark the
                    // host's position in the action sequence.
                }
            }
        }
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(step) = self.undo.redo().cloned() else {
            return false;
        };
        let steps: Vec<Step> = match &step {
            Step::Group(inner) => inner.clone(),
            s => vec![s.clone()],
        };
        let steps_len = steps.len();
        let mut multi_line = false;
        for (i, st) in steps.iter().enumerate() {
            let is_last = i + 1 == steps_len;
            match st {
                Step::Insert { pos, bytes } => {
                    self.pending.push(Modification::text_event(
                        modification_flags::BEFORE_INSERT | modification_flags::REDO,
                        *pos,
                        bytes.len(),
                        0,
                        bytes,
                    ));
                    self.change_history.redo_insert(*pos, bytes.len());
                    let prev_lines = self.line_count() as isize;
                    self.apply_insert_raw(*pos, bytes, None);
                    self.emit_undo_redo_step(
                        modification_flags::REDO,
                        modification_flags::INSERT_TEXT,
                        *pos,
                        bytes.len(),
                        prev_lines,
                        Some(bytes.clone()),
                        (*pos + bytes.len()) as isize,
                        is_last,
                        steps_len,
                        &mut multi_line,
                    );
                }
                Step::Delete { pos, bytes, .. } => {
                    self.pending.push(Modification::text_event(
                        modification_flags::BEFORE_DELETE | modification_flags::REDO,
                        *pos,
                        bytes.len(),
                        0,
                        bytes,
                    ));
                    let history_saved: Vec<i32> = if self.change_history.is_enabled() {
                        (*pos..*pos + bytes.len())
                            .map(|p| self.change_history.edition_at(p))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let prev_lines = self.line_count() as isize;
                    self.apply_delete_raw(*pos, *pos + bytes.len());
                    self.change_history
                        .redo_delete(*pos, bytes.len(), history_saved);
                    self.emit_undo_redo_step(
                        modification_flags::REDO,
                        modification_flags::DELETE_TEXT,
                        *pos,
                        bytes.len(),
                        prev_lines,
                        Some(bytes.clone()),
                        *pos as isize,
                        is_last,
                        steps_len,
                        &mut multi_line,
                    );
                }
                Step::Group(_) => unreachable!("groups are flattened when recorded"),
                Step::Container { .. } => {
                    // Container actions carry no text; they only mark the
                    // host's position in the action sequence.
                }
            }
        }
        true
    }

    /// Emits the after-event of one undo/redo step with the upstream flag
    /// combination (`MultiStepUndoRedo`, `LastStepInUndoRedo`,
    /// `MultilineUndoRedo`).
    #[allow(clippy::too_many_arguments)]
    fn emit_undo_redo_step(
        &mut self,
        step_flag: u32,
        text_flag: u32,
        position: usize,
        length: usize,
        prev_lines: isize,
        text: Option<Vec<u8>>,
        new_position: isize,
        is_last: bool,
        steps_len: usize,
        multi_line: &mut bool,
    ) {
        let lines_added = self.line_count() as isize - prev_lines;
        if lines_added != 0 {
            *multi_line = true;
        }
        let mut flags = step_flag | text_flag;
        if steps_len > 1 {
            flags |= modification_flags::MULTI_STEP_UNDO_REDO;
        }
        if is_last {
            flags |= modification_flags::LAST_STEP_IN_UNDO_REDO;
            if *multi_line {
                flags |= modification_flags::MULTILINE_UNDO_REDO;
            }
        }
        let mut event = Modification::text_event(
            flags,
            position,
            length,
            lines_added,
            &text.unwrap_or_default(),
        );
        event.new_position = new_position;
        self.pending.push(event);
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

    /// Upstream `CellBuffer::ChangeHistorySet`: disabling destroys the
    /// history, enabling starts it empty.
    pub fn set_change_history_enabled(&mut self, enabled: bool) {
        self.change_history.set_enabled(enabled, self.len());
    }

    pub fn change_history_enabled(&self) -> bool {
        self.change_history.is_enabled()
    }

    /// The change-history marker bits for one line (upstream `GetMark` with
    /// `includeChangeHistory`): insert editions over the line plus deletion
    /// flags up to the line end, shifted to the history marker numbers.
    pub fn change_history_marks(&self, line: usize) -> u32 {
        use crate::change_history::{CHANGE_ORIGINAL, MARKER_HISTORY_BASE, bit_for};
        if !self.change_history.is_enabled() || line >= self.line_count() {
            return 0;
        }
        let start = self.line_start(line).unwrap_or(0);
        let next = self.line_start(line + 1).unwrap_or(self.len());
        let mut marks = 0u32;
        let mut position = start;
        while position < next {
            let edition = self.change_history.edition_at(position);
            if edition > CHANGE_ORIGINAL {
                marks |= bit_for(edition);
            }
            position = self.change_history.edition_end_run(position);
        }
        let line_end = self.line_end_position(line).unwrap_or(start);
        let mut position = start;
        while position <= line_end {
            marks |= self.change_history.edition_deletes_at(position);
            position = self.change_history.edition_next_delete(position);
        }
        marks << MARKER_HISTORY_BASE
    }

    pub fn set_save_point(&mut self) {
        self.undo.set_save_point();
        self.change_history.set_save_point();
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
    // Markers
    // ------------------------------------------------------------------

    /// Adds `marker_num` to `line`, returning a new sequential handle
    /// (`SCI_MARKERADD`). Marker numbers above `MARKER_MAX` are rejected.
    pub fn add_mark(&mut self, line: usize, marker_num: u8) -> Option<i32> {
        if line >= self.line_count() {
            return None;
        }
        let handle = self.markers.add_mark(line, marker_num);
        if handle.is_some() {
            self.emit_line_event(modification_flags::CHANGE_MARKER, line);
        }
        handle
    }

    /// Removes one marker `marker_num` from `line`; `-1` clears the line
    /// (`SCI_MARKERDELETE`).
    pub fn delete_mark(&mut self, line: usize, marker_num: i32) -> bool {
        self.markers.delete_mark(line, marker_num)
    }

    /// Removes all markers with `marker_num` everywhere; `-1` removes every
    /// marker (`SCI_MARKERDELETEALL`).
    pub fn delete_all_marks(&mut self, marker_num: i32) -> bool {
        let changed = self.markers.delete_all_marks(marker_num);
        if changed {
            // Upstream reports the sweep with line = -1.
            let mut event = Modification::new(modification_flags::CHANGE_MARKER);
            event.line = -1;
            self.pending.push(event);
        }
        changed
    }

    /// Bit set of markers on `line` (`SCI_MARKERGET`).
    pub fn mark_value(&self, line: usize) -> i32 {
        self.markers.mark_value(line)
    }

    /// First line at or after `line_start` with a marker in `mask`
    /// (`SCI_MARKERNEXT`).
    pub fn marker_next(&self, line_start: usize, mask: i32) -> Option<usize> {
        self.markers.marker_next(line_start, mask)
    }

    /// Last line at or before `line` with a marker in `mask`
    /// (`SCI_MARKERPREVIOUS`).
    pub fn marker_previous(&self, line: usize, mask: i32) -> Option<usize> {
        self.markers.marker_previous(line, mask)
    }

    /// The line carrying `handle` (`SCI_MARKERLINEFROMHANDLE`).
    pub fn line_from_handle(&self, handle: i32) -> Option<usize> {
        self.markers.line_from_handle(handle)
    }

    /// Deletes the marker with `handle` (`SCI_MARKERDELETEHANDLE`).
    pub fn delete_mark_from_handle(&mut self, handle: i32) -> bool {
        self.markers.delete_mark_from_handle(handle)
    }

    /// The `which`-th handle on `line` (`SCI_MARKERHANDLEFROMLINE`).
    pub fn handle_from_line(&self, line: usize, which: usize) -> Option<i32> {
        self.markers.handle_from_line(line, which)
    }

    /// The `which`-th marker number on `line` (`SCI_MARKERNUMBERFROMLINE`).
    pub fn number_from_line(&self, line: usize, which: usize) -> Option<u8> {
        self.markers.number_from_line(line, which)
    }

    // ------------------------------------------------------------------
    // Folding and line state
    // ------------------------------------------------------------------

    /// Upstream `NextTab`: the column after the next tab stop.
    pub fn next_tab(column: isize, tab_size: isize) -> isize {
        ((column / tab_size) + 1) * tab_size
    }

    /// Upstream `PreviousTab`: the column of the previous tab stop.
    pub fn previous_tab(column: isize, tab_size: isize) -> isize {
        if column > 0 {
            ((column - 1) / tab_size) * tab_size
        } else {
            0
        }
    }

    /// Upstream `CreateIndentation`: tabs while `indent` fits and the host
    /// allows tabs, then the remaining spaces.
    pub fn create_indentation(indent: isize, tab_size: usize, insert_spaces: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut rest = indent.max(0);
        if !insert_spaces {
            while rest >= tab_size as isize {
                out.push(b'\t');
                rest -= tab_size as isize;
            }
        }
        while rest > 0 {
            out.push(b' ');
            rest -= 1;
        }
        out
    }

    /// Upstream `Document::GetColumn`: the display column of `pos` within
    /// its line, with tabs advancing to the next tab stop. Byte-level:
    /// every non-tab byte counts as one column (multi-byte sequences count
    /// per byte in this engine).
    pub fn get_column(&self, pos: usize, tab_size: usize) -> isize {
        let pos = pos.min(self.len());
        let line = self.line_from_position(pos);
        let start = self.line_start(line).unwrap_or_default();
        let mut column = 0isize;
        for i in start..pos {
            let ch = self.byte_at(i);
            if ch == b'\t' {
                column = Self::next_tab(column, tab_size as isize);
            } else if ch == b'\n' || ch == b'\r' {
                return column;
            } else {
                column += 1;
            }
        }
        column
    }

    /// Upstream `Document::GetLineIndentation`: the indent width of `line`
    /// in columns (spaces count one, tabs to the next tab stop).
    pub fn line_indentation(&self, line: usize, tab_size: usize) -> isize {
        let mut indent = 0isize;
        let start = self.line_start(line).unwrap_or_default();
        for i in start..self.len() {
            let ch = self.byte_at(i);
            if ch == b' ' {
                indent += 1;
            } else if ch == b'\t' {
                indent = Self::next_tab(indent, tab_size as isize);
            } else {
                return indent;
            }
        }
        indent
    }

    /// Upstream `Document::GetLineIndentPosition`: the first non-space byte
    /// of `line`.
    pub fn line_indent_position(&self, line: usize) -> usize {
        let mut pos = self.line_start(line).unwrap_or_default();
        while pos < self.len() {
            match self.byte_at(pos) {
                b' ' | b'\t' => pos += 1,
                _ => break,
            }
        }
        pos
    }

    /// Upstream `Document::SetLineIndentation`: replaces the leading
    /// whitespace of `line` with the generated indent text, returning the
    /// position after it.
    pub fn set_line_indentation(
        &mut self,
        line: usize,
        indent: isize,
        tab_size: usize,
        use_tabs: bool,
    ) -> Result<usize, Error> {
        let indent_of_line = self.line_indentation(line, tab_size);
        let indent = indent.max(0);
        if indent != indent_of_line {
            let text = Self::create_indentation(indent, tab_size, !use_tabs);
            let line_start = self.line_start(line).unwrap_or_default();
            let indent_pos = self.line_indent_position(line);
            self.begin_undo_action();
            self.replace_range(line_start..indent_pos, "")?;
            self.insert_bytes(line_start, &text)?;
            self.end_undo_action();
            return Ok(line_start + text.len());
        }
        Ok(self.line_indent_position(line))
    }

    /// Upstream `Document::Indent`: indents or dedents each line in
    /// `line_top..=line_bottom` by one indent step.
    pub fn indent_lines(
        &mut self,
        forwards: bool,
        line_bottom: isize,
        line_top: isize,
        tab_size: usize,
        indent_size: usize,
        use_tabs: bool,
    ) -> Result<(), Error> {
        let mut line = line_bottom;
        while line >= line_top {
            let line_u = line.max(0) as usize;
            if line_u < self.line_count() {
                let indent_of_line = self.line_indentation(line_u, tab_size);
                if forwards {
                    if self.line_start(line_u).unwrap_or_default()
                        < self.line_end_position(line_u).unwrap_or_default()
                    {
                        self.set_line_indentation(
                            line_u,
                            indent_of_line + indent_size as isize,
                            tab_size,
                            use_tabs,
                        )?;
                    }
                } else {
                    self.set_line_indentation(
                        line_u,
                        indent_of_line - indent_size as isize,
                        tab_size,
                        use_tabs,
                    )?;
                }
            }
            line -= 1;
        }
        Ok(())
    }

    /// Upstream `Document::FindColumn`: the byte position of `column`
    /// within `line`, expanding tabs.
    pub fn find_column(&self, line: usize, column: isize, tab_size: usize) -> usize {
        let mut position = self.line_start(line).unwrap_or_default();
        // Walk at most to the next line start; the terminator itself stops
        // the walk like upstream `cb.LineEnd`.
        let end = self.line_start(line + 1).unwrap_or(self.len());
        let mut current = 0isize;
        while current < column && position < end {
            let ch = self.byte_at(position);
            if ch == b'\n' || ch == b'\r' {
                return position;
            }
            if ch == b'\t' {
                current = Self::next_tab(current, tab_size as isize);
                if current > column {
                    return position;
                }
                position += 1;
            } else {
                current += 1;
                position += 1;
            }
        }
        position
    }

    /// Upstream `Document::ExtendWordSelect` behind `WordStartPosition` /
    /// `WordEndPosition`: walks from `pos` in `delta` direction while the
    /// character class stays the same, one *character* (UTF-8 sequence)
    /// at a time — upstream `CharacterBefore`/`CharacterAfter`. ASCII
    /// bytes classify through the caller's word table; multi-byte
    /// sequences classify through the Unicode categories (letters,
    /// numbers, and marks are words; separators and controls are space;
    /// punctuation and symbols are punctuation — upstream
    /// `WordCharacterClass` for the UTF-8 code page).
    /// `only_word_characters` (upstream `lParam != 0`) starts from the
    /// word class and stops at the first non-word character.
    pub fn extend_word_select(
        &self,
        mut pos: usize,
        delta: isize,
        only_word_characters: bool,
        word_chars: &[bool; 256],
    ) -> usize {
        // The class of one character starting at byte `at` (upstream
        // `WordCharacterClass`: word / space / punctuation).
        let class_at = |at: usize| -> u8 {
            let b = self.byte_at(at);
            if b < 0x80 {
                if crate::search::is_word_byte(b, word_chars) {
                    2
                } else if b.is_ascii_whitespace() {
                    0
                } else {
                    3
                }
            } else {
                match crate::charcategory::decode_utf8_at(|i| self.byte_at_opt(i), at)
                    .and_then(|(cp, _)| crate::charcategory::word_class(cp))
                {
                    Some(class) => class,
                    // Stray byte: keep the byte-level fallback.
                    None => {
                        if crate::search::is_word_byte(b, word_chars) {
                            2
                        } else {
                            3
                        }
                    }
                }
            }
        };
        // The UTF-8 width of the character ending at `end` (searching
        // back for its lead byte: upstream `CharacterBefore`).
        let width_before = |end: usize| -> usize {
            let mut lead = end - 1;
            let mut steps = 0;
            while lead > 0 && (self.byte_at(lead) & 0xC0) == 0x80 && steps < 3 {
                lead -= 1;
                steps += 1;
            }
            end - lead
        };
        // The UTF-8 width of the character at `at`.
        let width_at = |at: usize| -> usize {
            match crate::charcategory::decode_utf8_at(|i| self.byte_at_opt(i), at) {
                Some((_, width)) => width,
                None => 1,
            }
        };
        const WORD: u8 = 2;
        if delta < 0 {
            let cc_start = if only_word_characters {
                WORD
            } else if pos > 0 {
                class_at(pos - width_before(pos))
            } else {
                WORD
            };
            while pos > 0 {
                let width = width_before(pos);
                if class_at(pos - width) != cc_start {
                    break;
                }
                pos -= width;
            }
        } else {
            let cc_start = if only_word_characters {
                WORD
            } else if pos < self.len() {
                class_at(pos)
            } else {
                WORD
            };
            while pos < self.len() {
                let width = width_at(pos);
                if class_at(pos) != cc_start {
                    break;
                }
                pos += width;
            }
        }
        pos
    }

    /// Upstream `Document::WordCharacterClass` for one byte position:
    /// ASCII through the byte table, multi-byte through the Unicode
    /// categories. Shared by the word-edge checks below.
    fn word_character_class(&self, at: usize, word_chars: &[bool; 256]) -> u8 {
        let b = self.byte_at(at);
        if b < 0x80 {
            if crate::search::is_word_byte(b, word_chars) {
                2
            } else if b.is_ascii_whitespace() {
                0
            } else {
                3
            }
        } else {
            crate::charcategory::decode_utf8_at(|i| self.byte_at_opt(i), at)
                .and_then(|(cp, _)| crate::charcategory::word_class(cp))
                .unwrap_or(3)
        }
    }

    /// Upstream `Document::IsWordStartAt`: the character at `pos` is a
    /// word edge — its class is word/punctuation and differs from the
    /// character before (space at the document start).
    fn is_word_start_at(&self, pos: usize, word_chars: &[bool; 256]) -> bool {
        if pos >= self.len() {
            return false;
        }
        let cc_here = self.word_character_class(pos, word_chars);
        let cc_prev = if pos > 0 {
            let width = self.width_before(pos);
            self.word_character_class(pos - width, word_chars)
        } else {
            0
        };
        is_word_edge(cc_here, cc_prev)
    }

    /// Upstream `Document::IsWordEndAt`: the character before `pos`
    /// is a word/punctuation edge against the character at `pos`
    /// (space at the document end).
    fn is_word_end_at(&self, pos: usize, word_chars: &[bool; 256]) -> bool {
        if pos == 0 || pos > self.len() {
            return false;
        }
        let cc_prev = {
            let width = self.width_before(pos);
            self.word_character_class(pos - width, word_chars)
        };
        let cc_here = if pos < self.len() {
            self.word_character_class(pos, word_chars)
        } else {
            0
        };
        is_word_edge(cc_prev, cc_here)
    }

    /// Upstream `Document::IsWordAt` behind `SCI_ISRANGEWORD`.
    pub fn is_word_at(&self, start: usize, end: usize, word_chars: &[bool; 256]) -> bool {
        start < end
            && self.is_word_start_at(start, word_chars)
            && self.is_word_end_at(end, word_chars)
    }

    // ------------------------------------------------------------------
    // Word movement (upstream `Document::NextWordStart` / `NextWordEnd`
    // / `WordPartLeft` / `WordPartRight` behind the `SCI_WORD*` movement
    // commands): the caret walks whole UTF-8 characters, classified by
    // upstream `WordCharacterClass` — ASCII through the host's byte
    // classifier (which honors `SCI_SETWORDCHARS` and friends),
    // multi-byte through the Unicode categories, so NBSP separates
    // words, an em dash is punctuation, and a Unicode line separator is
    // a terminator run.
    // ------------------------------------------------------------------

    /// Upstream `Document::CharacterAfter`: the character starting at
    /// `pos`, as a code point and byte width. At and past the document
    /// end it is upstream `characterEmpty` — (0, 0).
    fn character_after(&self, pos: usize) -> (u32, usize) {
        match crate::charcategory::decode_utf8_at(|i| self.byte_at_opt(i), pos) {
            Some((ch, width)) => (ch, width),
            None => (0, 0),
        }
    }

    /// Upstream `Document::CharacterBefore`: the character ending at
    /// `pos`, as a code point and byte width ((0, 0) at the start).
    /// Stray continuation bytes keep upstream's one-byte replacement
    /// character.
    fn character_before(&self, pos: usize) -> (u32, usize) {
        if pos == 0 {
            return (0, 0);
        }
        let width = self.width_before(pos);
        let ch = crate::charcategory::decode_utf8_at(|i| self.byte_at_opt(i), pos - width)
            .map(|(ch, _)| ch)
            .unwrap_or(0xFFFD);
        (ch, width)
    }

    /// Upstream `Document::WordCharacterClass` over a decoded
    /// character: ASCII through the host's byte classifier, otherwise
    /// the Unicode categories mapped onto the same class constants.
    fn movement_class(&self, ch: u32, cc: &CharClassify) -> u8 {
        if ch < 0x80 {
            cc.class_of(ch as u8)
        } else {
            crate::charcategory::word_class(ch).unwrap_or(CLASS_PUNCTUATION)
        }
    }

    /// Upstream `Document::IsWordPartSeparator`: a word-class character
    /// that is ASCII punctuation — `_` with the default tables, plus any
    /// punctuation character the host has moved into the word class.
    fn is_word_part_separator(&self, ch: u32, cc: &CharClassify) -> bool {
        self.movement_class(ch, cc) == CLASS_WORD && is_ascii_punctuation(ch)
    }

    /// Upstream `Document::NextWordStart` behind `SCI_WORDLEFT` /
    /// `SCI_WORDRIGHT`: movement by whole words, crossing space runs.
    /// A line terminator is its own class, so a backward walk stops
    /// before it and a forward walk stops at the first non-space
    /// character of the next line.
    pub fn next_word_start(&self, mut pos: usize, delta: isize, cc: &CharClassify) -> usize {
        if delta < 0 {
            while pos > 0 {
                let (ch, width) = self.character_before(pos);
                if self.movement_class(ch, cc) != CLASS_SPACE {
                    break;
                }
                pos -= width;
            }
            if pos > 0 {
                let (ch, _) = self.character_before(pos);
                let cc_start = self.movement_class(ch, cc);
                while pos > 0 {
                    let (ch, width) = self.character_before(pos);
                    if self.movement_class(ch, cc) != cc_start {
                        break;
                    }
                    pos -= width;
                }
            }
        } else {
            let (ch, _) = self.character_after(pos);
            let cc_start = self.movement_class(ch, cc);
            while pos < self.len() {
                let (ch, width) = self.character_after(pos);
                if self.movement_class(ch, cc) != cc_start {
                    break;
                }
                pos += width;
            }
            while pos < self.len() {
                let (ch, width) = self.character_after(pos);
                if self.movement_class(ch, cc) != CLASS_SPACE {
                    break;
                }
                pos += width;
            }
        }
        pos
    }

    /// Upstream `Document::NextWordEnd` behind `SCI_WORDLEFTEND` /
    /// `SCI_WORDRIGHTEND`: movement to the far edge of the nearest
    /// word run.
    pub fn next_word_end(&self, mut pos: usize, delta: isize, cc: &CharClassify) -> usize {
        if delta < 0 {
            if pos > 0 {
                let (ch, _) = self.character_before(pos);
                let cc_start = self.movement_class(ch, cc);
                if cc_start != CLASS_SPACE {
                    while pos > 0 {
                        let (ch, width) = self.character_before(pos);
                        if self.movement_class(ch, cc) != cc_start {
                            break;
                        }
                        pos -= width;
                    }
                }
                while pos > 0 {
                    let (ch, width) = self.character_before(pos);
                    if self.movement_class(ch, cc) != CLASS_SPACE {
                        break;
                    }
                    pos -= width;
                }
            }
        } else {
            while pos < self.len() {
                let (ch, width) = self.character_after(pos);
                if self.movement_class(ch, cc) != CLASS_SPACE {
                    break;
                }
                pos += width;
            }
            if pos < self.len() {
                let (ch, _) = self.character_after(pos);
                let cc_start = self.movement_class(ch, cc);
                while pos < self.len() {
                    let (ch, width) = self.character_after(pos);
                    if self.movement_class(ch, cc) != cc_start {
                        break;
                    }
                    pos += width;
                }
            }
        }
        pos
    }

    /// Upstream `Document::WordPartLeft` behind `SCI_WORDPARTLEFT`:
    /// movement to the previous sub-word boundary, one character at a
    /// time — separators first, then a whole run of the kind the
    /// movement started in (a non-ASCII run counts as one part).
    pub fn word_part_left(&self, mut pos: usize, cc: &CharClassify) -> usize {
        if pos > 0 {
            pos -= self.character_before(pos).1;
            let ce_start = self.character_after(pos).0;
            if self.is_word_part_separator(ce_start, cc) {
                while pos > 0 && self.is_word_part_separator(self.character_after(pos).0, cc) {
                    pos -= self.character_before(pos).1;
                }
            }
            if pos > 0 {
                let ce_start = self.character_after(pos).0;
                pos -= self.character_before(pos).1;
                if is_ascii_lower(ce_start) {
                    while pos > 0 && is_ascii_lower(self.character_after(pos).0) {
                        pos -= self.character_before(pos).1;
                    }
                    let after = self.character_after(pos).0;
                    if !is_ascii_upper(after) && !is_ascii_lower(after) {
                        pos += self.character_after(pos).1;
                    }
                } else if is_ascii_upper(ce_start) {
                    while pos > 0 && is_ascii_upper(self.character_after(pos).0) {
                        pos -= self.character_before(pos).1;
                    }
                    if !is_ascii_upper(self.character_after(pos).0) {
                        pos += self.character_after(pos).1;
                    }
                } else if is_ascii_digit(ce_start) {
                    while pos > 0 && is_ascii_digit(self.character_after(pos).0) {
                        pos -= self.character_before(pos).1;
                    }
                    if !is_ascii_digit(self.character_after(pos).0) {
                        pos += self.character_after(pos).1;
                    }
                } else if is_ascii_punctuation(ce_start) {
                    while pos > 0 && is_ascii_punctuation(self.character_after(pos).0) {
                        pos -= self.character_before(pos).1;
                    }
                    if !is_ascii_punctuation(self.character_after(pos).0) {
                        pos += self.character_after(pos).1;
                    }
                } else if is_ascii_space(ce_start) {
                    while pos > 0 && is_ascii_space(self.character_after(pos).0) {
                        pos -= self.character_before(pos).1;
                    }
                    if !is_ascii_space(self.character_after(pos).0) {
                        pos += self.character_after(pos).1;
                    }
                } else if !is_ascii(ce_start) {
                    while pos > 0 && !is_ascii(self.character_after(pos).0) {
                        pos -= self.character_before(pos).1;
                    }
                    if is_ascii(self.character_after(pos).0) {
                        pos += self.character_after(pos).1;
                    }
                } else {
                    pos += self.character_after(pos).1;
                }
            }
        }
        pos
    }

    /// Upstream `Document::WordPartRight` behind `SCI_WORDPARTRIGHT`:
    /// movement to the next sub-word boundary, one character at a time —
    /// separators first, then a whole run of the kind the movement
    /// started in (an uppercase run ending in a lowercase character
    /// stops before it; a non-ASCII run counts as one part).
    pub fn word_part_right(&self, mut pos: usize, cc: &CharClassify) -> usize {
        let length = self.len();
        let mut ce_start = self.character_after(pos);
        if self.is_word_part_separator(ce_start.0, cc) {
            while pos < length && self.is_word_part_separator(self.character_after(pos).0, cc) {
                pos += self.character_after(pos).1;
            }
            ce_start = self.character_after(pos);
        }
        if !is_ascii(ce_start.0) {
            while pos < length && !is_ascii(self.character_after(pos).0) {
                pos += self.character_after(pos).1;
            }
        } else if is_ascii_lower(ce_start.0) {
            while pos < length && is_ascii_lower(self.character_after(pos).0) {
                pos += self.character_after(pos).1;
            }
        } else if is_ascii_upper(ce_start.0) {
            if is_ascii_lower(self.character_after(pos + ce_start.1).0) {
                pos += self.character_after(pos).1;
                while pos < length && is_ascii_lower(self.character_after(pos).0) {
                    pos += self.character_after(pos).1;
                }
            } else {
                while pos < length && is_ascii_upper(self.character_after(pos).0) {
                    pos += self.character_after(pos).1;
                }
            }
            if is_ascii_lower(self.character_after(pos).0)
                && is_ascii_upper(self.character_before(pos).0)
            {
                pos -= self.character_before(pos).1;
            }
        } else if is_ascii_digit(ce_start.0) {
            while pos < length && is_ascii_digit(self.character_after(pos).0) {
                pos += self.character_after(pos).1;
            }
        } else if is_ascii_punctuation(ce_start.0) {
            while pos < length && is_ascii_punctuation(self.character_after(pos).0) {
                pos += self.character_after(pos).1;
            }
        } else if is_ascii_space(ce_start.0) {
            while pos < length && is_ascii_space(self.character_after(pos).0) {
                pos += self.character_after(pos).1;
            }
        } else {
            pos += self.character_after(pos).1;
        }
        pos
    }

    /// The UTF-8 width of the character ending at `end`.
    fn width_before(&self, end: usize) -> usize {
        let mut lead = end - 1;
        let mut steps = 0;
        while lead > 0 && (self.byte_at(lead) & 0xC0) == 0x80 && steps < 3 {
            lead -= 1;
            steps += 1;
        }
        end - lead
    }

    /// Drains queued `SCN_NEEDSHOWN` touches.
    pub fn take_need_shown(&mut self) -> Vec<(usize, usize)> {
        std::mem::take(&mut self.pending_need_shown)
    }

    /// Sets the fold level of `line`, returning the previous value
    /// (`SCI_SETFOLDLEVEL`).
    pub fn set_fold_level(&mut self, line: usize, level: i32) -> i32 {
        let prev = self.fold_levels.set_level(line, level, self.line_count());
        if prev != level {
            let mut event = self.line_event(
                modification_flags::CHANGE_FOLD | modification_flags::CHANGE_MARKER,
                line,
            );
            event.fold_level_now = level;
            event.fold_level_prev = prev;
            self.pending.push(event);
        }
        prev
    }

    /// The fold level of `line` (`SCI_GETFOLDLEVEL`).
    pub fn get_fold_level(&self, line: usize) -> i32 {
        self.fold_levels.get_level(line)
    }

    /// The nearest header above `line` with a smaller level, if any
    /// (`SCI_GETFOLDPARENT`).
    pub fn fold_parent(&self, line: usize) -> Option<usize> {
        let level = level_number(self.fold_levels.get_level(line));
        for line_look in (0..line).rev() {
            let level_try = self.fold_levels.get_level(line_look);
            if level_is_header(level_try) && level_number(level_try) < level {
                return Some(line_look);
            }
        }
        None
    }

    /// The last line subordinate to `line_parent` (`SCI_GETLASTCHILD`).
    /// `level` overrides the parent level; `last_line` bounds the search.
    pub fn last_child(
        &self,
        line_parent: usize,
        level: Option<i32>,
        last_line: Option<isize>,
    ) -> isize {
        let level_start = level.map_or_else(
            || level_number(self.fold_levels.get_level(line_parent)),
            level_number,
        );
        let max_line = self.line_count().saturating_sub(1);
        let look_last = last_line.map_or(max_line, |l| (l.max(0) as usize).min(max_line));
        let mut line_max = line_parent;
        while line_max < max_line {
            let level_try = self.fold_levels.get_level(line_max + 1);
            if !is_subordinate(level_start, level_try) {
                break;
            }
            if line_max >= look_last && !level_is_whitespace(self.fold_levels.get_level(line_max)) {
                break;
            }
            line_max += 1;
        }
        if line_max > line_parent
            && level_start > level_number(self.fold_levels.get_level(line_max + 1))
            && level_is_whitespace(self.fold_levels.get_level(line_max))
        {
            line_max -= 1;
        }
        line_max as isize
    }

    /// Marks a fold region expanded or collapsed (`SCI_SETFOLDEXPANDED`).
    pub fn set_fold_expanded(&mut self, line: usize, expanded: bool) {
        self.fold_expanded.set_expanded(line, expanded);
    }

    /// Whether the fold region containing `line` is expanded
    /// (`SCI_GETFOLDEXPANDED`). Untracked lines are expanded.
    pub fn fold_expanded(&self, line: usize) -> bool {
        self.fold_expanded.is_expanded(line)
    }

    /// `SC_FOLDACTION_*` values (`ScintillaTypes.h`).
    pub const FOLD_ACTION_CONTRACT: isize = 0;
    pub const FOLD_ACTION_EXPAND: isize = 1;
    pub const FOLD_ACTION_TOGGLE: isize = 2;
    pub const FOLD_ACTION_CONTRACT_EVERY_LEVEL: isize = 4;

    /// Upstream `Editor::FoldLine`: toggles or sets the contraction of the
    /// fold containing `line`. A non-header line folds its nearest parent.
    pub fn fold_line(&mut self, line: usize, action: isize) {
        let mut line = line;
        let mut action = action;
        if action == Self::FOLD_ACTION_TOGGLE {
            if !level_is_header(self.get_fold_level(line)) {
                match self.fold_parent(line) {
                    Some(parent) => line = parent,
                    None => return,
                }
            }
            action = if self.fold_expanded(line) {
                Self::FOLD_ACTION_CONTRACT
            } else {
                Self::FOLD_ACTION_EXPAND
            };
        }
        if action == Self::FOLD_ACTION_CONTRACT {
            let line_max = self.last_child(line, None, None);
            if line_max > line as isize {
                self.set_fold_expanded(line, false);
            }
        } else if action == Self::FOLD_ACTION_EXPAND {
            self.set_fold_expanded(line, true);
        }
    }

    /// Upstream `Editor::FoldExpand` behind `SCI_FOLDCHILDREN` (the action
    /// and level come from the fold at `line`) and `SCI_EXPANDCHILDREN`
    /// (explicit expand with `level` from the message): applies the action
    /// to every header inside `line`'s block.
    pub fn fold_expand_children(&mut self, line: usize, action: isize, level: Option<i32>) {
        let mut expanding = action == Self::FOLD_ACTION_EXPAND;
        if action == Self::FOLD_ACTION_TOGGLE {
            expanding = !self.fold_expanded(line);
        }
        let level_number =
            level.map_or_else(|| level_number(self.get_fold_level(line)), level_number);
        let line_max = self.last_child(line, Some(level_number), None);
        self.set_fold_expanded(line, expanding);
        for child in line + 1..=line_max.max(line as isize) as usize {
            if level_is_header(self.get_fold_level(child)) {
                self.set_fold_expanded(child, expanding);
            }
        }
    }

    /// Upstream `Editor::FoldAll`: expands everything, contracts top-level
    /// folds, or toggles based on the first header's state. The
    /// `CONTRACT_EVERY_LEVEL` bit also contracts nested headers.
    pub fn fold_all(&mut self, action: isize) {
        let contract_all = action & Self::FOLD_ACTION_CONTRACT_EVERY_LEVEL != 0;
        let action = action & !Self::FOLD_ACTION_CONTRACT_EVERY_LEVEL;
        let mut expanding = action == Self::FOLD_ACTION_EXPAND;
        if action == Self::FOLD_ACTION_TOGGLE {
            for line in 0..self.line_count() {
                if level_is_header(self.get_fold_level(line)) {
                    expanding = !self.fold_expanded(line);
                    break;
                }
            }
        }
        if expanding {
            for line in 0..self.line_count() {
                if level_is_header(self.get_fold_level(line)) {
                    self.set_fold_expanded(line, true);
                }
            }
            return;
        }
        let mut line = 0usize;
        while line < self.line_count() {
            let level = self.get_fold_level(line);
            if level_is_header(level) && level_number(level) == FOLD_LEVEL_BASE {
                self.set_fold_expanded(line, false);
                let line_max = self.last_child(line, None, None);
                if line_max > line as isize && !contract_all {
                    line = line_max as usize;
                }
            } else if contract_all && level_is_header(level) {
                self.set_fold_expanded(line, false);
            }
            line += 1;
        }
    }

    /// Upstream `EnsureLineVisible` without view policies: expands every
    /// contracted ancestor hiding `line` and returns how many were opened.
    pub fn ensure_visible(&mut self, line: usize) -> usize {
        let mut opened = 0;
        let mut current = line;
        loop {
            match self.fold_parent(current) {
                Some(parent) => {
                    if !self.fold_expanded(parent) {
                        self.set_fold_expanded(parent, true);
                        opened += 1;
                    }
                    current = parent;
                }
                None => return opened,
            }
        }
    }

    /// Upstream `ContractedFoldNext`: the next line >= `start` that is a
    /// contracted header, or `None`.
    pub fn contracted_fold_next(&self, start: usize) -> Option<usize> {
        (start..self.line_count())
            .find(|line| !self.fold_expanded(*line) && level_is_header(self.get_fold_level(*line)))
    }

    /// `SCI_GETALLLINESVISIBLE`: 1 when every line is visible.
    pub fn all_lines_visible(&self) -> bool {
        (0..self.line_count()).all(|line| self.line_visible(line))
    }

    /// `SCI_SHOWLINES` / `SCI_HIDELINES` (upstream `SetVisible`): marks
    /// `[start, end)` — upstream takes an inclusive last line — directly
    /// hidden or shown, independently of folds. Hiding is recorded per
    /// line; showing also expands every contracted fold ancestor that
    /// hides any line in the range (upstream semantics).
    pub fn set_lines_visible(&mut self, start: usize, end: usize, visible: bool) {
        let last_line = self.line_count().saturating_sub(1);
        let start = start.min(last_line);
        // Upstream lParam is the inclusive last line; guard the range.
        let end_incl = (end.saturating_sub(1)).min(last_line);
        if visible {
            for line in start..=end_incl {
                self.hidden_lines.remove(&line);
            }
            // Show implies expanding contracted ancestors (EnsureVisible
            // behaviour for every line in the range).
            for line in start..=end_incl {
                let _ = self.ensure_visible(line);
            }
        } else {
            for line in start..=end_incl {
                self.hidden_lines.insert(line);
            }
        }
    }

    /// Directly-hidden lines (`SCI_HIDELINES`), tracked separately from
    /// fold contraction.
    pub fn directly_hidden(&self, line: usize) -> bool {
        self.hidden_lines.contains(&line)
    }

    /// `SCI_VISIBLEFROMDOCLINE`: the display line for `line`, counting
    /// only visible lines; lines hidden by folds or `SCI_HIDELINES`.
    pub fn display_from_doc(&self, line: usize) -> usize {
        let last = line.min(self.line_count().saturating_sub(1));
        (0..=last)
            .filter(|l| self.line_visible(*l))
            .count()
            .saturating_sub(1)
    }

    /// `SCI_DOCLINEFROMVISIBLE`: the document line shown at display line
    /// `display`.
    pub fn doc_from_display(&self, display: usize) -> usize {
        let visible_lines: Vec<usize> = (0..self.line_count())
            .filter(|l| self.line_visible(*l))
            .collect();
        visible_lines
            .get(display)
            .copied()
            .unwrap_or_else(|| visible_lines.last().copied().unwrap_or(0))
    }

    /// `SCI_WRAPCOUNT`: headless engine with no wrap layout: 1 per line.
    pub fn wrap_count(&self, line: usize) -> usize {
        let _ = line;
        1
    }

    /// The active line-character index types (`SCI_GETLINECHARACTERINDEX`).
    /// The headless engine computes UTF-16 counts on demand, so the
    /// UTF-16 index (bit 1) always reports active.
    pub fn line_character_index(&self) -> u32 {
        2 // LineCharacterIndexType::Utf16
    }

    /// `SCI_LINEFROMINDEXPOSITION`: the line containing UTF-16 offset
    /// `pos` (`LineCharacterIndexType::Utf16`).
    pub fn line_from_position_index(&self, pos: usize, index_type: u32) -> usize {
        if index_type & 2 == 0 {
            return self.line_from_position(pos);
        }
        let mut remaining = pos;
        for line in 0..self.line_count() {
            let start = self.line_start(line).unwrap_or(0);
            let end = self.line_end_position(line).unwrap_or(start);
            let units = self.count_utf16(start, end);
            if remaining < units {
                return line;
            }
            remaining -= units;
        }
        self.line_count().saturating_sub(1)
    }

    /// `SCI_INDEXPOSITIONFROMLINE`: the UTF-16 offset where `line`
    /// starts (`LineCharacterIndexType::Utf16`).
    pub fn index_line_start(&self, line: usize, index_type: u32) -> usize {
        if index_type & 2 == 0 {
            return self.line_start(line).unwrap_or(0);
        }
        let target = line.min(self.line_count().saturating_sub(1));
        let mut units = 0;
        for l in 0..target {
            let start = self.line_start(l).unwrap_or(0);
            let end = self.line_end_position(l).unwrap_or(start);
            units += self.count_utf16(start, end);
        }
        units
    }

    /// Upstream `BraceOpposite` (the pairs table).
    fn brace_opposite(ch: u8) -> u8 {
        match ch {
            b'(' => b')',
            b')' => b'(',
            b'[' => b']',
            b']' => b'[',
            b'{' => b'}',
            b'}' => b'{',
            b'<' => b'>',
            b'>' => b'<',
            _ => 0,
        }
    }

    /// `SCI_BRACEMATCH` / `SCI_BRACEMATCHNEXT` — upstream
    /// `Document::BraceMatch`: a depth counter walks in the direction
    /// implied by the character itself; positions past the styled region
    /// match any style, styled positions must share the brace's style.
    pub fn brace_match(
        &self,
        position: isize,
        _max_restyle: isize,
        start_pos: isize,
        use_start_pos: bool,
    ) -> isize {
        if position < 0 || position as usize >= self.len() {
            return -1;
        }
        let ch_brace = self.byte_at(position as usize);
        let ch_seek = Self::brace_opposite(ch_brace);
        if ch_seek == 0 {
            return -1;
        }
        let sty_brace = self.style_at(position as usize);
        if !matches!(
            ch_brace,
            b'(' | b'[' | b'{' | b'<' | b')' | b']' | b'}' | b'>'
        ) {
            return -1;
        }
        let direction: isize = if matches!(ch_brace, b'(' | b'[' | b'{' | b'<') {
            1
        } else {
            -1
        };
        let mut depth: isize = 1;
        let mut pos: isize = if use_start_pos {
            start_pos
        } else {
            position + direction
        };
        let len = self.len() as isize;
        while pos >= 0 && pos < len {
            let ch_at = self.byte_at(pos as usize);
            if ch_at == ch_brace || ch_at == ch_seek {
                let past_styled = (pos as usize) > self.end_styled();
                if past_styled || self.style_at(pos as usize) == sty_brace {
                    depth += if ch_at == ch_brace { 1 } else { -1 };
                    if depth == 0 {
                        return pos;
                    }
                }
            }
            pos += direction;
        }
        -1
    }

    /// Whether `line` is visible given the expansion of its ancestor fold
    /// regions (`SCI_GETLINEVISIBLE`).
    ///
    /// This is a document-level approximation: the upstream view also
    /// accounts for display options that do not exist in this engine.
    pub fn line_visible(&self, line: usize) -> bool {
        if self.hidden_lines.contains(&line) {
            return false;
        }
        // Without allocated fold levels no line is a header, so no fold
        // parent can exist and the walk below cannot find one; skipping it
        // keeps visibility O(log n) for documents that never folded.
        if !self.fold_levels.is_tracked() {
            return true;
        }
        let mut current = line;
        loop {
            match self.fold_parent(current) {
                Some(parent) => {
                    if !self.fold_expanded.is_expanded(parent) {
                        return false;
                    }
                    current = parent;
                }
                None => return true,
            }
        }
    }

    /// Sets the extra state integer of `line`, returning the previous value
    /// (`SCI_SETLINESTATE`).
    pub fn set_line_state(&mut self, line: usize, state: i32) -> i32 {
        let prev = self
            .line_states
            .set_line_state(line, state, self.line_count());
        if state != prev {
            self.emit_line_event(modification_flags::CHANGE_LINE_STATE, line);
        }
        prev
    }

    /// The extra state integer of `line` (`SCI_GETLINESTATE`).
    pub fn get_line_state(&self, line: usize) -> i32 {
        self.line_states.get_line_state(line)
    }

    /// Number of tracked line states (`SCI_GETMAXLINESTATE`).
    pub fn max_line_state(&self) -> usize {
        self.line_states.max_line_state()
    }

    // ------------------------------------------------------------------
    // Indicators (decorations)
    // ------------------------------------------------------------------

    pub fn set_indicator_current(&mut self, indicator: usize) {
        self.decorations.set_current_indicator(indicator);
    }

    pub fn indicator_current(&self) -> usize {
        self.decorations.current_indicator()
    }

    pub fn set_indicator_value(&mut self, value: i32) {
        self.decorations.set_current_value(value);
    }

    pub fn indicator_value(&self) -> i32 {
        self.decorations.current_value()
    }

    /// Fills the current indicator over a range, emitting
    /// `ChangeIndicator | User` with the trimmed range when it changed
    /// (upstream `DecorationFillRange`).
    pub fn decoration_fill_range(
        &mut self,
        position: usize,
        value: i32,
        fill_length: usize,
    ) -> FillResult {
        let result = self.decorations.fill_range(position, value, fill_length);
        if result.changed {
            let mut event =
                Modification::new(modification_flags::CHANGE_INDICATOR | modification_flags::USER);
            event.position = result.position;
            event.length = result.fill_length;
            self.pending.push(event);
        }
        result
    }

    pub fn indicator_all_on_for(&self, position: usize) -> i32 {
        self.decorations.all_on_for(position)
    }

    pub fn indicator_value_at(&self, indicator: usize, position: usize) -> i32 {
        self.decorations.value_at(indicator, position)
    }

    pub fn indicator_start(&self, indicator: usize, position: usize) -> usize {
        self.decorations.start(indicator, position)
    }

    pub fn indicator_end(&self, indicator: usize, position: usize) -> usize {
        self.decorations.end(indicator, position)
    }

    pub fn set_indicator_attribute(
        &mut self,
        indicator: usize,
        apply: impl FnOnce(&mut crate::decorations::IndicatorAttributes),
    ) {
        self.decorations.set_attribute(indicator, apply);
    }

    pub fn indicator_attribute(
        &self,
        indicator: usize,
    ) -> Option<crate::decorations::IndicatorAttributes> {
        self.decorations.attribute(indicator)
    }

    // ------------------------------------------------------------------
    // Annotations
    // ------------------------------------------------------------------

    /// Sets the annotation text of `line`; empty text clears it.
    pub fn annotation_set_text(&mut self, line: usize, text: &[u8]) {
        self.annotations.set_text(line, text);
    }

    /// The annotation text of `line`, if any.
    pub fn annotation_text(&self, line: usize) -> Option<&[u8]> {
        self.annotations.text(line)
    }

    pub fn annotation_set_style(&mut self, line: usize, style: i32) {
        self.annotations.set_style(line, style);
    }

    pub fn annotation_style(&self, line: usize) -> i32 {
        self.annotations.style(line)
    }

    /// Switches the annotation to per-byte styles.
    pub fn annotation_set_styles(&mut self, line: usize, styles: &[u8]) {
        self.annotations.set_styles(line, styles);
    }

    pub fn annotation_styles(&self, line: usize) -> Option<&[u8]> {
        self.annotations.styles(line)
    }

    /// The number of display lines the annotation spans.
    pub fn annotation_lines(&self, line: usize) -> usize {
        self.annotations.lines(line)
    }

    /// `SCI_MARGINSETTEXT` (delegates to the store).
    pub fn margin_set_text(&mut self, line: usize, text: &[u8]) {
        self.margin_text.set_text(line, text);
    }

    /// `SCI_MARGINGETTEXT`.
    pub fn margin_text(&self, line: usize) -> Option<&[u8]> {
        self.margin_text.text(line)
    }

    /// `SCI_MARGINSETSTYLE`.
    pub fn margin_set_style(&mut self, line: usize, style: i32) {
        self.margin_text.set_style(line, style);
    }

    /// `SCI_MARGINSETSTYLEOFFSET`.
    pub fn margin_set_style_offset(&mut self, offset: i32) {
        self.margin_text.set_style_offset(offset);
    }

    /// `SCI_MARGINGETSTYLEOFFSET`.
    pub fn margin_style_offset(&self) -> i32 {
        self.margin_text.style_offset()
    }

    /// `SCI_MARGINSETSTYLES`.
    pub fn margin_set_styles(&mut self, line: usize, styles: &[u8]) {
        self.margin_text.set_styles(line, styles);
    }

    /// `SCI_MARGINGETSTYLES`.
    pub fn margin_styles(&self, line: usize) -> Option<&[u8]> {
        self.margin_text.styles(line)
    }

    /// `SCI_MARGINGETSTYLE`.
    pub fn margin_style(&self, line: usize) -> i32 {
        self.margin_text.style(line).unwrap_or(0)
    }

    /// `SCI_MARGINTEXTCLEARALL`.
    pub fn margin_text_clear_all(&mut self) {
        self.margin_text.clear_all();
    }

    /// `SCI_EOLANNOTATIONSETTEXT`.
    pub fn eol_annotation_set_text(&mut self, line: usize, text: &[u8]) {
        self.eol_annotations.set_text(line, text);
    }

    /// `SCI_EOLANNOTATIONGETTEXT`.
    pub fn eol_annotation_text(&self, line: usize) -> Option<&[u8]> {
        self.eol_annotations.text(line)
    }

    /// `SCI_EOLANNOTATIONSETSTYLE`.
    pub fn eol_annotation_set_style(&mut self, line: usize, style: i32) {
        self.eol_annotations.set_style(line, style);
    }

    /// `SCI_EOLANNOTATIONGETSTYLE`.
    pub fn eol_annotation_style(&self, line: usize) -> i32 {
        self.eol_annotations.style(line)
    }

    /// `SCI_EOLANNOTATIONCLEARALL`.
    pub fn eol_annotation_clear_all(&mut self) {
        self.eol_annotations.clear_all();
    }

    pub fn annotation_clear_all(&mut self) {
        self.annotations.clear_all();
    }

    /// Display policy for annotations (upstream `AnnotationVisible` value).
    pub fn annotation_set_visible(&mut self, visible: i32) {
        self.annotation_visible = visible;
    }

    pub fn annotation_visible(&self) -> i32 {
        self.annotation_visible
    }

    // ------------------------------------------------------------------
    // UTF-16 code unit counting (upstream `CountUTF16`)
    // ------------------------------------------------------------------

    /// The number of UTF-16 code units over `[start, end)`: one per character
    /// plus one extra for each four-byte (non-BMP) character.
    pub fn count_utf16(&self, start: usize, end: usize) -> usize {
        let start = self.char_floor(start);
        let end = self.char_ceil(end.min(self.len()));
        let mut count = 0usize;
        let mut i = start;
        while i < end {
            let width = self.char_width_at(i);
            count += if width > 3 { 2 } else { 1 };
            i += width;
        }
        count
    }

    /// The position `delta` UTF-16 code units away from `pos` (upstream
    /// `GetRelativePositionUTF16`, DBCS branch used for UTF-8 documents).
    /// Walks one character at a time, counting two units for four-byte
    /// characters; a delta that would land inside a character overshoots and
    /// reaches the document edge, which upstream reports as
    /// `invalidPosition` (the editor clamps it to 0). `None` is that report.
    pub fn position_relative_utf16(&self, pos: usize, delta: isize) -> Option<usize> {
        let increment: isize = if delta > 0 { 1 } else { -1 };
        let mut pos = self.char_floor(pos.min(self.len()));
        let mut delta = delta;
        while delta != 0 {
            let pos_next = if increment > 0 {
                self.position_after(pos)
            } else {
                self.position_before(pos)
            };
            if pos_next == pos {
                return None; // document edge: upstream invalidPosition
            }
            let width = pos_next.abs_diff(pos);
            if width > 3 {
                // Four-byte character = 2 UTF-16 units.
                delta -= increment;
            }
            pos = pos_next;
            delta -= increment;
        }
        Some(pos)
    }

    /// Upstream `IsWhiteLine`: only spaces and tabs.
    fn is_white_line(&self, line: usize) -> bool {
        let start = self.line_start(line).unwrap_or(0);
        let end = self.line_end_position(line).unwrap_or(start);
        (start..end).all(|p| {
            let b = self.byte_at(p);
            b == b' ' || b == b'\t'
        })
    }

    /// Upstream `ParaUp`: the start of the previous paragraph.
    pub fn para_up(&self, pos: usize) -> usize {
        let mut line = self.line_from_position(pos) as isize;
        if self.line_start(line as usize).unwrap_or(0) == pos {
            line -= 1;
        }
        while line >= 0 && self.is_white_line(line as usize) {
            line -= 1;
        }
        while line >= 0 && !self.is_white_line(line as usize) {
            line -= 1;
        }
        self.line_start((line + 1).max(0) as usize).unwrap_or(0)
    }

    /// Upstream `ParaDown`: the start of the next paragraph, or the document
    /// end when the caret is in the last one.
    pub fn para_down(&self, pos: usize) -> usize {
        let mut line = self.line_from_position(pos);
        let total = self.line_count();
        while line < total && !self.is_white_line(line) {
            line += 1;
        }
        while line < total && self.is_white_line(line) {
            line += 1;
        }
        if line < total {
            self.line_start(line).unwrap_or(self.len())
        } else {
            self.len()
        }
    }

    /// Upstream `ChangeLastUndoActionText` for insertion steps.
    pub fn change_last_undo_insertion(&mut self, bytes: &[u8]) -> bool {
        self.undo.change_last_insertion(bytes)
    }

    /// The number of characters over `[start, end)` (upstream
    /// `CountCharacters`); ends snap to character boundaries.
    pub fn count_characters(&self, start: usize, end: usize) -> usize {
        let start = self.char_floor(start.min(self.len()));
        let end = self.char_ceil(end.min(self.len()));
        let mut count = 0usize;
        let mut i = start;
        while i < end {
            i += self.char_width_at(i);
            count += 1;
        }
        count
    }

    // ------------------------------------------------------------------
    // Notifications
    // ------------------------------------------------------------------

    /// Takes all pending modification notifications. Upstream hosts receive
    /// these as `SCN_MODIFIED`; this engine queues them instead of calling
    /// back into the host during the change.
    pub fn drain_modifications(&mut self) -> Vec<Modification> {
        std::mem::take(&mut self.pending)
    }

    fn line_event(&self, flags: u32, line: usize) -> Modification {
        let mut event = Modification::new(flags);
        event.position = self.line_start(line).unwrap_or(0);
        event.line = line as isize;
        event
    }

    fn emit_line_event(&mut self, flags: u32, line: usize) {
        let event = self.line_event(flags, line);
        self.pending.push(event);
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
        self.change_history.clear(self.len());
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
        self.markers = LineMarkers::new();
        self.fold_levels = FoldLevels::new();
        self.line_states = LineStates::new();
        self.annotations = Annotations::new();
        self.change_history.clear(0);
        self.fold_expanded = FoldExpanded::new();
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

/// Upstream `IsWordEdge`: the classes differ and the *left* side is a
/// word or punctuation character (space never starts or ends a word).
fn is_word_edge(cc: u8, cc_next: u8) -> bool {
    cc != cc_next && (cc == 2 || cc == 3)
}

/// Upstream `IsPunctuation` over a decoded character: the ASCII
/// punctuation set (which includes `_`).
fn is_ascii_punctuation(ch: u32) -> bool {
    matches!(ch, 0x21..=0x2F | 0x3A..=0x40 | 0x5B..=0x60 | 0x7B..=0x7E)
}

/// Upstream `IsASCII`.
fn is_ascii(ch: u32) -> bool {
    ch < 0x80
}

/// Upstream `IsUpperCase`.
fn is_ascii_upper(ch: u32) -> bool {
    (0x41..=0x5A).contains(&ch)
}

/// Upstream `IsLowerCase`.
fn is_ascii_lower(ch: u32) -> bool {
    (0x61..=0x7A).contains(&ch)
}

/// Upstream `IsADigit`.
fn is_ascii_digit(ch: u32) -> bool {
    (0x30..=0x39).contains(&ch)
}

/// Upstream `IsASpace`.
fn is_ascii_space(ch: u32) -> bool {
    ch == 0x20 || (0x09..=0x0D).contains(&ch)
}
