//! Editor facade: caret, selection, target range, and the message interface.
//!
//! [`Editor::dispatch`] is the compatibility entry point: a host sends an
//! upstream message number with `wParam`/`lParam` values plus an I/O adapter
//! ([`MessageIO`]) that supplies edit bytes and receives text. A future C-ABI
//! crate maps raw pointers onto the same adapter, keeping the boundary small.

use crate::document::{Document, EolMode, Error as DocError};
use crate::messages::Message;
use crate::search::{
    compile_regex, default_word_chars, expand_replacement, find_backward, find_forward,
    find_option, is_word_byte, owned_captures,
};

/// Upstream code page for UTF-8 documents (`SC_CP_UTF8`).
pub const CP_UTF8: u32 = 65001;

/// The I/O adapter for dispatch. `input` provides bytes for messages that
/// set text or search patterns; `output` receives text for retrieval
/// messages, always NUL-terminated when there is room.
#[derive(Debug)]
pub struct MessageIO<'a> {
    pub input: &'a [u8],
    pub output: &'a mut [u8],
}

impl<'a> MessageIO<'a> {
    pub fn new(input: &'a [u8], output: &'a mut [u8]) -> Self {
        Self { input, output }
    }

    fn write_output(&mut self, bytes: &[u8]) -> usize {
        let cap = self.output.len();
        if cap == 0 {
            return 0;
        }
        let n = bytes.len().min(cap - 1);
        self.output[..n].copy_from_slice(&bytes[..n]);
        self.output[n] = 0;
        n
    }
}

/// The editor component: a document plus caret, selection, target, and
/// search state.
#[derive(Debug)]
pub struct Editor {
    doc: Document,
    caret: usize,
    anchor: usize,
    target_start: usize,
    target_end: usize,
    search_flags: u32,
    tab_width: usize,
    word_chars_override: Option<[bool; 256]>,
    /// Capture groups of the last successful regex `SearchInTarget`.
    last_captures: Option<Vec<Option<Vec<u8>>>>,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    pub fn new() -> Self {
        Self {
            doc: Document::new(),
            caret: 0,
            anchor: 0,
            target_start: 0,
            target_end: 0,
            search_flags: 0,
            tab_width: 8,
            word_chars_override: None,
            last_captures: None,
        }
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.doc
    }

