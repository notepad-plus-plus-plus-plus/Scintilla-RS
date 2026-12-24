//! Multiple selections (upstream `Selection.cxx` / `Selection.h`).
//!
//! A [`Selection`] holds one or more [`SelectionRange`]s with one marked as
//! the main range. Ranges store raw caret/anchor positions; virtual space is
//! not modelled (always zero). Edits move every range with the upstream
//! `MoveForInsertDelete` rule: the start side of a range moves with an
//! insertion at its own position (preserving the selected length), and a
//! deletion clamps positions that fall inside the deleted span.

/// One selection: an anchor and a caret (upstream `SelectionRange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionRange {
    pub anchor: usize,
    pub caret: usize,
    /// Virtual-space columns past the line end for the anchor and caret
    /// (upstream `SelectionPosition::VirtualSpace`); zero unless virtual
    /// space is enabled.
    pub vs_anchor: usize,
    pub vs_caret: usize,
}

impl SelectionRange {
    pub fn new(anchor: usize, caret: usize) -> Self {
        Self {
            anchor,
            caret,
            vs_anchor: 0,
            vs_caret: 0,
        }
    }

    /// A range carrying virtual-space offsets.
    pub fn with_vs(anchor: usize, caret: usize, vs_anchor: usize, vs_caret: usize) -> Self {
        Self {
            anchor,
            caret,
            vs_anchor,
            vs_caret,
        }
    }

    /// The lower of anchor and caret.
    pub fn start(&self) -> usize {
        self.anchor.min(self.caret)
    }

    /// The higher of anchor and caret.
    pub fn end(&self) -> usize {
        self.anchor.max(self.caret)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.caret
    }

    pub fn reset(&mut self) {
        self.anchor = 0;
        self.caret = 0;
    }

    /// Upstream `MoveForInsertDelete`: each end's `moveForEqual` flag is
    /// true only when that end is strictly the selection start, so an
    /// insertion at the start of a selection moves both ends and an
    /// insertion at a collapsed range moves neither; a position inside a
    /// deletion clamps to the deletion start.
    pub fn move_for_insert_delete(&mut self, insertion: bool, start_change: usize, length: usize) {
        // Upstream `SelectionRange::MoveForInsertDelete`: the flags are
        // computed per end from strict comparisons, so a tie (a collapsed
        // range) moves neither end.
        let caret_is_start = self.caret < self.anchor;
        let anchor_is_start = self.anchor < self.caret;
        move_position(
            &mut self.caret,
            insertion,
            start_change,
            length,
            caret_is_start,
        );
        move_position(
            &mut self.anchor,
            insertion,
            start_change,
            length,
            anchor_is_start,
        );
        // Virtual space rides along with its position; an edit clears it.
        if insertion {
            self.vs_caret = 0;
            self.vs_anchor = 0;
        }
    }
}

/// Upstream `SelectionPosition::MoveForInsertDelete`.
fn move_position(
    position: &mut usize,
    insertion: bool,
    start_change: usize,
    length: usize,
    is_start: bool,
) {
    if insertion {
        if *position > start_change || (is_start && *position == start_change) {
            *position += length;
        }
    } else if *position > start_change {
        if *position < start_change + length {
            *position = start_change;
        } else {
            *position -= length;
        }
    }
}

/// Selection types (upstream `Selection::SelTypes` / `SC_SEL_*`).
pub const SEL_STREAM: i32 = 0;
pub const SEL_RECTANGLE: i32 = 1;
pub const SEL_LINES: i32 = 2;
pub const SEL_THIN: i32 = 3;

/// All selections with the main one marked (upstream `Selection`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    ranges: Vec<SelectionRange>,
    main: usize,
    /// `SC_SEL_*` mode; rectangles keep their base range separately and
    /// materialize one range per line when read (upstream
    /// `Selection::SelTypes::rectangle`).
    mode: i32,
    /// The rectangle's anchor/caret corners while `mode` is rectangle.
    rect_base: SelectionRange,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            ranges: vec![SelectionRange::new(0, 0)],
            main: 0,
            mode: SEL_STREAM,
            rect_base: SelectionRange::new(0, 0),
        }
    }
}

