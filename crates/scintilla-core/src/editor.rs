//! Editor facade: caret, selection, target range, and the message interface.
//!
//! [`Editor::dispatch`] is the compatibility entry point: a host sends an
//! upstream message number with `wParam`/`lParam` values plus an I/O adapter
//! ([`MessageIO`]) that supplies edit bytes and receives text. A future C-ABI
//! crate maps raw pointers onto the same adapter, keeping the boundary small.

use crate::autoc::AutoComplete;
use crate::charclass::{CLASS_SPACE, CLASS_WORD, CharClassify};
use crate::document::{Document, EolMode, Error as DocError};
use crate::element::{
    ELEMENT_CARET, ELEMENT_SELECTION_ADDITIONAL_BACK, ELEMENT_SELECTION_ADDITIONAL_TEXT,
    ELEMENT_SELECTION_BACK, ELEMENT_SELECTION_TEXT, ELEMENT_WHITE_SPACE, ELEMENT_WHITE_SPACE_BACK,
    ElementColours,
};
use crate::keymap::KeyMap;
use crate::messages::Message;
use crate::notification::{AutoCNotification, autoc_codes};
use crate::notification::{Modification, modification_flags};
use crate::search::{
    compile_regex, expand_replacement, find_backward, find_forward, find_option, owned_captures,
};
use crate::selection::{SEL_LINES, SEL_RECTANGLE, Selection, SelectionRange};
use crate::styletable::{MarginTable, MarkerTable, StyleTable};

