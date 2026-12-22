<div align="center">

# Edit

**An independent, embeddable Rust text-editing engine.**

The editing engine used by [Notepad](https://github.com/notepadrust/notepadrust),
designed to work with [Syntax](https://github.com/notepadrust/Syntax), the
first-party lexical analysis engine.

[![CI](https://github.com/notepadrust/Edit/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/notepadrust/Edit/actions/workflows/ci.yml)

</div>

Edit is an independent, pure-Rust text-editing engine: a UTF-8 document model
with per-byte styling, a persistent undo history, line-index tracking, and a
`SCI_*` message surface that host applications use to drive an editor
component. It is reusable on its own, with no filesystem, thread, or GUI
dependencies.

## Status

Early development. The engine core (document, undo, styling, search, and a growing
subset of the message interface) is implemented and tested. There is no platform
frontend yet: Edit is currently a library, not a windowed control. Do not
assume message coverage beyond the messages listed in
[`crates/edit/src/messages.rs`](crates/edit/src/messages.rs).

## Compatibility inventory

Honest status per the staged-compatibility policy. Do not assume coverage
beyond what is listed here.

**Implemented and tested** (message numbers locked against the widely
documented editing-component message interface the engine's `SCI_*`
values follow):

- Text model: UTF-8 documents, gap-buffer text and style storage, insert /
  insert-at-caret / append / replace-selection / set-text / clear-all,
  character-boundary checks, `SCI_GETCHARAT`, `SCI_GETSTYLEAT`.
- Lines: mixed LF / CRLF / CR endings, line count / length / text /
  end-position, line starts maintained through edits, `SCI_CONVERTEOLS`.
  The line-start bookkeeping matches an exhaustive oracle: an oracle test
  walks every possible deletion range and terminator-fragment insertion
  seam over documents with mixed endings (half-pair deletions, adjacent
  terminators, `\r\r` sequences) and compares line starts, lengths, and
  undo round-trips against a fresh scan of the resulting text.
- Undo: linear history with typing-run coalescing, `SCI_BEGINUNDOACTION`
  groups, collection toggle, save points, `SCI_GETMODIFY`, undo/redo through
  edits of every kind.
- Styling: `SCI_STARTSTYLING` / `SCI_SETSTYLING` / `SCI_GETENDSTYLED` /
  `SCI_CLEARDOCUMENTSTYLE`, style bytes maintained across edits.
- Selection and navigation: caret / anchor / selection API, word movement
  (`SCI_WORDLEFT` / `SCI_WORDRIGHT` / `*END` / `SCI_WORDPART*`), `SCI_HOME`,
  `SCI_LINEEND`, `SCI_VCHOME`, `SCI_DOCUMENTSTART` / `SCI_DOCUMENTEND`,
  `SCI_POSITIONBEFORE` / `SCI_POSITIONAFTER`.
- Editing commands: `SCI_DELWORDLEFT` / `SCI_DELWORDRIGHT`, `SCI_DELLINELEFT` /
  `SCI_DELLINERIGHT`, `SCI_LINEDELETE`, `SCI_LINETRANSPOSE`,
  `SCI_LINEDUPLICATE`, `SCI_LINESJOIN`.
- Markers: add (sequential handles), delete, delete-all, `SCI_MARKERGET`,
  inclusive `SCI_MARKERNEXT` / `SCI_MARKERPREVIOUS`, handle queries; markers
  shift with edits and merge into the surviving line when lines join.
- Folding metadata: `SCI_SETFOLDLEVEL` / `SCI_GETFOLDLEVEL`,
  `SCI_GETLASTCHILD`, `SCI_GETFOLDPARENT`, `SCI_SETFOLDEXPANDED` /
  `SCI_GETFOLDEXPANDED`, `SCI_GETLINEVISIBLE` (document-level approximation).
- Line state: `SCI_SETLINESTATE` / `SCI_GETLINESTATE` /
  `SCI_GETMAXLINESTATE`.
- Search: literal and regex search with upstream `SCFIND_*` flags, whole-word
  and word-start, target API, `SCI_SEARCHINTARGET`, `SCI_REPLACETARGET`,
  `SCI_REPLACETARGETRE`, `SCI_SEARCHNEXT` / `SCI_SEARCHPREV`,
  `SCI_TARGETWHOLEDOCUMENT`, custom word characters. Regex search runs on
  the approved `fancy-regex` engine, so backreferences and look-around
  work; case-insensitive search folds full Unicode case (literal and regex).
  Search is incremental: case-insensitive matching folds one character at a
  time against the folded needle (no folded copy of the document is ever
  materialized), forward searches stop at the first match, and backward
  search stays linear in the region size. A benchmark harness
  (`crates/edit/benches/`, `cargo bench`) measures the large-document
  scenarios; an equivalence suite compares the rewritten paths against
  the previous algorithms across a randomized corpus.
- Document state: read-only, EOL mode, UTF-8 code page, tab width.
- Indicators: run-based decorations per indicator id (upstream
  `Decoration` / `RunStyles` semantics — trimmed `FillRange` results,
  insertions inheriting the value before the point, deletions resuming the
  value from the run at the deleted span's end), `SCI_INDIC*` attribute
  storage, `SCI_INDICATORFILLRANGE` / `CLEARRANGE` / `ALLONFOR` (IME range
  excluded) / `VALUEAT` / `START` / `END`, `SCI_SETINDICATORCURRENT` /
  `VALUE` (value resets to 1 on indicator change), decoration shifts on
  every edit, and `ChangeIndicator` notification events. Also
  `SCI_TARGETFROMSELECTION`, `SCI_GETTAG` (regex capture groups), and
  `SCI_POSITIONRELATIVE`.
- Annotations: per-line annotation text with single-style or per-byte
  styles (`SCI_ANNOTATIONSETTEXT` / `GETTEXT` / `SETSTYLE` / `GETSTYLE` /
  `SETSTYLES` / `GETSTYLES` / `GETLINES` / `CLEARALL`), display-policy
  storage (`SCI_ANNOTATIONSETVISIBLE` / `GETVISIBLE`), annotations shifting
  with line edits and dropping with their line (upstream `LineAnnotation`
  semantics, `IndividualStyles = 0x100`).
- Multiple selections: a `Selection` of one or more ranges with a main one
  (upstream `Selection` semantics — `AddSelection` trims overlaps and makes
  the added range main, `SetSelection` collapses, `RotateSelection`,
  `SwapMainAnchorCaret`, `RemoveDuplicates` of empty ranges). The
  `SCI_*SELECTION*` family is dispatched (`GETSELECTIONS`, `ADDSELECTION`,
  `CLEARSELECTIONS`, `SET/GETMAINSELECTION`, `SET/GETSELECTIONN*`,
  `GETSELECTIONEMPTY`), plus the mode flags `SCI_SETMULTIPLESELECTION`,
  `SCI_SETADDITIONALSELECTIONTYPING`, `SCI_SETMULTIPASTE`,
  `SCI_SETVIRTUALSPACEOPTIONS`, `SCI_SETRECTANGULARSELECTIONMODIFIER`.
  Document edits move additional ranges by the upstream
  `MoveForInsertDelete` rule (start side moves at the insertion point,
  deletions clamp inside the span). Virtual space positions are always zero.
- Line operations and case: `SCI_MOVESELECTEDLINESUP` / `DOWN` (the
  selected-line block swaps with the neighbouring line, upstream bail
  conditions and EOL conservation included), `SCI_LOWERCASE` /
  `SCI_UPPERCASE` (full Unicode mapping through the case tables), and
  `SCI_SELECTIONDUPLICATE` (copies the selection, or the caret's line when
  the selection is empty — upstream `Duplicate(false)`).
- UTF-16 counting and conversions: `SCI_COUNTCODEUNITS` (one unit per
  character, two for non-BMP, ends snapped to character boundaries),
  `SCI_POSITIONRELATIVECODEUNITS` (upstream `GetRelativePositionUTF16`
  walk, including its overshoot-to-invalid behaviour which the editor
  clamps to 0), and `SCI_TARGETASUTF8` / `SCI_ENCODEDFROMUTF8`
  (byte-identical conversions for UTF-8 documents).
- Change history: `SCI_SETCHANGEHISTORY` / `SCI_GETCHANGEHISTORY` plus
  document-level tracking of insert editions and deletion markers (upstream
  `ChangeHistory.cxx` semantics — edits mark modified, `SCI_SETSAVEPOINT`
  converts modified to saved, undo/redo leave reverted-to-origin and
  reverted-to-change states, and deleting text records a deletion marker on
  the line that now starts at the deletion position). The per-line marker
  bits (`Document::change_history_marks`) shift into the upstream history
  marker numbers 21..=24; the upstream reversion log is folded into the main
  log, which yields the same observable states for reachable flows.
- Overtype and multi-caret typing: `SCI_SETOVERTYPE` / `SCI_GETOVERTYPE`
  plus the upstream `ReplaceSelection` semantics — every selection is
  processed in reverse document order, a non-empty selection is deleted
  before the text is inserted, overtype replaces the character at the caret
  (never a line terminator), each selection ends as an empty range at its
  inserted text, and the whole operation is one undo step. `SCI_REPLACESEL`
  with an empty replacement is a pure deletion, and zero-length edits take
  no undo step (upstream skips them).
- Multi-selection search: `SCI_MULTIPLESELECTADDNEXT` /
  `SCI_MULTIPLESELECTADDEACH` (upstream `MultipleSelectAdd`) — with an empty
  selection or multiple selection off, the word at the caret becomes the
  main selection through the character-based `ExtendWordSelect` pair with
  `onlyWordCharacters` (a caret inside, at, or just after a word selects the
  word through the Unicode classification — NBSP ends it; a caret on a
  non-word run with no word behind collapses to an empty range); otherwise
  the main selection's text is searched in the
  target range excluding the selection (after it, then before it) with the
  current search flags, each match added as the new main selection, and an
  overlapping addition trims to an empty caret like upstream
  `TrimSelection`. Also `SCI_COUNTCHARACTERS` (decoded characters, ends
  snapped to boundaries).
- Caret movement: the full character / word / line / home / document
  movement family including every `*EXTEND` variant (`SCI_CHARLEFTEXTEND`,
  `SCI_WORDLEFTENDEXTEND`, `SCI_VCHOMEEXTEND`, …), and movement applies to
  **every** selection like upstream `PositionMove` — each caret moves
  independently, extend variants keep their own anchor. Vertical movement
  keeps the byte column clamped to the destination line's end (upstream
  keeps the pixel column, which is view state).
- Deletion commands on every selection: `SCI_DELWORDLEFT` / `SCI_DELWORDRIGHT`
  / `SCI_DELWORDRIGHTEND` (2518) / `SCI_DELLINELEFT` / `SCI_DELLINERIGHT` /
  `SCI_LINEDELETE` apply per range like upstream
  `DeletionCommandOrSimilar` — with `SCI_SETADDITIONALSELECTIONTYPING` on,
  each caret deletes its own word/line (later ranges shift by each edit,
  duplicates removed, one undo step); with it off, the additional ranges are
  dropped first. `SCI_LINEDELETE` deletes every line a range touches.
  `SCI_SETTEXT` now leaves one empty selection at position 0 like upstream
  `SetText` (previously a stale anchor survived).
- Rectangular selections: `SCI_SETSELECTIONMODE` / `SCI_GETSELECTIONMODE`
  (`SC_SEL_STREAM`/`SC_SEL_RECTANGLE`/`SC_SEL_LINES`; lines mode extends each
  range to whole lines), the rectangle-extend movement family
  (`SCI_LINEDOWNRECTEXTEND`, `SCI_LINEUPRECTEXTEND`, `SCI_CHARLEFTRECTEXTEND`,
  `SCI_CHARRIGHTEXTENDRECT` numbers 2426..2432, `SCI_HOMERECTEXTEND`,
  `SCI_LINEENDRECTEXTEND`), and the rectangle corner accessors
  `SCI_SET/GETRECTANGULARSELECTIONCARET` / `SCI_SET/GETRECTANGULARSELECTIONANCHOR`.
  A rectangle materializes one virtual range per line with each end clamped
  to that line's content; `SCI_GETSELECTIONS` and the
  `SCI_GETSELECTIONN*` family report the virtual ranges, `SCI_GETMAINSELECTION`
  points at the caret-side line, and typing into a rectangle edits every
  line (converting to multiple stream selections, one undo step). Plain
  movement converts a rectangle to stream selections; deletion commands
  materialize the same way. Virtual space (the `SC_SEL_*` variants beyond
  column 0) is not modelled.
- Container and navigation leftovers: `SCI_GETUNDOCOLLECTION` (2019),
  `SCI_HIDESELECTION` / `SCI_GETSELECTIONHIDDEN`, `SCI_SETEVENTMASK` (stored;
  the host filters with it), `SCI_LINEREVERSE` (reverses the selected lines
  in place), paragraph navigation `SCI_PARADOWN` / `SCI_PARAUP` and their
  extend variants (upstream blank-line paragraph semantics, applied to every
  selection), `SCI_DELETERANGE` (a normal undoable deletion like upstream's
  `Document::DeleteChars` route), and `SCI_CHANGEINSERTION` (rewrites the
  last insertion's undo record only — the document text is the container's
  responsibility, matching upstream `ChangeLastUndoActionText`).
- AutoComplete state machine: `SCI_AUTOCSHOW` / `AUTOCCANCEL` / `AUTOCACTIVE`
  / `AUTOCPOSSTART` / `AUTOCCOMPLETE` / `AUTOCSTOPS` / `AUTOCSETGETSEPARATOR`
  / `AUTOCSELECT` / `AUTOCSETGETCANCELATSTART` / `AUTOCSETFILLUPS` /
  `AUTOCSETGETCHOOSESINGLE` / `AUTOCSETGETIGNORECASE` / `SCI_USERLISTSHOW` /
  `AUTOCSETGETAUTOHIDE` / `AUTOCGETCURRENT` (2445) / `AUTOCGETCURRENTTEXT` /
  `AUTOCSETGETORDER`. `SCI_AUTOCCOMPLETE` replaces the typed prefix with the
  selected item in one undo step and queues `SCN_AUTOCSELECTION` and
  `SCN_AUTOCCOMPLETED`; cancelling queues `SCN_AUTOCCANCELLED`; a user list
  queues `SCN_USERLISTSELECTION`. Hosts drain them via
  `Editor::take_autoc_notifications()` (the engine has no UI; the list and
  selection are the state a host renders).
- Virtual space: `SCI_SETVIRTUALSPACEOPTIONS` / `SCI_GETVIRTUALSPACEOPTIONS`
  with the `SCVS_RECTANGULARSELECTION` behaviour — with it on, a rectangle's
  right edge extends past line ends and the materialized ranges carry
  virtual-space columns (`SCI_GETSELECTIONNCARETVIRTUALSPACE` and friends
  report them). Typing at a virtual caret realizes the columns as spaces
  (upstream `RealizeVirtualSpace` minus its line-indentation special case,
  which this engine does not model). The rectangle corner VS accessors and
  the target-range VS accessors (`SCI_SET/GETTARGET*VIRTUALSPACE`) store and
  report offsets.
- Folding commands and visibility (issue #1): `SCI_TOGGLEFOLD` (a non-header
  line folds its nearest parent), `SCI_FOLDLINE` (with
  `SC_FOLDACTION_CONTRACT`/`EXPAND`/`TOGGLE`), `SCI_FOLDCHILDREN` /
  `SCI_EXPANDCHILDREN` (upstream `FoldExpand`: the line itself flips and
  every nested header inside the block is flattened to the same state),
  `SCI_FOLDALL` (contract / expand / toggle, with the
  `SC_FOLDACTION_CONTRACT_EVERY_LEVEL` bit contracting nested headers too),
  `SCI_ENSUREVISIBLE` / `SCI_ENSUREVISIBLEENFORCEPOLICY` (expand every
  contracted ancestor hiding the line), `SCI_GETALLLINESVISIBLE`,
  `SCI_CONTRACTEDFOLDNEXT`, `SCI_SETFOLDFLAGS`,
  `SCI_SET/GETAUTOMATICFOLD` (the `SC_AUTOMATICFOLD_SHOW` bit auto-reveals
  hidden lines the caret moves into), and the fold display text messages
  (`SCI_TOGGLEFOLDSHOWTEXT`, `SCI_FOLDDISPLAYTEXTSETSTYLE`/`GETSTYLE`,
  `SCI_SET/GETDEFAULTFOLDDISPLAYTEXT`). Line visibility derives from the
  contracted ancestors; inserts into a hidden region inherit the split
  line's fold level so the inserted lines stay hidden and
  `SCN_NEEDSHOWN`-shaped touches are queued for the host via
  `Editor::take_need_shown()`.
- Indicator hover and flags (`SCI_INDICSETHOVERSTYLE`/`GETHOVERSTYLE`,
  `SCI_INDICSETHOVERFORE`/`GETHOVERFORE`, `SCI_INDICSETFLAGS`/`GETFLAGS`),
  `SCI_ISRANGEWORD` (a full word boundary check over the engine's word
  character table), and stored view state: `SCI_SET/GETIDLESTYLING`,
  `SCI_MULTIEDGEADDLINE`/`MULTIEDGECLEARALL` (line/column pairs),
  `SCI_SET/GETMOUSEWHEELCAPTURES`, `SCI_SET/GETTABDRAWMODE`.
- Small-surface fidelity batch: `SCI_ADDUNDOACTION` now carries
  upstream's exact contract — the token is opaque (never clamped to
  the document length; a container action may carry any host value)
  and `UndoFlags::MayCoalesce` (lparam bit 0) flows through to the
  container step, so `SCI_GETUNDOACTIONTYPE` reports
  `SC_UNDOACTION_CONTAINER` with the coalesce bit exactly like
  `CellBuffer::AddUndoAction`; `SCI_GETFONTQUALITY` reports the
  stored value (the setter had been writing it but the getter
  returned a hardcoded 0); `SCI_CREATEDOCUMENT` stores its
  `DocumentOption` bits (`StylesNone` 0x1, `TextLarge` 0x100) and
  `SCI_GETDOCUMENTOPTIONS` reports them (upstream `pdoc->Options()`).
  A message-coverage sweep confirmed all 819 upstream messages are
  implemented (the nine apparent gaps were the engine's
  `EolAnnotation*` spellings of the upstream
  `SCI_EOLANNOTATION*` names).
- Per-style font metrics (upstream `vs.styles[style]`'s fonts): the
  host supplies one width table per style through
  `Editor::set_style_width_table`; `SCI_TEXTWIDTH` measures with the
  requested style's own font (tabs expanding in the same metrics),
  and the line layout gives every byte its own style's advance — so
  point mapping, wrapping, and `SCI_LINESSPLIT` all follow styled
  widths automatically. Bytes with no per-style table fall back to
  the base table from `Editor::set_char_width_table`, which also
  remains the whole geometry when no per-style tables exist.
- Point↔position mapping with host metrics (upstream
  `EditView::SPositionFromLocation`/`LocationFromPosition` +
  `LineLayout::FindPositionFromX`/`PointFromPosition`): the
  previously-stubbed `SCI_POSITIONFROMPOINT`/`...CLOSE`,
  `SCI_CHARPOSITIONFROMPOINT`/`...CLOSE`, `SCI_SELECTIONFROMPOINT`,
  and `SCI_POINTX/YFROMPOSITION` now compute real geometry once the
  host supplies font metrics — a point's visible row walks the
  fold-hidden display map with wrap-aware rows (each visible line
  consumes its wrap-break count), the byte inside the row comes from
  the upstream midpoint (or cell-edge, for the Char variants)
  `FindBefore` + forward scan, and results snap off multi-byte
  characters via `MovePositionOutsideChar`; `SCI_POINTY` reports the
  display row (fold-adjusted, wrap sub-line) times the line height
  and `SCI_POINTX` the byte offset in its sub-line plus the wrap
  indent. The wrap module grew the upstream layout primitives
  (`wrap_breaks` with the break points themselves, `SubLineRange`,
  `SubLineFromPosition`, `FindPositionFromX`, `PointFromPosition`'s
  x) and a line-height metric
  (`WidthTable::uniform_with_height`). `SCI_TEXTHEIGHT` now reports
  the metric, and `SCI_LINESSPLIT` is real: it lays each target line
  out (at the message's pixel width, defaulting to the wrap width)
  and inserts the document's EOL at every wrap break — target end
  tracking the insertions, the whole split one undo action — with
  the no-metrics defaults documented and intact.
- Undo selection history (upstream `Editor::RestoreSelection` +
  `ModelState::historyForUndo/historyForRedo`): user edits stage the
  selection against the undo action they precede; a user edit that
  spans several flat undo steps (selection replacement = delete +
  insert, recorded as one group) commits the staged snapshot keyed to
  the action frontier, with the first snapshot winning on coalesced
  actions exactly like upstream. Undo restores the pre-edit selection
  (reading `current + 1`), records the settled post-undo selection
  for the matching redo (keyed by the pre-undo index the redo returns
  to), and redo restores it; the restore applies after the
  event-driven selection moves settle. `SCI_SETUNDOCURRENT` truncates
  both stacks with the redo history (upstream `TruncateUndo`), and
  `SCI_SETUNDOSELECTIONHISTORY` disables the whole machinery.
- Lexer-instance contract (upstream `ILexer5` through
  `LexInterface`/`LexState`): a new `lexer_instance` trait takes the
  place of the `SCI_SETILEXER` pointer handoff — raw C pointers cannot
  cross the crate boundary, so the Syntax crate attaches its
  lexers through `Editor::set_lexer`. With an instance attached the
  whole lexer surface becomes instance-backed exactly like upstream:
  `SCI_GETLEXER`/`SCI_GETLEXERLANGUAGE` report the instance,
  `SCI_GETNAMEDSTYLES` returns -1 without one (upstream's
  no-instance contract) and the instance count plus engine-side
  sub-style allocations with one, `SCI_NAME/TAGS/DESCRIPTIONOFSTYLE`
  answer from the instance, `SCI_PROPERTYNAMES`/`PROPERTYTYPE`
  (Boolean fallback without an instance, upstream
  `TypeProperty::Boolean`)/`DESCRIBEPROPERTY`/
  `DESCRIBEKEYWORDSETS` expose the property catalog,
  `SCI_SETKEYWORDS` both stores the list and drives
  `WordListSet`-style installation, and `SCI_COLOURISE` styles and
  folds through the instance (`LexInterface::Colourise`: the
  initial style is the byte before the range; -1 end means the
  document end). Sub-style allocation now refuses without an
  instance, matching upstream's `LexState::AllocateSubStyles`.
- Wrap layout arithmetic (upstream `EditView::LayoutLine` +
  `LineLayout::WrapLine`): a new `wrap` module computes real display
  lines from host-supplied font metrics. The integration feeds the
  measured widths through `Editor::set_char_width_table` (per-byte
  advances, space width, average width) and `set_wrap_width` (the
  client area in pixels); until then the documented no-metrics
  defaults hold (`SCI_TEXTWIDTH` 0, `SCI_WRAPCOUNT` 1). With metrics:
  `SCI_TEXTWIDTH` measures tab-expanded text (per-line explicit stops
  via `SCI_ADDTABSTOP`, default `SCI_GETTABWIDTH` grid otherwise), and
  `SCI_WRAPCOUNT` ports the upstream break rules — fill each display
  line to the width, backtrack to the last space boundary (word and
  whitespace modes; char mode skips the backtrack), never break
  before the display line's start, at least one character per line,
  the wrap-indent modes (`Fixed`/`Same`/`Indent`/`DeepIndent`) with
  upstream's sanity fallback and the visual-flag reservations.
- Multi-byte code-page model (upstream `UniConversion.cxx` /
  `Document.cxx`): a new `dbcs` module ports `UTF8Classify` exactly —
  byte widths from the lead-byte table, overlong/surrogate/
  beyond-U+10FFFF rejected at width 1, the U+FFFE/U+FFFF/U+FDD0..FDEF
  non-characters keeping their full width but flagged invalid — plus
  `InGoodUTF8` and `MovePositionOutsideChar` (trail-byte snapping in
  both directions, CRLF fusing). `Document::position_before`/`after`
  now follow upstream `NextPosition` faithfully: `before` uses the
  early range check (a position at or beyond the length returns the
  length), `after` advances a well-formed character's full width,
  and `SCI_SETCODEPAGE` stores the page (UTF-8 and 0 accepted, DBCS
  pages refused while the engine stores validated UTF-8).
- Call-tip engine contract (upstream `CallTip.cxx`): `SCI_CALLTIPSHOW`
  resets the highlight range (a new tip never inherits the previous
  tip's highlight) exactly like upstream `CallTipStart`, and
  `SCI_CALLTIPSETHLT` clamps an inverted range to `(start, start)`
  (upstream `SetHighlight`) instead of accepting a flashing range.
- AutoComplete engine behaviour (upstream `AutoComplete.cxx`):
  `SCI_AUTOCSETORDER` with `SC_ORDER_PERFORMSORT` really sorts the
  list (case-aware, shorter-first ties) while `SC_ORDER_CUSTOM`/
  `PRESORTED` keep the host's order; `SCI_AUTOCCSELECT` now follows
  the upstream select semantics — first match under the case rules,
  `SC_CASEINSENSITIVEBEHAVIOUR_RESPECTCASE` prefers an exact-case
  match, a no-match with autoHide (the default) cancels the list and
  emits `SCN_AUTOCCANCELLED`, and without autoHide the selection
  clears to -1 (`SCI_AUTOCCURRENT`) while the list stays shown.
- Search-anchor semantics fixed: `SCI_SEARCHNEXT`/`SCI_SEARCHPREV`
  now search from the anchor pinned by `SCI_SEARCHANCHOR` to the
  document end/start respectively (upstream `Editor::SearchText`),
  not from the caret — the anchor moves only when the host re-anchors,
  so repeated searches without `SCI_SEARCHANCHOR` keep finding the
  same match, exactly like upstream.
- Macro recording: `SCI_STARTRECORD`/`SCI_STOPRECORD` now emit real
  `SCN_MACRORECORD` (2009) steps through upstream's
  `Editor::NotifyMacroRecord` allow-list (111 messages, parsed from the
  upstream switch rather than hand-copied): editing, clipboard,
  movement, and the scroll-by-line commands record with their exact
  wParam/lParam; text-taking messages carry their string parameter
  (`AddText`/`AppendText` by length, `ReplaceSel`/`InsertText`
  NUL-terminated); `SCI_NEWLINE` is filtered and re-recorded as
  `SCI_REPLACESEL` with the line terminator, exactly like upstream's
  char-insert path; anything outside the list (display state like
  `SCI_SETXCARETPOLICY`) is dropped. Hosts drain steps via
  `Editor::take_macro_records()`.
- Character-based word edges: `SCI_ISRANGEWORD` now runs upstream's
  `Document::IsWordAt` — `IsWordStartAt`/`IsWordEndAt` word-edge
  checks over the four classes (word, space, new-line, punctuation),
  character-based through the same Unicode categories, with the
  document bounds acting as space. Punctuation runs are edges too
  (`a -- b` recognises `--`), digits and letters share the word class
  so `1д2` is one run exactly like `1a2`, and half of a multi-byte
  character is never a word.
- Unicode word classification: upstream's `CharacterCategoryMap.cxx`
  range table (4145 packed entries, Unicode 17 data) is extracted
  verbatim into `charcategorytables.rs` and searched with the exact
  upstream binary search in `charcategory.rs::categorise`. The
  `SCI_WORDSTARTPOSITION`/`SCI_WORDENDPOSITION` walk now advances one
  UTF-8 character at a time (upstream `CharacterBefore`/
  `CharacterAfter`) and classifies through the full upstream
  `Document::WordCharacterClass` mapping: letters, numbers, and
  combining marks are words (so CJK and Cyrillic runs select whole
  words and letters merge across scripts); separators, controls, and
  unassigned are space (NBSP breaks words); punctuation and symbols
  are punctuation (em dashes, brackets). ASCII keeps the caller's
  word-character table.
- Character-based word movement (upstream `Document::NextWordStart` /
  `NextWordEnd` / `WordPartLeft` / `WordPartRight` behind the
  `SCI_WORD*` movement commands, extend variants, and the word
  deletion commands): the caret walks whole UTF-8 characters and
  classifies each through `Document::WordCharacterClass` — ASCII
  through the host's `SCI_SETWORDCHARS`/`SETWHITESPACECHARS`/
  `SETPUNCTUATIONCHARS` byte classifier (so a custom whitespace
  byte is crossed like a space), multi-byte through the Unicode
  categories. NBSP therefore breaks movement runs, an em dash is a
  punctuation run of its own, and a Unicode line separator (Zl/Zp)
  is a new-line run exactly like `\r`/`\n` — a backward walk stops
  before a terminator and a forward `SCI_WORDRIGHTEND` stops at the
  next line's first word, never fusing terminator and spaces into
  one step. `WordPart` movement treats a non-ASCII run as one
  sub-word, and upstream's `IsWordPartSeparator` (word-class
  punctuation — `_` by default, plus any punctuation byte the host
  moved into the word class) is dispatched through the real
  classifier, so the separator-skip loop crosses it together with
  the adjacent run exactly like upstream.
- Unicode case conversion and folding: the `casetables.rs` data is
  generated from the Unicode Character Database (Unicode 17.0.0) by
  `scripts/extract_case_tables.py`, whose `--verify` mode proves the
  checked-in tables against the UCD files (55 symmetric ranges, 155
  singletons, 307 complex cases); the data drives `charcase.rs` —
  fold/upper/lower over UTF-8 with the classic conversion semantics
  (ß -> SS, µ folds to μ but lowercases to itself,
  Greek final sigma folds to σ, identities never grow bytes).
  `SCI_UPPERCASE`/`SCI_LOWERCASE` now convert the full Unicode range
  instead of ASCII only; the fix also repaired a real UTF-8 bug in the
  selection case-change path (the common prefix/suffix trim could cut a
  multi-byte character in half, silently dropping the edit — trims now
  land on character boundaries). Case-insensitive literal search folds
  through the same tables (upstream `CaseFolderUnicode`): `straße`
  matches pattern `STRASSE`, `µ` matches `μ`, Cyrillic and Greek ranges
  fold, and ASCII-only searches keep the fast byte path.
- Renderer-dependent surface (the last 12 upstream messages — coverage is
  now **819/819, complete**): the point-mapping family
  (`SCI_POSITIONFROMPOINT`, `...CLOSE`, `SCI_CHARPOSITIONFROMPOINT`,
  `...CLOSE`, `SCI_SELECTIONFROMPOINT`, `SCI_POINTX/YFROMPOSITION`)
  returns the documented no-window results (0, and -1 for the Close
  variants), `SCI_FORMATRANGE`/`FORMATRANGEFULL` parse the real
  `RangeToFormat` wire struct — two device pointers, two rectangles,
  the trailing character range, clamped to the document, returning the
  printed length; drawing is the host renderer's job — and the
  direct-access pointers (`SCI_GETDIRECTFUNCTION`, `GETDIRECTPOINTER`,
  `GETDIRECTSTATUSFUNCTION`) stay 0 behind the crate boundary. A new
  exhaustiveness test (`renderer_stubs::every_upstream_message_is_
  implemented`) parses the compatibility lock and fails if any of the
  819 upstream messages ever goes missing.
- Final state surface: `SCI_GETMODEVENTMASK` (the getter for the existing
  setter; the default is now upstream's `EventMaskAll` = 0x7FFFFF —
  pure storage, the drain still delivers everything),
  `SCI_SET/GETCARETLINEBACKALPHA` (`SC_ALPHA_NOALPHA` flips the
  caret-line layer to base exactly like upstream),
  `SCI_SET/GETCARETLINEVISIBLEALWAYS`, `SCI_GETLINEENDTYPESACTIVE`
  (reports the allowed set), `SCI_SET/GETCHARACTERCATEGORYOPTIMIZATION`,
  `SCI_SET/GETTABMINIMUMWIDTH`, `SCI_CHOOSECARETX` (view-owned sticky x
  — no-op), `SCI_CHANGELEXERSTATE` (nothing to restyle headless),
  `SCI_GETDOCPOINTER` (0 across the boundary), and `SCI_NULL` (2172) —
  the internal zero value was renamed `None0` so upstream's real Null
  message could take its number.
- Selection serialization: the upstream wire format (`R`/`L`/`T` mode
  prefix, `#main,` when the main index is non-zero, then
  `anchor[-caret]` pairs with `v<virtualspace>` suffixes) for both
  `SCI_GETSELECTIONSERIALIZED` and `SCI_SETSELECTIONSERIALIZED` — the
  parser reproduces upstream's `Selection(std::string_view)` exactly,
  including the malformed-input fallback to an empty selection, and the
  deserialized selection is truncated to the document *in place* so
  rectangle mode survives (a new `Selection::set_range_positions`
  keeps the mode where `set_ranges` would flatten it).
  `SCI_REPLACERECTANGULAR` (clear the selection, then insert the text
  as a rectangle: CRLF/CR/LF fragments distributed per line at the
  caret's column) and `SCI_REPLACETARGETMINIMAL` (the minimal-reuse
  replace contract; headless it performs the target replace) complete
  the editing surface.
- Lexer describe and sub-style surface: the 40xx block lands in the
  engine as real storage the Syntax instance reads and writes
  through the new `Editor::lex_state_mut()` accessor (there is no
  upstream `SCI_SETLEXERLANGUAGE` message — the language travels with
  the ILexer instance). Sub-styles (`SCI_ALLOCATESUBSTYLES` through
  `SCI_GETNAMEDSTYLES`) are a genuine allocation ledger: blocks start
  past the base styles at 128, are keyed by base style, refuse
  allocation without a lexer attached (exactly upstream's empty
  `LexState`), and map `GetStyleFromSubStyle`/`GetPrimaryStyleFromStyle`
  through to the base. The describe strings
  (`SCI_PROPERTYNAMES`/`PROPERTYTYPE`/`DESCRIBEPROPERTY`/
  `DESCRIBEKEYWORDSETS`, `SCI_NAME/TAGS/DESCRIPTIONOFSTYLE`) return the
  documented empty defaults without a lexer, `SCI_SETIDENTIFIERS`
  stores the block's words, and `SCI_SETILEXER` accepts-and-ignores
  (the C-ABI pointer stays behind the boundary).
- Call tips: the full `SCI_CALLTIP*` surface stored for the renderer —
  `SCI_CALLTIPSHOW` (activates and anchors at the position, taking the
  tip text), `SCI_CALLTIPCANCEL`/`CALLTIPACTIVE` (lifecycle),
  `SCI_CALLTIPPOSSTART`/`SETPOSSTART` (the anchor position),
  `SCI_CALLTIPSETHLT` (highlight range in the tip text), the three
  colour setters (`SETBACK`/`SETFORE`/`SETFOREHLT`), `SCI_CALLTIPUSESTYLE`
  (tab size), and `SCI_CALLTIPSETPOSITION` (above the line).
- Miscellaneous state: `SCI_SET/GETFOCUS`, `SCI_USEPOPUP`,
  `SCI_SET/GETCURSOR`, `SCI_SET/GETCONTROLCHARSYMBOL`,
  `SCI_SET/GETIMEINTERACTION`, `SCI_SET/GETPOSITIONCACHE`,
  `SCI_SET/GETACCESSIBILITY`, `SCI_SET/GETCOMMANDEVENTS` (on by
  default), `SCI_SET/GETUNDOSELECTIONHISTORY` (on by default),
  `SCI_SET/GETLAYOUTTHREADS` (1 default), `SCI_SET/GETSCALETECHNIQUE`,
  `SCI_GETFONTQUALITY`, `SCI_SCROLLVERTICAL` (top line move),
  `SCI_SUPPORTSFEATURE` (0 headless), `SCI_START/STOPRECORD` (recorder
  state), and the UTF-16 line character index:
  `SCI_GETLINECHARACTERINDEX` reports the UTF-16 index active,
  `SCI_LINEFROMINDEXPOSITION` / `SCI_INDEXPOSITIONFROMLINE` map
  between UTF-16 offsets and lines over the existing `count_utf16`
  machinery (type 0 delegates to byte positions), with
  allocate/release as documented no-ops (computed on demand).
- Tab stops, RGBA images, margins, scrollbars: per-line explicit tab
  stops (`SCI_CLEARTABSTOPS` / `SCI_ADDTABSTOP` / `SCI_GETNEXTTABSTOP`,
  a new `tabstops.rs` store that follows line shifts), the RGBA image
  plumbing (`SCI_RGBAIMAGESETWIDTH/HEIGHT/SCALE` as pending dimensions,
  `SCI_MARKERDEFINERGBAIMAGE` storing pixels + declared size on the
  marker, `SCI_REGISTERRGBAIMAGE` validated), `SCI_SET/GETMARGINLEFT` /
  `MARGINRIGHT` pixel padding, `SCI_SET/GETMARGINOPTIONS`,
  `SCI_SET/GET(H|V)SCROLLBAR` (on by default), `SCI_ADDSTYLEDTEXT`
  (upstream's alternating character/style byte format, inserting at the
  caret and styling the insert), `SCI_ALLOCATELINES` (line-start
  capacity), and the font-metric stubs `SCI_TEXTWIDTH`/`SCI_TEXTHEIGHT`
  and `SCI_LINESSPLIT` (no renderer).
- Indicator alphas and additional selection: `SCI_INDICSET/GETALPHA`
  and `INDICSET/GETOUTLINEALPHA` as real per-indicator attributes
  (opaque default), `SCI_SETADDITIONALSELFORE`/`SELBACK` and
  `SCI_SETADDITIONALCARETFORE` through the element store
  (`Element::SelectionAdditionalText/Back`, `CaretAdditional` = 41),
  `SCI_SET/GETADDITIONALSELALPHA` (default 256 = `SC_ALPHA_NOALPHA`),
  and the view-only find-indicator range messages
  `SCI_FINDINDICATORSHOW/FLASH/HIDE`.
- Style extras: `SCI_STYLESET/GETVISIBLE` and `CHANGEABLE` (both on by
  default), `SCI_STYLESET/GETSTRETCH` (`FontStretch` storage),
  `SCI_STYLESET/GETINVISIBLEREPRESENTATION` (per-style replacement text
  for hidden styles), and `SCI_STYLEGETCHARACTERSET`.
- Undo, target, and selection extras: `SCI_SETTARGETRANGE` +
  `SCI_GETTARGETTEXT` (BytesResult read of the target), `SCI_SETSELECTION`
  (caret + anchor in one), `SCI_CHANGESELECTIONMODE` (mode-only flip),
  `SCI_GETLINESELSTART/ENDPOSITION` (the selection portion clipped to a
  line, `-1` when none), `SCI_SEARCHANCHOR` (stored for the incremental
  search commands), `SCI_ADDUNDOACTION` (a real container step in the
  undo stack: undo consumes it without touching text; coalescable
  containers merge with the following redo), `SCI_SETXCARETPOLICY` /
  `SETYCARETPOLICY` / `SETVISIBLEPOLICY` (stored `(policy, slop)` pairs),
  `SCI_TOGGLECARETSTICKY`, `SCI_SET/GETMOVEEXTENDSSELECTION`,
  `SCI_SETLENGTHFORENCODE`, `SCI_GETGAPPOSITION` (doc end),
  `SCI_MARGINGETSTYLE` / `SCI_MARGINTEXTCLEARALL`, and the safe-engine
  pointer stubs (`SCI_GETCHARACTERPOINTER`/`GETRANGEPOINTER` return 0 —
  no raw pointers cross the boundary) plus
  `SCI_RELEASE/ALLOCATEEXTENDEDSTYLES` (style table has all 256 slots).
- Navigation and edit commands (35 messages): the page family
  (`SCI_PAGEUP/PAGEDOWN` + Extend/RectExtend/Stuttered variants — one
  line per step headless, `LinesToScroll` floors at 1),
  `SCI_DELETEBACK`/`DELETEBACKNOTLINE` (upstream `DelCharBack`: deletes
  the byte before the caret; the NotLine variant spares line breaks),
  `SCI_EDITTOGGLEOVERTYPE`, `SCI_CANCEL` (drops additional selections and
  unselects), `SCI_FORMFEED` (inserts `\x0c`), `SCI_LINECUT` /
  `SCI_LINECOPY` (the whole lines under the selection, terminators
  included), the display and wrap navigation families
  (`SCI_HOMEDISPLAY`, `SCI_LINEENDDISPLAY`, `SCI_VCHOMEDISPLAY`, and the
  `*WRAP` variants — document-line equivalents headless; VCHome keeps
  upstream's two-stage press from the indent to column 0),
  `SCI_SCROLLTOSTART`/`TOEND`, and the view no-ops
  `SCI_VERTICALCENTRECARET`, `SCI_MOVECARETINSIDEVIEW`, `SCI_GRABFOCUS`.
- Brace matching: `SCI_BRACEMATCH` (2353) / `SCI_BRACEMATCHNEXT` (2369)
  — a faithful port of upstream `Document::BraceMatch`: the depth walk
  moves in the direction implied by the brace itself, positions past the
  styled region match any style, styled positions must share the brace's
  style, all four pairs `()[]{}` plus `<>`, `BraceMatchNext` starts its
  walk exactly at `startPos`. Also `SCI_BRACEHIGHLIGHT` / `BADLIGHT`
  (stored positions for the renderer) and `SCI_BRACEHIGHLIGHTINDICATOR` /
  `BADLIGHTINDICATOR` (bounded by `INDICATOR_MAX`).
- Line visibility and display mapping: `SCI_SHOWLINES` / `SCI_HIDELINES`
  (upstream `SetVisible` — an inclusive range recorded independently of
  folds; showing also expands contracted ancestors like `EnsureVisible`),
  with `SCI_GETLINEVISIBLE` and `SCI_GETALLLINESVISIBLE` now consulting
  both fold contraction and direct hides. `SCI_VISIBLEFROMDOCLINE` /
  `SCI_DOCLINEFROMVISIBLE` map between document and display line
  (out-of-range display clamps to the last visible line), and
  `SCI_WRAPCOUNT` (headless: always 1).
- EOL annotations: a `EolAnnotations` per-line store (in `perline.rs`,
  same shape as standard annotations but independent state, exactly like
  upstream's separate `EOLAnnotation` arrays). `SCI_EOLANNOTATIONSETTEXT`
  (empty text removes the entry), `GETTEXT` (BytesResult), `SET/GETSTYLE`,
  `CLEARALL`, `SET/GETVISIBLE`, `SET/GETSTYLEOFFSET` — and the store is
  wired into the document's line-shift paths, so EOL annotations follow
  their line across inserts and deletes.
- Print parameters and hotspots: `SCI_SET/GETPRINTWRAPMODE` (upstream
  clamps to Word or None), `SCI_SET/GETHOTSPOTACTIVEUNDERLINE` and
  `HOTSPOTSINGLELINE` (both on by default), and the hotspot colours
  `SCI_SET/GETHOTSPOTACTIVEFORE`/`ACTIVEBACK` written through the element
  store (`Element::HotSpotActive`/`Back`, `use=0` resets).
- The lexer-interface surface (`lexer.rs`): the property bag and keyword
  lists the Syntax instance reads. `SCI_SETPROPERTY` (key and value
  NUL-separated in the input buffer), `SCI_GETPROPERTY`/
  `GETPROPERTYEXPANDED`, `SCI_GETPROPERTYINT` (trimmed parse with a
  default), `SCI_SETKEYWORDS` (word lists 0..=8, crate-API readable),
  `SCI_GETLEXER` (0 — no lexer attached in the pure engine),
  `SCI_COLOURISE` (no-op: styling is host-driven through
  StartStyling/SetStyling), and `SCI_GETLEXERLANGUAGE`.
- Line margin text: a new `margin_text.rs` per-line store implements
  `SCI_MARGINSETTEXT`/`MARGINGETTEXT` (`BytesResult` convention),
  `SCI_MARGINSETSTYLE`, `SCI_MARGINSETSTYLES`/`MARGINGETSTYLES` (one
  style byte per text byte), `SCI_MARGINSET/GETSTYLEOFFSET`, and
  `SCI_ANNOTATIONSET/GETSTYLEOFFSET`. The store is wired into the
  document's line-shift paths exactly like markers and annotations, so
  margin text follows its line across inserts and deletes.
- Document lifecycle and status: `SCI_SET/GETIDENTIFIER`,
  `SCI_SET/GETSTATUS` (`SC_STATUS_*` storage), `SCI_GETDOCUMENTOPTIONS`
  (0 — no special options), `SCI_ALLOCATE` (reserves line-start capacity
  for a size estimate), and the document family — this engine is
  single-document, so `SCI_CREATEDOCUMENT`/`SCI_CREATELOADER` return
  distinct increasing ids (the loader also pre-allocates capacity),
  `SCI_ADDREF/RELEASEDOCUMENT` count references, and
  `SCI_SETDOCPOINTER` is a documented no-op (hosts use document crates
  directly).
- Mouse state and multi-selection extras: `SCI_SET/GETMOUSEDWELLTIME`,
  `SCI_SET/GETMOUSEDOWNCAPTURES` (on by default),
  `SCI_SET/GETMOUSESELECTIONRECTANGULARSWITCH`, `SCI_SET/GETDRAGDROPENABLED`
  (on by default), `SCI_SET/GETADDITIONALCARETSBLINK` /
  `ADDITIONALCARETSVISIBLE` (on by default), `SCI_SELECTIONISRECTANGLE`
  (follows the active `SC_SEL_*` mode), and `SCI_DROPSELECTIONN` — drops
  one selection but never the last, with the main index clamped.
- Character classification (`charclass.rs`, a faithful port of upstream
  `CharClassify`): four per-byte classes (space/newLine/word/punctuation)
  with upstream defaults (`\r`/`\n` newLine, controls + space → space,
  bytes ≥ 0x80 + ASCII alphanumerics + `_` → word). `SCI_SETWORDCHARS`
  now REPLACES the word set like upstream (previously it unioned into a
  bool override); `SCI_SET/GETWHITESPACECHARS`,
  `SCI_SET/GETPUNCTUATIONCHARS`, `SCI_SETCHARSDEFAULT`. Word navigation,
  word-part moves, and `SCI_ISRANGEWORD` read the same table.
  Also `SCI_SET/GETEXTRAASCENT`/`EXTRADESCENT`, `SCI_SET/GETBIDIRECTIONAL`
  (stored — platform subclasses implement rendering), and
  `SCI_SET/GETFONTLOCALE` (`StringResult` convention).
- Scroll and position state: `SCI_SET/GETFIRSTVISIBLELINE`,
  `SCI_SET/GETXOFFSET`, `SCI_LINESCROLL` (moves the top line by lParam
  and the x offset by wParam, returns 1 like upstream),
  `SCI_LINESCROLLUP/DOWN`, `SCI_SET/GETSCROLLWIDTH` and its tracking
  flag, `SCI_SET/GETENDATLASTLINE` (default on), `SCI_SCROLLCARET` /
  `SCI_SCROLLRANGE` (no-ops headless), and `SCI_LINESONSCREEN` (0 — no
  rendering surface).
- Word-wrap state and fold-margin colours: the wrap layout family
  (`SCI_SET/GETWRAPMODE`, `WRAPINDENTMODE`, `WRAPSTARTINDENT` (default 4),
  `WRAPVISUALFLAGS`, `WRAPVISUALFLAGSLOCATION`) stored for the future
  renderer, and `SCI_SETFOLDMARGINCOLOUR`/`SETFOLDMARGINHICOLOUR` with the
  upstream `OptionalColour` convention (`use=0` resets).
- Styled text retrieval: `SCI_GETSTYLEDTEXT` (2015) /
  `SCI_GETSTYLEDTEXTFULL` (2778) with the upstream `Sci_TextRange` input
  layout and interleaved byte/style pair output terminated by a doubled
  NUL, returning the pair count like upstream `iPlace`;
  `SCI_GETSTYLEINDEXAT` (0 at or past the end), `SCI_SETSTYLINGEX`
  (applies a byte-per-position style buffer from the current styling
  position), and the line-end type storage (`SCI_SET/GETLINEENDTYPESALLOWED`
  stored; `SCI_GETLINEENDTYPESSUPPORTED` reports 0 — this UTF-8 engine
  supports no Unicode line-end conversions).
- Marker appearance extras and character representations: the marker
  table gains `SCI_MARKERSETBACKSELECTED`, the translucent colour setters
  (`SCI_MARKERSETFORE/BACK/BACKSELECTEDTRANSLUCENT`),
  `SCI_MARKERSETSTROKEWIDTH`, `SCI_MARKERSETALPHA` (`SC_ALPHA_NOALPHA`
  resets to opaque + base layer), `SCI_MARKERGET/SETLAYER`,
  `SCI_MARKERDEFINEPIXMAP` (XPM bytes), and `SCI_MARKERENABLEHIGHLIGHT`
  (applies to every marker like upstream). Indicators gain
  `SCI_INDICSET/GETSTROKEWIDTH` (default 100 = 1px). A new
  `representation.rs` implements the `SCI_SETREPRESENTATION` family over
  a keyed map: `SCI_SET/GETREPRESENTATION` (both strings travel in the
  input buffer separated by a NUL, `StringResult` convention for the
  getter), `SCI_CLEARREPRESENTATION`, `SCI_CLEARALLREPRESENTATIONS`,
  `SCI_SET/GETREPRESENTATIONAPPEARANCE` (unset reports 0), and
  `SCI_SET/GETREPRESENTATIONCOLOUR` (unset reports -1). Also removed two
  invented `SCI_SET/GETCARETBLINK` messages that upstream does not
  define (their numbers belong to the representation messages).
- Autocomplete options: `SCI_AUTOCSETSTYLE` (default `STYLE_DEFAULT`
  33) /`GETSTYLE`, `SCI_AUTOCSET/GETOPTIONS` (`SC_AUTOC_*` bits),
  `SCI_AUTOCSET/GETDROPRESTOFWORD`, `SCI_REGISTERIMAGE` (XPM bytes by
  name) and `SCI_CLEARREGISTEREDIMAGES`, `SCI_AUTOCSET/GETTYPESEPARATOR`
  (default `'?'`), `SCI_AUTOCSET/GETMAXWIDTH` (0 automatic),
  `SCI_AUTOCSET/GETMAXHEIGHT` (default 5), `SCI_AUTOCSET/GETIMAGESCALE`
  (percent, default 100), `SCI_AUTOCSET/GETMULTI` (`SC_MULTIAUTO_*`), and
  `SCI_AUTOCSET/GETCASEINSENSITIVEBEHAVIOUR`.
- Whitespace, view flags, and zoom: `SCI_SET/GETVIEWWS` (`WhiteSpace`
  modes), `SCI_SETWHITESPACEFORE`/`BACK` (element store, `use=0` resets),
  `SCI_SET/GETWHITESPACESIZE`, `SCI_SET/GETVIEWEOL`,
  `SCI_SET/GETBUFFEREDDRAW`, `SCI_ZOOMIN`/`ZOOMOUT` (upstream bounds:
  the commands move only within +60/-10; `SCI_SETZOOM` is unclamped),
  `SCI_SET/GETINDENTATIONGUIDES`, `SCI_SET/GETHIGHLIGHTGUIDE`, the print
  parameters (`SCI_SETPRINTMAGNIFICATION`/`PRINTCOLOURMODE`),
  `SCI_SET/GETLAYOUTCACHE`, `SCI_SET/GETTECHNOLOGY` (stored, no render
  side effect, like upstream's default), `SCI_SET/GETPHASESDRAW`, and
  `SCI_SETFONTQUALITY`. Includes a compatibility fix:
  `SCI_SETMODEVENTMASK` is 2359 (previously misnumbered 2373, which is
  `SCI_SETZOOM`).
- Caret and selection appearance (upstream `ViewStyle` fields): the
  element-colour store (`element.rs`, upstream `ViewStyle::elementColours`)
  with `SCI_SET/GET/RESETELEMENTCOLOUR`, `SCI_GETELEMENTISSET`,
  `SCI_GETELEMENTALLOWSTRANSLUCENT`, `SCI_GETELEMENTBASECOLOUR`, keyed by
  the exact `Element` wire numbers; the legacy colour setters write the
  same entries (`SCI_SETSELFORE`/`SETSELBACK` set or reset the main and
  additional selection elements, `SCI_SETCARETFORE`); `SCI_GET/SETSELALPHA`
  (default `SC_ALPHA_NOALPHA`), `SCI_GET/SETSELEOLFILLED`, `SCI_GET/
  SETCARETFORE`, `SCI_GET/SETCARETPERIOD` (default 500 ms, 0 off),
  `SCI_GET/SETCARETLINEVISIBLE`, `SCI_GET/SETCARETLINEBACK`, `SCI_GET/
  SETCARETLINEFRAME`, `SCI_GET/SETSELECTIONLAYER` and `CARETLINELAYER`
  (`Layer` values), `SCI_GET/SETCARETLINEHIGHLIGHTSUBLINE`, `SCI_GET/
  SETCARETSTICKY` (clamped to `CaretSticky::WhiteSpace`), `SCI_GET/
  SETCARETWIDTH` (clamped 0..20), `SCI_GET/SETCARETSTYLE` (invalid
  combinations fall back to the line caret), `SCI_GET/SETCARETBLINK`, and
  `SCI_SETEMPTYSELECTION` (one empty range at the position, clamped).
- The key-to-command map (`keymap.rs`): `SCI_ASSIGNCMDKEY` (2070) /
  `SCI_CLEARCMDKEY` (2071) / `SCI_CLEARALLCMDKEYS` (2072) with the upstream
  wParam encoding (`key = wParam & 0xFFFF`, `modifiers = wParam >> 16`),
  overwrites on re-assignment, clearing by assigning `Message::Null`, and a
  deterministic `BTreeMap` store exposed through the crate API for hosts
  that route keyboard input.
- The undo-actions inspection API (upstream `UndoHistory`): a new
  `Step::Container` variant models `SCI_PUSHUNDOACTIONTYPE` host markers
  (type bits `0xFF`, coalesce bit `0x100`) with `SCI_CHANGELASTUNDOACTIONTEXT`
  text attachment; action-space is flattened so `BeginUndoAction` group
  members count individually. `SCI_GETUNDOSEQUENCE` (open group depth),
  `SCI_GETUNDOACTIONS`, `SCI_GETUNDOACTIONTYPE` (insert/remove/container,
  deletes report `remove | coalesceFlag` like upstream's stored
  `mayCoalesce`), `SCI_GETUNDOACTIONPOSITION`, `SCI_GETUNDOACTIONTEXT`
  (`BytesResult` convention: empty output buffer returns the length), the
  `SCI_SET/GETUNDOSAVEPOINT`, `SCI_SET/GETUNDODETACH`,
  `SCI_SET/GETUNDOTENTATIVE` markers (`-1` clears), and
  `SCI_SET/GETUNDOCURRENT` — rewinding moves the history cursor without
  dropping recorded actions, leaving them redoable like upstream
  `UndoHistory::SetCurrent`. Container actions carry no text: undo and redo
  step through them as boundaries.
- Style, margin, and marker definition tables (`styletable.rs`): the
  `SCI_STYLESET*`/`SCI_STYLEGET*` family over a 256-entry table (fore/back,
  bold driving `SC_WEIGHT_*`, italic, fractional sizes with
  `SC_FONT_SIZE_MULTIPLIER`, font names via the `StringResult` convention,
  EOL-filled, underline, `SC_CASE_*`, character set, hotspot,
  check-monospaced), `SCI_STYLECLEARALL` (copies the default style
  everywhere) and `SCI_STYLERESETDEFAULT`, `SCI_MARKERDEFINE`/
  `SCI_MARKERSETFORE`/`SCI_MARKERSETBACK`/`SCI_MARKERSYMBOLDEFINED` over 32
  marker definitions, and the full `SCI_SETMARGIN*N`/`SCI_GETMARGIN*N`
  family plus `SCI_SETMARGINS`/`SCI_GETMARGINS` over the five-margin table.
- Clipboard commands with an engine-side clipboard store (the host bridges
  it to the OS clipboard): `SCI_COPY`/`SCI_PASTE`/`SCI_CUT`/`SCI_CLEAR`,
  `SCI_COPYRANGE`, `SCI_COPYTEXT` (exactly `wParam` bytes), `SCI_CANPASTE`,
  `SCI_COPYALLOWLINE`/`SCI_CUTALLOWLINE` (an empty selection takes the
  caret's whole line including its terminator), `SCI_SETPASTECONVERTENDINGS`
  (default on: every line terminator in the pasted text is rewritten to the
  document's EOL mode), and `SCI_SETCOPYSEPARATOR`/`GETCOPYSEPARATOR`.
- Indentation and editing commands: `SCI_GETCOLUMN` (tab-stop arithmetic),
  `SCI_GETLINEINDENTATION`/`SETLINEINDENTATION`/`GETLINEINDENTPOSITION`
  (upstream `Document::` indentation semantics with
  `CreateIndentation`-style tab/space generation), `SCI_SETINDENT` (0 means
  the tab size), `SCI_SETUSETABS`, `SCI_SETTABINDENTS`,
  `SCI_SETBACKSPACEUNINDENTS`, `SCI_TAB`/`SCI_BACKTAB` (upstream
  `Editor::Indent`: a caret inside the indent shifts the line one step when
  `tabIndents` is set, otherwise a tab byte or spaces to the next tab stop;
  multi-line selections indent every covered line), `SCI_LINEINDENT` /
  `SCI_LINEDEDENT`, `SCI_NEWLINE` (clears the selection, inserts the line
  terminator), `SCI_WORDSTARTPOSITION`/`SCI_WORDENDPOSITION` (upstream
  `ExtendWordSelect`, byte-level two-class approximation),
  `SCI_FINDCOLUMN`, the edge line state (`SCI_SETEDGECOLUMN`/`MODE`/
  `COLOUR` and `SCI_GETMULTIEDGECOLUMN`, with `SCI_MULTIEDGEADDLINE` now
  storing upstream's line/column parameter order), and
  `SCI_GETBACKSPACEUNINDENTS`.
- Struct-based messages via a little-endian wire format (`structs.rs`,
  documented as the transcodable upstream C layout): `SCI_GETTEXTRANGE`
  (2162) / `SCI_GETTEXTRANGEFULL` (2039) copy `[cpMin, cpMax)` text to the
  output buffer (with the `cpMax == -1` document-end sentinel and
  out-of-order ranges returning 0), and `SCI_FINDTEXT` (2150) /
  `SCI_FINDTEXTFULL` (2196) search an explicit range — forward for
  `cpMin <= cpMax`, backward otherwise, regexes in both directions —
  writing the match range to output and leaving the target untouched.
- Notifications: `SCN_MODIFIED`-shaped events queued for the host —
  before-insert / before-delete notices, insert / delete text with line
  counts and the changed text, `StartAction` on new undo steps,
  `Undo` / `Redo` / `MultiStepUndoRedo` / `LastStepInUndoRedo` /
  `MultilineUndoRedo` during undo and redo, `ChangeMarker`, `ChangeFold`,
  `ChangeLineState`.

**Known differences from upstream** (documented choices):

- `SCI_GETLINEVISIBLE` is computed from fold levels and expansion state on the
  document side; the upstream view adds display options this engine does not
  have.
- Regex search runs on the approved `fancy-regex` engine: backreferences
  and look-around are supported, and matching is leftmost-first.
  `SCFIND_POSIX` and `SCFIND_CXX11REGEX` are accepted and select the same
  syntax (they do not switch bracket-escaping or leftmost-longest
  semantics).
- Case-insensitive literal search folds the full Unicode case fold
  (length-changing mappings included, so `straße` matches `STRASSE` and
  `µ` matches `μ`); regex search folds Unicode case per the engine's
  simple folding, which preserves diacritics.

**Not present here** (either host/frontend work by design, or genuinely
unimplemented): rendering, scrolling, and display (the engine stores view
state such as zoom level and scroll width but draws nothing — annotation,
indicator, and margin drawing belong to the host), lexer implementations
(lexical analysis lives in Syntax), and legacy DBCS code pages (documents
are UTF-8; convert legacy encodings before loading, see EncodeDetect). The
message surface beyond the inventory above holds storage or stub arms —
do not send undocumented messages expecting behaviour.

## Design

- **Message compatibility.** Message numbers follow the widely documented
  editing-component message interface (for example `SCI_GETTEXT = 2182`)
  so existing host code ports without changes. A compatibility test locks
  every implemented number in place.
- **Safe Rust.** The workspace forbids `unsafe`. A future C-ABI adapter crate will
  isolate the unavoidable boundary code.
- **Storage.** The document keeps text bytes and style bytes in parallel
  gap buffers with a maintained line-start index — the storage layout the
  classic editing-component message interface is shaped around, in
  platform-independent form.
- **Text correctness.** Documents are UTF-8 (code page 65001). Edits are rejected
  at non-character boundaries; invalid UTF-8 is never stored or silently replaced.
  LF, CRLF, and CR line endings are preserved and convertible on request.

## Build

Rust 1.85 or newer (edition 2024).

```sh
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

See [BUILD.md](BUILD.md) for details.

## Contributing

Development happens on `develop`; pull requests should target it. Read
[AGENTS.md](AGENTS.md) before making changes.

## Project relationship

Edit is an independent first-party engine. The `SCI_*` message numbers and
`SCFIND_*` flag values it dispatches follow the widely documented
editing-component message interface so existing host code can be ported
straight over; this repository is affiliated with no other project and
contains no third-party engine source code.

## License

Original code is licensed under your choice of
[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The provenance
record is [PROVENANCE.md](PROVENANCE.md).
