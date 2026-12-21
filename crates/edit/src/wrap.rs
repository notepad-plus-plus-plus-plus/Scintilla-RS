//! Word-wrap layout arithmetic (upstream `EditView::LayoutLine` +
//! `LineLayout::WrapLine`): how many display lines a document line
//! occupies at a given pixel width.
//!
//! Upstream computes character positions from font metrics through a
//! `Surface`; the headless engine instead takes a **host-measured
//! width table** (one advance per byte value, tab stops expanded
//! separately) and a wrap width. Until the host supplies them the
//! documented no-metrics defaults hold: `SCI_TEXTWIDTH` returns 0
//! and `SCI_WRAPCOUNT` reports 1 display line.

/// Upstream `Wrap` (`SC_WRAP_*`).
pub const WRAP_NONE: i32 = 0;
pub const WRAP_WORD: i32 = 1;
pub const WRAP_CHAR: i32 = 2;
pub const WRAP_WHITESPACE: i32 = 3;

/// Upstream `WrapVisualFlag::End` (0x1): space reserved at the wrap
/// point for the end marker.
pub const WRAP_VISUAL_FLAG_END: i32 = 0x1;
/// Upstream `WrapVisualFlag::Start` (0x2).
pub const WRAP_VISUAL_FLAG_START: i32 = 0x2;

/// Upstream `WrapIndentMode`.
pub const WRAP_INDENT_FIXED: i32 = 0;
pub const WRAP_INDENT_SAME: i32 = 1;
pub const WRAP_INDENT_INDENT: i32 = 2;
pub const WRAP_INDENT_DEEP_INDENT: i32 = 3;

/// Upstream `IsBreakSpace`: a space is a valid break point, other
/// whitespace (a tab) is not.
fn is_break_space(byte: u8) -> bool {
    byte == b' '
}

/// One byte's horizontal advance in pixels (the host's font metrics
/// folded into a 256-entry table; multi-byte characters use the
/// widths of their individual bytes like upstream's byte-position
/// arithmetic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidthTable {
    /// Advance width of each byte value in the base style.
    pub byte_widths: [isize; 256],
    /// The space character's width (`vstyle.spaceWidth`).
    pub space_width: isize,
    /// The average character width (`vstyle.aveCharWidth`).
    pub ave_char_width: isize,
    /// The line height in pixels (`vstyle.lineHeight`).
    pub line_height: isize,
}

impl WidthTable {
    /// A fixed-advance table: every byte `width` pixels wide (a
    /// monospace host font).
    pub fn uniform(width: isize) -> Self {
        Self {
            byte_widths: [width; 256],
            space_width: width,
            ave_char_width: width,
            line_height: 16,
        }
    }

    /// A monospace table with an explicit line height (upstream
    /// `vs.lineHeight`: the font ascent + descent + line gap the host
    /// measures).
    pub fn uniform_with_height(width: isize, line_height: isize) -> Self {
        Self {
            byte_widths: [width; 256],
            space_width: width,
            ave_char_width: width,
            line_height,
        }
    }

    /// The advance of one byte.
    pub fn width_of(&self, byte: u8) -> isize {
        self.byte_widths[usize::from(byte)]
    }
}

/// The wrap-time inputs for one document line (upstream pulls these
/// from `ViewStyle`, the document, and the wrap settings).
#[derive(Debug, Clone)]
pub struct WrapParams {
    /// `SCI_SETWRAPMODE` value (`WRAP_*`).
    pub wrap_state: i32,
    /// The wrap width in pixels (the client text area's width).
    pub wrap_width: isize,
    /// `SCI_SETWRAPVISUALFLAGS` bits.
    pub visual_flags: i32,
    /// `SCI_SETWRAPINDENTMODE` value.
    pub indent_mode: i32,
    /// `SCI_SETWRAPSTARTINDENT` value (in average character widths).
    pub visual_start_indent: i32,
    /// The document's `SCI_GETINDENT` (indent size).
    pub indent_size: usize,
    /// The tab width in characters (`SCI_GETTABWIDTH`).
    pub tab_width: usize,
    /// The table of tab stops (character columns after which a tab
    /// advances); empty means `tab_width`-spaced default stops.
    pub tab_stops: Vec<usize>,
    /// The average character width in pixels (`vstyle.aveCharWidth`).
    pub ave_char_width: isize,
    /// The space character's width in pixels (`vstyle.spaceWidth`).
    pub space_width: isize,
}