/// `SCVS_*` option bit (`ScintillaTypes.h`); the user-accessible bit only
/// affects host-side caret movement, which this engine does not model.
const SCVS_RECTANGULARSELECTION: i32 = 1;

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
pub struct Editor {
    doc: Document,
    /// All selections; `sel` marks the main range (upstream `Selection`).
    sel: Selection,
    target_start: usize,
    target_end: usize,
    search_flags: u32,
    tab_width: usize,
    /// The per-byte character classification (upstream `CharClassify`).
    char_classify: CharClassify,
    /// `SCI_SETBIDIRECTIONAL` state (stored; rendering decides).
    bidirectional: i32,
    /// `SCI_SETFONTLOCALE` name.
    font_locale: String,
    /// `SCI_SETEXTRAASCENT` / `EXTRADESCENT` pixels.
    extra_ascent: isize,
    extra_descent: isize,
    /// `SCI_SETMOUSEDWELLTIME` milliseconds (0 = no dwell events).
    dwell_time: isize,
    /// `SCI_SETMOUSEDOWNCAPTURES` flag (default on).
    mouse_down_captures: bool,
    /// `SCI_SETMOUSESELECTIONRECTANGULARSWITCH` flag.
    mouse_sel_rect_switch: bool,
    /// `SCI_SETDRAGDROPENABLED` flag (default on).
    drag_drop_enabled: bool,
    /// `SCI_SETADDITIONALCARETSBLINK` flag (default on).
    additional_carets_blink: bool,
    /// `SCI_SETADDITIONALCARETSVISIBLE` flag (default on).
    additional_carets_visible: bool,
    /// `SCI_SETIDENTIFIER` control ID.
    identifier: isize,
    /// `SCI_SETSTATUS` status code (`SC_STATUS_*`).
    status: isize,
    /// Bookkeeping for the document lifecycle messages: this engine is
    /// single-document, so `SCI_CREATEDOCUMENT`/`ADDREF`/`RELEASE` track
    /// counts instead of switching the active document.
    doc_refs: usize,
    created_docs: usize,
    /// Capture groups of the last successful regex `SearchInTarget`.
    last_captures: Option<Vec<Option<Vec<u8>>>>,
    /// `SCI_SETMULTIPLESELECTION` flag.
    multiple_selection: bool,
    /// `SCI_SETADDITIONALSELECTIONTYPING` flag.
    additional_selection_typing: bool,
    /// `SCI_SETMULTIPASTE` value (`MultiPaste`).
    multi_paste: i32,
    /// `SCI_SETVIRTUALSPACEOPTIONS` value (`SCVS_*` bits).
    virtual_space_options: i32,
    /// `SCI_SETRECTANGULARSELECTIONMODIFIER` value.
    rectangular_selection_modifier: i32,
    /// `SCI_SETCHANGEHISTORY` value (`ChangeHistoryOption`).
    change_history_option: i32,
    /// `SCI_SETOVERTYPE` flag: typed replacements overwrite the character at
    /// the caret instead of inserting.
    overtype: bool,
    /// `SCI_HIDESELECTION` flag.
    selection_hidden: bool,
    /// `SCI_SETEVENTMASK` value; the host filters notifications with it.
    event_mask: i32,
    /// The AutoComplete state machine (`SCI_AUTOCSHOW` and friends).
    autoc: AutoComplete,
    /// Virtual-space offsets for the target range.
    target_vs_start: usize,
    target_vs_end: usize,
    /// `SCI_SETAUTOMATICFOLD` value (`SC_AUTOMATICFOLD_*` bits).
    automatic_fold: i32,
    /// `SCI_SETFOLDFLAGS` value (view draw flags; stored).
    fold_flags: i32,
    /// `SCI_FOLDDISPLAYTEXTSETSTYLE` value.
    fold_display_text_style: i32,
    /// `SCI_SETIDLESTYLING` value (stored; the host drives styling).
    idle_styling: i32,
    /// `SCI_MULTIEDGEADDLINE` entries: (line, column) pairs.
    multi_edges: Vec<(isize, i32)>,
    /// `SCI_SETMOUSEWHEELCAPTURES` flag.
    mouse_wheel_captures: bool,
    /// `SCI_SETTABDRAWMODE` value (view draw mode; stored).
    tab_draw_mode: i32,
    /// `SCI_SETINDENT` value (0 means the tab size, like upstream).
    indent: usize,
    /// `SCI_SETUSETABS` flag (upstream `Document::useTabs`, default true).
    use_tabs: bool,
    /// `SCI_SETTABINDENTS` flag (upstream `tabIndents`, default false).
    tab_indents: bool,
    /// `SCI_SETBACKSPACEUNINDENTS` flag (upstream `backspaceUnindents`).
    backspace_unindents: bool,
    /// Edge line state: column, mode, colour (`SCI_SETEDGECOLUMN` family).
    edge_column: isize,
    edge_mode: i32,
    edge_colour: u32,
    /// Style definitions indexed by the document styling bytes.
    styles: StyleTable,
    /// Margin definitions (five, upstream `SC_MAX_MARGIN`).
    margins: MarginTable,
    /// Marker definitions (32, upstream `MARKER_MAX` + 1).
    marker_defs: MarkerTable,
    /// The key-to-command map (`SCI_ASSIGNCMDKEY` family).
    keymap: KeyMap,
    /// Element colours (`SCI_SETELEMENTCOLOUR` family and the legacy
    /// selection/caret setters).
    element_colours: ElementColours,
    /// `SCI_SETSELALPHA` value (`SC_ALPHA_NOALPHA` = 256 means opaque).
    sel_alpha: i32,
    /// `SCI_SETSELEOLFILLED` flag.
    sel_eol_filled: bool,
    /// `SCI_SETCARETPERIOD` milliseconds (0 stops blinking).
    caret_period: i32,
    /// `SCI_SETCARETLINEVISIBLE` flag.
    caret_line_visible: bool,
    /// `SCI_SETCARETLINEBACK` colour.
    caret_line_back: u32,
    /// `SCI_SETCARETLINEFRAME` pixel width (0 = filled line).
    caret_line_frame: isize,
    /// `SCI_SETSELECTIONLAYER` value (`Layer`: base/under/over).
    selection_layer: i32,
    /// `SCI_SETCARETLINELAYER` value.
    caret_line_layer: i32,
    /// `SCI_SETCARETLINEHIGHLIGHTSUBLINE` flag.
    caret_line_highlight_subline: bool,
    /// `SCI_SETCARETSTICKY` value (`CaretSticky`: off/on/whitespace).
    caret_sticky: i32,
    /// `SCI_SETCARETWIDTH` pixels (clamped 0..20).
    caret_width: i32,
    /// `SCI_SETCARETSTYLE` value (`CaretStyle` bits; invalid -> Line).
    caret_style: i32,
    /// `SCI_SETVIEWWS` value (`WhiteSpace`: invisible/visiblealways/
    /// visibleafterindentation/onlyindentation).
    view_ws: i32,
    /// `SCI_SETWHITESPACESIZE` dot size (0 = default size).
    whitespace_size: i32,
    /// `SCI_SETVIEWEOL` flag.
    view_eol: bool,
    /// `SCI_SETBUFFEREDDRAW` flag.
    buffered_draw: bool,
    /// `SCI_GETZOOM` level (the zoom commands clamp at +60/-10; `SetZoom`
    /// itself is unclamped, like upstream).
    zoom_level: i32,
    /// `SCI_SETINDENTATIONGUIDES` value (`IndentView`).
    indentation_guides: i32,
    /// `SCI_SETHIGHLIGHTGUIDE` column.
    highlight_guide: isize,
    /// `SCI_ANNOTATIONSETSTYLEOFFSET` (rendering offset, stored).
    annotation_style_offset: i32,
    /// The lexer-interface state (`SCI_SETPROPERTY` family).
    lex_state: crate::lexer::LexState,
    /// `SCI_SETHOTSPOTACTIVEUNDERLINE` flag (default on upstream).
    hotspot_underline: bool,
    /// `SCI_SETHOTSPOTSINGLELINE` flag (default on upstream).
    hotspot_single_line: bool,
    /// `SCI_SETPRINTWRAPMODE` (`Wrap::Word` maps to Word, else None —
    /// exactly the upstream clamp).
    print_wrap_mode: i32,
    /// `SCI_EOLANNOTATIONSETVISIBLE` mode (`EOLAnnotationVisible`).
    eol_annotation_visible: i32,
    /// `SCI_EOLANNOTATIONSETSTYLEOFFSET`.
    eol_annotation_style_offset: i32,
    /// `SCI_BRACEHIGHLIGHTINDICATOR` state: (set?, indicator).
    brace_highlight_indicator: (bool, i32),
    /// `SCI_BRACEBADLIGHTINDICATOR` state.
    brace_bad_light_indicator: (bool, i32),
    /// `SCI_BRACEHIGHLIGHT`/`BADLIGHT` positions (rendering reads these).
    brace_highlight: (isize, isize),
    brace_bad_light: isize,
    /// `SCI_SEARCHANCHOR` position for the incremental search commands.
    search_anchor: usize,
    /// `SCI_SETLENGTHFORENCODE`.
    length_for_encode: usize,
    /// `SCI_SETXCARETPOLICY` / `SETYCARETPOLICY` / `SETVISIBLEPOLICY`
    /// `(policy, slop)` pairs, stored for the future renderer.
    caret_x_policy: (i32, i32),
    caret_y_policy: (i32, i32),
    visible_policy: (i32, i32),
    /// `SCI_SETMOVEEXTENDSSELECTION`.
    move_extends_selection: bool,
    /// `SCI_SETADDITIONALSELALPHA` (alpha 0..=255, default 256 = opaque).
    additional_sel_alpha: i32,
    /// `SCI_FINDINDICATORSHOW/FLASH` stored range for the renderer.
    find_indicator: (isize, isize),
    /// Per-line explicit tab stops (`SCI_ADDTABSTOP` family).
    tab_stops: crate::tabstops::TabStops,
    /// Pending RGBA image dimensions (`SCI_RGBAIMAGESETWIDTH/HEIGHT`).
    rgba_image_width: i32,
    rgba_image_height: i32,
    rgba_image_scale: i32,
    /// `SCI_SETMARGINLEFT/RIGHT` pixel padding per margin.
    margin_left: i32,
    margin_right: i32,
    /// `SCI_SETH/VSCROLLBAR` visibility flags (default on).
    h_scrollbar: bool,
    v_scrollbar: bool,
    /// `SCI_SETMARGINOPTIONS` (`MarginOption` bits).
    margin_options: i32,
    /// `SCI_SETCARETLINEBACKALPHA` (`Alpha`; SC_ALPHA_NOALPHA flips the
    /// caret-line layer to base, like upstream).
    caret_line_back_alpha: i32,
    /// `SCI_SETCARETLINEVISIBLEALWAYS`.
    caret_line_always: bool,
    /// `SCI_SETCHARACTERCATEGORYOPTIMIZATION` (stored for the doc's
    /// character-category cache sizing).
    character_category_optimization: i32,
    /// `SCI_SETTABMINIMUMWIDTH` pixels.
    tab_minimum_width: i32,
    /// `SCI_SETFOCUS` state.
    has_focus: bool,
    /// `SCI_SETCURSOR` (`CursorShape`).
    cursor_shape: i32,
    /// `SCI_SETCONTROLCHARSYMBOL` (0 = the built-in pictures).
    control_char_symbol: i32,
    /// `SCI_SETIMEINTERACTION`.
    ime_interaction: i32,
    /// `SCI_SETPOSITIONCACHE` (layout cache size).
    position_cache: i32,
    /// `SCI_SETACCESSIBILITY` (`Accessibility`).
    accessibility: i32,
    /// `SCI_SETCOMMANDEVENTS` (SCN_COMMAND notifications on/off).
    command_events: bool,
    /// `SCI_SETUNDOSELECTIONHISTORY` (selection history in undo).
    undo_selection_history: bool,
    /// `SCI_SETLAYOUTTHREADS` (parallel layout threads).
    layout_threads: i32,
    /// `SCI_SETSCALETECHNIQUE`.
    scale_technique: i32,
    /// `SCI_USEPOPUP` (`PopUp` bits).
    use_popup: i32,
    /// `SCI_STARTRECORD`/`STOPRECORD` macro recorder state.
    recording: bool,
    /// Queued `SCN_MACRORECORD` steps, drained by
    /// `Editor::take_macro_records`.
    macro_records: Vec<crate::notification::MacroRecordNotification>,
    /// Call tip state (upstream `CallTip`): active flag, start
    /// position, text, highlight range, colours, tab size, above flag.
    call_tip_active: bool,
    call_tip_pos_start: usize,
    call_tip_text: Vec<u8>,
    call_tip_highlight: (isize, isize),
    call_tip_colour_bg: u32,
    call_tip_colour_fore: u32,
    call_tip_colour_hlt: u32,
    call_tip_tab_size: i32,
    call_tip_above: bool,
    /// `SCI_SETPRINTMAGNIFICATION` value.
    print_magnification: i32,
    /// `SCI_SETPRINTCOLOURMODE` value.
    print_colour_mode: i32,
    /// `SCI_SETLAYOUTCACHE` value (`Cache`).
    layout_cache: i32,
    /// `SCI_SETTECHNOLOGY` value (stored; no rendering side effects).
    technology: i32,
    /// `SCI_SETPHASESDRAW` value (`PhasesDraw`).
    phases_draw: i32,
    /// `SCI_SETFONTQUALITY` bits stored in `extraFontFlag`.
    font_quality: i32,
    /// `DocumentOption` bits from `SCI_CREATEDOCUMENT` (upstream
    /// `pdoc->Options()`): `StylesNone` 0x1, `TextLarge` 0x100.
    document_options: i32,
    /// Character representations (`SCI_SETREPRESENTATION` family).
    representations: crate::representation::Representations,
    /// `SCI_SETWRAPMODE` (`Wrap`: none/word/char/whitespace).
    wrap_mode: i32,
    /// `SCI_SETWRAPINDENTMODE` (`WrapIndentMode`).
    wrap_indent_mode: i32,
    /// `SCI_SETWRAPSTARTINDENT` (visual start indent, default 4).
    wrap_start_indent: i32,
    /// Undo selection history (upstream `ModelState::historyForUndo`):
    /// the staged snapshot (index + serialized selection) and the
    /// committed stack, keyed by undo action index.
    undo_sel_index: isize,
    undo_sel_staged: Option<String>,
    undo_sel_stack: std::collections::BTreeMap<isize, String>,
    /// Redo selection history (upstream `historyForRedo`).
    redo_sel_stack: std::collections::BTreeMap<isize, String>,
    /// A pending undo/redo selection restore, applied after the
    /// event-driven selection moves in `send`.
    pending_history_restore: Option<bool>,
    /// The undo stack index the pending undo started from: the redo
    /// matching that undo ends there, so it is the redo-snapshot key.
    pending_redo_key: Option<isize>,
    /// The host-measured font metrics (upstream `vstyle` widths). None
    /// until the integration supplies them; the width-dependent
    /// messages keep their documented no-metrics defaults then.
    width_table: Option<crate::wrap::WidthTable>,
    /// Per-style font metrics (upstream `vs.styles[style]`'s font):
    /// a host-measured width table for each styled byte run. The
    /// base table in `width_table` covers default-styled text.
    style_width_tables: std::collections::BTreeMap<u8, crate::wrap::WidthTable>,
    /// The wrap width in pixels (upstream `Editor::wrapWidth`, the
    /// client text area width; supplied by the host window).
    wrap_width: isize,
    /// `SCI_SETWRAPVISUALFLAGS` (`WrapVisualFlag` bits).
    wrap_visual_flags: i32,
    /// `SCI_SETWRAPVISUALFLAGSLOCATION` bits.
    wrap_visual_flags_location: i32,
    /// Fold margin colours (upstream `OptionalColour`: `None` until set,
    /// `use=0` resets).
    fold_margin_colour: Option<u32>,
    fold_margin_hi_colour: Option<u32>,
    /// The first visible line (`SCI_SETFIRSTVISIBLELINE`); view state the
    /// host renderer reads back.
    top_line: isize,
    /// Horizontal scroll offset in pixels (`SCI_SETXOFFSET`).
    x_offset: isize,
    /// `SCI_SETSCROLLWIDTH` (the widest line the host should allow).
    scroll_width: isize,
    /// `SCI_SETSCROLLWIDTHTRACKING` flag.
    scroll_width_tracking: bool,
    /// `SCI_SETENDATLASTLINE` flag (default on: no scrolling past the end).
    end_at_last_line: bool,
    /// The engine-side clipboard (`SCI_COPY` family); the host bridges this
    /// to the OS clipboard if it wants shared state.
    clipboard: Vec<u8>,
    /// `SCI_SETPASTECONVERTENDINGS` flag (default true, like upstream).
    paste_convert_endings: bool,
    /// `SCI_SETCOPYSEPARATOR` bytes appended between copied lines.
    copy_separator: Vec<u8>,
    /// `SCI_SETDEFAULTFOLDDISPLAYTEXT` bytes.
    default_fold_display_text: Vec<u8>,
    /// Queued `SCN_NEEDSHOWN` events: (first line, line count).
    need_shown: Vec<(usize, usize)>,
    /// True when the current dispatch already repositioned the main range
    /// (the tail edit shift then leaves it alone).
    main_repositioned: bool,
    /// True when the current dispatch placed every range itself and the
    /// tail must not shift any of them.
    ranges_final: bool,
    /// Notifications drained from the document, awaiting the host.
    notifications: Vec<Modification>,
    autoc_notifications: Vec<AutoCNotification>,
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
            sel: Selection::new(),
            target_start: 0,
            target_end: 0,
            search_flags: 0,
            tab_width: 8,
            char_classify: CharClassify::default_with_word(),
            bidirectional: 0,
            font_locale: String::new(),
            extra_ascent: 0,
            extra_descent: 0,
            dwell_time: 0,
            mouse_down_captures: true,
            mouse_sel_rect_switch: false,
            drag_drop_enabled: true,
            additional_carets_blink: true,
            additional_carets_visible: true,
            identifier: 0,
            status: 0,
            doc_refs: 1,
            created_docs: 0,
            last_captures: None,
            multiple_selection: false,
            additional_selection_typing: false,
            multi_paste: 0,
            virtual_space_options: 0,
            rectangular_selection_modifier: 0,
            change_history_option: 0,
            overtype: false,
            selection_hidden: false,
            event_mask: 0x7F_FF_FF, // upstream default: EventMaskAll
            autoc: AutoComplete::default(),
            target_vs_start: 0,
            target_vs_end: 0,
            automatic_fold: 0,
            fold_flags: 0,
            fold_display_text_style: 0,
            idle_styling: 0,
            multi_edges: Vec::new(),
            mouse_wheel_captures: true,
            tab_draw_mode: 0,
            indent: 0,
            use_tabs: true,
            tab_indents: false,
            backspace_unindents: false,
            edge_column: 0,
            edge_mode: 0,
            edge_colour: 0,
            styles: StyleTable::default(),
            margins: MarginTable::default(),
            marker_defs: MarkerTable::default(),
            keymap: KeyMap::new(),
            element_colours: ElementColours::default(),
            sel_alpha: 256,
            sel_eol_filled: false,
            caret_period: 500,
            caret_line_visible: false,
            caret_line_back: 0xFF_EE_EE_EE,
            caret_line_frame: 0,
            selection_layer: 0,
            caret_line_layer: 0,
            caret_line_highlight_subline: false,
            caret_sticky: 0,
            caret_width: 1,
            caret_style: 1,
            view_ws: 0,
            whitespace_size: 0,
            view_eol: false,
            buffered_draw: true,
            zoom_level: 0,
            indentation_guides: 0,
            highlight_guide: 0,
            print_magnification: 0,
            annotation_style_offset: 0,
            lex_state: crate::lexer::LexState::default(),
            hotspot_underline: true,
            hotspot_single_line: true,
            print_wrap_mode: 0,
            eol_annotation_visible: 0,
            eol_annotation_style_offset: 0,
            brace_highlight_indicator: (false, 0),
            brace_bad_light_indicator: (false, 0),
            brace_highlight: (-1, -1),
            brace_bad_light: -1,
            search_anchor: 0,
            length_for_encode: 0,
            caret_x_policy: (0, 0),
            caret_y_policy: (0, 0),
            visible_policy: (0, 0),
            move_extends_selection: false,
            additional_sel_alpha: 256,
            find_indicator: (-1, -1),
            tab_stops: crate::tabstops::TabStops::default(),
            rgba_image_width: 0,
            rgba_image_height: 0,
            rgba_image_scale: 100,
            margin_left: 0,
            margin_right: 0,
            h_scrollbar: true,
            v_scrollbar: true,
            margin_options: 0,
            caret_line_back_alpha: 256,
            caret_line_always: false,
            character_category_optimization: 0,
            tab_minimum_width: 0,
            has_focus: false,
            cursor_shape: -1,
            control_char_symbol: 0,
            ime_interaction: 0,
            position_cache: 0,
            accessibility: 0,
            command_events: true,
            undo_selection_history: true,
            layout_threads: 1,
            scale_technique: 0,
            use_popup: 1,
            recording: false,
            call_tip_active: false,
            call_tip_pos_start: 0,
            call_tip_text: Vec::new(),
            call_tip_highlight: (0, 0),
            call_tip_colour_bg: 0xFF_FF_FF,
            call_tip_colour_fore: 0,
            call_tip_colour_hlt: 0,
            call_tip_tab_size: 0,
            call_tip_above: false,
            print_colour_mode: 0,
            layout_cache: 0,
            technology: 0,
            phases_draw: 1,
            font_quality: 0,
            document_options: 0,
            representations: crate::representation::Representations::default(),
            wrap_mode: 0,
            wrap_indent_mode: 0,
            wrap_start_indent: 4,
            undo_sel_index: -1,
            undo_sel_staged: None,
            undo_sel_stack: std::collections::BTreeMap::new(),
            redo_sel_stack: std::collections::BTreeMap::new(),
            pending_history_restore: None,
            pending_redo_key: None,
            width_table: None,
            style_width_tables: std::collections::BTreeMap::new(),
            wrap_width: 0,
            wrap_visual_flags: 0,
            wrap_visual_flags_location: 0,
            fold_margin_colour: None,
            fold_margin_hi_colour: None,
            top_line: 0,
            x_offset: 0,
            scroll_width: 0,
            scroll_width_tracking: false,
            end_at_last_line: true,
            clipboard: Vec::new(),
            paste_convert_endings: true,
            copy_separator: Vec::new(),
            default_fold_display_text: Vec::new(),
            need_shown: Vec::new(),
            main_repositioned: false,
            ranges_final: false,
            notifications: Vec::new(),
            autoc_notifications: Vec::new(),
            macro_records: Vec::new(),
        }
    }

    /// Takes every notification queued since the last call, in order
    /// (upstream `SCN_MODIFIED` and friends).
    pub fn take_notifications(&mut self) -> Vec<Modification> {
        std::mem::take(&mut self.notifications)
    }
    /// Upstream `Editor::NotifyMacroRecord`: record one dispatched step
    /// when the message is in the upstream allow-list. Display and
    /// scrolling messages and `NewLine` are filtered out (`NewLine` is
    /// re-recorded as `ReplaceSel` from the newline command itself,
    /// exactly like upstream). Text-taking messages also carry their
    /// string parameter through `text`.
    fn record_step(&mut self, message: Message, wparam: usize, lparam: isize, io: &MessageIO<'_>) {
        if !macro_recordable(message) {
            return;
        }
        // Parameter conventions differ per message: ReplaceSel and
        // InsertText take NUL-terminated text (InsertText's wparam is
        // the position); AddText and AppendText take wparam length
        // bytes with no terminator.
        let text = match message {
            Message::ReplaceSel | Message::InsertText => Some(nul_terminated_input(io).to_vec()),
            Message::AddText | Message::AppendText => Some(sized_input(io, wparam).to_vec()),
            _ => None,
        };
        self.macro_records
            .push(crate::notification::MacroRecordNotification {
                message: message.code(),
                wparam,
                lparam,
                text,
            });
    }

    /// Drains queued `SCN_NEEDSHOWN` events: hidden lines that were touched
    /// by an edit (upstream `NotifyNeedShown`).
    pub fn take_need_shown(&mut self) -> Vec<(usize, usize)> {
        std::mem::take(&mut self.need_shown)
    }

    /// Upstream `ModelState::RememberSelectionForUndo`: stage the
    /// current selection against the undo index it precedes (called
    /// on user edits with `USER | BEFORE_*` semantics).
    fn remember_selection_for_undo(&mut self, index: isize) {
        self.undo_sel_index = index;
        self.undo_sel_staged = Some(self.sel.to_serialized());
    }

    /// Upstream `ModelState::RememberSelectionOntoStack`: commit the
    /// staged snapshot when the next undo action landed at
    /// `staged_index + 1` (coalesced actions keep the first snapshot).
    fn remember_selection_onto_stack(&mut self, index: isize) {
        // The staged snapshot keys to the action that follows the
        // staged undo current; a user edit can span several flat undo
        // steps (a group), so the after-current can be further ahead.
        // The first snapshot on a key wins (upstream: coalesced actions
        // keep the first selection).
        if self.undo_sel_index >= 0 {
            let key = self.undo_sel_index + 1;
            if !self.undo_sel_stack.contains_key(&key) {
                if let Some(snap) = self.undo_sel_staged.take() {
                    self.undo_sel_stack.insert(key, snap);
                }
            } else {
                self.undo_sel_staged = None;
            }
        }
        let _ = index;
    }

    /// Upstream `Editor::RestoreSelection` without the scroll
    /// tracking: restore the history selection for the undo/redo
    /// direction (`undo` reads `current + 1` because the undo already
    /// happened; `redo` reads `current`). Returns true when a stored
    /// selection was applied.
    fn restore_selection_history(&mut self, history_undo: bool) -> bool {
        let index = self.doc.undo_current() + if history_undo { 1 } else { 0 };
        let snapshot = if history_undo {
            self.undo_sel_stack.get(&index).cloned()
        } else {
            self.redo_sel_stack.get(&index).cloned()
        };
        match snapshot {
            Some(s) if !s.is_empty() => {
                let restored = crate::selection::Selection::from_serialized(&s);
                self.sel = restored;
                self.main_repositioned = true;
                true
            }
            _ => false,
        }
    }

    /// Upstream `ModelState::TruncateUndo`: drop history entries at or
    /// after `index` (on `SCI_SETUNDOCURRENT` rewinds).
    fn truncate_selection_history(&mut self, index: isize) {
        self.undo_sel_stack.retain(|&k, _| k < index);
        self.redo_sel_stack.retain(|&k, _| k < index);
    }

    /// Attaches a lexer instance (upstream `SCI_SETILEXER` /
    /// `LexInterface::SetInstance`; the pointer handoff cannot cross
    /// the crate boundary so the Lexilla-RS crate calls this with its
    /// `LexerInstance` implementation). The lexer language follows
    /// the instance's name.
    pub fn set_lexer(&mut self, instance: Box<dyn crate::lexer_instance::LexerInstance>) {
        self.lex_state.set_instance(instance);
    }

    /// Supplies the host font metrics (upstream `vstyle`'s average
    /// character width, space width, and per-byte advances). Until
    /// this is called, the width-dependent messages (`SCI_TEXTWIDTH`,
    /// `SCI_TEXTHEIGHT`, `SCI_WRAPCOUNT`, `SCI_LINESSPLIT`) keep their
    /// documented no-metrics defaults — a headless engine has no font.
    /// Lays one document line out with the host metrics (upstream
    /// `RetrieveLineLayout` + `LayoutLine`): the wrap break starts and
    /// the byte x-positions of the line's content (terminator
    /// excluded). None without host metrics — the no-metrics default.
    fn line_layout(&self, line: usize) -> Option<(Vec<usize>, Vec<isize>)> {
        let table = self.width_table.as_ref()?;
        let _ = table;
        let mut line_bytes = self.doc.line_bytes(line).ok()?;
        while matches!(line_bytes.last(), Some(b'\n') | Some(b'\r')) {
            line_bytes.pop();
        }
        let line_start = self.doc.line_start(line).ok()?;
        let stops = self.tab_stops.stops_for(line);
        let positions = if self.style_width_tables.is_empty() {
            crate::wrap::byte_positions(&line_bytes, table, self.tab_width, &stops)
        } else {
            // Per-style metrics: each byte advances by its own
            // style's table (upstream measures through
            // `vs.styles[style].font`), tabs expanding in the tab's
            // style.
            let mut positions = Vec::with_capacity(line_bytes.len() + 1);
            let mut x = 0isize;
            let mut column = 0usize;
            for (i, &byte) in line_bytes.iter().enumerate() {
                positions.push(x);
                let table_i = self
                    .table_for_style(self.doc.style_at(line_start + i))
                    .unwrap();
                if byte == b'\t' {
                    let next_stop = if stops.is_empty() {
                        (column / self.tab_width.max(1) + 1) * self.tab_width.max(1)
                    } else {
                        match stops.iter().find(|&&s| s > column) {
                            Some(&s) => s,
                            None => (column / self.tab_width.max(1) + 1) * self.tab_width.max(1),
                        }
                    };
                    x += table_i.width_of(byte) * (next_stop - column) as isize;
                    column = next_stop;
                } else {
                    x += table_i.width_of(byte);
                    column += 1;
                }
            }
            positions.push(x);
            positions
        };
        let params = crate::wrap::WrapParams {
            wrap_state: self.wrap_mode,
            wrap_width: self.wrap_width,
            visual_flags: self.wrap_visual_flags,
            indent_mode: self.wrap_indent_mode,
            visual_start_indent: self.wrap_start_indent,
            indent_size: self.indent,
            tab_width: self.tab_width,
            tab_stops: stops,
            ave_char_width: table.ave_char_width,
            space_width: table.space_width,
        };
        let starts = crate::wrap::wrap_breaks(&line_bytes, &positions, &params);
        Some((starts, positions))
    }

    /// The wrap indent of one laid-out line in pixels (upstream
    /// recomputes it inside `LayoutLine`; the headless layout exposes
    /// it for the wrapped-line x shift).
    fn line_wrap_indent(
        &self,
        line: usize,
        starts: &[usize],
        positions: &[isize],
    ) -> Option<isize> {
        let table = self.width_table.as_ref()?;
        if starts.len() <= 1 {
            return Some(0);
        }
        let mut line_bytes = self.doc.line_bytes(line).ok()?;
        while matches!(line_bytes.last(), Some(b'\n') | Some(b'\r')) {
            line_bytes.pop();
        }
        let mut wrap_indent: isize = match self.wrap_indent_mode {
            crate::wrap::WRAP_INDENT_FIXED => {
                self.wrap_start_indent as isize * table.ave_char_width
            }
            crate::wrap::WRAP_INDENT_SAME => 0,
            crate::wrap::WRAP_INDENT_INDENT => self.indent as isize * table.space_width,
            crate::wrap::WRAP_INDENT_DEEP_INDENT => self.indent as isize * 2 * table.space_width,
            _ => 0,
        };
        if self.wrap_indent_mode != crate::wrap::WRAP_INDENT_FIXED {
            for (i, &byte) in line_bytes.iter().enumerate() {
                if byte != b' ' && byte != b'\t' {
                    wrap_indent += positions[i];
                    break;
                }
            }
            let content_width = self.wrap_width.max(20);
            if wrap_indent > content_width - table.ave_char_width * 15 {
                wrap_indent = match self.wrap_indent_mode {
                    crate::wrap::WRAP_INDENT_INDENT => self.indent as isize * table.space_width,
                    crate::wrap::WRAP_INDENT_DEEP_INDENT => {
                        self.indent as isize * 2 * table.space_width
                    }
                    _ => self.wrap_start_indent as isize * table.ave_char_width,
                };
            }
            if self.wrap_visual_flags & crate::wrap::WRAP_VISUAL_FLAG_START != 0
                && wrap_indent < table.ave_char_width
            {
                wrap_indent = table.ave_char_width;
            }
        }
        Some(wrap_indent)
    }

    pub fn set_char_width_table(&mut self, table: crate::wrap::WidthTable) {
        self.width_table = Some(table);
    }

    /// Supplies the font metrics for one style (upstream
    /// `vs.styles[style]`'s measured font). `SCI_TEXTWIDTH` and the
    /// line layout use it for bytes carrying that style byte; bytes
    /// with no per-style table fall back to the base table.
    pub fn set_style_width_table(&mut self, style: u8, table: crate::wrap::WidthTable) {
        self.style_width_tables.insert(style, table);
    }

    /// The width table for a style byte: the per-style table when the
    /// host supplied one, otherwise the base table.
    fn table_for_style(&self, style: u8) -> Option<&crate::wrap::WidthTable> {
        self.style_width_tables
            .get(&style)
            .or(self.width_table.as_ref())
    }

    /// The wrap width in pixels: the client text area's width the host
    /// window reports (upstream `Editor::wrapWidth`).
    pub fn set_wrap_width(&mut self, width: isize) {
        self.wrap_width = width.max(0);
    }

    /// Drains the AutoComplete-family notifications
    /// (`SCN_AUTOCSELECTION`, `SCN_AUTOCCOMPLETED`, `SCN_AUTOCCANCELLED`,
    /// `SCN_USERLISTSELECTION`).
    pub fn take_autoc_notifications(&mut self) -> Vec<AutoCNotification> {
        std::mem::take(&mut self.autoc_notifications)
    }

    /// The queued notifications without draining them.
    pub fn notifications(&self) -> &[Modification] {
        &self.notifications
    }

    /// Drains the recorded macro steps emitted since the last call
    /// (upstream `SCN_MACRORECORD`). Order is dispatch order; the
    /// queue fills only between `SCI_STARTRECORD` and
    /// `SCI_STOPRECORD`, and `NewLine` is re-recorded as
    /// `SCI_REPLACESEL` exactly like upstream.
    pub fn take_macro_records(&mut self) -> Vec<crate::notification::MacroRecordNotification> {
        std::mem::take(&mut self.macro_records)
    }

    /// The queued macro steps without draining them.
    pub fn macro_records(&self) -> &[crate::notification::MacroRecordNotification] {
        &self.macro_records
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.doc
    }

    pub fn current_position(&self) -> usize {
        self.sel.caret()
    }

    pub fn anchor(&self) -> usize {
        self.sel.anchor()
    }

    pub fn selection_start(&self) -> usize {
        self.sel.anchor().min(self.sel.caret())
    }

    pub fn selection_end(&self) -> usize {
        self.sel.anchor().max(self.sel.caret())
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
        self.main_repositioned = true;
        let len = self.doc.len();
        self.sel.set_main_positions(anchor.min(len), caret.min(len));
    }

    /// Repositions the main range's caret, marking it as manually placed for
    /// the tail edit shift.
    fn set_caret_main(&mut self, caret: usize) {
        self.main_repositioned = true;
        self.sel.set_caret(caret);
    }

    /// Repositions the main range's anchor, marking it as manually placed.
    fn set_anchor_main(&mut self, anchor: usize) {
        self.main_repositioned = true;
        self.sel.set_anchor(anchor);
    }

    /// The word (or run) boundaries around `caret` (upstream
    /// `ExtendWordSelect` used by `MultipleSelectAdd`): a caret inside or at
    /// the edge of a word expands to the word, other characters expand to
    /// their class run.
    fn word_boundaries_at(&self, caret: usize) -> (usize, usize) {
        let table = self.word_chars();
        let len = self.doc.len();
        let class = |pos: usize| -> u8 {
            let b = self.doc.byte_at(pos);
            if table[b as usize] {
                0
            } else if b == b' ' || b == b'\t' {
                1
            } else {
                2
            }
        };
        if caret >= len {
            return (caret, caret);
        }
        let cls = class(caret);
        let on_word = cls == 0 || (caret > 0 && class(caret - 1) == 0);
        let target = if on_word { 0 } else { cls };
        let mut start = caret;
        while start > 0 && class(start - 1) == target {
            start -= 1;
        }
        let mut end = caret;
        while end < len && class(end) == target {
            end += 1;
        }
        (start, end)
    }

    /// Upstream `MultipleSelectAdd`: with an empty selection (or when
    /// multiple selection is off) the word at the caret becomes the main
    /// selection; otherwise the main selection's text is searched in the
    /// target range excluding the selection (after it, then before it), and
    /// each match is added as the new main selection.
    fn multiple_select_add(&mut self, each: bool) {
        let main = self.sel_main_range();
        if main.is_empty() || !self.multiple_selection {
            let (start, end) = self.word_boundaries_at(main.caret);
            self.set_sel_raw(start, end);
            return;
        }
        let selected = self
            .doc
            .slice_copy(main.start()..main.end())
            .unwrap_or_default();
        if selected.is_empty() {
            return;
        }
        let target_start = self.target_start.min(self.target_end);
        let target_end = self.target_start.max(self.target_end);
        let mut search_ranges: Vec<(usize, usize)> = Vec::new();
        let after_end = main.end().min(target_end);
        if main.end() < target_end {
            search_ranges.push((after_end, target_end));
        }
        if target_start < main.start() {
            search_ranges.push((target_start, main.start()));
        }
        let word_chars = self.word_chars();
        let flags = self.search_flags;
        for (from, to) in search_ranges {
            let mut search_start = from;
            loop {
                let region = self.doc.slice_copy(search_start..to).unwrap_or_default();
                let found =
                    match crate::search::find_forward(&region, 0, &selected, flags, &word_chars) {
                        Ok(Some(m)) => Some((search_start + m.start, search_start + m.end)),
                        _ => None,
                    };
                match found {
                    Some((pos, end)) => {
                        self.sel.add_selection(pos, end);
                        if !each {
                            return;
                        }
                        search_start = end;
                    }
                    None => break,
                }
            }
        }
    }

    /// The word/line deletion commands (upstream `DeletionCommandOrSimilar`,
    /// Editor.cxx ~3860).
    fn deletion_command(&mut self, command: DeletionCommand) {
        let leftwards = matches!(
            command,
            DeletionCommand::WordLeft | DeletionCommand::LineLeft
        );
        // Without additional selection typing the additional ranges are
        // dropped first and only the main selection is edited.
        if !self.additional_selection_typing && self.sel.count() > 1 {
            let main = self.sel.range_main();
            self.sel.set_selection(main.anchor, main.caret);
        }
        let materialized = self.sel_ranges();
        let grouped = materialized.len() > 1 || !leftwards;
        if grouped {
            self.doc.begin_undo_action();
        }
        let mut ranges: Vec<SelectionRange> = materialized;
        for i in 0..ranges.len() {
            let caret = ranges[i].caret;
            let line = self.doc.line_from_position(caret);
            let (start, end) = match command {
                DeletionCommand::WordLeft => {
                    (self.navigation_position(NavCommand::WordLeft, caret), caret)
                }
                DeletionCommand::WordRight => (
                    caret,
                    self.navigation_position(NavCommand::WordRight, caret),
                ),
                DeletionCommand::WordRightEnd => (
                    caret,
                    self.navigation_position(NavCommand::WordRightEnd, caret),
                ),
                DeletionCommand::LineLeft => (self.doc.line_start(line).unwrap_or(0), caret),
                DeletionCommand::LineRight => {
                    (caret, self.doc.line_end_position(line).unwrap_or(caret))
                }
                DeletionCommand::Line => {
                    // Delete every line the range touches.
                    let end_line = self.doc.line_from_position(ranges[i].end());
                    let from = self.doc.line_start(line).unwrap_or(0);
                    let to = if end_line + 1 < self.doc.line_count() {
                        self.doc.line_start(end_line + 1).unwrap_or(self.doc.len())
                    } else {
                        self.doc.len()
                    };
                    (from, to)
                }
            };
            if start < end && self.doc.delete_range(start..end).is_ok() {
                // This edit is before every remaining range; shift them
                // by its net size.
                let net = (end - start) as isize;
                for later in ranges[i + 1..].iter_mut() {
                    later.anchor = if later.anchor >= end {
                        later.anchor - net as usize
                    } else {
                        later.anchor.min(start)
                    };
                    later.caret = if later.caret >= end {
                        later.caret - net as usize
                    } else {
                        later.caret.min(start)
                    };
                }
            }
            // The caret lands at the deletion start.
            ranges[i] = SelectionRange::new(start, start);
        }
        self.sel.set_ranges(ranges);
        self.main_repositioned = true;
        self.ranges_final = true;
        self.sel.remove_duplicates();
        if grouped {
            self.doc.end_undo_action();
        }
    }

    /// The selected-line block for line operations (upstream `MoveSelectedLines`
    /// pre-processing): the block starts at its first line's beginning and ends
    /// at the beginning of the following line; `append_eol` is set when the
    /// block reaches the document end without a terminator.
    fn selected_line_block(&self) -> (usize, usize, bool) {
        let range = self.sel.range_main();
        let selection_start = range.start();
        let selection_end = range.end();
        let start_line = self.doc.line_from_position(selection_start);
        let start = self.doc.line_start(start_line).unwrap_or(0);
        let end_line = self.doc.line_from_position(selection_end);
        let mut end = selection_end;
        let mut append_eol = false;
        let line_start_of_end = self.doc.line_start(end_line).unwrap_or(selection_end);
        if selection_end > line_start_of_end || start == selection_end {
            end = self.doc.line_start(end_line + 1).unwrap_or(self.doc.len());
            append_eol = end == self.doc.len() && self.doc.line_from_position(end) == end_line;
        }
        (start, end, append_eol)
    }

    /// Upstream `MoveSelectedLines`: swaps the selected-line block with the
    /// line above (`delta < 0`) or below (`delta > 0`), keeping the selection
    /// on the moved block.
    fn move_selected_lines(&mut self, delta: isize) {
        let doc_len = self.doc.len();
        let (start, end, append_eol) = self.selected_line_block();
        let end_line = self.doc.line_from_position(end);
        let doc_end_line_empty = self.doc.line_start(end_line).unwrap_or(doc_len) == doc_len;
        if (start == 0 && delta < 0)
            || (end == doc_len && delta > 0 && !doc_end_line_empty)
            || (start == end && !(delta < 0 && doc_end_line_empty && end == doc_len))
        {
            return;
        }
        let eol = String::from_utf8_lossy(self.doc.eol_mode().bytes()).into_owned();
        let block = self.doc.slice_copy(start..end).unwrap_or_default();
        let mut block_text = String::from_utf8_lossy(&block).into_owned();
        if append_eol {
            block_text.push_str(&eol);
        }
        self.doc.begin_undo_action();
        if delta < 0 {
            let above_line = self.doc.line_from_position(start) - 1;
            let dest = self.doc.line_start(above_line).unwrap_or(0);
            // When the block lacks its own terminator, the line above loses
            // its EOL to the moved block (upstream grabs `start - 1`).
            let grab = if append_eol { 1 } else { 0 };
            let above = self.doc.slice_copy(dest..start - grab).unwrap_or_default();
            let above = String::from_utf8_lossy(&above).into_owned();
            let _ = self
                .doc
                .replace_range(dest..end, &(block_text.clone() + &above));
            self.set_sel_raw(dest + block_text.len(), dest);
        } else {
            let below_end = self.doc.line_start(end_line + 1).unwrap_or(doc_len);
            let below = self.doc.slice_copy(end..below_end).unwrap_or_default();
            let below = String::from_utf8_lossy(&below).into_owned();
            if below.is_empty() && !append_eol && end == below_end {
                // Nothing below the block: the document cannot change and the
                // caret moves onto the empty end line (upstream net effect).
                self.doc.end_undo_action();
                self.set_sel_raw(below_end, below_end);
                return;
            }
            let (replacement, moved) = if !below.is_empty() && !below.ends_with('\n') {
                // The last line has no terminator: it moves between the two
                // parts, so the block gives up its own trailing EOL
                // (upstream net effect when the selection reaches the last
                // line's start).
                let body = block_text
                    .strip_suffix(&eol)
                    .unwrap_or(&block_text)
                    .to_owned();
                let text = below.clone() + &eol + &body;
                (text, body)
            } else {
                let text = below.clone() + &block_text;
                (text, block_text.clone())
            };
            let _ = self.doc.replace_range(start..below_end, &replacement);
            let new_start = start
                + below.len()
                + if moved.len() != block_text.len() {
                    eol.len()
                } else {
                    0
                };
            self.set_sel_raw(new_start + moved.len(), new_start);
        }
        self.doc.end_undo_action();
    }

    /// Upstream `ChangeCaseOfSelection` for the main range. Case mapping is
    /// Unicode-aware (upstream `CaseConvert.cxx` tables, ported in
    /// `charcase.rs`): handles Latin-1, Greek, Cyrillic, and the
    /// length-changing cases (ß -> SS); bytes with no mapping pass
    /// through unchanged.
    fn change_case_of_selection(&mut self, upper: bool) {
        let range = self.sel.range_main();
        if range.is_empty() {
            return;
        }
        let (start, end) = (range.start(), range.end());
        let text = match self.doc.slice_copy(start..end) {
            Ok(text) => text,
            Err(_) => return,
        };
        let conversion = if upper {
            crate::charcase::CaseConversion::Upper
        } else {
            crate::charcase::CaseConversion::Lower
        };
        let mapped = crate::charcase::convert(&text, conversion);
        if mapped == text {
            return;
        }
        // Trim the common prefix and suffix; the replacement only
        // touches the differing middle. The trims land on UTF-8
        // character boundaries — a shared leading continuation byte
        // (e.g. a↔A inside a two-byte sequence) must not split a
        // character, so walk the prefix back to its lead byte and only
        // keep a suffix whose bytes align from both ends.
        let mut prefix = 0;
        while prefix < text.len() && prefix < mapped.len() && text[prefix] == mapped[prefix] {
            prefix += 1;
        }
        while prefix > 0 && (text[prefix] & 0xC0) == 0x80 {
            prefix -= 1;
        }
        let mut suffix = 0;
        while suffix < text.len() - prefix
            && suffix < mapped.len() - prefix
            && text[text.len() - 1 - suffix] == mapped[mapped.len() - 1 - suffix]
        {
            suffix += 1;
        }
        while suffix > 0 && (text[text.len() - suffix] & 0xC0) == 0x80 {
            suffix -= 1;
        }
        let middle_slice = &mapped[prefix..mapped.len() - suffix];
        let middle = String::from_utf8(middle_slice.to_vec()).unwrap_or_else(|_| {
            // Cannot happen with the aligned trims, but never fall
            // back to an empty edit: keep the full mapping instead.
            String::from_utf8_lossy(&mapped).into_owned()
        });
        self.doc.begin_undo_action();
        let _ = self
            .doc
            .replace_range(start + prefix..end - suffix, &middle);
        self.doc.end_undo_action();
        // Upstream restores the captured range, moving only the end side by
        // the size difference of the replaced middle.
        let mid_len = (end - suffix) - (start + prefix);
        let diff = middle.len() as isize - mid_len as isize;
        let (mut anchor, mut caret) = (range.anchor, range.caret);
        if anchor > caret {
            anchor = (anchor as isize + diff).max(0) as usize;
        } else {
            caret = (caret as isize + diff).max(0) as usize;
        }
        self.set_sel_raw(anchor, caret);
    }

    fn word_chars(&self) -> [bool; 256] {
        self.char_classify.word_table()
    }

    /// Computes the target position of a caret-movement command
    /// (upstream `PositionMove`, document-based variants only).
    fn navigation_position(&mut self, command: NavCommand, pos: usize) -> usize {
        let table = self.word_chars();
        let hay = self.doc.bytes_to(self.doc.len());
        match command {
            NavCommand::WordLeft => next_word_start(&table, hay, pos, -1),
            NavCommand::WordRight => next_word_start(&table, hay, pos, 1),
            NavCommand::WordLeftEnd => next_word_end(&table, hay, pos, -1),
            NavCommand::WordRightEnd => next_word_end(&table, hay, pos, 1),
            NavCommand::WordPartLeft => word_part_left(hay, pos),
            NavCommand::WordPartRight => word_part_right(hay, pos),
            NavCommand::Home => self
                .doc
                .position_from_line(self.doc.line_from_position(pos)),
            NavCommand::LineEnd => self
                .doc
                .line_end_position(self.doc.line_from_position(pos))
                .unwrap_or(pos),
            NavCommand::VCHome => vchome_position(&self.doc, pos),
            NavCommand::CharLeft => self.doc.position_before(pos),
            NavCommand::CharRight => self.doc.position_after(pos),
            NavCommand::DocumentStart => 0,
            NavCommand::DocumentEnd => self.doc.len(),
            NavCommand::LineUp => self.line_move_position(pos, -1),
            NavCommand::LineDown => self.line_move_position(pos, 1),
            NavCommand::ParaUp => self.doc.para_up(pos),
            NavCommand::ParaDown => self.doc.para_down(pos),
        }
    }

    /// Vertical line movement keeping the byte column (upstream keeps the
    /// visual column, which depends on the view; the engine clamps to the
    /// destination line's end). Movement stops at the first and last lines.
    fn line_move_position(&self, pos: usize, delta: isize) -> usize {
        let line = self.doc.line_from_position(pos);
        let new_line = line as isize + delta;
        if new_line < 0 || new_line as usize >= self.doc.line_count() {
            return pos;
        }
        let new_line = new_line as usize;
        let column = pos - self.doc.line_start(line).unwrap_or(0);
        let new_start = self.doc.line_start(new_line).unwrap_or(0);
        let new_end = self.doc.line_end_position(new_line).unwrap_or(new_start);
        (new_start + column).min(new_end)
    }

    /// The materialized selection ranges: for a rectangle, one range per
    /// line between the base corners with each end clamped to its line's
    /// content (upstream `RangesForRectangle`); otherwise the stored ranges.
    fn sel_ranges(&self) -> Vec<SelectionRange> {
        if self.sel.mode() != SEL_RECTANGLE {
            return (0..self.sel.count())
                .map(|r| self.sel.range(r).unwrap())
                .collect();
        }
        let base = self.sel.rect_base();
        let start = base.start();
        let end = base.end();
        let line_a = self.doc.line_from_position(start);
        let line_b = self.doc.line_from_position(end);
        let start_line_start = self.doc.line_start(line_a).unwrap_or(0);
        let end_line_start = self.doc.line_start(line_b).unwrap_or(0);
        let col_start = start - start_line_start;
        // The caret's virtual space extends the rectangle's right edge
        // (upstream tracks both corners; the caret side drives it here).
        let col_end = end - end_line_start + base.vs_caret;
        let rect_vs = self.virtual_space_options & SCVS_RECTANGULARSELECTION != 0;
        let mut ranges = Vec::new();
        for line in line_a..=line_b {
            let line_start = self.doc.line_start(line).unwrap_or(0);
            let line_end = self.doc.line_end_position(line).unwrap_or(line_start);
            let s = (line_start + col_start).min(line_end);
            let target = line_start + col_end;
            if rect_vs && target > line_end {
                // The right edge extends past the line end into virtual space.
                let e = line_end.max(s);
                let vs = target - line_end;
                ranges.push(SelectionRange::with_vs(s, e, 0, vs));
            } else {
                let e = target.min(line_end);
                ranges.push(SelectionRange::new(s, e));
            }
        }
        ranges
    }

    /// The main range's index within the materialized ranges: the caret side
    /// of the rectangle (the last line when dragging down, the first when up).
    fn sel_ranges_main_index(&self) -> usize {
        if self.sel.mode() != SEL_RECTANGLE {
            return self.sel.main_index();
        }
        let base = self.sel.rect_base();
        let caret_line = self.doc.line_from_position(base.caret);
        let anchor_line = self.doc.line_from_position(base.anchor);
        if caret_line >= anchor_line {
            self.sel_ranges().len() - 1
        } else {
            0
        }
    }

    /// The materialized main range.
    fn sel_main_range(&self) -> SelectionRange {
        let ranges = self.sel_ranges();
        ranges[self.sel_ranges_main_index().min(ranges.len() - 1)]
    }

    /// A rectangle extend command (upstream `*RECTEXTEND`): the rectangle's
    /// caret corner moves per the navigation command, the anchor stays, and
    /// the selection becomes or stays a rectangle.
    fn rect_extend(&mut self, command: NavCommand) {
        let base = if self.sel.mode() == SEL_RECTANGLE {
            self.sel.rect_base()
        } else {
            let main = self.sel.range_main();
            SelectionRange::new(main.anchor, main.caret)
        };
        let new_caret = self.navigation_position(command, base.caret);
        self.sel
            .set_rect_base(SelectionRange::new(base.anchor, new_caret));
        self.main_repositioned = true;
    }

    /// Moves every selection for a movement message (upstream `PositionMove`
    /// applies the command to all selections): the caret moves per range and
    /// the anchor follows unless the movement extends the selection.
    fn move_all_carets(&mut self, command: NavCommand, extends: bool) {
        let materialized = self.sel_ranges();
        let mut new_ranges: Vec<SelectionRange> = Vec::with_capacity(materialized.len());
        for range in materialized {
            let new_caret = self.navigation_position(command, range.caret);
            let anchor = if extends { range.anchor } else { new_caret };
            new_ranges.push(SelectionRange::new(anchor, new_caret));
        }
        self.sel.set_ranges(new_ranges);
        self.main_repositioned = true;
        self.automatic_fold_show();
    }

    /// A `Layer` value from lParam for the marker-layer arms.
    fn marker_layer(lparam: isize) -> i32 {
        lparam as i32
    }

    /// Upstream `Selection::Truncate` after deserialization: clamps
    /// every stored position and virtual-space offset to the document.
    fn truncate_selection_to_doc(&mut self) {
        // Clamp in place: `set_ranges` would flatten rectangle mode
        // back to stream (upstream `Truncate` preserves the type).
        let len = self.doc.len();
        let count = self.sel.count();
        for r in 0..count {
            if let Some(range) = self.sel.range(r) {
                let clamped = SelectionRange::with_vs(
                    range.anchor.min(len),
                    range.caret.min(len),
                    range.vs_anchor,
                    range.vs_caret,
                );
                self.sel
                    .set_range_vs(r, clamped.vs_anchor, clamped.vs_caret);
                self.sel
                    .set_range_positions(r, clamped.anchor, clamped.caret);
            }
        }
    }

    /// Upstream `InsertPasteShape(rectangular)`: splits the payload on
    /// its EOLs and inserts one fragment per line, starting at the
    /// caret's line, at the caret's column (clamped to each line's
    /// end). The caret ends after the last inserted fragment.
    fn insert_rectangular(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        // Split on CRLF, lone CR, or lone LF.
        let mut fragments: Vec<&[u8]> = Vec::new();
        let mut start = 0;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\n' {
                fragments.push(&bytes[start..i]);
                i += 1;
                start = i;
            } else if bytes[i] == b'\r' {
                fragments.push(&bytes[start..i]);
                i += if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    2
                } else {
                    1
                };
                start = i;
            } else {
                i += 1;
            }
        }
        if start < bytes.len() {
            fragments.push(&bytes[start..]);
        }
        // Column from the caret's line start.
        let caret = self.sel_main_range().caret;
        let first_line = self.doc.line_from_position(caret);
        let line_start = self.doc.line_start(first_line).unwrap_or(0);
        let column = caret - line_start;
        let mut pos = caret;
        let mut last_end = caret;
        for (offset, fragment) in fragments.iter().enumerate() {
            let line = first_line + offset;
            if line >= self.doc.line_count() {
                break;
            }
            let ls = self.doc.line_start(line).unwrap_or(0);
            let le = self.doc.line_end_position(line).unwrap_or(ls);
            let at = (ls + column).min(le);
            if self.doc.insert_bytes(at, fragment).is_ok() {
                last_end = at + fragment.len();
                pos = last_end;
            }
        }
        let _ = pos;
        self.set_sel_raw(last_end, last_end);
    }

    /// The lexer-interface state: the Lexilla-RS crate attaches its
    /// lexers and reads properties/keyword lists through here, and
    /// tests use it to set the lexer language (there is no upstream
    /// `SCI_SETLEXERLANGUAGE` message on this surface — the language
    /// travels through the ILexer instance).
    pub fn lex_state_mut(&mut self) -> &mut crate::lexer::LexState {
        &mut self.lex_state
    }

    /// Upstream `Editor::PageMove` semantics with a headless page: the
    /// scroll amount is `LinesToScroll() - 1` floored at 1, so the caret
    /// moves one line per page step here.
    fn page_move(&mut self, direction: isize, extend: bool) {
        self.move_all_carets_by_lines(direction, extend);
    }

    /// Moves every caret `delta` document lines (the headless page step).
    fn move_all_carets_by_lines(&mut self, delta: isize, extend: bool) {
        let materialized = self.sel_ranges();
        let mut new_ranges: Vec<SelectionRange> = Vec::with_capacity(materialized.len());
        for range in materialized {
            let line = self.doc.line_from_position(range.caret) as isize;
            let new_line = (line + delta).clamp(0, self.doc.line_count() as isize - 1);
            let new_pos = self
                .doc
                .line_start(new_line as usize)
                .unwrap_or(range.caret);
            let anchor = if extend { range.anchor } else { new_pos };
            new_ranges.push(SelectionRange::new(anchor, new_pos));
        }
        self.sel.set_ranges(new_ranges);
        self.main_repositioned = true;
        self.automatic_fold_show();
    }

    /// Upstream `DelCharBack`: deletes the byte before the caret; at a
    /// line start deletes the line terminator when `allow_line_break`.
    fn del_char_back(&mut self, allow_line_break: bool) {
        let materialized = self.sel_ranges();
        for range in materialized {
            if range.caret != range.anchor {
                // Selection: delete the selection contents (upstream
                // BackSpace clears the selection first).
                let start = range.start().min(range.end());
                let end = range.end().max(range.start());
                if self.doc.delete_range(start..end).is_ok() {
                    self.set_sel_raw(start, start);
                }
                continue;
            }
            if range.caret == 0 {
                continue;
            }
            let prev = range.caret - 1;
            let ch = self.doc.byte_at(prev);
            let is_line_break = ch == b'\n' || ch == b'\r';
            if is_line_break && !allow_line_break {
                continue;
            }
            if self.doc.delete_range(prev..range.caret).is_ok() {
                self.set_sel_raw(prev, prev);
            }
        }
    }

    /// Cuts the caret's whole line to the clipboard (upstream `LineCut`:
    /// select the lines, cut, and leave the caret at the cut start).
    fn line_cut(&mut self) {
        let start_line = self.doc.line_from_position(self.sel_main_range().start());
        let end_line = self.doc.line_from_position(self.sel_main_range().end());
        let start = self.doc.line_start(start_line).unwrap_or(0);
        let end = if end_line + 1 < self.doc.line_count() {
            self.doc.line_start(end_line + 1).unwrap_or(self.doc.len())
        } else {
            self.doc.len()
        };
        let text = self.doc.slice_copy(start..end).unwrap_or_default();
        self.clipboard = text;
        if self.doc.delete_range(start..end).is_ok() {
            self.set_sel_raw(start, start);
        }
    }

    /// Copies the caret's whole line to the clipboard (upstream
    /// `LineCopy`: the lines from the selection's start to its end line,
    /// including the last terminator).
    fn line_copy(&mut self) {
        let start_line = self.doc.line_from_position(self.sel_main_range().start());
        let end_line = self.doc.line_from_position(self.sel_main_range().end());
        let start = self.doc.line_start(start_line).unwrap_or(0);
        let end = if end_line + 1 < self.doc.line_count() {
            self.doc.line_start(end_line + 1).unwrap_or(self.doc.len())
        } else {
            self.doc.len()
        };
        let text = self.doc.slice_copy(start..end).unwrap_or_default();
        self.clipboard = text;
    }

    /// Whether the main selection is empty.
    fn sel_is_empty(&self) -> bool {
        self.sel_ranges().iter().all(|r| r.is_empty())
    }

    /// Converts every line terminator in `bytes` to the document's EOL
    /// (upstream `Paste` conversion driven by
    /// `SCI_SETPASTECONVERTENDINGS`).
    fn convert_line_endings(&self, bytes: &[u8]) -> Vec<u8> {
        let eol = self.eol_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\r' {
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                out.extend_from_slice(&eol);
            } else if bytes[i] == b'\n' {
                out.extend_from_slice(&eol);
            } else {
                out.push(bytes[i]);
            }
            i += 1;
        }
        out
    }

    /// The document's line terminator as bytes (upstream `EOLString`).
    fn eol_bytes(&self) -> Vec<u8> {
        match self.doc.eol_mode() {
            EolMode::Crlf => b"\r\n".to_vec(),
            EolMode::Cr => b"\r".to_vec(),
            EolMode::Lf => b"\n".to_vec(),
        }
    }

    /// Upstream `Editor::Indent`: the core of `SCI_TAB`/`SCI_BACKTAB` (for
    /// a single-line selection) and `SCI_LINEINDENT`/`SCI_LINEDEDENT` (for
    /// multi-line selections and the explicit line modes).
    fn indent_command(&mut self, forwards: bool, line_indent: bool) {
        let ranges = self.sel_ranges();
        self.doc.begin_undo_action();
        let mut new_ranges: Vec<SelectionRange> = Vec::with_capacity(ranges.len());
        for range in ranges {
            let line_of_anchor = self.doc.line_from_position(range.anchor);
            let caret = range.caret;
            let line_current = self.doc.line_from_position(caret);
            let tab = self.tab_width as isize;
            let step = self.indent_size() as isize;
            if line_of_anchor == line_current && !line_indent {
                if forwards {
                    if !range.is_empty() {
                        let _ = self.doc.replace_range(range.start()..range.end(), "");
                    }
                    let caret = range.start();
                    let indentation = self.doc.line_indentation(line_current, self.tab_width);
                    let column = self.doc.get_column(caret, self.tab_width);
                    if column <= indentation && self.tab_indents {
                        // Inside the initial whitespace: outdent one step.
                        let target = indentation + step - (indentation % step);
                        let pos = self
                            .doc
                            .set_line_indentation(
                                line_current,
                                target,
                                self.tab_width,
                                self.use_tabs,
                            )
                            .unwrap_or(caret);
                        new_ranges.push(SelectionRange::new(pos, pos));
                    } else if self.use_tabs {
                        let _ = self.doc.insert_bytes(caret, b"\t");
                        new_ranges.push(SelectionRange::new(caret + 1, caret + 1));
                    } else {
                        let num_spaces = self.tab_width - ((column as usize) % self.tab_width);
                        let padding = vec![b' '; num_spaces];
                        let _ = self.doc.insert_bytes(caret, &padding);
                        new_ranges
                            .push(SelectionRange::new(caret + num_spaces, caret + num_spaces));
                    }
                } else {
                    let indentation = self.doc.line_indentation(line_current, self.tab_width);
                    let column = self.doc.get_column(caret, self.tab_width);
                    if column <= indentation && self.tab_indents {
                        let pos = self
                            .doc
                            .set_line_indentation(
                                line_current,
                                indentation - step,
                                self.tab_width,
                                self.use_tabs,
                            )
                            .unwrap_or(caret);
                        new_ranges.push(SelectionRange::new(pos, pos));
                    } else {
                        // Back to the previous tab stop column.
                        let new_column = (((column - 1) / tab) * tab).max(0);
                        let mut new_pos = caret;
                        while new_pos > 0
                            && self.doc.get_column(new_pos - 1, self.tab_width) >= new_column
                            && self.doc.get_column(new_pos, self.tab_width) > new_column
                        {
                            new_pos -= 1;
                        }
                        new_ranges.push(SelectionRange::new(new_pos, new_pos));
                    }
                }
            } else {
                // Multi-line selection or the explicit line commands:
                // indent / dedent the covered lines, then rebuild the
                // selection like upstream.
                let anchor_pos_on_line =
                    range.anchor - self.doc.line_start(line_of_anchor).unwrap_or_default();
                let current_pos_on_line =
                    caret - self.doc.line_start(line_current).unwrap_or_default();
                let line_top = line_of_anchor.min(line_current);
                let mut line_bottom = line_of_anchor.max(line_current);
                if line_bottom > 0
                    && (self.doc.line_start(line_bottom).unwrap_or_default() == range.anchor
                        || self.doc.line_start(line_bottom).unwrap_or_default() == caret)
                {
                    line_bottom -= 1;
                }
                let _ = self.doc.indent_lines(
                    forwards,
                    line_bottom as isize,
                    line_top as isize,
                    self.tab_width,
                    self.indent_size(),
                    self.use_tabs,
                );
                if line_of_anchor < line_current {
                    let (caret_pos, anchor_pos) = if current_pos_on_line == 0 {
                        (
                            self.doc.line_start(line_current).unwrap_or_default(),
                            self.doc.line_start(line_of_anchor).unwrap_or_default(),
                        )
                    } else {
                        (
                            self.doc.line_start(line_current + 1).unwrap_or_default(),
                            self.doc.line_start(line_of_anchor).unwrap_or_default(),
                        )
                    };
                    new_ranges.push(SelectionRange::new(anchor_pos, caret_pos));
                } else {
                    let (caret_pos, anchor_pos) = if anchor_pos_on_line == 0 {
                        (
                            self.doc.line_start(line_current).unwrap_or_default(),
                            self.doc.line_start(line_of_anchor).unwrap_or_default(),
                        )
                    } else {
                        (
                            self.doc.line_start(line_current).unwrap_or_default(),
                            self.doc.line_start(line_of_anchor + 1).unwrap_or_default(),
                        )
                    };
                    new_ranges.push(SelectionRange::new(anchor_pos, caret_pos));
                }
            }
        }
        self.sel.set_ranges(new_ranges);
        self.main_repositioned = true;
        self.doc.end_undo_action();
    }

    /// A line-number parameter clamped to the document (`SCI_GETLINE*`
    /// messages pass line indices, not positions).
    fn line_param(&self, wparam: usize) -> usize {
        wparam.min(self.doc.line_count().saturating_sub(1))
    }

    /// The effective indent step (`SCI_GETINDENT` 0 means the tab size,
    /// like upstream `Document::IndentSize`).
    fn indent_size(&self) -> usize {
        if self.indent == 0 {
            self.tab_width
        } else {
            self.indent
        }
    }

    /// `SC_AUTOMATICFOLD_SHOW`: the caret entering a hidden line reveals it
    /// (upstream auto-show behaviour for caret movement).
    fn automatic_fold_show(&mut self) {
        if self.automatic_fold & 1 != 0 {
            let line = self.doc.line_from_position(self.sel.caret());
            if !self.doc.line_visible(line) {
                self.doc.ensure_visible(line);
            }
        }
    }

    // ------------------------------------------------------------------
    // Editing through caret/selection
    // ------------------------------------------------------------------

    /// Replaces the current selection with `bytes` (`SCI_REPLACESEL`).
    /// Upstream `ReplaceSelection`: every selection is processed in reverse
    /// document order; an empty selection in overtype mode deletes the
    /// character at the caret first (never a line terminator), and each
    /// selection ends as an empty range at the inserted text's end.
    pub fn replace_selection(&mut self, bytes: &[u8]) -> Result<(), DocError> {
        let text = std::str::from_utf8(bytes).map_err(|_| DocError::InvalidUtf8)?;
        let mut ranges: Vec<SelectionRange> = self.sel_ranges();
        ranges.sort_by_key(|r| r.start());
        let grouped = ranges.len() > 1 || ranges.iter().any(|r| !r.is_empty()) || self.overtype;
        if grouped {
            self.doc.begin_undo_action();
        }
        let mut placed: Vec<SelectionRange> = Vec::with_capacity(ranges.len());
        for range in ranges.into_iter().rev() {
            let insert_end = if range.is_empty() {
                let mut pos = range.start();
                let vs = range.vs_caret;
                if vs > 0 {
                    // Upstream `RealizeVirtualSpace`: the virtual columns
                    // become real spaces before the text lands.
                    let padding = " ".repeat(vs);
                    self.doc.insert_bytes(pos, padding.as_bytes())?;
                    pos += vs;
                }
                if self.overtype && pos < self.doc.len() {
                    let byte = self.doc.byte_at(pos);
                    let at_line_end = byte == b'\r' || byte == b'\n';
                    if !at_line_end {
                        let after = self.doc.position_after(pos);
                        self.doc.replace_range(pos..after, "")?;
                    }
                }
                self.doc.insert_bytes(pos, bytes)?;
                pos + text.len()
            } else {
                self.doc.replace_range(range.start()..range.end(), text)?;
                range.start() + text.len()
            };
            // This edit sits before every already-placed range and shifts
            // them by its net size (upstream: the synchronous notification
            // moves the live ranges).
            let net = text.len() as isize - range.start().abs_diff(range.end()) as isize;
            if net != 0 {
                for placed_range in &mut placed {
                    placed_range.anchor = (placed_range.anchor as isize + net) as usize;
                    placed_range.caret = (placed_range.caret as isize + net) as usize;
                }
            }
            placed.push(SelectionRange::new(insert_end, insert_end));
        }
        placed.reverse();
        self.sel.set_ranges(placed);
        self.main_repositioned = true;
        self.ranges_final = true;
        if grouped {
            self.doc.end_undo_action();
        }
        Ok(())
    }

    /// Inserts text at `pos`; a negative position inserts at the caret
    /// (`SCI_INSERTTEXT`). The caret does not move.
    pub fn insert_at(&mut self, pos: isize, bytes: &[u8]) -> Result<(), DocError> {
        let pos = if pos < 0 {
            self.sel.caret()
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
        self.main_repositioned = false;
        self.ranges_final = false;
        // Upstream `Editor::WndProc`: the optional macro recording
        // hook runs before the message is executed, on the raw
        // parameters (`SCN_MACRORECORD`).
        if self.recording {
            self.record_step(message, wparam, lparam, io);
        }
        // Upstream `Editor::NotifyModified`: before a user edit the
        // selection is staged for the undo history
        // (`RememberSelectionForUndo(UndoCurrent())`), and after the
        // edit it lands on the stack (`RememberSelectionOntoStack`).
        let history_edit = self.undo_selection_history && user_edit_message(message);
        let stage_undo_current = self.doc.undo_current();
        if history_edit {
            self.remember_selection_for_undo(stage_undo_current);
        }
        let result = self.send_inner(message, wparam, lparam, io);
        // Upstream `NotifyModified`: document edits move every selection
        // range by the `MoveForInsertDelete` rule. When the dispatched
        // command already placed the main range itself (as `SCI_REPLACESEL`
        // does), the main range keeps that position and only the additional
        // ranges follow the edit.
        let events = self.doc.drain_modifications();
        let mut edits = false;
        if history_edit && !events.is_empty() {
            let after = self.doc.undo_current();
            self.remember_selection_onto_stack(after);
        }
        for event in &events {
            let insertion = event.modification_type & modification_flags::INSERT_TEXT != 0;
            let deletion = event.modification_type & modification_flags::DELETE_TEXT != 0;
            if insertion || deletion {
                edits = true;
                if self.ranges_final {
                    // The command placed every range itself.
                } else if self.main_repositioned {
                    self.sel
                        .move_positions_excluding_main(insertion, event.position, event.length);
                } else {
                    self.sel
                        .move_positions(insertion, event.position, event.length);
                }
            }
        }

        // Upstream `Editor::RestoreSelection` + the undo path's
        // `RememberSelectionForRedoOntoStack`: the history snapshot
        // replaces the selection after the event-driven moves settle,
        // and an undo records the settled selection for the redo.
        if let Some(history_undo) = self.pending_history_restore.take() {
            if self.undo_selection_history {
                if history_undo {
                    // Upstream `RememberSelectionForRedoOntoStack`:
                    // the settled post-undo selection is what the
                    // matching redo (which returns to the pre-undo
                    // index) restores.
                    let index = self.pending_redo_key.take().unwrap_or_default();
                    self.restore_selection_history(true);
                    let settled = self.sel.to_serialized();
                    self.redo_sel_stack.insert(index, settled);
                } else {
                    self.restore_selection_history(false);
                }
            }
        }
        if edits {
            self.sel.clamp_to(self.doc.len());
            self.sel.remove_duplicates();
        }
        self.notifications.extend(events);
        // Surface hidden-line touches queued by the document (`SCN_NEEDSHOWN`).
        self.need_shown.extend(self.doc.take_need_shown());
        result
    }

    fn send_inner(
        &mut self,
        message: Message,
        wparam: usize,
        lparam: isize,
        io: &mut MessageIO<'_>,
    ) -> isize {
        use Message::*;
        match message {
            Message::None0 => 0,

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
                // Upstream `SetText` leaves one empty selection at position 0.
                self.set_sel_raw(0, 0);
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
                let line = self.doc.line_from_position(self.sel.caret());
                match self.doc.line_bytes(line) {
                    Ok(bytes) => {
                        io.write_output(&bytes);
                        (self.sel.caret() - self.doc.line_start(line).unwrap_or(0)) as isize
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
                self.set_caret_main(0);
                self.set_anchor_main(0);
                0
            }
            ClearDocumentStyle => {
                self.doc.clear_document_style();
                0
            }

            // ---- Positions and selection -----------------------------
            GetCurrentPos => self.sel.caret() as isize,
            SetCurrentPos => {
                self.set_caret_main(self.clamp_pos(wparam as isize));
                0
            }
            GetAnchor => self.sel.anchor() as isize,
            SetAnchor => {
                self.set_anchor_main(self.clamp_pos(wparam as isize));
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
                self.set_anchor_main(start);
                if self.sel.caret() < start {
                    self.set_caret_main(start);
                }
                0
            }
            GetSelectionStart => self.selection_start() as isize,
            SetSelectionEnd => {
                let end = self.clamp_pos(lparam.max(0));
                self.set_caret_main(end);
                if self.sel.anchor() > end {
                    self.set_anchor_main(end);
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
            Undo => {
                let pre_undo_current = self.doc.undo_current();
                let done = self.doc.undo();
                if done {
                    // Upstream `RememberSelectionForRedoOntoStack` on
                    // the undo path. The snapshot taken in `send`
                    // (after the event-driven moves and the history
                    // restore settle) is what the matching redo
                    // restores.
                    // The redo that matches this undo ends back at
                    // the pre-undo current: that is the redo stack key.
                    self.pending_redo_key = Some(pre_undo_current);
                    self.pending_history_restore = Some(true);
                }
                done as isize
            }
            Redo => {
                let done = self.doc.redo();
                if done && self.undo_selection_history {
                    self.pending_history_restore = Some(false);
                }
                done as isize
            }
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
                // Upstream `Document::SetDBCSCodePage`: known pages are
                // accepted and stored, unknown ones rejected (return
                // 0). The engine stores validated UTF-8, so `SC_CP_UTF8`
                // and 0 succeed; DBCS pages are refused.
                if self.doc.set_code_page(wparam as i32) {
                    1
                } else {
                    0
                }
            }
            GetCodePage => self.doc.code_page() as isize,
            SetTabWidth => {
                self.tab_width = wparam;
                0
            }
            GetTabWidth => self.tab_width as isize,
            SetWordChars => {
                // Upstream: the listed bytes become word class and every
                // other byte loses it (SetCharClasses after clearing the
                // word class, applied by the SCI contract: the custom list
                // REPLACES the word set).
                let bytes = nul_terminated_input(io);
                let mut cc = CharClassify::new();
                cc.set_default(false);
                cc.set_chars(bytes, CLASS_WORD);
                self.char_classify = cc;
                0
            }
            GetWordChars => {
                let chars = self.char_classify.chars_of_class(CLASS_WORD);
                io.write_output(&chars) as isize
            }

            // ---- Search ----------------------------------------------
            SetSearchFlags => {
                self.search_flags = wparam as u32;
                0
            }
            GetSearchFlags => self.search_flags as isize,
            SetTargetStart => {
                self.target_start = self.clamp_pos(wparam as isize);
                0
            }
            GetTargetStart => self.target_start as isize,
            SetTargetEnd => {
                self.target_end = self.clamp_pos(wparam as isize);
                0
            }
            GetTargetEnd => self.target_end as isize,
            FindText | FindTextFull => {
                // Upstream `Sci_TextToFind`/`Sci_TextToFindFull`: wParam
                // carries the flags, the input buffer holds the character
                // range (32-bit for FindText, 64-bit for FindTextFull)
                // followed by the pattern; the match range goes to output.
                let full = message == Message::FindTextFull;
                let range_len = if full {
                    crate::structs::CHARACTER_RANGE_FULL_SIZE
                } else {
                    crate::structs::CHARACTER_RANGE_SIZE
                };
                let (start, end) = if full {
                    crate::structs::parse_char_range_full(io.input).unwrap_or((0, 0))
                } else {
                    crate::structs::parse_char_range32(io.input).unwrap_or((0, 0))
                };
                let pattern = {
                    let raw = io.input.get(range_len..).unwrap_or(&[]);
                    match raw.split_last() {
                        Some((&0, rest)) => rest,
                        _ => raw,
                    }
                };
                if pattern.is_empty() {
                    return -1;
                }
                let words = self.word_chars();
                let end = if end < 0 {
                    self.doc.len()
                } else {
                    (end.min(self.doc.len() as isize)) as usize
                };
                match find_in_range(&self.doc, &words, wparam as u32, start, end, pattern) {
                    Some((m_start, m_end)) => {
                        if full {
                            crate::structs::write_char_range_full(io.output, m_start, m_end);
                        } else {
                            crate::structs::write_char_range32(io.output, m_start, m_end);
                        }
                        m_start as isize
                    }
                    None => -1,
                }
            }
            GetTextRange | GetTextRangeFull => {
                // Upstream `Sci_TextRange`/`Sci_TextRangeFull`: the input
                // buffer holds the character range; the text goes to output.
                let full = message == Message::GetTextRangeFull;
                let (start, end) = if full {
                    crate::structs::parse_char_range_full(io.input).unwrap_or((0, 0))
                } else {
                    crate::structs::parse_char_range32(io.input).unwrap_or((0, 0))
                };
                let len = self.doc.len();
                let end = if end < 0 {
                    len
                } else {
                    (end as usize).min(len)
                };
                let start = start.min(end);
                if start >= end {
                    return 0;
                }
                let bytes = self.doc.slice_copy(start..end).unwrap_or_default();
                io.write_output(&bytes) as isize
            }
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
                // Upstream `Editor::SearchText`: the search runs from
                // the *anchor* (`SCI_SEARCHANCHOR`) to the document end,
                // not from the caret.
                let hay = self.doc.bytes_from(self.search_anchor);
                let m = find_forward(hay, 0, pattern, wparam as u32, &word_chars)
                    .ok()
                    .flatten();
                match m {
                    Some(m) => {
                        let start_abs = self.search_anchor + m.start;
                        let end_abs = self.search_anchor + m.end;
                        self.set_sel_raw(start_abs, end_abs);
                        start_abs as isize
                    }
                    None => -1,
                }
            }
            SearchPrev => {
                let pattern = nul_terminated_input(io);
                let word_chars = self.word_chars();
                // Upstream: search from the anchor back to the start.
                let hay = self.doc.bytes_to(self.search_anchor);
                let m = find_backward(hay, hay.len(), pattern, wparam as u32, &word_chars)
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

            // ---- Renderer-dependent surface --------------------------------------------
            PositionFromPoint
            | PositionFromPointClose
            | CharPositionFromPoint
            | CharPositionFromPointClose
            | SelectionFromPoint => {
                // Upstream `SPositionFromLocation`: the point maps to
                // a visible line through the display-line map, then
                // to a byte inside that line's laid-out sub-line.
                // Without host metrics there is no layout: the
                // documented failure is 0 / -1 (the Close variants
                // report -1 when the point is outside).
                let Some(table) = &self.width_table else {
                    return if matches!(
                        message,
                        Message::PositionFromPointClose | Message::CharPositionFromPointClose
                    ) {
                        -1
                    } else {
                        0
                    };
                };
                let close = matches!(
                    message,
                    Message::PositionFromPointClose | Message::CharPositionFromPointClose
                );
                let char_position = matches!(
                    message,
                    Message::CharPositionFromPoint | Message::CharPositionFromPointClose
                );
                let line_height = table.line_height.max(1);
                let x = wparam as isize;
                let y = lparam;
                if close && y < 0 {
                    return -1;
                }
                // Upstream maps the point's visible row through the
                // display-line map; with wrap on, a document line
                // spans several rows (its display offset plus the
                // sub-line).
                let mut row = y.div_euclid(line_height).max(0) as usize;
                let mut line_doc = 0usize;
                let mut found = false;
                let line_count = self.doc.line_count();
                for line in 0..line_count {
                    if !self.doc.line_visible(line) {
                        continue;
                    }
                    let (starts, _) = match self.line_layout(line) {
                        Some(v) => v,
                        None => (vec![0usize], Vec::new()),
                    };
                    let rows_here = starts.len().max(1);
                    if row < rows_here {
                        line_doc = line;
                        found = true;
                        break;
                    }
                    row -= rows_here;
                }
                if !found {
                    return if close { -1 } else { self.doc.len() as isize };
                }
                let sub_line = row;
                if line_doc >= self.doc.line_count() {
                    return if close { -1 } else { self.doc.len() as isize };
                }
                let Some((starts, positions)) = self.line_layout(line_doc) else {
                    return if close { -1 } else { 0 };
                };
                let num_chars = positions.len().saturating_sub(1);
                let (range_start, range_end) = crate::wrap::sub_line_range(&starts, sub_line);
                let range_end = range_end.min(num_chars);
                let wrap_indent = self
                    .line_wrap_indent(line_doc, &starts, &positions)
                    .unwrap_or(0);
                let mut px = x;
                if sub_line > 0 {
                    px += wrap_indent;
                }
                let pos_in_line = crate::wrap::find_position_from_x(
                    &positions,
                    range_start,
                    range_end,
                    px,
                    char_position,
                );
                let pos_line_start = self.doc.line_start(line_doc).unwrap_or(0);
                if pos_in_line < range_end {
                    let raw = (pos_in_line + pos_line_start).min(self.doc.len());
                    let snapped = self.doc.move_position_outside_char(raw, true);
                    return snapped as isize;
                }
                if matches!(message, Message::SelectionFromPoint) {
                    // Selection from point with a past-the-end click
                    // keeps the end position (no virtual space from
                    // the point path).
                }
                if close {
                    if pos_in_line >= range_end && px < positions[range_end] {
                        let raw = (range_end + pos_line_start).min(self.doc.len());
                        let snapped = self.doc.move_position_outside_char(raw, true);
                        return snapped as isize;
                    }
                    return -1;
                }
                (pos_line_start + num_chars) as isize
            }
            PointXFromPosition | PointYFromPosition => {
                // Upstream `LocationFromPosition` +
                // `LineLayout::PointFromPosition`: the y is the display
                // line times the line height; the x is the byte's
                // offset inside its sub-line plus the wrap indent.
                // Without metrics: 0.
                let Some(table) = &self.width_table else {
                    return 0;
                };
                let pos = self.clamp_pos(wparam as isize);
                let line_doc = self.doc.line_from_position(pos);
                let Some((starts, positions)) = self.line_layout(line_doc) else {
                    return 0;
                };
                let line_start = self.doc.line_start(line_doc).unwrap_or(0);
                let pos_in_line = pos - line_start;
                let line_height = table.line_height.max(1);
                if message == Message::PointYFromPosition {
                    let line_start_set = self.doc.display_from_doc(line_doc);
                    let sub = crate::wrap::sub_line_from_position(&starts, pos_in_line);
                    return (line_start_set as isize + sub as isize) * line_height;
                }
                let wrap_indent = self
                    .line_wrap_indent(line_doc, &starts, &positions)
                    .unwrap_or(0);
                let sub = crate::wrap::sub_line_from_position(&starts, pos_in_line);
                let x = crate::wrap::x_of_position(&positions, &starts, pos_in_line);
                if sub > 0 { x + wrap_indent } else { x }
            }
            FormatRange | FormatRangeFull => {
                // The RangeToFormat wire struct's trailing character
                // range is parsed and clamped so the print contract
                // holds; drawing to the device context is the host
                // renderer's job. Returns the printed length like
                // upstream when asked to draw (wparam != 0), else 0.
                if wparam == 0 {
                    0
                } else {
                    let pointer_width = std::mem::size_of::<usize>();
                    let parsed = if message == Message::FormatRange {
                        crate::structs::parse_format_range_tail(io.input, pointer_width)
                    } else {
                        crate::structs::parse_format_range_full_tail(io.input, pointer_width)
                    };
                    match parsed {
                        Some((start, end)) => {
                            let len = self.doc.len();
                            let end_clamped = if end < 0 {
                                len
                            } else {
                                (end as usize).min(len)
                            };
                            (end_clamped.saturating_sub(start)) as isize
                        }
                        None => 0,
                    }
                }
            }
            GetDirectFunction | GetDirectPointer | GetDirectStatusFunction => {
                // The direct-access C function table stays behind the
                // boundary; the host calls `dispatch` through the crate.
                0
            }

            // ---- Remaining state -------------------------------------------------------
            Null => 0,
            GetModEventMask => self.event_mask as isize,
            ChooseCaretX => {
                // Upstream SetLastXChosen: the caret's column becomes
                // the sticky x for vertical moves. There is no stored
                // x here (the view owns it headless), so the command
                // computes nothing persistent — accepted as a no-op.
                0
            }
            SetCaretLineBackAlpha => {
                self.caret_line_back_alpha = wparam as i32;
                // NoAlpha (256) drops the caret-line layer to base.
                if wparam as i32 == 256 {
                    self.caret_line_layer = 0;
                } else {
                    self.caret_line_layer = 1;
                }
                0
            }
            GetCaretLineBackAlpha => self.caret_line_back_alpha as isize,
            GetCaretLineVisibleAlways => self.caret_line_always as isize,
            SetCaretLineVisibleAlways => {
                self.caret_line_always = wparam != 0;
                0
            }
            GetLineEndTypesActive => self.doc.line_end_types_active() as isize,
            ChangeLexerState => {
                // Upstream invalidates the styling range so the lexer
                // re-runs; headless there is nothing to restyle.
                let _ = (wparam, lparam);
                0
            }
            SetCharacterCategoryOptimization => {
                self.character_category_optimization = wparam as i32;
                0
            }
            GetCharacterCategoryOptimization => self.character_category_optimization as isize,
            SetTabMinimumWidth => {
                self.tab_minimum_width = wparam as i32;
                0
            }
            GetTabMinimumWidth => self.tab_minimum_width as isize,
            GetDocPointer => 0,

            // ---- Selection serialization and rectangular replace ---------------------
            SetSelectionSerialized => {
                let text = nul_terminated_input(io);
                let parsed =
                    crate::selection::Selection::from_serialized(&String::from_utf8_lossy(text));
                // Upstream Truncate: clamp every position to the doc.
                self.sel = parsed;
                self.truncate_selection_to_doc();
                self.main_repositioned = true;
                0
            }
            GetSelectionSerialized => {
                let text = self.sel.to_serialized();
                io.write_output(text.as_bytes()) as isize
            }
            ReplaceRectangular => {
                // Upstream: clear the rectangular selection's contents,
                // then insert the text as a rectangle at the caret.
                let bytes = sized_input(io, wparam).to_vec();
                self.doc.begin_undo_action();
                if !self.sel_main_range().is_empty() {
                    let _ = self.replace_selection(b"");
                }
                self.insert_rectangular(&bytes);
                self.doc.end_undo_action();
                0
            }
            ReplaceTargetMinimal => {
                // Upstream ReplaceType::minimal: the replaced text is
                // reused as much as possible; headless this collapses
                // to the basic replace of the target range.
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

            // ---- Lexer describe and sub-style surface --------------------------------
            PrivateLexerCall => 0,
            PropertyNames => {
                // Upstream `LexState::PropertyNames` through the
                // attached instance; empty without one.
                let names = self.lex_state.property_names();
                io.write_output(names.as_bytes()) as isize
            }
            PropertyType => {
                // Upstream `LexState::PropertyType`: SC_TYPE_*.
                let key = nul_terminated_input(io);
                self.lex_state.property_type(&String::from_utf8_lossy(key)) as isize
            }
            DescribeProperty => {
                let key = nul_terminated_input(io);
                let desc = self
                    .lex_state
                    .describe_property(&String::from_utf8_lossy(key));
                io.write_output(desc.as_bytes()) as isize
            }
            DescribeKeyWordSets => {
                let sets = self.lex_state.describe_word_list_sets();
                io.write_output(sets.as_bytes()) as isize
            }
            AllocateSubStyles => {
                self.lex_state
                    .allocate_sub_styles(wparam as i32, lparam as i32) as isize
            }
            GetSubStylesStart => self.lex_state.sub_styles_start(wparam as i32) as isize,
            GetSubStylesLength => self.lex_state.sub_styles_length(wparam as i32) as isize,
            FreeSubStyles => {
                self.lex_state.free_sub_styles();
                0
            }
            SetIdentifiers => {
                let words = nul_terminated_input(io);
                self.lex_state
                    .set_identifiers(wparam as i32, std::str::from_utf8(words).unwrap_or(""));
                0
            }
            DistanceToSecondaryStyles => self.lex_state.distance_to_secondary_styles() as isize,
            GetSubStyleBases => {
                let bases = self.lex_state.sub_style_bases();
                io.write_output(bases.as_bytes()) as isize
            }
            GetStyleFromSubStyle => self.lex_state.style_from_sub_style(wparam as i32) as isize,
            GetPrimaryStyleFromStyle => {
                self.lex_state.primary_style_from_style(wparam as i32) as isize
            }
            GetNamedStyles => self.lex_state.named_styles() as isize,
            NameOfStyle => {
                let name = self.lex_state.name_of_style(wparam as i32);
                io.write_output(name.as_bytes()) as isize
            }
            TagsOfStyle => {
                let tags = self.lex_state.tags_of_style(wparam as i32);
                io.write_output(tags.as_bytes()) as isize
            }
            DescriptionOfStyle => {
                let desc = self.lex_state.description_of_style(wparam as i32);
                io.write_output(desc.as_bytes()) as isize
            }
            SetILexer => {
                // The C-ABI lexer pointer cannot cross the message
                // boundary; the Lexilla-RS crate attaches its lexers
                // through `Editor::set_lexer` (the crate trait). The
                // message itself stays the upstream no-op wire-wise.
                0
            }

            // ---- Call tips ----------------------------------------------------------------
            CallTipShow => {
                // Upstream `CallTip::CallTipStart`: the tip anchors at
                // the position, the highlight resets (a new tip must
                // not inherit the previous one's), and `\n` is the
                // only multi-line separator (containers must avoid
                // `\r`). The headless engine stores the state for the
                // renderer.
                self.call_tip_active = true;
                self.call_tip_pos_start = wparam;
                self.call_tip_text = nul_terminated_input(io).to_vec();
                self.call_tip_highlight = (0, 0);
                0
            }
            CallTipCancel => {
                self.call_tip_active = false;
                0
            }
            CallTipActive => self.call_tip_active as isize,
            CallTipPosStart => self.call_tip_pos_start as isize,
            CallTipSetPosStart => {
                self.call_tip_pos_start = wparam;
                0
            }
            CallTipSetHlt => {
                // Upstream `CallTip::SetHighlight`: end clamps to at
                // least start (an inverted range highlights nothing
                // rather than flashing).
                self.call_tip_highlight = (wparam as isize, lparam.max(wparam as isize));
                0
            }
            CallTipSetBack => {
                self.call_tip_colour_bg = wparam as u32;
                0
            }
            CallTipSetFore => {
                self.call_tip_colour_fore = wparam as u32;
                0
            }
            CallTipSetForeHlt => {
                self.call_tip_colour_hlt = wparam as u32;
                0
            }
            CallTipUseStyle => {
                self.call_tip_tab_size = wparam as i32;
                0
            }
            CallTipSetPosition => {
                self.call_tip_above = wparam != 0;
                0
            }

            // ---- Miscellaneous state ---------------------------------------------------
            SetFocus => {
                self.has_focus = wparam != 0;
                0
            }
            GetFocus => self.has_focus as isize,
            UsePopUp => {
                self.use_popup = wparam as i32;
                0
            }
            SetCursor => {
                self.cursor_shape = wparam as i32;
                0
            }
            GetCursor => self.cursor_shape as isize,
            SetControlCharSymbol => {
                self.control_char_symbol = wparam as i32;
                0
            }
            GetControlCharSymbol => self.control_char_symbol as isize,
            GetIMEInteraction => self.ime_interaction as isize,
            SetIMEInteraction => {
                self.ime_interaction = wparam as i32;
                0
            }
            GetFontQuality => self.font_quality as isize,
            SetPositionCache => {
                self.position_cache = wparam as i32;
                0
            }
            GetPositionCache => self.position_cache as isize,
            SetAccessibility => {
                self.accessibility = wparam as i32;
                0
            }
            GetAccessibility => self.accessibility as isize,
            GetLineCharacterIndex => self.doc.line_character_index() as isize,
            AllocateLineCharacterIndex | ReleaseLineCharacterIndex => {
                // The UTF-16 index is computed on demand: nothing to
                // allocate or release.
                0
            }
            LineFromIndexPosition => {
                self.doc.line_from_position_index(wparam, lparam as u32) as isize
            }
            IndexPositionFromLine => self.doc.index_line_start(wparam, lparam as u32) as isize,
            SetCommandEvents => {
                self.command_events = wparam != 0;
                0
            }
            GetCommandEvents => self.command_events as isize,
            SupportsFeature => {
                // Upstream Supports(): the headless engine implements
                // none of the optional platform features (line-undo-
                // operations needs the full container API,
                // virtual-space-availability is on by default).
                let _ = wparam;
                0
            }
            SetUndoSelectionHistory => {
                self.undo_selection_history = wparam != 0;
                0
            }
            GetUndoSelectionHistory => self.undo_selection_history as isize,
            SetLayoutThreads => {
                self.layout_threads = wparam as i32;
                0
            }
            GetLayoutThreads => self.layout_threads as isize,
            ScrollVertical => {
                // Upstream: scroll to the line after wrap-aware
                // conversion; headless, the top line moves directly.
                self.top_line = wparam as isize;
                0
            }
            SetScaleTechnique => {
                self.scale_technique = wparam as i32;
                0
            }
            GetScaleTechnique => self.scale_technique as isize,
            StartRecord => {
                self.recording = true;
                0
            }
            StopRecord => {
                self.recording = false;
                0
            }

            // ---- Tab stops, RGBA images, margins, scrollbars --------------------------
            AddStyledText => {
                // Alternating character/style bytes: insert the text at
                // the caret, then style it (upstream AddStyledText).
                let raw = sized_input(io, wparam);
                let text: Vec<u8> = raw.chunks_exact(2).map(|c| c[0]).collect();
                let styles: Vec<u8> = raw.chunks_exact(2).map(|c| c[1]).collect();
                if !text.is_empty() {
                    let caret = self.sel_main_range().caret;
                    if self.doc.insert_bytes(caret, &text).is_ok() {
                        // Style from the insert position (the styling
                        // cursor sits at the caret).
                        self.doc.start_styling(caret);
                        self.doc.set_styling_ex(&styles);
                        self.set_sel_raw(caret + text.len(), caret + text.len());
                    }
                }
                0
            }
            SetHScrollBar => {
                self.h_scrollbar = wparam != 0;
                0
            }
            GetHScrollBar => self.h_scrollbar as isize,
            SetVScrollBar => {
                self.v_scrollbar = wparam != 0;
                0
            }
            GetVScrollBar => self.v_scrollbar as isize,
            SetMarginLeft => {
                self.margin_left = lparam as i32;
                0
            }
            GetMarginLeft => self.margin_left as isize,
            SetMarginRight => {
                self.margin_right = lparam as i32;
                0
            }
            GetMarginRight => self.margin_right as isize,
            TextWidth => {
                // Upstream `Editor::TextWidth` measures through the
                // style's own font (`vs.styles[wParam]`); headless the
                // width comes from the host's supplied per-style
                // metrics. No table, no font: 0.
                let style = wparam.min(255) as u8;
                let Some(table) = self.table_for_style(style).cloned() else {
                    return 0;
                };
                let bytes = nul_terminated_input(io);
                let mut x = 0isize;
                let mut column = 0usize;
                for &byte in bytes {
                    if byte == b'\t' {
                        let next_stop = self.tab_stops.next(wparam, column as i32) as usize;
                        let next_stop = if next_stop > column {
                            next_stop
                        } else {
                            (column / self.tab_width.max(1) + 1) * self.tab_width.max(1)
                        };
                        x += table.width_of(byte) * (next_stop - column) as isize;
                        column = next_stop;
                    } else {
                        x += table.width_of(byte);
                        column += 1;
                    }
                }
                x
            }
            TextHeight => match &self.width_table {
                // Upstream: `vs.lineHeight`. No font: 0.
                Some(table) => table.line_height,
                None => 0,
            },
            LinesSplit => {
                // Upstream `Editor::LinesSplit`: every wrap break
                // point of each target line gains the document's EOL.
                // pixel width 0 uses the wrap width; without host
                // metrics there is no layout to split by (0, the
                // documented no-metrics default).
                let Some(_) = &self.width_table else {
                    return 0;
                };
                let pixel_width = if wparam > 0 {
                    wparam as isize
                } else {
                    self.wrap_width
                };
                let saved_wrap_width = self.wrap_width;
                if pixel_width > 0 {
                    self.wrap_width = pixel_width;
                }
                let (tstart, tend) = (
                    self.target_start.min(self.target_end),
                    self.target_start.max(self.target_end),
                );
                let mut line = self.doc.line_from_position(tstart);
                let mut end = tend;
                self.doc.begin_undo_action();
                while let Some((starts, _)) = self.line_layout(line) {
                    let line_start = self.doc.line_start(line).unwrap_or(0);
                    let mut inserted_total = 0usize;
                    for &brk in starts.iter().skip(1) {
                        let at = line_start + inserted_total + brk;
                        let eol = self.eol_bytes();
                        if self.doc.insert_bytes(at, &eol).is_ok() {
                            let len = eol.len();
                            self.target_end += len;
                            end += len;
                            inserted_total += len;
                        }
                    }
                    line += 1;
                    if line > self.doc.line_from_position(end) {
                        break;
                    }
                }
                self.doc.end_undo_action();
                self.wrap_width = saved_wrap_width;
                0
            }
            AllocateLines => {
                self.doc.allocate(wparam);
                0
            }
            ClearTabStops => {
                self.tab_stops.clear(wparam);
                0
            }
            AddTabStop => {
                self.tab_stops.add(wparam, lparam as i32);
                0
            }
            GetNextTabStop => self.tab_stops.next(wparam, lparam as i32) as isize,
            RGBAImageSetWidth => {
                self.rgba_image_width = wparam as i32;
                0
            }
            RGBAImageSetHeight => {
                self.rgba_image_height = wparam as i32;
                0
            }
            RGBAImageSetScale => {
                self.rgba_image_scale = wparam as i32;
                0
            }
            MarkerDefineRGBAImage => {
                if wparam <= crate::perline::MARKER_MAX as usize {
                    let def = self.marker_defs.get_mut(wparam);
                    def.rgba_image = io.input.to_vec();
                    def.rgba_width = self.rgba_image_width;
                    def.rgba_height = self.rgba_image_height;
                }
                0
            }
            RegisterRGBAImage => {
                // Associates the RGBA data with an image id for
                // autocomplete lists; headless: validated and accepted.
                0
            }
            SetMarginOptions => {
                self.margin_options = wparam as i32;
                0
            }
            GetMarginOptions => self.margin_options as isize,

            // ---- Indicator alphas and additional selection -------------------------
            IndicSetAlpha => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.alpha = lparam as i32);
                0
            }
            IndicGetAlpha => self.doc.indicator_attribute(wparam).map_or(0, |a| a.alpha) as isize,
            IndicSetOutlineAlpha => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.outline_alpha = lparam as i32);
                0
            }
            IndicGetOutlineAlpha => self
                .doc
                .indicator_attribute(wparam)
                .map_or(0, |a| a.outline_alpha) as isize,
            SetAdditionalSelFore => {
                if wparam != 0 {
                    self.element_colours.set(
                        crate::element::ELEMENT_SELECTION_ADDITIONAL_TEXT,
                        lparam as u32,
                    );
                } else {
                    self.element_colours
                        .reset(crate::element::ELEMENT_SELECTION_ADDITIONAL_TEXT);
                }
                0
            }
            SetAdditionalSelBack => {
                if wparam != 0 {
                    self.element_colours.set(
                        crate::element::ELEMENT_SELECTION_ADDITIONAL_BACK,
                        lparam as u32,
                    );
                } else {
                    self.element_colours
                        .reset(crate::element::ELEMENT_SELECTION_ADDITIONAL_BACK);
                }
                0
            }
            SetAdditionalSelAlpha => {
                self.additional_sel_alpha = wparam as i32;
                0
            }
            GetAdditionalSelAlpha => self.additional_sel_alpha as isize,
            SetAdditionalCaretFore => {
                if wparam != 0 {
                    self.element_colours
                        .set(crate::element::ELEMENT_ADDITIONAL_CARET, lparam as u32);
                } else {
                    self.element_colours
                        .reset(crate::element::ELEMENT_ADDITIONAL_CARET);
                }
                0
            }
            GetAdditionalCaretFore => {
                self.element_colours
                    .forced(crate::element::ELEMENT_ADDITIONAL_CARET, 0) as isize
            }
            FindIndicatorShow | FindIndicatorFlash => {
                // View-only: the range is stored for the renderer.
                self.find_indicator = (wparam as isize, lparam);
                0
            }
            FindIndicatorHide => {
                self.find_indicator = (-1, -1);
                0
            }

            // ---- Style extras ---------------------------------------------------------
            StyleSetVisible => {
                self.styles.get_mut(wparam).visible = lparam != 0;
                0
            }
            StyleGetVisible => self.styles.get(wparam).visible as isize,
            StyleSetChangeable => {
                self.styles.get_mut(wparam).changeable = lparam != 0;
                0
            }
            StyleGetChangeable => self.styles.get(wparam).changeable as isize,
            StyleSetInvisibleRepresentation => {
                self.styles.get_mut(wparam).invisible_representation =
                    nul_terminated_input(io).to_vec();
                0
            }
            StyleGetInvisibleRepresentation => {
                io.write_output(&self.styles.get(wparam).invisible_representation) as isize
            }
            StyleSetStretch => {
                self.styles.get_mut(wparam).stretch = lparam as i32;
                0
            }
            StyleGetStretch => self.styles.get(wparam).stretch as isize,
            StyleGetCharacterSet => self.styles.get(wparam).character_set as isize,

            // ---- Undo, target, and selection extras --------------------------------
            SearchAnchor => {
                self.search_anchor = self.clamp_pos(self.sel.caret() as isize);
                0
            }
            SetXCaretPolicy => {
                self.caret_x_policy = (wparam as i32, lparam as i32);
                0
            }
            SetYCaretPolicy => {
                self.caret_y_policy = (wparam as i32, lparam as i32);
                0
            }
            SetVisiblePolicy => {
                self.visible_policy = (wparam as i32, lparam as i32);
                0
            }
            GetLineSelStartPosition => {
                // Upstream: the selection portion's start on `line`, or
                // -1 when the line has no selected portion.
                let start = self.doc.line_start(wparam).unwrap_or(0);
                let end = self.doc.line_end_position(wparam).unwrap_or(start);
                let mut result: isize = -1;
                for range in self.sel_ranges() {
                    let rs = range.start().min(range.end());
                    let re = range.end().max(range.start());
                    if re > start && rs < end {
                        result = rs.max(start) as isize;
                        break;
                    }
                }
                result
            }
            GetLineSelEndPosition => {
                let start = self.doc.line_start(wparam).unwrap_or(0);
                let end = self.doc.line_end_position(wparam).unwrap_or(start);
                let mut result: isize = -1;
                for range in self.sel_ranges() {
                    let rs = range.start().min(range.end());
                    let re = range.end().max(range.start());
                    if re > start && rs < end {
                        result = re.min(end) as isize;
                        break;
                    }
                }
                result
            }
            SetLengthForEncode => {
                self.length_for_encode = self.clamp_pos(wparam as isize);
                0
            }
            ToggleCaretSticky => {
                self.caret_sticky = if self.caret_sticky == 0 { 1 } else { 0 };
                0
            }
            ReleaseAllExtendedStyles => 0,
            AllocateExtendedStyles => 0,
            AddUndoAction => {
                // Upstream `CellBuffer::AddUndoAction(token,
                // mayCoalesce)`: a container step whose token the
                // host reads back through `SCI_GETUNDOACTIONPOSITION`.
                // The token is opaque upstream — never clamped to the
                // document length (a container action may carry any
                // host value) — and `UndoFlags::MayCoalesce` (lparam
                // bit 0) decides whether it merges with the next edit.
                let may_coalesce = lparam & 1 != 0;
                self.doc.push_undo_action(
                    crate::undo::ACTION_CONTAINER as u32
                        | if may_coalesce {
                            crate::undo::COALESCE_FLAG
                        } else {
                            0
                        },
                    wparam,
                );
                0
            }
            GetCharacterPointer => 0,
            GetRangePointer => 0,
            GetGapPosition => self.doc.len() as isize,
            SetTargetRange => {
                let start = self.clamp_pos(wparam as isize);
                let end = self.clamp_pos(lparam);
                self.target_start = start;
                self.target_end = end;
                0
            }
            GetTargetText => {
                let (start, end) = (
                    self.target_start.min(self.target_end),
                    self.target_start.max(self.target_end),
                );
                let text = self.doc.slice_copy(start..end).unwrap_or_default();
                io.write_output(&text) as isize
            }
            GetMoveExtendsSelection => self.move_extends_selection as isize,
            SetMoveExtendsSelection => {
                self.move_extends_selection = wparam != 0;
                0
            }
            MarginGetStyle => self.doc.margin_style(wparam) as isize,
            MarginTextClearAll => {
                self.doc.margin_text_clear_all();
                0
            }
            ChangeSelectionMode => {
                // Upstream SetSelectionMode(wParam, false): only the
                // mode flips; the ranges stay.
                self.sel.set_mode(wparam as i32);
                0
            }
            SetSelection => {
                let caret = self.clamp_pos(wparam as isize);
                let anchor = self.clamp_pos(lparam);
                self.sel
                    .set_ranges(vec![SelectionRange::new(anchor, caret)]);
                self.main_repositioned = true;
                0
            }

            // ---- Navigation and edit commands -----------------------------------------
            PageUp => {
                self.page_move(-1, false);
                0
            }
            PageUpExtend => {
                self.page_move(-1, true);
                0
            }
            PageDown => {
                self.page_move(1, false);
                0
            }
            PageDownExtend => {
                self.page_move(1, true);
                0
            }
            PageUpRectExtend => {
                self.page_move(-1, true);
                0
            }
            PageDownRectExtend => {
                self.page_move(1, true);
                0
            }
            StutteredPageUp => {
                self.page_move(-1, false);
                0
            }
            StutteredPageUpExtend => {
                self.page_move(-1, true);
                0
            }
            StutteredPageDown => {
                self.page_move(1, false);
                0
            }
            StutteredPageDownExtend => {
                self.page_move(1, true);
                0
            }
            EditToggleOvertype => {
                self.overtype = !self.overtype;
                0
            }
            Cancel => {
                // Upstream: drop additional selections, unselect.
                let main = self.sel_main_range();
                self.sel.set_ranges(vec![main]);
                self.set_sel_raw(main.caret, main.caret);
                0
            }
            DeleteBack => {
                self.del_char_back(true);
                0
            }
            DeleteBackNotLine => {
                self.del_char_back(false);
                0
            }
            FormFeed => {
                let caret = self.clamp_pos(self.sel_main_range().caret as isize);
                let sel_range = self.sel_main_range();
                if sel_range.caret != sel_range.anchor {
                    let _ = self.replace_selection(b"");
                }
                let _ = self.doc.insert_bytes(caret, b"\x0c");
                self.set_sel_raw(caret + 1, caret + 1);
                0
            }
            LineCut => {
                self.line_cut();
                0
            }
            LineCopy => {
                self.line_copy();
                0
            }
            HomeDisplay => {
                self.move_all_carets(NavCommand::Home, false);
                0
            }
            HomeDisplayExtend => {
                self.move_all_carets(NavCommand::Home, true);
                0
            }
            LineEndDisplay => {
                self.move_all_carets(NavCommand::LineEnd, false);
                0
            }
            LineEndDisplayExtend => {
                self.move_all_carets(NavCommand::LineEnd, true);
                0
            }
            VCHomeDisplay => {
                self.move_all_carets(NavCommand::VCHome, false);
                0
            }
            VCHomeDisplayExtend => {
                self.move_all_carets(NavCommand::VCHome, true);
                0
            }
            HomeWrap => {
                self.move_all_carets(NavCommand::Home, false);
                0
            }
            HomeWrapExtend => {
                self.move_all_carets(NavCommand::Home, true);
                0
            }
            LineEndWrap => {
                self.move_all_carets(NavCommand::LineEnd, false);
                0
            }
            LineEndWrapExtend => {
                self.move_all_carets(NavCommand::LineEnd, true);
                0
            }
            VCHomeWrap => {
                self.move_all_carets(NavCommand::VCHome, false);
                0
            }
            VCHomeWrapExtend => {
                self.move_all_carets(NavCommand::VCHome, true);
                0
            }
            VCHomeRectExtend => {
                self.move_all_carets(NavCommand::VCHome, true);
                0
            }
            VerticalCentreCaret => {
                // No view to recentre: a no-op.
                0
            }
            ScrollToStart => {
                self.top_line = 0;
                0
            }
            ScrollToEnd => {
                self.top_line = (self.doc.line_count() as isize).saturating_sub(1);
                0
            }
            MoveCaretInsideView => {
                // No view: the caret is trivially inside.
                0
            }
            GrabFocus => 0,

            // ---- Brace matching ------------------------------------------------------
            BraceMatch => self.doc.brace_match(wparam as isize, lparam, 0, false),
            BraceMatchNext => self.doc.brace_match(wparam as isize, 0, lparam, true),
            BraceHighlight => {
                // Upstream SetBraceHighlight(pos1, pos2, style); the
                // highlight pair is stored for the renderer.
                self.brace_highlight = (wparam as isize, lparam);
                0
            }
            BraceBadLight => {
                self.brace_bad_light = lparam;
                0
            }
            BraceHighlightIndicator => {
                if lparam >= 0 && lparam as usize <= crate::decorations::INDICATOR_MAX {
                    self.brace_highlight_indicator = (wparam != 0, lparam as i32);
                }
                0
            }
            BraceBadLightIndicator => {
                if lparam >= 0 && lparam as usize <= crate::decorations::INDICATOR_MAX {
                    self.brace_bad_light_indicator = (wparam != 0, lparam as i32);
                }
                0
            }

            // ---- Line visibility and display mapping ------------------------------
            VisibleFromDocLine => self.doc.display_from_doc(wparam) as isize,
            DocLineFromVisible => self.doc.doc_from_display(wparam) as isize,
            ShowLines => {
                // Upstream SetVisible(start, endInclusive, true).
                self.doc
                    .set_lines_visible(wparam, lparam.max(0) as usize + 1, true);
                0
            }
            HideLines => {
                self.doc
                    .set_lines_visible(wparam, lparam.max(0) as usize + 1, false);
                0
            }
            WrapCount => {
                // Upstream `Editor::WrapCount` lays the line out at the
                // wrap width and reports its display-line count.
                // Headless: compute from the host's width table.
                let Some(table) = &self.width_table else {
                    return 1;
                };
                let Some(mut line_bytes) = self.doc.line_bytes(wparam).ok() else {
                    return 1;
                };
                // The terminator is not layout content.
                while matches!(line_bytes.last(), Some(b'\n') | Some(b'\r')) {
                    line_bytes.pop();
                }
                let stops = self.tab_stops.stops_for(wparam);
                let positions =
                    crate::wrap::byte_positions(&line_bytes, table, self.tab_width, &stops);
                let params = crate::wrap::WrapParams {
                    wrap_state: self.wrap_mode,
                    wrap_width: self.wrap_width,
                    visual_flags: self.wrap_visual_flags,
                    indent_mode: self.wrap_indent_mode,
                    visual_start_indent: self.wrap_start_indent,
                    indent_size: self.indent,
                    tab_width: self.tab_width,
                    tab_stops: stops,
                    ave_char_width: table.ave_char_width,
                    space_width: table.space_width,
                };
                crate::wrap::wrap_display_lines(&line_bytes, &positions, &params) as isize
            }

            // ---- EOL annotations ----------------------------------------------------
            EolAnnotationSetText => {
                self.doc
                    .eol_annotation_set_text(wparam, nul_terminated_input(io));
                0
            }
            EolAnnotationGetText => match self.doc.eol_annotation_text(wparam) {
                Some(bytes) if !io.output.is_empty() => io.write_output(bytes) as isize,
                Some(bytes) => bytes.len() as isize,
                None => 0,
            },
            EolAnnotationSetStyle => {
                self.doc.eol_annotation_set_style(wparam, lparam as i32);
                0
            }
            EolAnnotationGetStyle => self.doc.eol_annotation_style(wparam) as isize,
            EolAnnotationClearAll => {
                self.doc.eol_annotation_clear_all();
                0
            }
            EolAnnotationSetVisible => {
                self.eol_annotation_visible = wparam as i32;
                0
            }
            EolAnnotationGetVisible => self.eol_annotation_visible as isize,
            EolAnnotationSetStyleOffset => {
                self.eol_annotation_style_offset = wparam as i32;
                0
            }
            EolAnnotationGetStyleOffset => self.eol_annotation_style_offset as isize,

            // ---- Print parameters and hotspots --------------------------------------
            SetHotspotActiveFore => {
                // Upstream writes the HotSpotActive element; use=0 resets.
                if wparam != 0 {
                    self.element_colours
                        .set(crate::element::ELEMENT_HOTSPOT_ACTIVE, lparam as u32);
                } else {
                    self.element_colours
                        .reset(crate::element::ELEMENT_HOTSPOT_ACTIVE);
                }
                0
            }
            GetHotspotActiveFore => {
                self.element_colours
                    .forced(crate::element::ELEMENT_HOTSPOT_ACTIVE, 0) as isize
            }
            SetHotspotActiveBack => {
                if wparam != 0 {
                    self.element_colours
                        .set(crate::element::ELEMENT_HOTSPOT_ACTIVE_BACK, lparam as u32);
                } else {
                    self.element_colours
                        .reset(crate::element::ELEMENT_HOTSPOT_ACTIVE_BACK);
                }
                0
            }
            GetHotspotActiveBack => {
                self.element_colours
                    .forced(crate::element::ELEMENT_HOTSPOT_ACTIVE_BACK, 0) as isize
            }
            SetHotspotActiveUnderline => {
                self.hotspot_underline = wparam != 0;
                0
            }
            GetHotspotActiveUnderline => self.hotspot_underline as isize,
            SetHotspotSingleLine => {
                self.hotspot_single_line = wparam != 0;
                0
            }
            GetHotspotSingleLine => self.hotspot_single_line as isize,
            SetPrintWrapMode => {
                // Upstream maps Wrap::Word to Word, anything else to None.
                self.print_wrap_mode = if wparam == 1 { 1 } else { 0 };
                0
            }
            GetPrintWrapMode => self.print_wrap_mode as isize,

            // ---- Lexer interface ---------------------------------------------------
            GetLexer => self.lex_state.lexer_identifier() as isize,
            Colourise => {
                // Upstream `LexInterface::Colourise`: style + fold the
                // range through the attached instance; end -1 means the
                // document end. Without an instance: upstream's
                // container path (the host restyles).
                self.lex_state.colourise(&mut self.doc, wparam, lparam);
                0
            }
            SetProperty => {
                // Key and value arrive NUL-separated in the input buffer.
                let raw = io.input;
                if let Some(pos) = raw.iter().position(|&b| b == 0) {
                    let (key, rest) = raw.split_at(pos);
                    let mut value = rest.get(1..).unwrap_or(&[]);
                    if value.last() == Some(&0) {
                        value = &value[..value.len() - 1];
                    }
                    self.lex_state.set_prop(
                        &String::from_utf8_lossy(key),
                        &String::from_utf8_lossy(value),
                    );
                }
                0
            }
            SetKeyWords => {
                // Upstream stores the list in `LexState` and notifies
                // the instance (`WordListSet`), which returns the first
                // styling-invalid position.
                let words = nul_terminated_input(io);
                let text = String::from_utf8_lossy(words).into_owned();
                let _ = self.lex_state.word_list_set(wparam, &text);
                self.lex_state.set_keywords(wparam, &text);
                0
            }
            GetProperty | GetPropertyExpanded => {
                let key = nul_terminated_input(io);
                let value = self.lex_state.prop(&String::from_utf8_lossy(key));
                io.write_output(value.as_bytes()) as isize
            }
            GetPropertyInt => {
                let key = nul_terminated_input(io);
                self.lex_state
                    .prop_int(&String::from_utf8_lossy(key), lparam as i32) as isize
            }
            GetLexerLanguage => io.write_output(self.lex_state.lexer_name().as_bytes()) as isize,

            // ---- Margin text and annotation offsets --------------------------------
            MarginSetText => {
                self.doc.margin_set_text(wparam, nul_terminated_input(io));
                0
            }
            MarginGetText => match self.doc.margin_text(wparam) {
                Some(bytes) if !io.output.is_empty() => io.write_output(bytes) as isize,
                Some(bytes) => bytes.len() as isize,
                None => 0,
            },
            MarginSetStyle => {
                self.doc.margin_set_style(wparam, lparam as i32);
                0
            }
            MarginSetStyles => {
                // Upstream: wParam is the line, the styles bytes come from
                // the buffer (one per text byte, trailing NUL stripped).
                let mut styles = io.input.to_vec();
                if styles.last() == Some(&0) {
                    styles.pop();
                }
                self.doc.margin_set_styles(wparam, &styles);
                0
            }
            MarginGetStyles => match self.doc.margin_styles(wparam) {
                Some(bytes) if !io.output.is_empty() => io.write_output(bytes) as isize,
                Some(bytes) => bytes.len() as isize,
                None => 0,
            },
            MarginSetStyleOffset => {
                self.doc.margin_set_style_offset(wparam as i32);
                0
            }
            MarginGetStyleOffset => self.doc.margin_style_offset() as isize,
            AnnotationSetStyleOffset => {
                self.annotation_style_offset = wparam as i32;
                0
            }
            AnnotationGetStyleOffset => self.annotation_style_offset as isize,

            // ---- Document lifecycle and status ------------------------------------
            SetIdentifier => {
                self.identifier = wparam as isize;
                0
            }
            GetIdentifier => self.identifier,
            GetDocumentOptions => self.document_options as isize,
            CreateDocument => {
                // Single-document engine: create is counted, not
                // switched. The DocumentOption bits (upstream
                // `pdoc->Options()`) are stored for the getter.
                self.document_options = wparam as i32;
                self.created_docs += 1;
                self.created_docs as isize
            }
            AddRefDocument => {
                self.doc_refs = self.doc_refs.saturating_add(1);
                0
            }
            ReleaseDocument => {
                self.doc_refs = self.doc_refs.saturating_sub(1);
                0
            }
            CreateLoader => {
                // Like CreateDocument but for background loading: the
                // engine pre-allocates the requested capacity.
                self.doc.allocate(wparam);
                self.created_docs += 1;
                self.created_docs as isize
            }
            SetDocPointer => {
                // No document switching in the embedded engine; the host
                // uses document crates directly.
                0
            }
            Allocate => {
                // Upstream Document::Allocate: pre-allocate line memory.
                self.doc.allocate(wparam);
                0
            }
            SetStatus => {
                self.status = wparam as isize;
                0
            }
            GetStatus => self.status,

            // ---- Mouse state and multi-selection extras -------------------------
            SetMouseDwellTime => {
                self.dwell_time = wparam as isize;
                0
            }
            GetMouseDwellTime => self.dwell_time,
            SelectionIsRectangle => (self.sel.mode() == crate::selection::SEL_RECTANGLE) as isize,
            SetMouseDownCaptures => {
                self.mouse_down_captures = wparam != 0;
                0
            }
            GetMouseDownCaptures => self.mouse_down_captures as isize,
            SetAdditionalCaretsBlink => {
                self.additional_carets_blink = wparam != 0;
                0
            }
            GetAdditionalCaretsBlink => self.additional_carets_blink as isize,
            SetAdditionalCaretsVisible => {
                self.additional_carets_visible = wparam != 0;
                0
            }
            GetAdditionalCaretsVisible => self.additional_carets_visible as isize,
            SetMouseSelectionRectangularSwitch => {
                self.mouse_sel_rect_switch = wparam != 0;
                0
            }
            GetMouseSelectionRectangularSwitch => self.mouse_sel_rect_switch as isize,
            DropSelectionN => {
                self.sel.drop_selection(wparam);
                0
            }
            GetDragDropEnabled => self.drag_drop_enabled as isize,
            SetDragDropEnabled => {
                self.drag_drop_enabled = wparam != 0;
                0
            }

            // ---- Character classes, bidirectional, font locale ------------------
            SetWhitespaceChars => {
                let bytes = nul_terminated_input(io);
                self.char_classify.set_chars(bytes, CLASS_SPACE);
                0
            }
            GetWhitespaceChars => {
                let chars = self.char_classify.chars_of_class(CLASS_SPACE);
                io.write_output(&chars) as isize
            }
            SetPunctuationChars => {
                let bytes = nul_terminated_input(io);
                self.char_classify
                    .set_chars(bytes, crate::charclass::CLASS_PUNCTUATION);
                0
            }
            GetPunctuationChars => {
                let chars = self
                    .char_classify
                    .chars_of_class(crate::charclass::CLASS_PUNCTUATION);
                io.write_output(&chars) as isize
            }
            SetCharsDefault => {
                // Upstream SetDefaultCharClasses(true).
                self.char_classify.set_default(true);
                0
            }
            SetExtraAscent => {
                self.extra_ascent = wparam as isize;
                0
            }
            GetExtraAscent => self.extra_ascent,
            SetExtraDescent => {
                self.extra_descent = wparam as isize;
                0
            }
            GetExtraDescent => self.extra_descent,
            SetBidirectional => {
                // Platform subclasses implement this; stored only.
                self.bidirectional = wparam as i32;
                0
            }
            GetBidirectional => self.bidirectional as isize,
            SetFontLocale => {
                self.font_locale = String::from_utf8_lossy(nul_terminated_input(io))
                    .trim_end_matches('\0')
                    .to_string();
                0
            }
            GetFontLocale => io.write_output(self.font_locale.as_bytes()) as isize,

            // ---- Scroll and position state ----------------------------------------
            SetFirstVisibleLine => {
                self.top_line = wparam as isize;
                0
            }
            GetFirstVisibleLine => self.top_line,
            SetXOffset => {
                self.x_offset = wparam as isize;
                0
            }
            GetXOffset => self.x_offset,
            LinesOnScreen => {
                // No rendering surface: no lines are on screen.
                0
            }
            SetScrollWidth => {
                self.scroll_width = wparam as isize;
                0
            }
            GetScrollWidth => self.scroll_width,
            SetScrollWidthTracking => {
                self.scroll_width_tracking = wparam != 0;
                0
            }
            GetScrollWidthTracking => self.scroll_width_tracking as isize,
            SetEndAtLastLine => {
                self.end_at_last_line = wparam != 0;
                0
            }
            GetEndAtLastLine => self.end_at_last_line as isize,
            LineScroll => {
                // Upstream: top line moves by lParam, horizontal by
                // wParam * spaceWidth. Headless, wParam is the pixel
                // delta directly. Returns 1 like upstream.
                self.top_line += lparam;
                self.x_offset += wparam as isize;
                1
            }
            LineScrollUp => {
                self.top_line -= 1;
                0
            }
            LineScrollDown => {
                self.top_line += 1;
                0
            }
            ScrollCaret => {
                // With no surface, the caret is trivially visible.
                0
            }
            ScrollRange => {
                // View-only in upstream; the range is accepted and stored
                // state is unchanged.
                0
            }

            // ---- Wrap state and fold margin colours ------------------------------
            SetWrapMode => {
                self.wrap_mode = wparam as i32;
                0
            }
            GetWrapMode => self.wrap_mode as isize,
            SetWrapIndentMode => {
                self.wrap_indent_mode = wparam as i32;
                0
            }
            GetWrapIndentMode => self.wrap_indent_mode as isize,
            SetWrapStartIndent => {
                self.wrap_start_indent = wparam as i32;
                0
            }
            GetWrapStartIndent => self.wrap_start_indent as isize,
            SetWrapVisualFlags => {
                self.wrap_visual_flags = wparam as i32;
                0
            }
            GetWrapVisualFlags => self.wrap_visual_flags as isize,
            SetWrapVisualFlagsLocation => {
                self.wrap_visual_flags_location = wparam as i32;
                0
            }
            GetWrapVisualFlagsLocation => self.wrap_visual_flags_location as isize,
            SetFoldMarginColour => {
                self.fold_margin_colour = if wparam != 0 {
                    Some(lparam as u32)
                } else {
                    None
                };
                0
            }
            SetFoldMarginHiColour => {
                self.fold_margin_hi_colour = if wparam != 0 {
                    Some(lparam as u32)
                } else {
                    None
                };
                0
            }

            // ---- Styled text retrieval -------------------------------------------
            GetStyledText | GetStyledTextFull => {
                // Upstream `Sci_TextRange`-shaped input (the character
                // range), then interleaved byte/style pairs written to the
                // output buffer with a doubled NUL terminator.
                let full = message == Message::GetStyledTextFull;
                let (start, end) = if full {
                    crate::structs::parse_char_range_full(io.input).unwrap_or((0, 0))
                } else {
                    crate::structs::parse_char_range32(io.input).unwrap_or((0, 0))
                };
                let len = self.doc.len();
                let end = if end < 0 {
                    len
                } else {
                    (end.min(len as isize)) as usize
                };
                let start = start.min(end);
                let mut styled = Vec::with_capacity((end - start) * 2 + 2);
                for i in start..end {
                    styled.push(self.doc.byte_at(i));
                    styled.push(self.doc.style_at(i));
                }
                // Upstream writes the doubled NUL terminator and returns
                // `iPlace`: the byte/style pair count, terminators excluded.
                let pair_count = styled.len();
                styled.push(0);
                styled.push(0);
                io.write_output(&styled);
                pair_count as isize
            }
            GetStyleIndexAt => {
                let pos = self.clamp_pos(wparam as isize);
                if pos >= self.doc.len() {
                    0
                } else {
                    self.doc.style_at(pos) as isize
                }
            }
            SetStylingEx => {
                // Upstream: wParam bytes of style data from the buffer,
                // applied from the current styling position.
                self.doc.set_styling_ex(sized_input(io, wparam));
                0
            }
            SetLineEndTypesAllowed => {
                self.doc.set_line_end_types_allowed(wparam as u32);
                0
            }
            GetLineEndTypesAllowed => self.doc.line_end_types_allowed() as isize,
            GetLineEndTypesSupported => {
                // Only UTF-8 is supported: no Unicode line-end types.
                0
            }

            // ---- Marker extras and representations ------------------------------
            MarkerSetBackSelected => {
                self.marker_defs.get_mut(wparam).back_selected = lparam as u32;
                0
            }
            MarkerEnableHighlight => {
                let highlight = wparam != 0;
                for marker in 0..=crate::perline::MARKER_MAX as usize {
                    self.marker_defs.get_mut(marker).highlight = highlight;
                }
                0
            }
            MarkerSetForeTranslucent => {
                self.marker_defs.get_mut(wparam).fore = lparam as u32;
                0
            }
            MarkerSetBackTranslucent => {
                self.marker_defs.get_mut(wparam).back = lparam as u32;
                0
            }
            MarkerSetBackSelectedTranslucent => {
                self.marker_defs.get_mut(wparam).back_selected = lparam as u32;
                0
            }
            MarkerSetStrokeWidth => {
                self.marker_defs.get_mut(wparam).stroke_width = lparam as i32;
                0
            }
            MarkerSetAlpha => {
                let marker = self.marker_defs.get_mut(wparam);
                if lparam == 256 {
                    // SC_ALPHA_NOALPHA: opaque + base layer, like upstream.
                    marker.alpha = 256;
                    marker.layer = 0;
                } else {
                    marker.alpha = lparam as i32;
                }
                0
            }
            MarkerGetLayer => self.marker_defs.get(wparam).layer as isize,
            MarkerSetLayer => {
                self.marker_defs.get_mut(wparam).layer = Self::marker_layer(lparam);
                0
            }
            MarkerDefinePixmap => {
                // The input buffer holds the XPM text.
                self.marker_defs.get_mut(wparam).pixmap = io.input.to_vec();
                0
            }
            IndicSetStrokeWidth => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.stroke_width = lparam as i32);
                0
            }
            IndicGetStrokeWidth => self
                .doc
                .indicator_attribute(wparam)
                .map_or(100, |a| a.stroke_width) as isize,
            SetRepresentation => {
                // Upstream takes both strings as pointers; here the input
                // buffer carries `encoded\0representation\0` with both
                // trailing NULs stripped like upstream C strings.
                let raw = io.input;
                if let Some(pos) = raw.iter().position(|&b| b == 0) {
                    let (encoded, rest) = raw.split_at(pos);
                    let mut value = rest.get(1..).unwrap_or(&[]);
                    if value.last() == Some(&0) {
                        value = &value[..value.len() - 1];
                    }
                    self.representations.set(encoded, value);
                }
                0
            }
            GetRepresentation => {
                let encoded = nul_terminated_input(io);
                match self.representations.get(encoded) {
                    Some(repr) if !io.output.is_empty() => {
                        io.write_output(&repr.string_rep) as isize
                    }
                    Some(repr) => repr.string_rep.len() as isize,
                    None => 0,
                }
            }
            ClearRepresentation => {
                let encoded = nul_terminated_input(io);
                self.representations.clear(encoded);
                0
            }
            ClearAllRepresentations => {
                self.representations.clear_all();
                0
            }
            SetRepresentationAppearance => {
                let encoded = nul_terminated_input(io);
                self.representations.set_appearance(encoded, lparam as i32);
                0
            }
            GetRepresentationAppearance => {
                let encoded = nul_terminated_input(io);
                self.representations
                    .get(encoded)
                    .map_or(0, |r| r.appearance as isize)
            }
            SetRepresentationColour => {
                let encoded = nul_terminated_input(io);
                self.representations.set_colour(encoded, lparam as u32);
                0
            }
            GetRepresentationColour => {
                let encoded = nul_terminated_input(io);
                self.representations
                    .get(encoded)
                    .map_or(-1, |r| r.colour as isize)
            }

            // ---- Autocomplete options -------------------------------------------
            AutoCSetStyle => {
                self.autoc.style = wparam as i32;
                0
            }
            AutoCGetStyle => self.autoc.style as isize,
            AutoCSetOptions => {
                self.autoc.options = wparam as i32;
                0
            }
            AutoCGetOptions => self.autoc.options as isize,
            AutoCSetDropRestOfWord => {
                self.autoc.drop_rest_of_word = wparam != 0;
                0
            }
            AutoCGetDropRestOfWord => self.autoc.drop_rest_of_word as isize,
            RegisterImage => {
                // wParam names the image; the input buffer carries the XPM.
                let name = String::from_utf8_lossy(nul_terminated_input(io))
                    .trim_end_matches('\0')
                    .to_string();
                self.autoc.images.insert(name, io.input.to_vec());
                0
            }
            ClearRegisteredImages => {
                self.autoc.images.clear();
                0
            }
            AutoCSetTypeSeparator => {
                self.autoc.type_separator = char::from_u32(wparam as u32).unwrap_or('?');
                0
            }
            AutoCGetTypeSeparator => self.autoc.type_separator as isize,
            AutoCSetMaxWidth => {
                self.autoc.max_width = wparam as isize;
                0
            }
            AutoCGetMaxWidth => self.autoc.max_width,
            AutoCSetMaxHeight => {
                self.autoc.max_height = wparam as isize;
                0
            }
            AutoCGetMaxHeight => self.autoc.max_height,
            AutoCSetImageScale => {
                self.autoc.image_scale = wparam as isize;
                0
            }
            AutoCGetImageScale => self.autoc.image_scale,
            AutoCSetMulti => {
                self.autoc.multi = wparam as i32;
                0
            }
            AutoCGetMulti => self.autoc.multi as isize,
            AutoCSetCaseInsensitiveBehaviour => {
                self.autoc.case_insensitive_behaviour = wparam as i32;
                0
            }
            AutoCGetCaseInsensitiveBehaviour => self.autoc.case_insensitive_behaviour as isize,

            // ---- Whitespace, view flags, zoom ---------------------------------
            SetViewWS => {
                self.view_ws = wparam as i32;
                0
            }
            GetViewWS => self.view_ws as isize,
            SetWhitespaceFore => {
                if wparam != 0 {
                    self.element_colours.set(ELEMENT_WHITE_SPACE, lparam as u32);
                } else {
                    self.element_colours.reset(ELEMENT_WHITE_SPACE);
                }
                0
            }
            SetWhitespaceBack => {
                if wparam != 0 {
                    self.element_colours
                        .set(ELEMENT_WHITE_SPACE_BACK, lparam as u32);
                } else {
                    self.element_colours.reset(ELEMENT_WHITE_SPACE_BACK);
                }
                0
            }
            SetWhitespaceSize => {
                self.whitespace_size = wparam as i32;
                0
            }
            GetWhitespaceSize => self.whitespace_size as isize,
            SetViewEOL => {
                self.view_eol = wparam != 0;
                0
            }
            GetViewEOL => self.view_eol as isize,
            SetBufferedDraw => {
                self.buffered_draw = wparam != 0;
                0
            }
            GetBufferedDraw => self.buffered_draw as isize,
            ZoomIn => {
                // Upstream clamps at +60.
                if self.zoom_level < 60 {
                    self.zoom_level += 1;
                }
                0
            }
            ZoomOut => {
                if self.zoom_level > -10 {
                    self.zoom_level -= 1;
                }
                0
            }
            GetZoom => self.zoom_level as isize,
            SetZoom => {
                self.zoom_level = wparam as i32;
                0
            }
            SetIndentationGuides => {
                self.indentation_guides = wparam as i32;
                0
            }
            GetIndentationGuides => self.indentation_guides as isize,
            SetHighlightGuide => {
                self.highlight_guide = wparam as isize;
                0
            }
            GetHighlightGuide => self.highlight_guide,
            SetPrintMagnification => {
                self.print_magnification = wparam as i32;
                0
            }
            GetPrintMagnification => self.print_magnification as isize,
            SetPrintColourMode => {
                self.print_colour_mode = wparam as i32;
                0
            }
            GetPrintColourMode => self.print_colour_mode as isize,
            SetLayoutCache => {
                self.layout_cache = wparam as i32;
                0
            }
            GetLayoutCache => self.layout_cache as isize,
            SetTechnology => {
                // Upstream: no action by default; the value is stored.
                self.technology = wparam as i32;
                0
            }
            GetTechnology => self.technology as isize,
            SetPhasesDraw => {
                self.phases_draw = wparam as i32;
                0
            }
            GetPhasesDraw => self.phases_draw as isize,
            SetFontQuality => {
                self.font_quality = wparam as i32;
                0
            }

            // ---- Element colours ---------------------------------------------
            SetElementColour => {
                self.element_colours.set(wparam as i32, lparam as u32);
                0
            }
            GetElementColour => self.element_colours.get(wparam as i32),
            ResetElementColour => {
                self.element_colours.reset(wparam as i32);
                0
            }
            GetElementIsSet => self.element_colours.is_set(wparam as i32) as isize,
            GetElementAllowsTranslucent => {
                // Upstream reports per-element translucency support; the
                // colour-capable elements all allow it here.
                1
            }
            GetElementBaseColour => {
                // No platform theme: an unset element reports 0 (black).
                0
            }

            // ---- Caret and selection appearance -----------------------------
            SetSelFore => {
                // Upstream sets both the main and additional text colours;
                // wParam 0 resets them.
                if wparam != 0 {
                    self.element_colours
                        .set(ELEMENT_SELECTION_TEXT, lparam as u32);
                    self.element_colours
                        .set(ELEMENT_SELECTION_ADDITIONAL_TEXT, lparam as u32);
                } else {
                    self.element_colours.reset(ELEMENT_SELECTION_TEXT);
                    self.element_colours
                        .reset(ELEMENT_SELECTION_ADDITIONAL_TEXT);
                }
                0
            }
            SetSelBack => {
                if wparam != 0 {
                    self.element_colours
                        .set(ELEMENT_SELECTION_BACK, lparam as u32);
                    self.element_colours
                        .set(ELEMENT_SELECTION_ADDITIONAL_BACK, lparam as u32);
                } else {
                    self.element_colours.reset(ELEMENT_SELECTION_BACK);
                    self.element_colours
                        .reset(ELEMENT_SELECTION_ADDITIONAL_BACK);
                }
                0
            }
            GetSelAlpha => self.sel_alpha as isize,
            SetSelAlpha => {
                self.sel_alpha = lparam as i32;
                0
            }
            GetSelEOLFilled => self.sel_eol_filled as isize,
            SetSelEOLFilled => {
                self.sel_eol_filled = wparam != 0;
                0
            }
            SetCaretFore => {
                self.element_colours.set(ELEMENT_CARET, wparam as u32);
                0
            }
            GetCaretFore => self.element_colours.forced(ELEMENT_CARET, 0) as isize,
            SetCaretPeriod => {
                self.caret_period = wparam as i32;
                0
            }
            GetCaretPeriod => self.caret_period as isize,
            GetCaretLineVisible => self.caret_line_visible as isize,
            SetCaretLineVisible => {
                self.caret_line_visible = wparam != 0;
                0
            }
            GetCaretLineBack => self.caret_line_back as isize,
            SetCaretLineBack => {
                self.caret_line_back = wparam as u32;
                0
            }
            GetCaretLineFrame => self.caret_line_frame,
            SetCaretLineFrame => {
                self.caret_line_frame = wparam as isize;
                0
            }
            SetEmptySelection => {
                // Upstream `SetEmptySelection`: one empty selection at the
                // position; the main range is repositioned.
                let pos = self.clamp_pos(wparam as isize);
                self.sel.set_ranges(vec![SelectionRange::new(pos, pos)]);
                self.main_repositioned = true;
                self.ranges_final = true;
                0
            }
            GetSelectionLayer => self.selection_layer as isize,
            SetSelectionLayer => {
                self.selection_layer = wparam as i32;
                0
            }
            GetCaretLineLayer => self.caret_line_layer as isize,
            SetCaretLineLayer => {
                self.caret_line_layer = wparam as i32;
                0
            }
            GetCaretLineHighlightSubLine => self.caret_line_highlight_subline as isize,
            SetCaretLineHighlightSubLine => {
                self.caret_line_highlight_subline = wparam != 0;
                0
            }
            GetCaretSticky => self.caret_sticky as isize,
            SetCaretSticky => {
                // Upstream clamps to CaretSticky::WhiteSpace (2).
                if wparam <= 2 {
                    self.caret_sticky = wparam as i32;
                }
                0
            }
            GetCaretWidth => self.caret_width as isize,
            SetCaretWidth => {
                self.caret_width = (wparam as i32).clamp(0, 20);
                0
            }
            GetCaretStyle => self.caret_style as isize,
            SetCaretStyle => {
                // Invalid combinations default to the line caret (upstream
                // rejects anything above Block|OverstrikeBlock|Curses|
                // BlockAfter).
                let style = wparam as i32;
                self.caret_style = if style <= 0x2 | 0x10 | 0x20 | 0x40 {
                    style
                } else {
                    1
                };
                0
            }
            // ---- Key bindings -----------------------------------------------
            AssignCmdKey => {
                let pair = KeyMap::split_wparam(wparam);
                self.keymap.assign(
                    pair,
                    crate::messages::Message::from_code(lparam as u32)
                        .unwrap_or(crate::messages::Message::None0),
                );
                0
            }
            ClearCmdKey => {
                // Upstream clears by assigning Message::Null.
                let pair = KeyMap::split_wparam(wparam);
                self.keymap.assign(pair, Message::None0);
                0
            }
            ClearAllCmdKeys => {
                self.keymap.clear();
                0
            }

            // ---- Undo action inspection -----------------------------------
            GetUndoSequence => self.doc.undo_sequence_depth(),
            GetUndoActions => self.doc.undo_action_count(),
            SetUndoSavePoint => {
                self.doc.set_undo_save_point_action(wparam as isize);
                0
            }
            GetUndoSavePoint => self.doc.undo_save_point_action(),
            SetUndoDetach => {
                self.doc.set_undo_detach(wparam as isize);
                0
            }
            GetUndoDetach => self.doc.undo_detach(),
            SetUndoTentative => {
                self.doc.set_undo_tentative(wparam as isize);
                0
            }
            GetUndoTentative => self.doc.undo_tentative(),
            SetUndoCurrent => {
                self.doc.set_undo_current(wparam as isize);
                // Upstream `ModelState::TruncateUndo`: the history
                // beyond the rewind point is dropped with the redo
                // steps.
                self.truncate_selection_history(wparam as isize);
                0
            }
            GetUndoCurrent => self.doc.undo_current(),
            PushUndoActionType => {
                self.doc
                    .push_undo_action(wparam as u32, self.clamp_pos(lparam));
                0
            }
            ChangeLastUndoActionText => {
                let bytes = sized_input(io, wparam).to_vec();
                (self.doc.change_last_undo_action_text(&bytes)) as isize
            }
            GetUndoActionType => self.doc.undo_action_type(wparam as isize),
            GetUndoActionPosition => self.doc.undo_action_position(wparam as isize),
            GetUndoActionText => {
                // Upstream `BytesResult(lParam, text)`: no output buffer
                // means the caller asked for the length.
                let text = self.doc.undo_action_text(wparam as isize);
                match text {
                    Some(bytes) if !io.output.is_empty() => io.write_output(bytes) as isize,
                    Some(bytes) => bytes.len() as isize,
                    None => 0,
                }
            }

            // ---- Style, margin, and marker definitions --------------------
            MarkerDefine => {
                self.marker_defs.get_mut(wparam).symbol = lparam as i32;
                0
            }
            MarkerSetFore => {
                self.marker_defs.get_mut(wparam).fore = lparam as u32;
                0
            }
            MarkerSetBack => {
                self.marker_defs.get_mut(wparam).back = lparam as u32;
                0
            }
            MarkerSymbolDefined => self.marker_defs.get(wparam).symbol as isize,
            StyleClearAll => {
                self.styles.clear_all();
                0
            }
            StyleResetDefault => {
                self.styles.reset_default();
                0
            }
            StyleSetFore => {
                self.styles.get_mut(wparam).fore = lparam as u32;
                0
            }
            StyleGetFore => self.styles.get(wparam).fore as isize,
            StyleSetBack => {
                self.styles.get_mut(wparam).back = lparam as u32;
                0
            }
            StyleGetBack => self.styles.get(wparam).back as isize,
            StyleSetBold => {
                let bold = lparam != 0;
                let style = self.styles.get_mut(wparam);
                style.bold = bold;
                style.weight = if bold {
                    crate::styletable::WEIGHT_BOLD
                } else {
                    crate::styletable::WEIGHT_NORMAL
                };
                0
            }
            StyleGetBold => self.styles.get(wparam).bold as isize,
            StyleSetItalic => {
                self.styles.get_mut(wparam).italic = lparam != 0;
                0
            }
            StyleGetItalic => self.styles.get(wparam).italic as isize,
            StyleSetSize => {
                self.styles.get_mut(wparam).size_fractional =
                    (lparam.max(0) as i32) * crate::styletable::FONT_SIZE_MULTIPLIER;
                0
            }
            StyleGetSize => {
                (self.styles.get(wparam).size_fractional / crate::styletable::FONT_SIZE_MULTIPLIER)
                    as isize
            }
            StyleSetSizeFractional => {
                self.styles.get_mut(wparam).size_fractional = lparam as i32;
                0
            }
            StyleGetSizeFractional => self.styles.get(wparam).size_fractional as isize,
            StyleSetFont => {
                self.styles.get_mut(wparam).font = nul_terminated_input(io).to_vec();
                0
            }
            StyleGetFont => {
                // Upstream: wParam is the style; the length comes back when
                // there is no output buffer to fill.
                let font = self.styles.get(wparam).font.clone();
                if io.output.is_empty() {
                    return font.len() as isize;
                }
                io.write_output(&font) as isize
            }
            StyleSetEOLFilled => {
                self.styles.get_mut(wparam).eol_filled = lparam != 0;
                0
            }
            StyleGetEOLFilled => self.styles.get(wparam).eol_filled as isize,
            StyleSetUnderline => {
                self.styles.get_mut(wparam).underline = lparam != 0;
                0
            }
            StyleGetUnderline => self.styles.get(wparam).underline as isize,
            StyleSetCase => {
                self.styles.get_mut(wparam).case = lparam as i32;
                0
            }
            StyleGetCase => self.styles.get(wparam).case as isize,
            StyleSetWeight => {
                self.styles.get_mut(wparam).weight = lparam as i32;
                0
            }
            StyleGetWeight => self.styles.get(wparam).weight as isize,
            StyleSetCharacterSet => {
                self.styles.get_mut(wparam).character_set = lparam as i32;
                0
            }
            StyleSetHotSpot => {
                self.styles.get_mut(wparam).hotspot = lparam != 0;
                0
            }
            StyleGetHotSpot => self.styles.get(wparam).hotspot as isize,
            StyleSetCheckMonospaced => {
                self.styles.get_mut(wparam).check_monospaced = lparam != 0;
                0
            }
            StyleGetCheckMonospaced => self.styles.get(wparam).check_monospaced as isize,
            SetMarginTypeN => {
                self.margins.get_mut(wparam).margin_type = lparam as i32;
                0
            }
            GetMarginTypeN => self.margins.get(wparam).margin_type as isize,
            SetMarginWidthN => {
                self.margins.get_mut(wparam).width = lparam;
                0
            }
            GetMarginWidthN => self.margins.get(wparam).width,
            SetMarginMaskN => {
                self.margins.get_mut(wparam).mask = lparam as u32;
                0
            }
            GetMarginMaskN => self.margins.get(wparam).mask as isize,
            SetMarginSensitiveN => {
                self.margins.get_mut(wparam).sensitive = lparam != 0;
                0
            }
            GetMarginSensitiveN => self.margins.get(wparam).sensitive as isize,
            SetMarginCursorN => {
                self.margins.get_mut(wparam).cursor = lparam as i32;
                0
            }
            GetMarginCursorN => self.margins.get(wparam).cursor as isize,
            SetMarginBackN => {
                self.margins.get_mut(wparam).back = lparam as u32;
                0
            }
            GetMarginBackN => self.margins.get(wparam).back as isize,
            SetMargins => {
                self.margins.set_visible_count(wparam);
                0
            }
            GetMargins => self.margins.visible_count() as isize,

            // ---- Clipboard -----------------------------------------------
            CanPaste => (!self.clipboard.is_empty()) as isize,
            Copy => {
                self.clipboard = self.selected_bytes();
                0
            }
            CopyRange => {
                let start = self.clamp_pos(wparam as isize);
                let end = self.clamp_pos(lparam);
                let (start, end) = (start.min(end), start.max(end));
                self.clipboard = self.doc.slice_copy(start..end).unwrap_or_default();
                0
            }
            CopyText => {
                self.clipboard = sized_input(io, wparam).to_vec();
                0
            }
            CopyAllowLine => {
                // Upstream: an empty selection copies the caret's whole
                // line including its terminator; otherwise like Copy.
                if self.sel_is_empty() {
                    let line = self.doc.line_from_position(self.sel.caret());
                    let start = self.doc.line_start(line).unwrap_or_default();
                    let end = self.doc.line_start(line + 1).unwrap_or(self.doc.len());
                    let mut bytes = self.doc.slice_copy(start..end).unwrap_or_default();
                    if !self.copy_separator.is_empty() && bytes.last() == Some(&b'\n') {
                        bytes.extend_from_slice(&self.copy_separator);
                    }
                    self.clipboard = bytes;
                } else {
                    self.clipboard = self.selected_bytes();
                }
                0
            }
            Cut | CutAllowLine => {
                let is_line = message == Message::CutAllowLine;
                if is_line {
                    // Mirror CopyAllowLine first, then delete the lines via
                    // a widened selection.
                    let caret = self.sel.caret();
                    if self.sel_is_empty() {
                        let line = self.doc.line_from_position(caret);
                        let start = self.doc.line_start(line).unwrap_or_default();
                        let end = self.doc.line_start(line + 1).unwrap_or(self.doc.len());
                        self.clipboard = self.doc.slice_copy(start..end).unwrap_or_default();
                        self.sel.set_ranges(vec![SelectionRange::new(start, end)]);
                        let _ = self.replace_selection(b"");
                        return 0;
                    }
                }
                self.clipboard = self.selected_bytes();
                let _ = self.replace_selection(b"");
                0
            }
            Paste => {
                let mut bytes = self.clipboard.clone();
                if self.paste_convert_endings {
                    bytes = self.convert_line_endings(&bytes);
                }
                let _ = self.replace_selection(&bytes);
                0
            }
            Clear => {
                let _ = self.replace_selection(b"");
                0
            }
            SetPasteConvertEndings => {
                self.paste_convert_endings = wparam != 0;
                0
            }
            GetPasteConvertEndings => self.paste_convert_endings as isize,
            SetCopySeparator => {
                self.copy_separator = nul_terminated_input(io).to_vec();
                0
            }
            GetCopySeparator => {
                if wparam == 0 {
                    return self.copy_separator.len() as isize;
                }
                io.write_output(&self.copy_separator) as isize
            }

            // ---- Indentation and editing commands -------------------------
            SetIndent => {
                self.indent = wparam.min(1024);
                0
            }
            GetIndent => self.indent as isize,
            SetUseTabs => {
                self.use_tabs = wparam != 0;
                0
            }
            GetUseTabs => self.use_tabs as isize,
            SetTabIndents => {
                self.tab_indents = wparam != 0;
                0
            }
            GetTabIndents => self.tab_indents as isize,
            SetBackSpaceUnIndents => {
                self.backspace_unindents = wparam != 0;
                0
            }
            GetBackSpaceUnIndents => self.backspace_unindents as isize,
            SetLineIndentation => {
                let line = self.line_param(wparam);
                match self
                    .doc
                    .set_line_indentation(line, lparam, self.tab_width, self.use_tabs)
                {
                    Ok(pos) => pos as isize,
                    Err(_) => -1,
                }
            }
            GetLineIndentation => {
                let line = self.line_param(wparam);
                self.doc.line_indentation(line, self.tab_width)
            }
            GetLineIndentPosition => {
                let line = self.line_param(wparam);
                self.doc.line_indent_position(line) as isize
            }
            GetColumn => {
                let pos = self.clamp_pos(wparam as isize);
                self.doc.get_column(pos, self.tab_width)
            }
            FindColumn => {
                let line = self.line_param(wparam);
                self.doc.find_column(line, lparam, self.tab_width) as isize
            }
            WordStartPosition => {
                let words = self.word_chars();
                self.doc.extend_word_select(
                    self.clamp_pos(wparam as isize),
                    -1,
                    lparam != 0,
                    &words,
                ) as isize
            }
            WordEndPosition => {
                let words = self.word_chars();
                self.doc
                    .extend_word_select(self.clamp_pos(wparam as isize), 1, lparam != 0, &words)
                    as isize
            }
            Tab => {
                self.indent_command(true, false);
                0
            }
            LineIndent => {
                self.indent_command(true, true);
                0
            }
            BackTab => {
                self.indent_command(false, false);
                0
            }
            LineDedent => {
                self.indent_command(false, true);
                0
            }
            NewLine => {
                // Upstream `Editor::NewLine`: clear the selection, then
                // insert the line terminator at the caret. While
                // recording, each terminator byte is re-recorded as
                // `SCI_REPLACESEL` (upstream re-plays it through the
                // char-insert path; a single ReplaceSel with the whole
                // terminator reproduces the same document edit).
                let eol = self.eol_bytes();
                let _ = self.replace_selection(&eol);
                if self.recording {
                    self.macro_records
                        .push(crate::notification::MacroRecordNotification {
                            message: Message::ReplaceSel.code(),
                            wparam: 0,
                            lparam: 0,
                            text: Some(eol.clone()),
                        });
                }
                0
            }
            GetEdgeColumn => self.edge_column,
            SetEdgeColumn => {
                self.edge_column = wparam as isize;
                0
            }
            GetEdgeMode => self.edge_mode as isize,
            SetEdgeMode => {
                self.edge_mode = wparam as i32;
                0
            }
            GetEdgeColour => self.edge_colour as isize,
            SetEdgeColour => {
                self.edge_colour = wparam as u32;
                0
            }
            GetMultiEdgeColumn => {
                // Upstream: the column registered for that line, or -1.
                self.multi_edges
                    .iter()
                    .find(|(line, _)| *line == wparam as isize)
                    .map_or(-1, |(_, column)| *column as isize)
            }

            // ---- Indicators, edges, misc view state ----------------------
            IndicSetHoverStyle => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.hover_style = lparam as i32);
                0
            }
            IndicGetHoverStyle => self
                .doc
                .indicator_attribute(wparam)
                .map_or(-1, |a| a.hover_style as isize),
            IndicSetHoverFore => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.hover_fore = lparam as u32);
                0
            }
            IndicGetHoverFore => self
                .doc
                .indicator_attribute(wparam)
                .map_or(0, |a| a.hover_fore as isize),
            IndicSetFlags => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.flags = lparam as i32);
                0
            }
            IndicGetFlags => self
                .doc
                .indicator_attribute(wparam)
                .map_or(0, |a| a.flags as isize),
            IsRangeWord => {
                // Upstream `Document::IsWordAt`, character-based: word
                // edges at both ends (word/punctuation against a
                // differing class), Unicode categories for non-ASCII.
                let start = wparam;
                let end = (lparam.max(0) as usize).min(self.doc.len());
                let words = self.word_chars();
                self.doc.is_word_at(start, end, &words) as isize
            }
            SetIdleStyling => {
                self.idle_styling = wparam as i32;
                0
            }
            GetIdleStyling => self.idle_styling as isize,
            MultiEdgeAddLine => {
                self.multi_edges.push((wparam as isize, lparam as i32));
                0
            }
            MultiEdgeClearAll => {
                self.multi_edges.clear();
                0
            }
            SetMouseWheelCaptures => {
                self.mouse_wheel_captures = wparam != 0;
                0
            }
            GetMouseWheelCaptures => self.mouse_wheel_captures as isize,
            GetTabDrawMode => self.tab_draw_mode as isize,
            SetTabDrawMode => {
                self.tab_draw_mode = wparam as i32;
                0
            }

            // ---- Folding -------------------------------------------------
            ToggleFold => {
                self.doc
                    .fold_line(wparam, crate::document::Document::FOLD_ACTION_TOGGLE);
                0
            }
            FoldLine => {
                self.doc.fold_line(wparam, lparam);
                0
            }
            FoldChildren => {
                self.doc.fold_expand_children(wparam, lparam, None);
                0
            }
            ExpandChildren => {
                let level = if lparam < 0 {
                    None
                } else {
                    Some(lparam as i32)
                };
                self.doc.fold_expand_children(
                    wparam,
                    crate::document::Document::FOLD_ACTION_EXPAND,
                    level,
                );
                0
            }
            FoldAll => {
                self.doc.fold_all(wparam as isize);
                0
            }
            EnsureVisible | EnsureVisibleEnforcePolicy => {
                // Upstream `EnsureLineVisible`: expand the folds hiding the
                // line (view policies do not exist in this engine).
                self.doc.ensure_visible(wparam);
                0
            }
            GetAllLinesVisible => self.doc.all_lines_visible() as isize,
            ContractedFoldNext => self
                .doc
                .contracted_fold_next(wparam)
                .map_or(-1, |line| line as isize),
            SetFoldFlags => {
                self.fold_flags = wparam as i32;
                0
            }
            SetAutomaticFold => {
                self.automatic_fold = wparam as i32;
                0
            }
            GetAutomaticFold => self.automatic_fold as isize,
            ToggleFoldShowText => {
                // A fold display text toggle; the display text is view-side.
                self.doc
                    .fold_line(wparam, crate::document::Document::FOLD_ACTION_TOGGLE);
                0
            }
            FoldDisplayTextSetStyle => {
                self.fold_display_text_style = wparam as i32;
                0
            }
            FoldDisplayTextGetStyle => self.fold_display_text_style as isize,
            SetDefaultFoldDisplayText => {
                self.default_fold_display_text = sized_input(io, wparam).to_vec();
                0
            }
            GetDefaultFoldDisplayText => {
                // Upstream `StringResult`: the length, or the bytes.
                if wparam == 0 {
                    return self.default_fold_display_text.len() as isize;
                }
                io.write_output(&self.default_fold_display_text) as isize
            }

            // ---- Virtual space ------------------------------------------
            // Selection ranges carry virtual-space columns past the line
            // end; typing realizes them as spaces (upstream
            // `RealizeVirtualSpace` without the indent adjustment).
            SetSelectionNCaretVirtualSpace => {
                let ranges = self.sel_ranges();
                if wparam < ranges.len() {
                    let r = ranges[wparam];
                    self.sel
                        .set_range_vs(wparam, r.vs_anchor, lparam.max(0) as usize);
                }
                0
            }
            GetSelectionNCaretVirtualSpace => {
                self.sel_ranges().get(wparam).map_or(0, |r| r.vs_caret) as isize
            }
            SetSelectionNAnchorVirtualSpace => {
                let ranges = self.sel_ranges();
                if wparam < ranges.len() {
                    let r = ranges[wparam];
                    self.sel
                        .set_range_vs(wparam, lparam.max(0) as usize, r.vs_caret);
                }
                0
            }
            GetSelectionNAnchorVirtualSpace => {
                self.sel_ranges().get(wparam).map_or(0, |r| r.vs_anchor) as isize
            }
            GetSelectionNStartVirtualSpace => {
                self.sel_ranges()
                    .get(wparam)
                    .map_or(0, |r| r.vs_anchor.min(r.vs_caret)) as isize
            }
            GetSelectionNEndVirtualSpace => {
                self.sel_ranges()
                    .get(wparam)
                    .map_or(0, |r| r.vs_anchor.max(r.vs_caret)) as isize
            }
            SetRectangularSelectionCaretVirtualSpace => {
                let base = self.sel.rect_base();
                self.sel.set_rect_base(SelectionRange::with_vs(
                    base.anchor,
                    base.caret,
                    base.vs_anchor,
                    wparam,
                ));
                0
            }
            GetRectangularSelectionCaretVirtualSpace => self.sel.rect_base().vs_caret as isize,
            SetRectangularSelectionAnchorVirtualSpace => {
                let base = self.sel.rect_base();
                self.sel.set_rect_base(SelectionRange::with_vs(
                    base.anchor,
                    base.caret,
                    wparam,
                    base.vs_caret,
                ));
                0
            }
            GetRectangularSelectionAnchorVirtualSpace => self.sel.rect_base().vs_anchor as isize,
            SetVirtualSpaceOptions => {
                self.virtual_space_options = wparam as i32;
                0
            }
            GetVirtualSpaceOptions => self.virtual_space_options as isize,
            SetTargetStartVirtualSpace => {
                self.target_vs_start = lparam.max(0) as usize;
                0
            }
            GetTargetStartVirtualSpace => self.target_vs_start as isize,
            SetTargetEndVirtualSpace => {
                self.target_vs_end = lparam.max(0) as usize;
                0
            }
            GetTargetEndVirtualSpace => self.target_vs_end as isize,

            // ---- AutoComplete -------------------------------------------
            AutoCShow => {
                let list = nul_terminated_input(io);
                let list = String::from_utf8_lossy(list).into_owned();
                let caret = self.sel.caret();
                self.autoc.show(wparam, caret, &list);
                0
            }
            AutoCCancel => {
                if let Some(note) = self.autoc.cancel() {
                    self.autoc_notifications.push(note);
                }
                0
            }
            AutoCActive => self.autoc.active as isize,
            AutoCPosStart => self.autoc.pos_start as isize,
            AutoCComplete => {
                // Replace the typed prefix with the selected item.
                if !self.autoc.active {
                    return 0;
                }
                let text = match self.autoc.current_text() {
                    Some(text) => text.to_owned(),
                    None => return 0,
                };
                let start = self.autoc.pos_start;
                let caret = self.sel.caret();
                self.autoc_notifications.push(AutoCNotification {
                    code: autoc_codes::AUTOCSELECTION,
                    text: text.clone(),
                    position: start,
                    list_type: self.autoc.list_type,
                });
                self.doc.begin_undo_action();
                if caret > start {
                    let _ = self.doc.delete_range(start..caret);
                }
                let _ = self.doc.insert_bytes(start, text.as_bytes());
                self.doc.end_undo_action();
                self.set_sel_raw(start + text.len(), start + text.len());
                self.autoc_notifications.push(AutoCNotification {
                    code: autoc_codes::AUTOCCOMPLETED,
                    text,
                    position: start,
                    list_type: self.autoc.list_type,
                });
                self.autoc.active = false;
                0
            }
            AutoCStops => {
                self.autoc.stops = String::from_utf8_lossy(sized_input(io, wparam)).into_owned();
                0
            }
            AutoCSetSeparator => {
                self.autoc.separator = char::from_u32(wparam as u32).unwrap_or(' ');
                0
            }
            AutoCGetSeparator => self.autoc.separator as u32 as isize,
            AutoCSelect => {
                let prefix = String::from_utf8_lossy(sized_input(io, wparam)).into_owned();
                if self.autoc.active {
                    let was_active = self.autoc.active;
                    self.autoc.select(&prefix);
                    // Upstream `AutoComplete::Select` cancels the list
                    // on a no-match under autoHide; the host sees
                    // `SCN_AUTOCCANCELLED`.
                    if was_active && !self.autoc.active {
                        self.autoc_notifications.push(AutoCNotification {
                            code: crate::notification::autoc_codes::AUTOCCANCELLED,
                            text: String::new(),
                            position: self.autoc.pos_start,
                            list_type: self.autoc.list_type,
                        });
                    }
                }
                0
            }
            AutoCSetCancelAtStart => {
                self.autoc.cancel_at_start = wparam != 0;
                0
            }
            AutoCGetCancelAtStart => self.autoc.cancel_at_start as isize,
            AutoCSetFillUps => {
                self.autoc.fillups = String::from_utf8_lossy(sized_input(io, wparam)).into_owned();
                0
            }
            AutoCSetChooseSingle => {
                self.autoc.choose_single = wparam != 0;
                0
            }
            AutoCGetChooseSingle => self.autoc.choose_single as isize,
            AutoCSetIgnoreCase => {
                self.autoc.ignore_case = wparam != 0;
                0
            }
            AutoCGetIgnoreCase => self.autoc.ignore_case as isize,
            UserListShow => {
                let list = nul_terminated_input(io);
                let list = String::from_utf8_lossy(list).into_owned();
                self.autoc.list = list
                    .split(self.autoc.separator)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                self.autoc.list_type = wparam as i32;
                self.autoc.active = false;
                self.autoc_notifications.push(AutoCNotification {
                    code: autoc_codes::USERLISTSELECTION,
                    text: String::new(),
                    position: self.sel.caret(),
                    list_type: wparam as i32,
                });
                0
            }
            AutoCSetAutoHide => {
                self.autoc.auto_hide = wparam != 0;
                0
            }
            AutoCGetAutoHide => self.autoc.auto_hide as isize,
            AutoCGetCurrent => {
                // Upstream `ListBox::GetSelection`: -1 when nothing is
                // selected (a failed non-autoHide select).
                if self.autoc.current == usize::MAX {
                    -1
                } else {
                    self.autoc.current as isize
                }
            }
            AutoCGetCurrentText => {
                // wparam is the buffer size; write the item NUL-terminated.
                let text = self.autoc.current_text().unwrap_or("");
                io.write_output(text.as_bytes()) as isize
            }
            AutoCSetOrder => {
                self.autoc.order = wparam as i32;
                0
            }
            AutoCGetOrder => self.autoc.order as isize,

            // ---- Container and navigation leftovers ---------------------
            GetUndoCollection => self.doc.is_collecting_undo() as isize,
            HideSelection => {
                self.selection_hidden = wparam != 0;
                0
            }
            GetSelectionHidden => self.selection_hidden as isize,
            SetModEventMask => {
                self.event_mask = wparam as i32;
                0
            }
            ParaDown => {
                self.move_all_carets(NavCommand::ParaDown, false);
                0
            }
            ParaDownExtend => {
                self.move_all_carets(NavCommand::ParaDown, true);
                0
            }
            ParaUp => {
                self.move_all_carets(NavCommand::ParaUp, false);
                0
            }
            ParaUpExtend => {
                self.move_all_carets(NavCommand::ParaUp, true);
                0
            }
            LineReverse => {
                let (start, end, append_eol) = self.selected_line_block();
                if start < end {
                    let eol = String::from_utf8_lossy(self.doc.eol_mode().bytes()).into_owned();
                    let block = self.doc.slice_copy(start..end).unwrap_or_default();
                    let mut block_text = String::from_utf8_lossy(&block).into_owned();
                    if append_eol {
                        block_text.push_str(&eol);
                    }
                    let mut lines: Vec<&str> = block_text.split_inclusive('\n').collect();
                    lines.reverse();
                    let reversed: String = lines.concat();
                    self.doc.begin_undo_action();
                    let _ = self.doc.replace_range(start..end, &reversed);
                    self.doc.end_undo_action();
                    self.set_sel_raw(start, start);
                }
                0
            }
            DeleteRange => {
                // Upstream routes this through `Document::DeleteChars`: a
                // normal, undoable deletion.
                let start = wparam;
                let length = lparam.max(0) as usize;
                let end = (start + length).min(self.doc.len());
                if start < end {
                    let _ = self.doc.delete_range(start..end);
                }
                0
            }
            ChangeInsertion => {
                let bytes = sized_input(io, wparam).to_vec();
                self.doc.change_last_undo_insertion(&bytes) as isize
            }

            // ---- Selection modes and rectangle extend -------------------
            SetSelectionMode => {
                let mode = wparam as i32;
                self.sel.set_mode(mode);
                if mode == SEL_LINES {
                    // Extend every range to cover whole lines.
                    let ranges: Vec<SelectionRange> = (0..self.sel.count())
                        .map(|r| {
                            let range = self.sel.range(r).unwrap();
                            let start_line = self.doc.line_from_position(range.start());
                            let mut end_line = self.doc.line_from_position(range.end());
                            if range.end() > self.doc.line_start(end_line).unwrap_or(0) {
                                end_line += 1;
                            }
                            let start = self.doc.line_start(start_line).unwrap_or(0);
                            let end = if end_line < self.doc.line_count() {
                                self.doc.line_start(end_line).unwrap_or(self.doc.len())
                            } else {
                                self.doc.len()
                            };
                            SelectionRange::new(start, end)
                        })
                        .collect();
                    self.sel.set_ranges(ranges);
                    // set_ranges ends rectangle mode; restore lines mode.
                    self.sel.set_mode(SEL_LINES);
                }
                0
            }
            GetSelectionMode => self.sel.mode() as isize,
            LineDownRectExtend => {
                self.rect_extend(NavCommand::LineDown);
                0
            }
            LineUpRectExtend => {
                self.rect_extend(NavCommand::LineUp);
                0
            }
            CharLeftRectExtend => {
                self.rect_extend(NavCommand::CharLeft);
                0
            }
            CharRightRectExtend => {
                self.rect_extend(NavCommand::CharRight);
                0
            }
            HomeRectExtend => {
                self.rect_extend(NavCommand::Home);
                0
            }
            LineEndRectExtend => {
                self.rect_extend(NavCommand::LineEnd);
                0
            }
            SetRectangularSelectionCaret => {
                let pos = self.clamp_pos(wparam as isize);
                let base = self.sel.rect_base();
                self.sel
                    .set_rect_base(SelectionRange::new(base.anchor, pos));
                0
            }
            GetRectangularSelectionCaret => self.sel.rect_base().caret as isize,
            SetRectangularSelectionAnchor => {
                let pos = self.clamp_pos(wparam as isize);
                let base = self.sel.rect_base();
                self.sel.set_rect_base(SelectionRange::new(pos, base.caret));
                0
            }
            GetRectangularSelectionAnchor => self.sel.rect_base().anchor as isize,

            // ---- Caret movement by word and line ----------------------
            CharLeft => {
                self.move_all_carets(NavCommand::CharLeft, false);
                0
            }
            CharLeftExtend => {
                self.move_all_carets(NavCommand::CharLeft, true);
                0
            }
            CharRight => {
                self.move_all_carets(NavCommand::CharRight, false);
                0
            }
            CharRightExtend => {
                self.move_all_carets(NavCommand::CharRight, true);
                0
            }
            LineUp => {
                self.move_all_carets(NavCommand::LineUp, false);
                0
            }
            LineUpExtend => {
                self.move_all_carets(NavCommand::LineUp, true);
                0
            }
            LineDown => {
                self.move_all_carets(NavCommand::LineDown, false);
                0
            }
            LineDownExtend => {
                self.move_all_carets(NavCommand::LineDown, true);
                0
            }
            WordLeft => {
                self.move_all_carets(NavCommand::WordLeft, false);
                0
            }
            WordLeftExtend => {
                self.move_all_carets(NavCommand::WordLeft, true);
                0
            }
            WordRight => {
                self.move_all_carets(NavCommand::WordRight, false);
                0
            }
            WordRightExtend => {
                self.move_all_carets(NavCommand::WordRight, true);
                0
            }
            WordLeftEnd => {
                self.move_all_carets(NavCommand::WordLeftEnd, false);
                0
            }
            WordRightEnd => {
                self.move_all_carets(NavCommand::WordRightEnd, false);
                0
            }
            WordPartLeft => {
                self.move_all_carets(NavCommand::WordPartLeft, false);
                0
            }
            WordPartRight => {
                self.move_all_carets(NavCommand::WordPartRight, false);
                0
            }
            Home => {
                self.move_all_carets(NavCommand::Home, false);
                0
            }
            LineEnd => {
                self.move_all_carets(NavCommand::LineEnd, false);
                0
            }
            VCHome => {
                self.move_all_carets(NavCommand::VCHome, false);
                0
            }
            VCHomeExtend => {
                self.move_all_carets(NavCommand::VCHome, true);
                0
            }
            WordLeftEndExtend => {
                self.move_all_carets(NavCommand::WordLeftEnd, true);
                0
            }
            WordRightEndExtend => {
                self.move_all_carets(NavCommand::WordRightEnd, true);
                0
            }
            WordPartLeftExtend => {
                self.move_all_carets(NavCommand::WordPartLeft, true);
                0
            }
            WordPartRightExtend => {
                self.move_all_carets(NavCommand::WordPartRight, true);
                0
            }
            HomeExtend => {
                self.move_all_carets(NavCommand::Home, true);
                0
            }
            LineEndExtend => {
                self.move_all_carets(NavCommand::LineEnd, true);
                0
            }
            DocumentStartExtend => {
                self.move_all_carets(NavCommand::DocumentStart, true);
                0
            }
            DocumentEndExtend => {
                self.move_all_carets(NavCommand::DocumentEnd, true);
                0
            }
            DocumentStart => {
                self.set_sel_raw(0, 0);
                0
            }
            DocumentEnd => {
                let len = self.doc.len();
                self.set_sel_raw(len, len);
                0
            }

            // ---- Word and line deletion -------------------------------
            DelWordLeft => {
                self.deletion_command(DeletionCommand::WordLeft);
                0
            }
            DelWordRight => {
                self.deletion_command(DeletionCommand::WordRight);
                0
            }
            DelWordRightEnd => {
                self.deletion_command(DeletionCommand::WordRightEnd);
                0
            }
            DelLineLeft => {
                self.deletion_command(DeletionCommand::LineLeft);
                0
            }
            DelLineRight => {
                self.deletion_command(DeletionCommand::LineRight);
                0
            }

            // ---- Line commands ----------------------------------------
            LineDelete => {
                self.deletion_command(DeletionCommand::Line);
                0
            }
            LineTranspose => {
                let line = self.doc.line_from_position(self.sel.caret());
                if line > 0 {
                    let start_previous = self.doc.line_start(line - 1).unwrap_or(0);
                    let previous = self
                        .doc
                        .slice_copy(
                            start_previous
                                ..self
                                    .doc
                                    .line_end_position(line - 1)
                                    .unwrap_or(start_previous),
                        )
                        .unwrap_or_default();
                    let start_current = self.doc.line_start(line).unwrap_or(0);
                    let current = self
                        .doc
                        .slice_copy(
                            start_current
                                ..self.doc.line_end_position(line).unwrap_or(start_current),
                        )
                        .unwrap_or_default();
                    self.doc.begin_undo_action();
                    let _ = self
                        .doc
                        .delete_range(start_current..start_current + current.len());
                    let _ = self
                        .doc
                        .delete_range(start_previous..start_previous + previous.len());
                    let mut caret = start_current - previous.len();
                    let _ = self.doc.insert_bytes(start_previous, &current);
                    caret += current.len();
                    let _ = self.doc.insert_bytes(caret, &previous);
                    self.doc.end_undo_action();
                    // Caret moves to the start of the (swapped) current line.
                    self.set_sel_raw(caret, caret);
                }
                0
            }
            LineDuplicate => {
                let line = self.doc.line_from_position(self.sel.caret());
                let start = self.doc.line_start(line).unwrap_or(0);
                let end = self.doc.line_end_position(line).unwrap_or(start);
                let text = self.doc.slice_copy(start..end).unwrap_or_default();
                let eol = self.doc.eol_mode().bytes();
                self.doc.begin_undo_action();
                let _ = self
                    .doc
                    .insert_str(end, std::str::from_utf8(eol).unwrap_or("\n"));
                let _ = self.doc.insert_bytes(end + eol.len(), &text);
                self.doc.end_undo_action();
                0
            }
            LinesJoin => {
                let (tstart, tend) = (
                    self.target_start.min(self.target_end),
                    self.target_start.max(self.target_end),
                );
                let mut end = tend;
                let line = self.doc.line_from_position(tstart);
                self.doc.begin_undo_action();
                while let Ok(pos) = self.doc.line_end_position(line) {
                    if pos >= self.doc.len() || pos >= end {
                        break;
                    }
                    let ch_prev = if pos > 0 {
                        self.doc.byte_at(pos - 1)
                    } else {
                        0
                    };
                    let width =
                        if self.doc.byte_at(pos) == b'\r' && self.doc.byte_at(pos + 1) == b'\n' {
                            2
                        } else {
                            1
                        };
                    let _ = self.doc.delete_range(pos..pos + width);
                    if ch_prev != b' ' {
                        // Ensure at least one space separates joined lines.
                        if self.doc.insert_str(pos, " ").is_ok() {
                            end += 1;
                        }
                    }
                }
                self.doc.end_undo_action();
                self.target_end = end;
                0
            }
            TargetWholeDocument => {
                let len = self.doc.len();
                self.target_start = 0;
                self.target_end = len;
                0
            }

            // ---- Markers ----------------------------------------------
            MarkerAdd => match self
                .doc
                .add_mark(wparam, lparam.clamp(0, u8::MAX as isize) as u8)
            {
                Some(handle) => handle as isize,
                None => -1,
            },
            MarkerAddSet => {
                let line = wparam.min(self.doc.line_count().saturating_sub(1));
                let mut value = lparam.max(0);
                for num in 0..=u8::MAX as isize {
                    if value & 1 == 1 {
                        let _ = self.doc.add_mark(line, num as u8);
                    }
                    value >>= 1;
                    if value == 0 {
                        break;
                    }
                }
                0
            }
            MarkerDelete => {
                let line = wparam.min(self.doc.line_count().saturating_sub(1));
                self.doc.delete_mark(line, lparam as i32);
                0
            }
            MarkerDeleteAll => {
                self.doc.delete_all_marks(wparam as u32 as i32);
                0
            }
            MarkerGet => {
                let line = wparam.min(self.doc.line_count().saturating_sub(1));
                self.doc.mark_value(line) as isize
            }
            MarkerNext => self
                .doc
                .marker_next(wparam, lparam as i32)
                .map_or(-1, |line| line as isize),
            MarkerPrevious => self
                .doc
                .marker_previous(
                    wparam.min(self.doc.line_count().saturating_sub(1)),
                    lparam as i32,
                )
                .map_or(-1, |line| line as isize),
            MarkerLineFromHandle => self
                .doc
                .line_from_handle(wparam as i32)
                .map_or(-1, |line| line as isize),
            MarkerDeleteHandle => {
                self.doc.delete_mark_from_handle(wparam as i32);
                0
            }
            MarkerHandleFromLine => self
                .doc
                .handle_from_line(
                    wparam.min(self.doc.line_count().saturating_sub(1)),
                    lparam.max(0) as usize,
                )
                .map_or(-1, |h| h as isize),
            MarkerNumberFromLine => self
                .doc
                .number_from_line(
                    wparam.min(self.doc.line_count().saturating_sub(1)),
                    lparam.max(0) as usize,
                )
                .map_or(-1, |n| n as isize),

            // ---- Folding and line state -------------------------------
            SetFoldLevel => self.doc.set_fold_level(wparam, lparam as i32) as isize,
            GetFoldLevel => self.doc.get_fold_level(wparam) as isize,
            GetLastChild => {
                let level = if lparam < 0 {
                    None
                } else {
                    Some(lparam as i32)
                };
                self.doc.last_child(wparam, level, None)
            }
            GetFoldParent => self
                .doc
                .fold_parent(wparam)
                .map_or(-1, |line| line as isize),
            GetLineVisible => self.doc.line_visible(wparam) as isize,
            SetFoldExpanded => {
                self.doc.set_fold_expanded(wparam, lparam != 0);
                0
            }
            GetFoldExpanded => self.doc.fold_expanded(wparam) as isize,
            SetLineState => self.doc.set_line_state(wparam, lparam as i32) as isize,
            GetLineState => self.doc.get_line_state(wparam) as isize,
            GetMaxLineState => self.doc.max_line_state() as isize,

            // ---- Indicators -------------------------------------------
            SetIndicatorCurrent => {
                self.doc.set_indicator_current(wparam);
                0
            }
            GetIndicatorCurrent => self.doc.indicator_current() as isize,
            SetIndicatorValue => {
                self.doc.set_indicator_value(lparam as i32);
                0
            }
            GetIndicatorValue => self.doc.indicator_value() as isize,
            IndicatorFillRange => {
                self.doc.decoration_fill_range(
                    wparam,
                    self.doc.indicator_value(),
                    lparam.max(0) as usize,
                );
                0
            }
            IndicatorClearRange => {
                self.doc
                    .decoration_fill_range(wparam, 0, lparam.max(0) as usize);
                0
            }
            IndicatorAllOnFor => self.doc.indicator_all_on_for(wparam) as isize,
            IndicatorValueAt => {
                self.doc.indicator_value_at(wparam, lparam.max(0) as usize) as isize
            }
            IndicatorStart => self.doc.indicator_start(wparam, lparam.max(0) as usize) as isize,
            IndicatorEnd => self.doc.indicator_end(wparam, lparam.max(0) as usize) as isize,
            IndicSetStyle => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.style = lparam as i32);
                0
            }
            IndicGetStyle => self
                .doc
                .indicator_attribute(wparam)
                .map_or(-1, |a| a.style as isize),
            IndicSetFore => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.fore = lparam as u32);
                0
            }
            IndicGetFore => self
                .doc
                .indicator_attribute(wparam)
                .map_or(-1, |a| a.fore as isize),
            IndicSetUnder => {
                self.doc
                    .set_indicator_attribute(wparam, |a| a.under = lparam != 0);
                0
            }
            IndicGetUnder => self
                .doc
                .indicator_attribute(wparam)
                .map_or(-1, |a| a.under as isize),

            // ---- Target and positions ---------------------------------
            TargetFromSelection => {
                let (start, end) = if self.sel.anchor() <= self.sel.caret() {
                    (self.sel.anchor(), self.sel.caret())
                } else {
                    (self.sel.caret(), self.sel.anchor())
                };
                self.target_start = start;
                self.target_end = end;
                0
            }
            GetTag => {
                // Upstream writes capture `wparam` into the buffer at lParam;
                // here the MessageIO output buffer plays that role.
                let Some(captures) = &self.last_captures else {
                    return -1;
                };
                let index = wparam.min(captures.len().saturating_sub(1));
                let Some(capture) = &captures[index] else {
                    return -1;
                };
                io.write_output(capture) as isize
            }
            PositionRelative => {
                let mut pos = wparam.min(self.doc.len());
                let mut delta = lparam;
                while delta < 0 && pos > 0 {
                    pos = self.doc.position_before(pos);
                    delta += 1;
                }
                while delta > 0 && pos < self.doc.len() {
                    pos = self.doc.position_after(pos);
                    delta -= 1;
                }
                pos as isize
            }

            // ---- Annotations ------------------------------------------
            AnnotationSetText => {
                let text = nul_terminated_input(io);
                self.doc.annotation_set_text(wparam, text);
                0
            }
            AnnotationGetText => {
                let text = self.doc.annotation_text(wparam).unwrap_or(&[]);
                io.write_output(text) as isize
            }
            AnnotationSetStyle => {
                self.doc.annotation_set_style(wparam, lparam as i32);
                0
            }
            AnnotationGetStyle => self.doc.annotation_style(wparam) as isize,
            AnnotationSetStyles => {
                // Upstream: wParam = line, lParam = styles buffer.
                let styles = sized_input(io, usize::MAX);
                self.doc.annotation_set_styles(wparam, styles);
                0
            }
            AnnotationGetStyles => {
                let styles = self.doc.annotation_styles(wparam).unwrap_or(&[]);
                io.write_output(styles) as isize
            }
            AnnotationGetLines => self.doc.annotation_lines(wparam) as isize,
            AnnotationClearAll => {
                self.doc.annotation_clear_all();
                0
            }
            AnnotationSetVisible => {
                self.doc.annotation_set_visible(wparam as i32);
                0
            }
            AnnotationGetVisible => self.doc.annotation_visible() as isize,

            // ---- Multiple selections ----------------------------------
            GetSelections => self.sel_ranges().len() as isize,
            ClearSelections => {
                self.sel.clear();
                0
            }
            // Upstream `AddSelection(SelectionRange(caret=wParam, anchor=lParam))`.
            AddSelection => {
                let caret = self.clamp_pos(wparam as isize);
                let anchor = self.clamp_pos(lparam);
                self.sel.add_selection(anchor, caret);
                0
            }
            SetMainSelection => {
                self.sel.set_main(wparam);
                0
            }
            GetMainSelection => self.sel_ranges_main_index() as isize,
            SetSelectionNCaret => {
                if wparam < self.sel.count() {
                    self.sel.set_range_caret(wparam, self.clamp_pos(lparam));
                }
                0
            }
            GetSelectionNCaret => self.sel_ranges().get(wparam).map_or(0, |r| r.caret) as isize,
            SetSelectionNAnchor => {
                if wparam < self.sel.count() {
                    self.sel.set_range_anchor(wparam, self.clamp_pos(lparam));
                }
                0
            }
            GetSelectionNAnchor => self.sel_ranges().get(wparam).map_or(0, |r| r.anchor) as isize,
            SetSelectionNStart => {
                if wparam < self.sel.count() {
                    self.sel.range_start_set(wparam, self.clamp_pos(lparam));
                }
                0
            }
            GetSelectionNStart => self.sel_ranges().get(wparam).map_or(0, |r| r.start()) as isize,
            SetSelectionNEnd => {
                if wparam < self.sel.count() {
                    self.sel.range_end_set(wparam, self.clamp_pos(lparam));
                }
                0
            }
            GetSelectionNEnd => self.sel_ranges().get(wparam).map_or(0, |r| r.end()) as isize,
            GetSelectionEmpty => self.sel.is_empty() as isize,
            RotateSelection => {
                self.sel.rotate_main();
                0
            }
            SwapMainAnchorCaret => {
                self.sel.swap_main_anchor_caret();
                0
            }
            SetMultipleSelection => {
                self.multiple_selection = wparam != 0;
                0
            }
            GetMultipleSelection => self.multiple_selection as isize,
            SetAdditionalSelectionTyping => {
                self.additional_selection_typing = wparam != 0;
                0
            }
            GetAdditionalSelectionTyping => self.additional_selection_typing as isize,
            SetMultiPaste => {
                self.multi_paste = wparam as i32;
                0
            }
            GetMultiPaste => self.multi_paste as isize,
            SetRectangularSelectionModifier => {
                self.rectangular_selection_modifier = wparam as i32;
                0
            }
            GetRectangularSelectionModifier => self.rectangular_selection_modifier as isize,

            // ---- Line operations and case ------------------------------
            LowerCase => {
                self.change_case_of_selection(false);
                0
            }
            UpperCase => {
                self.change_case_of_selection(true);
                0
            }
            MoveSelectedLinesUp => {
                self.move_selected_lines(-1);
                0
            }
            MoveSelectedLinesDown => {
                self.move_selected_lines(1);
                0
            }
            // ---- Overtype ----------------------------------------------
            SetOvertype => {
                self.overtype = wparam != 0;
                0
            }
            GetOvertype => self.overtype as isize,

            // ---- Multiple selection search ------------------------------
            MultipleSelectAddNext => {
                self.multiple_select_add(false);
                0
            }
            MultipleSelectAddEach => {
                self.multiple_select_add(true);
                0
            }
            CountCharacters => self.doc.count_characters(wparam, lparam.max(0) as usize) as isize,

            // ---- Change history ----------------------------------------
            // Upstream stores the full option on the editor and enables the
            // document log for the Enabled/Markers/Indicators bits.
            SetChangeHistory => {
                self.change_history_option = wparam as i32;
                self.doc.set_change_history_enabled(wparam & 1 != 0);
                0
            }
            GetChangeHistory => self.change_history_option as isize,

            // ---- UTF-16 counting and conversions -----------------------
            CountCodeUnits => self.doc.count_utf16(wparam, lparam.max(0) as usize) as isize,
            PositionRelativeCodeUnits => self
                .doc
                .position_relative_utf16(wparam, lparam)
                // Upstream clamps invalidPosition to 0.
                .unwrap_or(0) as isize,
            // The document encoding is UTF-8, so both conversions are
            // byte-identical (upstream converts through the document codec).
            TargetAsUTF8 => {
                let (start, end) = (
                    self.target_start.min(self.target_end),
                    self.target_start.max(self.target_end),
                );
                let text = self.doc.slice_copy(start..end).unwrap_or_default();
                io.write_output(&text) as isize
            }
            EncodedFromUTF8 => {
                let utf8 = sized_input(io, wparam);
                io.write_output(utf8) as isize
            }

            // Upstream `Duplicate(false)`: an empty selection duplicates the
            // caret's line, a non-empty selection inserts a copy after itself.
            SelectionDuplicate => {
                let range = self.sel.range_main();
                let eol = String::from_utf8_lossy(self.doc.eol_mode().bytes()).into_owned();
                self.doc.begin_undo_action();
                if range.is_empty() {
                    let line = self.doc.line_from_position(range.caret);
                    let start = self.doc.line_start(line).unwrap_or(0);
                    let end = self.doc.line_end_position(line).unwrap_or(start);
                    let text = self.doc.slice_copy(start..end).unwrap_or_default();
                    let _ = self.doc.insert_bytes(end, eol.as_bytes());
                    let _ = self.doc.insert_bytes(end + eol.len(), &text);
                } else {
                    let text = self
                        .doc
                        .slice_copy(range.start()..range.end())
                        .unwrap_or_default();
                    let _ = self.doc.insert_bytes(range.end(), &text);
                }
                self.doc.end_undo_action();
                0
            }
        }
    }
}