    pub fn current_position(&self) -> usize {
        self.caret
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    pub fn selection_start(&self) -> usize {
        self.anchor.min(self.caret)
    }

    pub fn selection_end(&self) -> usize {
        self.anchor.max(self.caret)
    }

    pub fn selected_bytes(&self) -> Vec<u8> {
        let (s, e) = (self.selection_start(), self.selection_end());
        self.doc.slice_copy(s..e).unwrap_or_default()
    }

    fn clamp_pos(&self, pos: isize) -> usize {
        if pos < 0 {
            0
        } else {
            (pos as usize).min(self.doc.len())
        }
    }

    fn set_sel_raw(&mut self, anchor: usize, caret: usize) {
        self.anchor = anchor.min(self.doc.len());
        self.caret = caret.min(self.doc.len());
    }

    fn word_chars(&self) -> [bool; 256] {
        match &self.word_chars_override {
            Some(table) => *table,
            None => default_word_chars(),
        }
    }

    // ------------------------------------------------------------------
    // Editing through caret/selection
    // ------------------------------------------------------------------

    /// Replaces the current selection with `bytes`, moving the caret to the
    /// end of the inserted text (`SCI_REPLACESEL`).
    pub fn replace_selection(&mut self, bytes: &[u8]) -> Result<(), DocError> {
        let (s, e) = (self.selection_start(), self.selection_end());
        self.doc.replace_range(
            s..e,
            std::str::from_utf8(bytes).map_err(|_| DocError::InvalidUtf8)?,
        )?;
        self.caret = s + bytes.len();
        self.anchor = self.caret;
        Ok(())
    }

    /// Inserts text at `pos`; a negative position inserts at the caret
    /// (`SCI_INSERTTEXT`). The caret does not move.
    pub fn insert_at(&mut self, pos: isize, bytes: &[u8]) -> Result<(), DocError> {
        let pos = if pos < 0 {
            self.caret
        } else {
            self.clamp_pos(pos)
        };
        let text = std::str::from_utf8(bytes).map_err(|_| DocError::InvalidUtf8)?;
        self.doc.insert_str(pos, text)?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Dispatch
    // ------------------------------------------------------------------

    /// Sends an upstream message number. Returns the `sptr_t` result; unknown
    /// messages return `0`. Text-bearing parameters and buffers flow through
    /// `io` instead of raw pointers.
    pub fn dispatch(
        &mut self,
        message: u32,
        wparam: usize,
        lparam: isize,
        io: &mut MessageIO<'_>,
    ) -> isize {
        let Some(message) = Message::from_code(message) else {
            return 0;
        };
        self.send(message, wparam, lparam, io)
    }

    /// Typed variant of [`Editor::dispatch`].
    pub fn send(
        &mut self,
        message: Message,
        wparam: usize,
        lparam: isize,
        io: &mut MessageIO<'_>,
    ) -> isize {
        use Message::*;
        match message {
            // ---- Text ------------------------------------------------
            AddText => {
                let bytes = sized_input(io, wparam);
                let text = match std::str::from_utf8(bytes) {
                    Ok(t) => t,
                    Err(_) => return 0,
                };
                let end = self.doc.len();
                if self.doc.insert_str(end, text).is_ok() {
                    bytes.len() as isize
                } else {
                    0
                }
            }
            InsertText => {
                let bytes = nul_terminated_input(io);
                // Upstream passes the position in wParam; (uptr_t)-1 means
                // the caret position.
                if self.insert_at(wparam as isize, bytes).is_ok() {
                    1
                } else {
                    0
                }
            }
            AppendText => {
                let bytes = sized_input(io, wparam);
                let text = match std::str::from_utf8(bytes) {
                    Ok(t) => t,
                    Err(_) => return 0,
                };
                let end = self.doc.len();
                if self.doc.insert_str(end, text).is_ok() {
                    bytes.len() as isize
                } else {
                    0
                }
            }
            SetText => {
                let bytes = nul_terminated_input(io);
                if let Ok(text) = std::str::from_utf8(bytes) {
                    let _ = self.doc.set_text(text);
                }
                0
            }
            GetText => {
                if wparam == 0 {
                    return self.doc.len() as isize;
                }
                let bytes = self.doc.slice_copy(0..self.doc.len()).unwrap_or_default();
                io.write_output(&bytes) as isize
            }
            GetTextLength => self.doc.len() as isize,
            GetCharAt => self.doc.byte_at(wparam) as isize,
            GetLength => self.doc.len() as isize,
            GetLine => {
                let line = wparam;
                match self.doc.line_bytes(line) {
                    Ok(bytes) => io.write_output(&bytes) as isize,
                    Err(_) => 0,
                }
            }
            GetLineCount => self.doc.line_count() as isize,
            LineLength => self.doc.line_length(wparam).unwrap_or(0) as isize,
            GetCurLine => {
                let line = self.doc.line_from_position(self.caret);
                match self.doc.line_bytes(line) {
                    Ok(bytes) => {
                        io.write_output(&bytes);
                        (self.caret - self.doc.line_start(line).unwrap_or(0)) as isize
                    }
                    Err(_) => 0,
                }
            }
            ReplaceSel => {
                let bytes = nul_terminated_input(io);
                match self.replace_selection(bytes) {
                    Ok(()) => 0,
                    Err(_) => 0,
                }
            }
            ClearAll => {
                self.doc.clear_all();
                self.caret = 0;
                self.anchor = 0;
                0
            }
            ClearDocumentStyle => {
                self.doc.clear_document_style();
                0
            }

            // ---- Positions and selection -----------------------------
            GetCurrentPos => self.caret as isize,
            SetCurrentPos => {
                self.caret = self.clamp_pos(wparam as isize);
                0
            }
            GetAnchor => self.anchor as isize,
            SetAnchor => {
                self.anchor = self.clamp_pos(wparam as isize);
                0
            }
            GotoPos => {
                let pos = self.clamp_pos(wparam as isize);
                self.set_sel_raw(pos, pos);
                0
            }
            GotoLine => {
                let line = wparam.min(self.doc.line_count().saturating_sub(1));
                let pos = self.doc.position_from_line(line);
                self.set_sel_raw(pos, pos);
                0
            }
            SelectAll => {
                self.set_sel_raw(0, self.doc.len());
                0
            }
            SetSel => {
                self.set_sel_raw(self.clamp_pos(wparam as isize), self.clamp_pos(lparam));
                0
            }
            SetSelectionStart => {
                let start = self.clamp_pos(wparam as isize);
                self.anchor = start;
                if self.caret < start {
                    self.caret = start;
                }
                0
            }
            GetSelectionStart => self.selection_start() as isize,
            SetSelectionEnd => {
                let end = self.clamp_pos(lparam.max(0));
                self.caret = end;
                if self.anchor > end {
                    self.anchor = end;
                }
                0
            }
            GetSelectionEnd => self.selection_end() as isize,
            LineFromPosition => self.doc.line_from_position(wparam) as isize,
            PositionFromLine => {
                let line = wparam.min(self.doc.line_count().saturating_sub(1));
                self.doc.position_from_line(line) as isize
            }
            GetLineEndPosition => self.doc.line_end_position(wparam).unwrap_or(0) as isize,
            PositionBefore => self.doc.position_before(wparam) as isize,
            PositionAfter => self.doc.position_after(wparam) as isize,
            GetSelText => {
                let bytes = self.selected_bytes();
                io.write_output(&bytes) as isize
            }

            // ---- Undo ------------------------------------------------
            Undo => self.doc.undo() as isize,
            Redo => self.doc.redo() as isize,
            CanUndo => self.doc.can_undo() as isize,
            CanRedo => self.doc.can_redo() as isize,
            EmptyUndoBuffer => {
                self.doc.empty_undo_buffer();
                0
            }
            BeginUndoAction => {
                self.doc.begin_undo_action();
                0
            }
            EndUndoAction => {
                self.doc.end_undo_action();
                0
            }
            SetUndoCollection => {
                self.doc.set_undo_collection(wparam != 0);
                0
            }
            SetSavePoint => {
                self.doc.set_save_point();
                0
            }
            GetModify => self.doc.is_modified() as isize,

            // ---- Styling ----------------------------------------------
            StartStyling => {
                self.doc.start_styling(wparam);
                0
            }
            SetStyling => {
                self.doc.set_styling(wparam, lparam.clamp(0, 255) as u8);
                0
            }
            GetEndStyled => self.doc.end_styled() as isize,
            GetStyleAt => self.doc.style_at(wparam) as isize,

            // ---- Document state --------------------------------------
            SetReadOnly => {
                self.doc.set_read_only(wparam != 0);
                0
            }
            GetReadOnly => self.doc.is_read_only() as isize,
            SetEOLMode => match EolMode::from_u32(wparam as u32) {
                Some(mode) => {
                    self.doc.set_eol_mode(mode);
                    0
                }
                None => 0,
            },
            GetEOLMode => self.doc.eol_mode() as isize,
            ConvertEOLs => match EolMode::from_u32(wparam as u32) {
                Some(mode) => match self.doc.convert_eols(mode) {
                    Ok(()) => 0,
                    Err(_) => 0,
                },
                None => 0,
            },
            SetCodePage => {
                // The engine is UTF-8-only; other code pages are rejected.
                let _ = wparam;
                0
            }
            GetCodePage => CP_UTF8 as isize,
            SetTabWidth => {
                self.tab_width = wparam;
                0
            }
            GetTabWidth => self.tab_width as isize,
            SetWordChars => {
                let bytes = nul_terminated_input(io);
                let mut table = [false; 256];
                for &b in bytes {
                    table[b as usize] = true;
                }
                self.word_chars_override = Some(table);
                0
            }
            GetWordChars => match &self.word_chars_override {
                Some(table) => {
                    let chars: Vec<u8> = (0u16..256)
                        .map(|b| b as u8)
                        .filter(|&b| is_word_byte(b, table))
                        .collect();
                    io.write_output(&chars) as isize
                }
                None => 0,
            },

            // ---- Search ----------------------------------------------
            SetSearchFlags => {
                self.search_flags = wparam as u32;
                0
            }
            GetSearchFlags => self.search_flags as isize,
            SetTargetStart => {
                self.target_start = self.clamp_pos(lparam.max(0));
                0
            }
            GetTargetStart => self.target_start as isize,
            SetTargetEnd => {
                self.target_end = self.clamp_pos(lparam.max(0));
                0
            }
            GetTargetEnd => self.target_end as isize,
            SearchInTarget => {
                let pattern = sized_input(io, wparam);
                let (start, end) = (
                    self.target_start.min(self.target_end),
                    self.target_start.max(self.target_end),
                );
                if start > self.doc.len() || end > self.doc.len() {
                    return -1;
                }
                let region = self.doc.slice_copy(start..end).unwrap_or_default();
                if self.search_flags & find_option::REG_EXP != 0 {
                    let re = match compile_regex(pattern, self.search_flags) {
                        Ok(re) => re,
                        Err(_) => return -1,
                    };
                    match re.captures(&region) {
                        Some(caps) => {
                            let m = caps.get(0).expect("group 0 exists");
                            let abs = (start + m.start(), start + m.end());
                            self.last_captures = Some(owned_captures(&caps));
                            self.target_start = abs.0;
                            self.target_end = abs.1;
                            abs.0 as isize
                        }
                        None => -1,
                    }
                } else {
                    let word_chars = self.word_chars();
                    match find_forward(&region, 0, pattern, self.search_flags, &word_chars) {
                        Ok(Some(m)) => {
                            self.target_start = start + m.start;
                            self.target_end = start + m.end;
                            self.last_captures = None;
                            (start + m.start) as isize
                        }
                        _ => -1,
                    }
                }
            }
            ReplaceTarget => {
                let bytes = if wparam == usize::MAX {
                    nul_terminated_input(io).to_vec()
                } else {
                    sized_input(io, wparam).to_vec()
                };
                let text = match std::str::from_utf8(&bytes) {
                    Ok(t) => t,
                    Err(_) => return 0,
                };
                let (start, end) = (
                    self.target_start.min(self.target_end),
                    self.target_start.max(self.target_end),
                );
                if self.doc.replace_range(start..end, text).is_err() {
                    return 0;
                }
                self.target_end = start + bytes.len();
                bytes.len() as isize
            }
            ReplaceTargetRE => {
                let Some(captures) = &self.last_captures else {
                    return 0;
                };
                let template = nul_terminated_input(io);
                let expanded = expand_replacement(template, captures);
                let text = match std::str::from_utf8(&expanded) {
                    Ok(t) => t,
                    Err(_) => return 0,
                };
                let (start, end) = (
                    self.target_start.min(self.target_end),
                    self.target_start.max(self.target_end),
                );
                if self.doc.replace_range(start..end, text).is_err() {
                    return 0;
                }
                self.target_end = start + expanded.len();
                expanded.len() as isize
            }
            SearchNext => {
                let pattern = nul_terminated_input(io);
                let word_chars = self.word_chars();
                let hay = self.doc.slice_copy(0..self.doc.len()).unwrap_or_default();
                let m = find_forward(&hay, self.caret, pattern, wparam as u32, &word_chars)
                    .ok()
                    .flatten();
                match m {
                    Some(m) => {
                        self.set_sel_raw(m.start, m.end);
                        m.start as isize
                    }
                    None => -1,
                }
            }
            SearchPrev => {
                let pattern = nul_terminated_input(io);
                let word_chars = self.word_chars();
                let hay = self.doc.slice_copy(0..self.doc.len()).unwrap_or_default();
                let m = find_backward(&hay, self.caret, pattern, wparam as u32, &word_chars)
                    .ok()
                    .flatten();
                match m {
                    Some(m) => {
                        // The caret lands at the start of the match.
                        self.set_sel_raw(m.end, m.start);
                        m.start as isize
                    }
                    None => -1,
                }
            }
        }
    }
}

/// Input bytes limited to `wparam` bytes (upstream length parameters).
fn sized_input<'b>(io: &MessageIO<'b>, wparam: usize) -> &'b [u8] {
    let len = io.input.len().min(wparam);
    &io.input[..len]
}

/// Input bytes given as a NUL-terminated string: one trailing NUL removed.
fn nul_terminated_input<'b>(io: &MessageIO<'b>) -> &'b [u8] {
    if let Some((&0, rest)) = io.input.split_last() {
        rest
    } else {
        io.input
    }
}