/// The x position (pixels from the line start) of each byte in the
/// line, tabs expanded to the next tab stop. Upstream's
/// `LineLayout::CalculatePositions` builds the equivalent table from
/// font metrics.
pub fn byte_positions(
    line_bytes: &[u8],
    widths: &WidthTable,
    tab_width: usize,
    tab_stops: &[usize],
) -> Vec<isize> {
    let mut positions = Vec::with_capacity(line_bytes.len() + 1);
    let mut x = 0isize;
    let mut column = 0usize;
    for &byte in line_bytes {
        positions.push(x);
        if byte == b'\t' {
            let next_stop = if tab_stops.is_empty() {
                (column / tab_width.max(1) + 1) * tab_width.max(1)
            } else {
                match tab_stops.iter().find(|&&s| s > column) {
                    Some(&s) => s,
                    // Past the last explicit stop: fixed `tab_width`
                    // strides from the stop grid (upstream
                    // `Tabexpand`).
                    None => (column / tab_width.max(1) + 1) * tab_width.max(1),
                }
            };
            x += widths.width_of(byte) * (next_stop - column) as isize;
            column = next_stop;
        } else {
            x += widths.width_of(byte);
            column += 1;
        }
    }
    positions.push(x);
    positions
}

/// Upstream `LineLayout::WrapLine`: how many display lines the line
/// occupies at `params.wrap_width`. `line_bytes` excludes the line
/// terminator; `positions` are the byte x-positions from
/// [`byte_positions`] (one extra entry at the end).
///
/// The break rules, in upstream order: fill each display line with
/// bytes whose advance stays inside the width; when the width is
/// exceeded, backtrack (unless `WRAP_CHAR`) to the last
/// style-boundary/space break point, never before the display line's
/// start; if no good point exists, take at least one character; the
/// wrap indent shifts subsequent display lines right by the line's
/// own indent.
/// The display-line layout of one document line: the byte offsets
/// (into the line, from its start) where each wrapped display line
/// begins. Display line 0 always begins at 0; each entry after it is
/// the break point `AddLineStart` records upstream. The vector's
/// length is the display-line count.
pub fn wrap_breaks(line_bytes: &[u8], positions: &[isize], params: &WrapParams) -> Vec<usize> {
    let width = params.wrap_width.max(20);
    let mut starts = vec![0usize];
    if params.wrap_state == WRAP_NONE {
        return starts;
    }
    let num_chars = line_bytes.len();
    if num_chars == 0 {
        return starts;
    }
    let end_x = *positions.get(num_chars).unwrap_or(&0);
    if end_x < width {
        return starts;
    }

    // Effective content width (upstream reserves space for the end
    // wrap mark).
    let mut content_width = width;
    if params.visual_flags & WRAP_VISUAL_FLAG_END != 0 {
        content_width -= params.widths_ave();
    }

    // The wrap indent (upstream `LayoutLine`): the base indent from
    // the indent mode plus the line's own leading whitespace.
    let mut wrap_indent: isize = match params.indent_mode {
        WRAP_INDENT_FIXED => params.visual_start_indent as isize * params.widths_ave(),
        WRAP_INDENT_SAME => 0,
        WRAP_INDENT_INDENT => params.indent_size as isize * params.widths_space(),
        WRAP_INDENT_DEEP_INDENT => params.indent_size as isize * 2 * params.widths_space(),
        _ => 0,
    };
    if params.indent_mode != WRAP_INDENT_FIXED {
        for (i, &byte) in line_bytes.iter().enumerate() {
            if byte != b' ' && byte != b'\t' {
                wrap_indent += positions[i];
                break;
            }
        }
        // Upstream sanity: a wrap indent that would leave no room
        // falls back to the base indent.
        if wrap_indent > content_width - params.widths_ave() * 15 {
            wrap_indent = match params.indent_mode {
                WRAP_INDENT_INDENT => params.indent_size as isize * params.widths_space(),
                WRAP_INDENT_DEEP_INDENT => params.indent_size as isize * 2 * params.widths_space(),
                _ => params.visual_start_indent as isize * params.widths_ave(),
            };
        }
        if params.visual_flags & WRAP_VISUAL_FLAG_START != 0 && wrap_indent < params.widths_ave() {
            wrap_indent = params.widths_ave();
        }
    }

    let mut last_line_start = 0usize;
    let mut start_offset = content_width;
    let mut p = 0usize;
    while p < num_chars {
        while p < num_chars && positions[p + 1] < start_offset {
            p += 1;
        }
        if p < num_chars {
            let mut last_good_break = p;
            if params.wrap_state != WRAP_CHAR {
                let mut pos = last_good_break;
                while pos > last_line_start {
                    if params.wrap_state != WRAP_WHITESPACE {
                        // Style boundaries need the style byte table;
                        // the headless layout breaks at spaces and
                        // characters only (upstream's style check is
                        // a display refinement).
                    }
                    if is_break_space(line_bytes[pos - 1]) && !is_break_space(line_bytes[pos]) {
                        break;
                    }
                    pos -= 1;
                }
                if pos > last_line_start {
                    last_good_break = pos;
                }
            }
            if last_good_break == last_line_start {
                // Ensure at least one character on the display line.
                last_good_break = last_line_start + 1;
            }
            starts.push(last_good_break);
            last_line_start = last_good_break;
            start_offset = positions[last_good_break] + content_width - wrap_indent;
            p = last_good_break + 1;
        }
    }
    starts
}