/// Navigation commands shared by movement messages (`PositionMove` upstream).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeletionCommand {
    WordLeft,
    WordRight,
    WordRightEnd,
    LineLeft,
    LineRight,
    Line,
}

#[derive(Clone, Copy)]
enum NavCommand {
    ParaUp,
    ParaDown,
    CharLeft,
    CharRight,
    LineUp,
    LineDown,
    WordLeft,
    WordRight,
    WordLeftEnd,
    WordRightEnd,
    WordPartLeft,
    WordPartRight,
    Home,
    LineEnd,
    VCHome,
    DocumentStart,
    DocumentEnd,
}

/// Character classes for word navigation, mirroring the upstream
/// `CharacterClass` / `CharClassify` defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    NewLine,
    Space,
    Word,
    Punctuation,
}

fn classify(table: &[bool; 256], b: u8) -> CharClass {
    match b {
        b'\r' | b'\n' => CharClass::NewLine,
        b if b <= b' ' || b == 0x7F => CharClass::Space,
        b if table[b as usize] => CharClass::Word,
        _ => CharClass::Punctuation,
    }
}

/// Upstream `IsPunctuation`: the ASCII punctuation set (includes `_`).
fn is_punctuation(b: u8) -> bool {
    matches!(b, b'!'..=b'/' | b':'..=b'@' | b'['..=b'`' | b'{'..=b'~')
}

