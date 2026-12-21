#![forbid(unsafe_code)]

//! Edit: a safe-Rust text-editing engine with a message-style API.
//! It speaks the classic editing-component message interface (`SCI_*` messages).
//!
//! The crate is platform independent: no filesystem, no threads, no GUI.
//! Hosts own storage on disk and drive the engine through [`Editor::dispatch`]
//! or the typed document API.
//!
//! - [`document`] — UTF-8 document model with line indexing and styling.
//! - [`undo`] — undo history with grouping, coalescing, and save points.
//! - [`search`] — literal and regex search with upstream `SCFIND_*` flags.
//! - [`messages`] — the `SCI_*` message enum with upstream message numbers.
//! - [`editor`] — caret, selection, target range, and message dispatch.
//! - [`gapvec`] — the gap buffer primitive used for text and style storage.

pub mod autoc;
pub mod casetables;
pub mod change_history;
pub mod charcase;
pub mod charcategory;
pub mod charcategorytables;
pub mod charclass;
pub mod dbcs;
pub mod decorations;
pub mod document;
pub mod editor;
pub mod element;
pub mod gapvec;
pub mod keymap;
pub mod lexer;
pub mod lexer_instance;
pub mod margin_text;
pub mod messages;
pub mod notification;
pub mod perline;
pub mod representation;
pub mod runstyles;
pub mod search;
pub mod selection;
pub mod structs;
pub mod styletable;
pub mod tabstops;
pub mod undo;
pub mod wrap;

pub use decorations::{Decorations, INDICATOR_IME, INDICATOR_MAX, IndicatorAttributes};
pub use document::{Document, EolMode, Error};
pub use editor::{CP_UTF8, Editor, MessageIO};
pub use lexer_instance::LexerInstance;
pub use messages::Message;

pub use wrap::{WidthTable, WrapParams};

pub use notification::{
    AutoCNotification, MacroRecordNotification, Modification, autoc_codes, modification_flags,
};
pub use perline::{
    FOLD_LEVEL_BASE, FOLD_LEVEL_HEADER_FLAG, FOLD_LEVEL_NUMBER_MASK, FOLD_LEVEL_WHITE_FLAG,
    FoldExpanded, FoldLevels, LineMarkers, LineStates, MARKER_MAX,
};
pub use runstyles::{FillResult, RunStyles};
pub use search::find_option;
pub use selection::{Selection, SelectionRange};
pub use undo::{Step, UndoStack};