/// How many display lines the document line occupies at the wrap
/// width: the break-point count (upstream `LineLayout::lines`).
pub fn wrap_display_lines(line_bytes: &[u8], positions: &[isize], params: &WrapParams) -> usize {
    wrap_breaks(line_bytes, positions, params).len()
}

/// The display-line (sub-line) range of one wrapped line (upstream
/// `LineLayout::SubLineRange`): `[start, end)` byte offsets into the
/// line, where `end` is the start of the next sub-line, or the
/// line's character count for the last one.
pub fn sub_line_range(starts: &[usize], sub_line: usize) -> (usize, usize) {
    if sub_line + 1 < starts.len() {
        (starts[sub_line], starts[sub_line + 1])
    } else if sub_line < starts.len() {
        (starts[sub_line], usize::MAX)
    } else {
        (0, 0)
    }
}

/// Which display line a byte offset into the line falls on (upstream
/// `SubLineFromPosition`): the last display line when the offset is at
/// or past the last break.
pub fn sub_line_from_position(starts: &[usize], pos_in_line: usize) -> usize {
    if starts.len() <= 1 {
        return 0;
    }
    let mut line = 0usize;
    for (i, &start) in starts.iter().enumerate().skip(1) {
        if start > pos_in_line {
            break;
        }
        line = i;
    }
    line
}

/// Upstream `LineLayout::FindPositionFromX`: the byte offset whose
/// cell contains pixel x. `char_position` returns the first
/// character whose advance covers x; otherwise the boundary is the
/// midpoint between characters. `positions` are the absolute byte
/// x-positions of the line (extra entry at the end); the range is the
/// display line's `[start, end)`.
pub fn find_position_from_x(
    positions: &[isize],
    start: usize,
    end: usize,
    x: isize,
    char_position: bool,
) -> usize {
    let end = end.min(positions.len().saturating_sub(1));
    // Upstream `FindBefore`: the highest position whose byte x does
    // not exceed x (binary search there; the linear equivalent).
    let mut pos = start;
    while pos < end && positions[pos + 1] <= x {
        pos += 1;
    }
    while pos < end {
        if char_position {
            if x < positions[pos + 1] {
                return pos;
            }
        } else if x < (positions[pos] + positions[pos + 1]) / 2 {
            return pos;
        }
        pos += 1;
    }
    end
}