impl Selection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count(&self) -> usize {
        self.ranges.len()
    }

    /// Sets the virtual-space offsets of one stored range (stream mode).
    /// Writes one range's positions in place (upstream `SetRange` for
    /// index n), preserving the mode.
    pub fn set_range_positions(&mut self, index: usize, anchor: usize, caret: usize) {
        if let Some(range) = self.ranges.get_mut(index) {
            range.anchor = anchor;
            range.caret = caret;
        }
    }

    pub fn set_range_vs(&mut self, index: usize, vs_anchor: usize, vs_caret: usize) {
        if let Some(range) = self.ranges.get_mut(index) {
            range.vs_anchor = vs_anchor;
            range.vs_caret = vs_caret;
        }
    }

    pub fn main_index(&self) -> usize {
        self.main
    }

    pub fn mode(&self) -> i32 {
        self.mode
    }

    /// Sets the selection type. Rectangle mode stores the current main range
    /// as the rectangle base; other modes keep the ranges as they are.
    pub fn set_mode(&mut self, mode: i32) {
        if mode == SEL_RECTANGLE {
            self.rect_base = self.ranges[self.main];
        }
        self.mode = mode;
    }

    pub fn rect_base(&self) -> SelectionRange {
        self.rect_base
    }

    pub fn set_rect_base(&mut self, base: SelectionRange) {
        self.rect_base = base;
        self.mode = SEL_RECTANGLE;
    }

    pub fn main(&self) -> usize {
        self.main
    }

    /// Marks range `r` as main; ignored when out of bounds.
    pub fn set_main(&mut self, r: usize) {
        if r < self.ranges.len() {
            self.main = r;
        }
    }

    pub fn range(&self, r: usize) -> Option<SelectionRange> {
        self.ranges.get(r).copied()
    }

    /// Upstream `DropSelection`: removes range `r`. The last remaining
    /// selection is never dropped (upstream keeps at least one), and the
    /// main index clamps into range.
    pub fn drop_selection(&mut self, r: usize) {
        if self.ranges.len() > 1 && r < self.ranges.len() {
            self.ranges.remove(r);
            if self.main >= self.ranges.len() {
                self.main = self.ranges.len() - 1;
            } else if self.main > r {
                self.main -= 1;
            }
        }
    }

    pub fn set_range_caret(&mut self, r: usize, caret: usize) {
        if let Some(range) = self.ranges.get_mut(r) {
            range.caret = caret;
        }
    }

    pub fn set_range_anchor(&mut self, r: usize, anchor: usize) {
        if let Some(range) = self.ranges.get_mut(r) {
            range.anchor = anchor;
        }
    }

    pub fn range_main(&self) -> SelectionRange {
        self.ranges[self.main]
    }

    pub fn caret(&self) -> usize {
        self.ranges[self.main].caret
    }

    pub fn anchor(&self) -> usize {
        self.ranges[self.main].anchor
    }

    /// Moves the main range's caret without touching other ranges.
    pub fn set_caret(&mut self, caret: usize) {
        self.ranges[self.main].caret = caret;
    }

    pub fn set_anchor(&mut self, anchor: usize) {
        self.ranges[self.main].anchor = anchor;
    }

    /// Moves both ends of the main range without touching other ranges
    /// (the shape used by position-setting messages like `SCI_SETCURRENTPOS`).
    pub fn set_main_positions(&mut self, anchor: usize, caret: usize) {
        let range = &mut self.ranges[self.main];
        range.anchor = anchor;
        range.caret = caret;
    }

    /// Replaces all ranges, keeping the main index valid (upstream
    /// `SetRanges`). Placing ranges ends rectangle mode.
    pub fn set_ranges(&mut self, ranges: Vec<SelectionRange>) {
        if ranges.is_empty() {
            return;
        }
        self.mode = SEL_STREAM;
        self.ranges = ranges;
        if self.main >= self.ranges.len() {
            self.main = self.ranges.len() - 1;
        }
    }

    /// `SCI_GETSELECTIONSERIALIZED`: the upstream wire format — an
    /// optional `R`/`L`/`T` mode prefix, an optional `#main,` when the
    /// main index is non-zero, then `anchor[-caret]` pairs joined by
    /// commas; rectangle/thin selections serialize their base range.
    /// Virtual space rides along as `v<n>` suffixes.
    pub fn to_serialized(&self) -> String {
        let mut result = String::new();
        match self.mode {
            SEL_RECTANGLE => result.push('R'),
            SEL_LINES => result.push('L'),
            SEL_THIN => result.push('T'),
            _ => {}
        }
        if self.main > 0 {
            result.push('#');
            result.push_str(&self.main.to_string());
            result.push(',');
        }
        if self.mode == SEL_RECTANGLE || self.mode == SEL_THIN {
            result.push_str(&Self::range_to_string(&self.rect_base));
        } else {
            for (r, range) in self.ranges.iter().enumerate() {
                if r > 0 {
                    result.push(',');
                }
                result.push_str(&Self::range_to_string(range));
            }
        }
        result
    }

    fn range_to_string(range: &SelectionRange) -> String {
        let mut out = String::new();
        out.push_str(&Self::position_to_string(range.anchor, range.vs_anchor));
        if range.caret != range.anchor || range.vs_caret != range.vs_anchor {
            out.push('-');
            out.push_str(&Self::position_to_string(range.caret, range.vs_caret));
        }
        out
    }

    fn position_to_string(position: usize, virtual_space: usize) -> String {
        if virtual_space > 0 {
            format!("{position}v{virtual_space}")
        } else {
            position.to_string()
        }
    }

    /// `SCI_SETSELECTIONSERIALIZED`: parses the wire format produced by
    /// [`Self::to_serialized`]. Malformed input yields the empty
    /// selection, like upstream's catch-all.
    pub fn from_serialized(serialized: &str) -> Self {
        let mut sel = Self::default();
        let mut sv = serialized;
        if sv.is_empty() {
            return sel;
        }
        // Mode prefix.
        let mode = match sv.chars().next() {
            Some('R') => SEL_RECTANGLE,
            Some('L') => SEL_LINES,
            Some('T') => SEL_THIN,
            _ => SEL_STREAM,
        };
        if mode != SEL_STREAM {
            sv = &sv[1..];
        }
        // Optional main index.
        let mut main = 0usize;
        if let Some(rest) = sv.strip_prefix('#') {
            let (num, rest2) = take_number(rest);
            main = num;
            sv = rest2.strip_prefix(',').unwrap_or(rest2);
        }
        if mode == SEL_RECTANGLE || mode == SEL_THIN {
            let Some(range) = Self::range_from_sv(&mut sv) else {
                return Self::default();
            };
            sel.set_mode(mode);
            sel.rect_base = range;
            // Ensure enough ranges exist for `main` to be in bounds.
            for _ in 0..=main {
                sel.ranges.push(SelectionRange::new(0, 0));
            }
            sel.main = main.min(sel.ranges.len() - 1);
            return sel;
        }
        let mut ranges: Vec<SelectionRange> = Vec::new();
        while !sv.is_empty() {
            if let Some(stripped) = sv.strip_prefix(',') {
                sv = stripped;
            }
            match Self::range_from_sv(&mut sv) {
                Some(range) => ranges.push(range),
                None => {
                    if ranges.is_empty() {
                        return Self::default();
                    }
                    break;
                }
            }
        }
        if ranges.is_empty() {
            return Self::default();
        }
        sel.set_mode(mode);
        sel.main = main.min(ranges.len() - 1);
        sel.ranges = ranges;
        sel
    }

    fn range_from_sv(sv: &mut &str) -> Option<SelectionRange> {
        let (anchor, vs_anchor, rest) = take_position(sv)?;
        *sv = rest;
        if let Some(stripped) = sv.strip_prefix('-') {
            *sv = stripped;
            let (caret, vs_caret, rest2) = take_position(sv)?;
            *sv = rest2;
            Some(SelectionRange::with_vs(anchor, caret, vs_anchor, vs_caret))
        } else {
            Some(SelectionRange::with_vs(
                anchor, anchor, vs_anchor, vs_anchor,
            ))
        }
    }

    /// Collapses to a single range and makes it main (upstream
    /// `SetSelection`).
    pub fn set_selection(&mut self, anchor: usize, caret: usize) {
        self.ranges.truncate(1);
        self.ranges[0] = SelectionRange::new(anchor, caret);
        self.main = 0;
    }

    /// Collapses to a single empty range at 0 (upstream `Clear`).
    pub fn clear(&mut self) {
        self.set_selection(0, 0);
    }

    /// Adds a selection and makes it main (upstream `AddSelection`), trimming
    /// it so it does not overlap an existing range.
    pub fn add_selection(&mut self, anchor: usize, caret: usize) {
        let mut range = SelectionRange::new(anchor, caret);
        self.trim_selection(&mut range);
        self.ranges.push(range);
        self.main = self.ranges.len() - 1;
    }

    /// Upstream `TrimSelection`: a new range overlapping an existing one is
    /// trimmed to the adjacent edge.
    fn trim_selection(&self, range: &mut SelectionRange) {
        for (i, other) in self.ranges.iter().enumerate() {
            if i == self.main || range.start() >= other.end() || other.start() >= range.end() {
                continue;
            }
            if range.start() < other.start() {
                // Keep the head, cut the tail at the other range's start.
                if range.anchor > range.caret {
                    range.anchor = other.start();
                } else {
                    range.caret = other.start();
                }
            } else {
                // Keep the tail, cut the head at the other range's end.
                if range.anchor < range.caret {
                    range.anchor = other.end();
                } else {
                    range.caret = other.end();
                }
            }
        }
    }

    /// Upstream `RotateMain`: the next range becomes main.
    pub fn rotate_main(&mut self) {
        self.main = (self.main + 1) % self.ranges.len();
    }

    /// Upstream `SwapMainAnchorCaret`.
    pub fn swap_main_anchor_caret(&mut self) {
        let main = &mut self.ranges[self.main];
        std::mem::swap(&mut main.anchor, &mut main.caret);
    }

    /// True when there is a single empty range (upstream `Empty`).
    pub fn is_empty(&self) -> bool {
        self.ranges.len() == 1 && self.ranges[0].is_empty()
    }

    /// Sets the start (lower) side of range `r` (upstream `StartSet`).
    pub fn range_start_set(&mut self, r: usize, pos: usize) {
        if let Some(range) = self.ranges.get_mut(r) {
            if range.anchor < range.caret {
                range.anchor = pos;
            } else {
                range.caret = pos;
            }
        }
    }

    /// Sets the end (higher) side of range `r` (upstream `EndSet`).
    pub fn range_end_set(&mut self, r: usize, pos: usize) {
        if let Some(range) = self.ranges.get_mut(r) {
            if range.anchor < range.caret {
                range.caret = pos;
            } else {
                range.anchor = pos;
            }
        }
    }

    /// Moves every range for a document edit (upstream `MovePositions`).
    pub fn move_positions(&mut self, insertion: bool, start_change: usize, length: usize) {
        for range in &mut self.ranges {
            range.move_for_insert_delete(insertion, start_change, length);
        }
    }

    /// Moves every range except the main one for a document edit: used when
    /// the dispatched command already placed the main range itself.
    pub fn move_positions_excluding_main(
        &mut self,
        insertion: bool,
        start_change: usize,
        length: usize,
    ) {
        for (i, range) in self.ranges.iter_mut().enumerate() {
            if i != self.main {
                range.move_for_insert_delete(insertion, start_change, length);
            }
        }
    }

    /// Clamps every position to `length` after a shrinking edit.
    pub fn clamp_to(&mut self, length: usize) {
        for range in &mut self.ranges {
            range.anchor = range.anchor.min(length);
            range.caret = range.caret.min(length);
        }
    }

    /// Upstream `RemoveDuplicates`: later duplicates of an empty range are
    /// dropped, keeping the main index valid.
    pub fn remove_duplicates(&mut self) {
        let mut i = 0;
        while i < self.ranges.len() {
            if !self.ranges[i].is_empty() {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < self.ranges.len() {
                if self.ranges[i] == self.ranges[j] {
                    self.ranges.remove(j);
                    if self.main >= j && self.main > 0 {
                        self.main -= 1;
                    }
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
    }
}

/// Parses a decimal prefix, returning the value and the remainder.
fn take_number(sv: &str) -> (usize, &str) {
    let digits = sv.find(|c: char| !c.is_ascii_digit()).unwrap_or(sv.len());
    let (num, rest) = sv.split_at(digits);
    (num.parse().unwrap_or(0), rest)
}

/// Parses `position` with an optional `v<virtualspace>` suffix.
fn take_position(sv: &str) -> Option<(usize, usize, &str)> {
    if sv.is_empty() || !sv.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let (position, rest) = take_number(sv);
    if let Some(rest2) = rest.strip_prefix('v') {
        let (vs, rest3) = take_number(rest2);
        Some((position, vs, rest3))
    } else {
        Some((position, 0, rest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_single_empty_range() {
        let sel = Selection::new();
        assert_eq!(sel.count(), 1);
        assert_eq!(sel.main(), 0);
        assert_eq!(sel.caret(), 0);
        assert_eq!(sel.anchor(), 0);
    }

    #[test]
    fn add_selection_makes_new_range_main() {
        let mut sel = Selection::new();
        sel.add_selection(0, 4);
        assert_eq!(sel.count(), 2);
        assert_eq!(sel.main(), 1);
        assert_eq!(sel.range_main(), SelectionRange::new(0, 4));
        sel.add_selection(8, 12);
        assert_eq!(sel.count(), 3);
        assert_eq!(sel.main(), 2);
        sel.set_main(0);
        assert_eq!(sel.caret(), 0);
    }

    #[test]
    fn set_selection_collapses() {
        let mut sel = Selection::new();
        sel.add_selection(0, 4);
        sel.add_selection(8, 12);
        sel.set_selection(3, 5);
        assert_eq!(sel.count(), 1);
        assert_eq!(sel.range_main(), SelectionRange::new(3, 5));
        sel.clear();
        assert_eq!(sel.range_main(), SelectionRange::new(0, 0));
    }

    #[test]
    fn insert_preserves_selected_length() {
        let mut sel = Selection::new();
        sel.set_selection(0, 2);
        sel.add_selection(6, 10);
        sel.set_main(0);
        // Insert 3 bytes at 6: the second range shifts and keeps its length.
        sel.move_positions(true, 6, 3);
        assert_eq!(sel.range(0), Some(SelectionRange::new(0, 2)));
        assert_eq!(sel.range(1), Some(SelectionRange::new(9, 13)));
        // Insert exactly at a range's start: the start side moves.
        let mut sel2 = Selection::new();
        sel2.set_selection(4, 8);
        sel2.move_positions(true, 4, 2);
        assert_eq!(sel2.range_main(), SelectionRange::new(6, 10));
    }

    #[test]
    fn insert_at_a_collapsed_range_moves_neither_end() {
        // Upstream `SelectionRange::MoveForInsertDelete`: both
        // `moveForEqual` flags are false on a tie, so an insertion at a
        // collapsed range's position moves neither end.
        let mut sel = Selection::new();
        sel.set_selection(4, 4);
        sel.move_positions(true, 4, 2);
        assert_eq!(sel.range_main(), SelectionRange::new(4, 4));
        // And when the collapsed range sits after the insertion point it
        // shifts whole.
        let mut sel2 = Selection::new();
        sel2.set_selection(8, 8);
        sel2.move_positions(true, 4, 2);
        assert_eq!(sel2.range_main(), SelectionRange::new(10, 10));
    }

    #[test]
    fn equal_length_replacement_collapses_the_selection_to_the_target_start() {
        // The conformance scenario: a selection 0..5, then the target
        // replace 0..5 with the same-length text. The deletion clamps the
        // caret to the deletion start and the insertion at that position
        // moves neither end — the selection collapses (upstream behavior;
        // the caret is placed explicitly only by SCI_REPLACESEL).
        let mut sel = Selection::new();
        sel.set_selection(0, 5);
        sel.move_positions(false, 0, 5);
        assert_eq!(sel.range_main(), SelectionRange::new(0, 0));
        sel.move_positions(true, 0, 5);
        assert_eq!(sel.range_main(), SelectionRange::new(0, 0));
    }

    #[test]
    fn delete_clamps_positions_inside_the_span() {
        let mut sel = Selection::new();
        sel.set_selection(0, 2);
        sel.add_selection(4, 10);
        sel.set_main(1);
        // Delete [5, 9): positions inside clamp to 5, later ones shift back.
        sel.move_positions(false, 5, 4);
        assert_eq!(sel.range(0), Some(SelectionRange::new(0, 2)));
        assert_eq!(sel.range(1), Some(SelectionRange::new(4, 6)));
        // Delete [0, 20) entirely: everything clamps to 0.
        sel.move_positions(false, 0, 20);
        sel.clamp_to(0);
        assert_eq!(sel.range(1), Some(SelectionRange::new(0, 0)));
    }

    #[test]
    fn duplicates_of_empty_ranges_are_removed() {
        let mut sel = Selection::new();
        sel.add_selection(4, 4);
        sel.add_selection(4, 4);
        sel.set_main(0);
        sel.remove_duplicates();
        assert_eq!(sel.count(), 2, "first empty range kept, duplicate dropped");
        assert_eq!(sel.main(), 0);
    }

    #[test]
    fn rotate_and_swap() {
        let mut sel = Selection::new();
        sel.set_selection(0, 2);
        sel.add_selection(4, 6);
        sel.add_selection(8, 10);
        sel.set_main(0);
        sel.rotate_main();
        assert_eq!(sel.main(), 1);
        sel.set_main(2);
        sel.rotate_main();
        assert_eq!(sel.main(), 0);
        sel.swap_main_anchor_caret();
        assert_eq!(
            sel.range_main(),
            SelectionRange {
                anchor: 2,
                caret: 0,
                vs_anchor: 0,
                vs_caret: 0
            }
        );
    }
}