/// Upstream `IsASpace`.
fn is_a_space(b: u8) -> bool {
    b == b' ' || (0x09..=0x0D).contains(&b)
}

/// Upstream `IsWordPartSeparator`: a word-class punctuation byte, which for
/// ASCII is exactly `_`.
fn is_word_part_separator(b: u8) -> bool {
    b == b'_'
}

/// Upstream `Editor::FindText` search core over an explicit range: a
/// forward search when `start <= end`, a backward one otherwise. Regexes
/// work in both directions; the target is not modified.
fn find_in_range(
    doc: &Document,
    word_chars: &[bool; 256],
    flags: u32,
    start: usize,
    end: usize,
    pattern: &[u8],
) -> Option<(usize, usize)> {
    if start > doc.len() || end > doc.len() {
        return None;
    }
    if start <= end {
        let region = doc.slice_copy(start..end).unwrap_or_default();
        find_forward(&region, 0, pattern, flags, word_chars)
            .ok()
            .flatten()
            .map(|m| (start + m.start, start + m.end))
    } else {
        let region = doc.slice_copy(end..start).unwrap_or_default();
        find_backward(&region, region.len(), pattern, flags, word_chars)
            .ok()
            .flatten()
            .map(|m| (end + m.start, end + m.end))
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

/// Upstream `Document::NextWordStart`: movement by whole words, crossing
/// space runs. Byte-level port; multi-byte sequences move per byte.
fn next_word_start(table: &[bool; 256], hay: &[u8], mut pos: usize, delta: i32) -> usize {
    let class = |b: u8| classify(table, b);
    if delta < 0 {
        while pos > 0 && class(hay[pos - 1]) == CharClass::Space {
            pos -= 1;
        }
        if pos > 0 {
            let cc_start = class(hay[pos - 1]);
            while pos > 0 && class(hay[pos - 1]) == cc_start {
                pos -= 1;
            }
        }
    } else if pos < hay.len() {
        let cc_start = class(hay[pos]);
        while pos < hay.len() && class(hay[pos]) == cc_start {
            pos += 1;
        }
        while pos < hay.len() && class(hay[pos]) == CharClass::Space {
            pos += 1;
        }
    }
    pos
}

/// Upstream `Document::NextWordEnd`: movement to word ends.
fn next_word_end(table: &[bool; 256], hay: &[u8], mut pos: usize, delta: i32) -> usize {
    let class = |b: u8| classify(table, b);
    if delta < 0 {
        if pos > 0 {
            let cc_start = class(hay[pos - 1]);
            if cc_start != CharClass::Space {
                while pos > 0 && class(hay[pos - 1]) == cc_start {
                    pos -= 1;
                }
            }
            while pos > 0 && class(hay[pos - 1]) == CharClass::Space {
                pos -= 1;
            }
        }
    } else {
        while pos < hay.len() && class(hay[pos]) == CharClass::Space {
            pos += 1;
        }
        if pos < hay.len() {
            let cc_start = class(hay[pos]);
            while pos < hay.len() && class(hay[pos]) == cc_start {
                pos += 1;
            }
        }
    }
    pos
}

/// Upstream `Document::WordPartLeft`: movement to camel-case word parts.
fn word_part_left(hay: &[u8], mut pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    pos -= 1;
    if is_word_part_separator(hay[pos]) {
        while pos > 0 && is_word_part_separator(hay[pos - 1]) {
            pos -= 1;
        }
    }
    if pos > 0 {
        let ce = hay[pos];
        pos -= 1;
        let next = |p: usize| hay.get(p).copied().unwrap_or(b' ');
        if ce.is_ascii_lowercase() {
            while pos > 0 && next(pos).is_ascii_lowercase() {
                pos -= 1;
            }
            if !next(pos).is_ascii_uppercase() && !next(pos).is_ascii_lowercase() {
                pos += 1;
            }
        } else if ce.is_ascii_uppercase() {
            while pos > 0 && next(pos).is_ascii_uppercase() {
                pos -= 1;
            }
            if !next(pos).is_ascii_uppercase() {
                pos += 1;
            }
        } else if ce.is_ascii_digit() {
            while pos > 0 && next(pos).is_ascii_digit() {
                pos -= 1;
            }
            if !next(pos).is_ascii_digit() {
                pos += 1;
            }
        } else if is_punctuation(ce) {
            while pos > 0 && is_punctuation(next(pos)) {
                pos -= 1;
            }
            if !is_punctuation(next(pos)) {
                pos += 1;
            }
        } else if is_a_space(ce) {
            while pos > 0 && is_a_space(next(pos)) {
                pos -= 1;
            }
            if !is_a_space(next(pos)) {
                pos += 1;
            }
        } else if ce >= 0x80 {
            while pos > 0 && next(pos) >= 0x80 {
                pos -= 1;
            }
            if next(pos) < 0x80 {
                pos += 1;
            }
        } else {
            pos += 1;
        }
    }
    pos
}

/// Upstream `Document::WordPartRight`: movement to camel-case word parts.
fn word_part_right(hay: &[u8], mut pos: usize) -> usize {
    if is_word_part_separator(*hay.get(pos).unwrap_or(&b' ')) {
        while pos < hay.len() && is_word_part_separator(hay[pos]) {
            pos += 1;
        }
    }
    let Some(ce) = hay.get(pos).copied() else {
        return pos;
    };
    if ce >= 0x80 {
        while pos < hay.len() && hay[pos] >= 0x80 {
            pos += 1;
        }
    } else if ce.is_ascii_lowercase() {
        while pos < hay.len() && hay[pos].is_ascii_lowercase() {
            pos += 1;
        }
    } else if ce.is_ascii_uppercase() {
        if hay.get(pos + 1).is_some_and(|&b| b.is_ascii_lowercase()) {
            pos += 1;
            while pos < hay.len() && hay[pos].is_ascii_lowercase() {
                pos += 1;
            }
        } else {
            while pos < hay.len() && hay[pos].is_ascii_uppercase() {
                pos += 1;
            }
        }
        if hay.get(pos).is_some_and(|&b| b.is_ascii_lowercase())
            && pos > 0
            && hay[pos - 1].is_ascii_uppercase()
        {
            pos -= 1;
        }
    } else if ce.is_ascii_digit() {
        while pos < hay.len() && hay[pos].is_ascii_digit() {
            pos += 1;
        }
    } else if is_punctuation(ce) {
        while pos < hay.len() && is_punctuation(hay[pos]) {
            pos += 1;
        }
    } else if is_a_space(ce) {
        while pos < hay.len() && is_a_space(hay[pos]) {
            pos += 1;
        }
    } else {
        pos += 1;
    }
    pos
}

/// Upstream `Document::VCHomePosition`: alternating between the first
/// non-blank column and the start of the line.
fn vchome_position(doc: &Document, pos: usize) -> usize {
    let line = doc.line_from_position(pos);
    let start = doc.line_start(line).unwrap_or(0);
    let end = doc.line_end_position(line).unwrap_or(start);
    let mut start_text = start;
    while start_text < end && matches!(doc.byte_at(start_text), b' ' | b'\t') {
        start_text += 1;
    }
    if pos == start_text { start } else { start_text }
}

/// Upstream `Editor::NotifyMacroRecord`: true when the message is
/// recordable — the macro allow-list in the upstream switch. The
/// display/scroll/cancel tail block and `default:` filter
/// everything else out.
fn macro_recordable(message: Message) -> bool {
    use Message::*;
    matches!(
        message,
        Cut | Copy
            | Paste
            | Clear
            | ReplaceSel
            | AddText
            | InsertText
            | AppendText
            | ClearAll
            | SelectAll
            | GotoLine
            | GotoPos
            | SearchAnchor
            | SearchNext
            | SearchPrev
            | LineDown
            | LineDownExtend
            | ParaDown
            | ParaDownExtend
            | LineUp
            | LineUpExtend
            | ParaUp
            | ParaUpExtend
            | CharLeft
            | CharLeftExtend
            | CharRight
            | CharRightExtend
            | WordLeft
            | WordLeftExtend
            | WordRight
            | WordRightExtend
            | WordPartLeft
            | WordPartLeftExtend
            | WordPartRight
            | WordPartRightExtend
            | WordLeftEnd
            | WordLeftEndExtend
            | WordRightEnd
            | WordRightEndExtend
            | Home
            | HomeExtend
            | LineEnd
            | LineEndExtend
            | HomeWrap
            | HomeWrapExtend
            | LineEndWrap
            | LineEndWrapExtend
            | DocumentStart
            | DocumentStartExtend
            | DocumentEnd
            | DocumentEndExtend
            | StutteredPageUp
            | StutteredPageUpExtend
            | StutteredPageDown
            | StutteredPageDownExtend
            | PageUp
            | PageUpExtend
            | PageDown
            | PageDownExtend
            | EditToggleOvertype
            | Cancel
            | DeleteBack
            | Tab
            | LineIndent
            | BackTab
            | LineDedent
            | FormFeed
            | VCHome
            | VCHomeExtend
            | VCHomeWrap
            | VCHomeWrapExtend
            | VCHomeDisplay
            | VCHomeDisplayExtend
            | DelWordLeft
            | DelWordRight
            | DelWordRightEnd
            | DelLineLeft
            | DelLineRight
            | LineCopy
            | LineCut
            | LineDelete
            | LineTranspose
            | LineReverse
            | LineDuplicate
            | LowerCase
            | UpperCase
            | LineScrollDown
            | LineScrollUp
            | DeleteBackNotLine
            | HomeDisplay
            | HomeDisplayExtend
            | LineEndDisplay
            | LineEndDisplayExtend
            | SetSelectionMode
            | LineDownRectExtend
            | LineUpRectExtend
            | CharLeftRectExtend
            | CharRightRectExtend
            | HomeRectExtend
            | VCHomeRectExtend
            | LineEndRectExtend
            | PageUpRectExtend
            | PageDownRectExtend
            | SelectionDuplicate
            | CopyAllowLine
            | CutAllowLine
            | VerticalCentreCaret
            | MoveSelectedLinesUp
            | MoveSelectedLinesDown
            | ScrollToStart
            | ScrollToEnd
    )
}

/// True for the messages that count as user edits for the undo
/// selection history (upstream stages on `USER | BEFORE_INSERT` /
/// `BEFORE_DELETE` modification events; headless, the editing command
/// set is the equivalent trigger).
fn user_edit_message(message: Message) -> bool {
    use Message::*;
    matches!(
        message,
        ReplaceSel
            | AddText
            | InsertText
            | AppendText
            | Clear
            | ClearAll
            | Cut
            | Paste
            | DeleteBack
            | DeleteBackNotLine
            | DelWordLeft
            | DelWordRight
            | DelWordRightEnd
            | DelLineLeft
            | DelLineRight
            | LineDelete
            | LineCut
            | NewLine
            | Tab
            | BackTab
            | LineIndent
            | LineDedent
            | FormFeed
            | LineTranspose
            | LineReverse
            | LineDuplicate
            | SelectionDuplicate
            | LowerCase
            | UpperCase
            | CharLeftRectExtend
            | MoveSelectedLinesUp
            | MoveSelectedLinesDown
    )
}