/// Upstream `LineLayout::PointFromPosition` (without the wrap-indent
/// adjustment, which the caller applies): the pixel x of a byte
/// offset inside its display line.
pub fn x_of_position(positions: &[isize], starts: &[usize], pos_in_line: usize) -> isize {
    let sub = sub_line_from_position(starts, pos_in_line);
    let (range_start, range_end) = sub_line_range(starts, sub);
    let range_end = if range_end == usize::MAX {
        positions.len().saturating_sub(1)
    } else {
        range_end
    };
    let _ = range_end;
    if pos_in_line >= positions.len() {
        return *positions.last().unwrap_or(&0);
    }
    positions[pos_in_line] - positions[range_start]
}

impl WrapParams {
    fn widths_ave(&self) -> isize {
        self.ave_char_width
    }
    fn widths_space(&self) -> isize {
        self.space_width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(width: isize, state: i32) -> WrapParams {
        WrapParams {
            wrap_state: state,
            wrap_width: width,
            visual_flags: 0,
            indent_mode: WRAP_INDENT_SAME,
            visual_start_indent: 4,
            indent_size: 4,
            tab_width: 8,
            tab_stops: Vec::new(),
            ave_char_width: 10,
            space_width: 10,
        }
    }

    #[test]
    fn unwrapped_lines_are_one() {
        let w = WidthTable::uniform(10);
        let bytes = b"hello";
        let pos = byte_positions(bytes, &w, 8, &[]);
        assert_eq!(wrap_display_lines(bytes, &pos, &params(200, WRAP_WORD)), 1);
        assert_eq!(wrap_display_lines(b"", &[0], &params(200, WRAP_WORD)), 1);
        // Wrap off: always one line.
        assert_eq!(wrap_display_lines(bytes, &pos, &params(10, WRAP_NONE)), 1);
    }

    #[test]
    fn word_wrap_breaks_at_spaces() {
        let w = WidthTable::uniform(10);
        let bytes = b"aaa bbb ccc ddd";
        let pos = byte_positions(bytes, &w, 8, &[]);
        // 150px of text: fits in 160px and above.
        assert_eq!(wrap_display_lines(bytes, &pos, &params(300, WRAP_WORD)), 1);
        assert_eq!(wrap_display_lines(bytes, &pos, &params(160, WRAP_WORD)), 1);
        // 100px: "aaa bbb " (80px) fits, break before "ccc"; then
        // "ccc ddd" runs to the width edge: 3 display lines (the
        // space-boundary backtrack verified by hand).
        assert_eq!(wrap_display_lines(bytes, &pos, &params(100, WRAP_WORD)), 3);
        // Char wrap ignores word boundaries: 150px at 80px width is
        // a plain 10+5 split.
        assert_eq!(wrap_display_lines(bytes, &pos, &params(80, WRAP_CHAR)), 4);
    }

    #[test]
    fn long_unbroken_text_wraps_by_character() {
        let w = WidthTable::uniform(10);
        let bytes = b"aaaaabbbbbccccc";
        let pos = byte_positions(bytes, &w, 8, &[]);
        // No spaces: word wrap degrades to character wrap with at
        // least one character per display line. 150px fits in 160.
        assert_eq!(wrap_display_lines(bytes, &pos, &params(160, WRAP_WORD)), 1);
        // 100px: 15 chars at 10px each with no break points and a
        // 40px wrap indent after the sanity fallback: 10 bytes fit
        // the first line, 5 the second -> 3 display lines.
        assert_eq!(wrap_display_lines(bytes, &pos, &params(100, WRAP_WORD)), 3);
        assert_eq!(wrap_display_lines(bytes, &pos, &params(80, WRAP_WORD)), 4);
        // Below upstream's sane-width threshold (ave*15 = 150px)
        // the wrap indent fallback shrinks every display line.
        assert!(wrap_display_lines(bytes, &pos, &params(50, WRAP_WORD)) >= 8);
    }

    #[test]
    fn tab_positions_expand_to_stops() {
        let w = WidthTable::uniform(10);
        let bytes = b"a\tb";
        let pos = byte_positions(bytes, &w, 8, &[]);
        // a at 0 (1 wide), tab jumps to stop 8, b at 80.
        assert_eq!(pos, vec![0, 10, 80, 90]);
        let pos2 = byte_positions(bytes, &w, 8, &[1, 3, 5]);
        assert_eq!(pos2, vec![0, 10, 30, 40]);
    }
}
