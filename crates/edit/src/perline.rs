//! Per-line metadata: markers, fold levels, and line states.
//!
//! Semantics mirror the upstream editing component's `PerLine` layer
//! (`MarkerHandleSet`, `LineMarkers`, `LineLevels`, `LineState`):
//!
//! - Marker handles are allocated sequentially starting at 1.
//! - Markers on removed lines are merged into the surviving line above, so
//!   joining a bookmarked line keeps the bookmark.
//! - Fold levels default to `FOLD_LEVEL_BASE`; removing a line merges its
//!   header flag into the line above, while removing the last line clears
//!   the header flag of the new last line.
//! - Line states default to 0.

use std::collections::BTreeMap;

/// Upstream `FoldLevel` constants (`ScintillaTypes.h`).
pub const FOLD_LEVEL_BASE: i32 = 0x400;
pub const FOLD_LEVEL_WHITE_FLAG: i32 = 0x1000;
pub const FOLD_LEVEL_HEADER_FLAG: i32 = 0x2000;
pub const FOLD_LEVEL_NUMBER_MASK: i32 = 0x0FFF;

/// Highest valid marker number (`MARKER_MAX`).
pub const MARKER_MAX: u8 = 31;

pub fn level_number(level: i32) -> i32 {
    level & FOLD_LEVEL_NUMBER_MASK
}

pub fn level_is_header(level: i32) -> bool {
    level & FOLD_LEVEL_HEADER_FLAG == FOLD_LEVEL_HEADER_FLAG
}

pub fn level_is_whitespace(level: i32) -> bool {
    level & FOLD_LEVEL_WHITE_FLAG == FOLD_LEVEL_WHITE_FLAG
}

/// Upstream `IsSubordinate`: whitespace lines belong to any fold, otherwise
/// the trial level must be numerically deeper.
pub fn is_subordinate(level_start: i32, level_try: i32) -> bool {
    level_is_whitespace(level_try) || level_start < level_number(level_try)
}

/// One marker instance on a line: a sequential handle plus the marker number.
type MarkerEntry = (i32, u8);

/// Markers attached to lines, keyed sparsely by line index.
#[derive(Debug, Default)]
pub struct LineMarkers {
    entries: BTreeMap<usize, Vec<MarkerEntry>>,
    handle_current: i32,
}

impl LineMarkers {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bit set of marker numbers on `line` (upstream `MarkerGet`).
    pub fn mark_value(&self, line: usize) -> i32 {
        self.entries
            .get(&line)
            .map(|set| set.iter().fold(0i32, |acc, &(_, num)| acc | (1 << num)))
            .unwrap_or(0)
    }

    /// Adds `marker_num` to `line`, returning the new handle. Rejects marker
    /// numbers above `MARKER_MAX` (upstream shifts them into a bitmask).
    pub fn add_mark(&mut self, line: usize, marker_num: u8) -> Option<i32> {
        if marker_num > MARKER_MAX {
            return None;
        }
        self.handle_current += 1;
        self.entries
            .entry(line)
            .or_default()
            .push((self.handle_current, marker_num));
        Some(self.handle_current)
    }

    /// Removes one matching marker from `line`; `marker_num == -1` clears
    /// every marker on the line (upstream `DeleteMark` with `all = false`).
    pub fn delete_mark(&mut self, line: usize, marker_num: i32) -> bool {
        let Some(set) = self.entries.get_mut(&line) else {
            return false;
        };
        if marker_num == -1 {
            let had = !set.is_empty();
            set.clear();
            if had {
                self.entries.remove(&line);
            }
            return had;
        }
        if let Some(pos) = set.iter().position(|&(_, num)| num as i32 == marker_num) {
            set.remove(pos);
            if set.is_empty() {
                self.entries.remove(&line);
            }
            true
        } else {
            false
        }
    }

    /// Removes every marker with `marker_num` from all lines; `-1` removes
    /// all markers (upstream `DeleteAllMarks`).
    pub fn delete_all_marks(&mut self, marker_num: i32) -> bool {
        let mut changed = false;
        if marker_num == -1 {
            changed = !self.entries.is_empty();
            self.entries.clear();
            return changed;
        }
        let lines: Vec<usize> = self.entries.keys().copied().collect();
        for line in lines {
            while self.delete_mark(line, marker_num) {
                changed = true;
            }
        }
        changed
    }

    /// The line carrying `handle`, if any (upstream `LineFromHandle`).
    pub fn line_from_handle(&self, handle: i32) -> Option<usize> {
        self.entries
            .iter()
            .find(|(_, set)| set.iter().any(|&(h, _)| h == handle))
            .map(|(&line, _)| line)
    }

    /// Removes the marker identified by `handle` (upstream
    /// `DeleteMarkFromHandle`). Returns whether anything changed.
    pub fn delete_mark_from_handle(&mut self, handle: i32) -> bool {
        let Some(line) = self.line_from_handle(handle) else {
            return false;
        };
        let set = self.entries.get_mut(&line).expect("line came from the map");
        let Some(pos) = set.iter().position(|&(h, _)| h == handle) else {
            return false;
        };
        set.remove(pos);
        if set.is_empty() {
            self.entries.remove(&line);
        }
        true
    }

    /// The `which`-th handle on `line` (upstream `HandleFromLine`).
    pub fn handle_from_line(&self, line: usize, which: usize) -> Option<i32> {
        self.entries
            .get(&line)
            .and_then(|set| set.get(which))
            .map(|&(h, _)| h)
    }

    /// The `which`-th marker number on `line` (upstream `NumberFromLine`).
    pub fn number_from_line(&self, line: usize, which: usize) -> Option<u8> {
        self.entries
            .get(&line)
            .and_then(|set| set.get(which))
            .map(|&(_, n)| n)
    }

    /// First line at or after `line_start` holding any marker in `mask`
    /// (upstream `MarkerNext`; the start line is included).
    pub fn marker_next(&self, line_start: usize, mask: i32) -> Option<usize> {
        self.entries
            .range(line_start..)
            .find(|(_, set)| set.iter().fold(0i32, |acc, &(_, n)| acc | (1 << n)) & mask != 0)
            .map(|(&line, _)| line)
    }

    /// Last line at or before `line` holding any marker in `mask` (upstream
    /// `MarkerPrevious`; the start line is included).
    pub fn marker_previous(&self, line: usize, mask: i32) -> Option<usize> {
        self.entries
            .range(..=line)
            .rev()
            .find(|(_, set)| set.iter().fold(0i32, |acc, &(_, n)| acc | (1 << n)) & mask != 0)
            .map(|(&l, _)| l)
    }

    /// Line-index maintenance for inserted lines: new lines carry no markers.
    pub fn insert_lines(&mut self, at_line: usize, count: usize) {
        if count == 0 {
            return;
        }
        let shifted: Vec<(usize, Vec<MarkerEntry>)> = self
            .entries
            .range(at_line..)
            .map(|(&l, set)| (l, set.clone()))
            .collect();
        for (l, set) in shifted {
            self.entries.remove(&l);
            self.entries.insert(l + count, set);
        }
    }

    /// Line-index maintenance for removed lines: the markers of every
    /// removed line merge into the surviving line above (`first - 1`),
    /// following the upstream `RemoveLine`/`MergeMarkers` behaviour so
    /// bookmarks survive line joins.
    pub fn remove_lines(&mut self, first: usize, count: usize) {
        if count == 0 {
            return;
        }
        let last = first + count - 1;
        let mut merged: Vec<MarkerEntry> = Vec::new();
        for line in first..=last {
            if let Some(set) = self.entries.remove(&line) {
                // Upstream splices each removed set in front of the
                // surviving set, so later removals end up first.
                merged.splice(0..0, set);
            }
        }
        if first > 0 && !merged.is_empty() {
            self.entries
                .entry(first - 1)
                .or_default()
                .splice(0..0, merged);
        }
        let shifted: Vec<(usize, Vec<MarkerEntry>)> = self
            .entries
            .range((last + 1)..)
            .map(|(&l, set)| (l, set.clone()))
            .collect();
        for (l, set) in shifted {
            self.entries.remove(&l);
            self.entries.insert(l - count, set);
        }
    }
}

/// Fold levels per line, allocated on first use (upstream `LineLevels`).
#[derive(Debug, Default)]
pub struct FoldLevels {
    levels: Option<Vec<i32>>,
}

impl FoldLevels {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the fold level of `line`, returning the previous value. Out of
    /// range lines report the new value unchanged, like upstream `SetLevel`.
    pub fn set_level(&mut self, line: usize, level: i32, line_count: usize) -> i32 {
        if line >= line_count {
            return level;
        }
        let levels = self
            .levels
            .get_or_insert_with(|| vec![FOLD_LEVEL_BASE; line_count]);
        let prev = levels.get(line).copied().unwrap_or(FOLD_LEVEL_BASE);
        if let Some(slot) = levels.get_mut(line) {
            *slot = level;
        }
        prev
    }

    /// The fold level of `line`; unset or out of range lines report
    /// `FOLD_LEVEL_BASE` (upstream `GetLevel`).
    pub fn get_level(&self, line: usize) -> i32 {
        self.levels
            .as_ref()
            .and_then(|levels| levels.get(line).copied())
            .unwrap_or(FOLD_LEVEL_BASE)
    }

    /// Whether any per-line fold level is allocated at all.
    ///
    /// A document that never styled or folded carries no level array, so
    /// no line can be a fold header and no fold parent can exist; callers
    /// use this to skip fold searches that would otherwise walk the whole
    /// document for nothing.
    pub fn is_tracked(&self) -> bool {
        self.levels.is_some()
    }

    /// Line-index maintenance: inserted lines inherit the level of the line
    /// they were split from (upstream `InsertLines`).
    pub fn insert_lines(&mut self, at_line: usize, count: usize, inherit_from: usize) {
        let Some(levels) = &mut self.levels else {
            return;
        };
        if count == 0 || at_line > levels.len() {
            return;
        }
        let value = levels.get(inherit_from).copied().unwrap_or(FOLD_LEVEL_BASE);
        levels.splice(at_line..at_line, vec![value; count]);
    }

    /// Line-index maintenance for removed lines. When the removal reaches
    /// the document end, the surviving line above loses its header flag;
    /// otherwise the removed header flags merge into it (upstream
    /// `RemoveLine`, adapted for multi-line removals).
    pub fn remove_lines(&mut self, first: usize, count: usize) {
        let Some(levels) = &mut self.levels else {
            return;
        };
        if count == 0 || first >= levels.len() {
            return;
        }
        let last = (first + count).min(levels.len());
        let header_bits = levels[first..last]
            .iter()
            .fold(0i32, |acc, &l| acc | (l & FOLD_LEVEL_HEADER_FLAG));
        let reached_end = last == levels.len();
        levels.splice(first..last, std::iter::empty());
        if first > 0 {
            if reached_end {
                levels[first - 1] &= !FOLD_LEVEL_HEADER_FLAG;
            } else {
                levels[first - 1] |= header_bits;
            }
        }
    }
}

/// Line states per line, allocated on first use (upstream `LineState`).
#[derive(Debug, Default)]
pub struct LineStates {
    states: Option<Vec<i32>>,
}

impl LineStates {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the state of `line`, returning the previous value. Out of range
    /// lines report the new value unchanged, like upstream `SetLineState`.
    pub fn set_line_state(&mut self, line: usize, state: i32, line_count: usize) -> i32 {
        if line >= line_count {
            return state;
        }
        let states = self.states.get_or_insert_with(|| vec![0; line_count]);
        let prev = states.get(line).copied().unwrap_or(0);
        if let Some(slot) = states.get_mut(line) {
            *slot = state;
        }
        prev
    }

    /// The state of `line`; unset lines report 0 (upstream `GetLineState`).
    pub fn get_line_state(&self, line: usize) -> i32 {
        self.states
            .as_ref()
            .and_then(|states| states.get(line).copied())
            .unwrap_or(0)
    }

    /// Number of tracked line states (upstream `GetMaxLineState`).
    pub fn max_line_state(&self) -> usize {
        self.states.as_ref().map_or(0, Vec::len)
    }

    /// Line-index maintenance: inserted lines inherit the state of the line
    /// they were split from.
    pub fn insert_lines(&mut self, at_line: usize, count: usize, inherit_from: usize) {
        let Some(states) = &mut self.states else {
            return;
        };
        if count == 0 || at_line > states.len() {
            return;
        }
        let value = states.get(inherit_from).copied().unwrap_or(0);
        states.splice(at_line..at_line, vec![value; count]);
    }

    /// Line-index maintenance for removed lines.
    pub fn remove_lines(&mut self, first: usize, count: usize) {
        let Some(states) = &mut self.states else {
            return;
        };
        if count == 0 || first >= states.len() {
            return;
        }
        let last = (first + count).min(states.len());
        states.splice(first..last, std::iter::empty());
    }
}

/// Upstream `IndividualStyles`: the style value that marks per-byte styles.
pub const INDIVIDUAL_STYLES: i32 = 0x100;

/// The annotation of one line: one style for the whole text, or one style
/// byte per text byte (upstream `AnnotationHeader` with `IndividualStyles`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnotationText {
    Single { text: Vec<u8>, style: i32 },
    PerByte { text: Vec<u8>, styles: Vec<u8> },
}

impl AnnotationText {
    fn text(&self) -> &[u8] {
        match self {
            Self::Single { text, .. } => text,
            Self::PerByte { text, .. } => text,
        }
    }
}

/// Annotations attached to lines, keyed sparsely by line index (upstream
/// `LineAnnotation`). Empty text clears the annotation; setting the text
/// keeps the style.
#[derive(Debug, Default)]
pub struct Annotations {
    per_line: BTreeMap<usize, AnnotationText>,
}

/// The end-of-line annotation store (`SCI_EOLANNOTATIONSETTEXT` family).
/// Same shape as `Annotations` but independent state, exactly like the
/// upstream `EOLAnnotation` per-line arrays.
#[derive(Debug, Clone, Default)]
pub struct EolAnnotations {
    per_line: BTreeMap<usize, AnnotationText>,
}

impl EolAnnotations {
    pub fn new() -> Self {
        Self::default()
    }

    /// `SCI_EOLANNOTATIONSETTEXT`; an empty slice clears the entry.
    pub fn set_text(&mut self, line: usize, text: &[u8]) {
        if text.is_empty() {
            self.per_line.remove(&line);
            return;
        }
        match self.per_line.get_mut(&line) {
            Some(AnnotationText::Single { text: slot, .. }) => *slot = text.to_vec(),
            Some(AnnotationText::PerByte { text: slot, styles }) => {
                *slot = text.to_vec();
                styles.resize(text.len(), 0);
            }
            None => {
                self.per_line.insert(
                    line,
                    AnnotationText::Single {
                        text: text.to_vec(),
                        style: 0,
                    },
                );
            }
        }
    }

    /// `SCI_EOLANNOTATIONGETTEXT` (BytesResult: length when the output
    /// buffer is empty, bytes otherwise).
    pub fn text(&self, line: usize) -> Option<&[u8]> {
        self.per_line.get(&line).map(|e| e.text())
    }

    /// `SCI_EOLANNOTATIONSETSTYLE`.
    pub fn set_style(&mut self, line: usize, style: i32) {
        if let Some(AnnotationText::Single { style: slot, .. }) = self.per_line.get_mut(&line) {
            *slot = style;
        }
    }

    /// `SCI_EOLANNOTATIONGETSTYLE`.
    pub fn style(&self, line: usize) -> i32 {
        match self.per_line.get(&line) {
            Some(AnnotationText::Single { style, .. }) => *style,
            _ => 0,
        }
    }

    /// `SCI_EOLANNOTATIONCLEARALL`.
    pub fn clear_all(&mut self) {
        self.per_line.clear();
    }

    /// Removes the lines `[line, line+count)` and shifts the tail down.
    pub fn remove_lines(&mut self, line: usize, count: usize) {
        for i in line..line + count {
            self.per_line.remove(&i);
        }
        let tail = self.per_line.split_off(&(line + count));
        for (k, v) in tail {
            self.per_line.insert(k - count, v);
        }
    }

    /// Inserts `count` empty entries at `line`, shifting the tail up.
    pub fn insert_lines(&mut self, line: usize, count: usize) {
        let tail = self.per_line.split_off(&line);
        for (k, v) in tail {
            self.per_line.insert(k + count, v);
        }
    }
}

impl Annotations {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the annotation text; an empty slice clears it while keeping the
    /// style slot, like upstream `SetText`.
    pub fn set_text(&mut self, line: usize, text: &[u8]) {
        if text.is_empty() {
            if let Some(existing) = self.per_line.get_mut(&line) {
                match existing {
                    AnnotationText::Single { text, .. } => text.clear(),
                    AnnotationText::PerByte { text, styles } => {
                        text.clear();
                        styles.clear();
                    }
                }
            }
            return;
        }
        match self.per_line.get_mut(&line) {
            Some(AnnotationText::Single { text: slot, .. }) => *slot = text.to_vec(),
            Some(AnnotationText::PerByte { text: slot, styles }) => {
                *slot = text.to_vec();
                styles.resize(text.len(), 0);
            }
            None => {
                self.per_line.insert(
                    line,
                    AnnotationText::Single {
                        text: text.to_vec(),
                        style: 0,
                    },
                );
            }
        }
    }

    /// The annotation text of `line`, if any.
    pub fn text(&self, line: usize) -> Option<&[u8]> {
        self.per_line.get(&line).map(AnnotationText::text)
    }

    /// Sets the single style of the line's annotation (upstream `SetStyle`).
    pub fn set_style(&mut self, line: usize, style: i32) {
        match self.per_line.get_mut(&line) {
            Some(AnnotationText::Single { style: slot, .. }) => *slot = style,
            Some(AnnotationText::PerByte { .. }) => {
                let text = self.per_line[&line].text().to_vec();
                self.per_line
                    .insert(line, AnnotationText::Single { text, style });
            }
            None => {
                self.per_line.insert(
                    line,
                    AnnotationText::Single {
                        text: Vec::new(),
                        style,
                    },
                );
            }
        }
    }

    /// The style of the line's annotation; per-byte annotations report
    /// [`INDIVIDUAL_STYLES`] (upstream `Style`).
    pub fn style(&self, line: usize) -> i32 {
        match self.per_line.get(&line) {
            Some(AnnotationText::Single { style, .. }) => *style,
            Some(AnnotationText::PerByte { .. }) => INDIVIDUAL_STYLES,
            None => 0,
        }
    }

    /// Switches the line's annotation to per-byte styles (upstream
    /// `SetStyles`); missing bytes fill with style 0.
    pub fn set_styles(&mut self, line: usize, styles: &[u8]) {
        let text = self
            .per_line
            .get(&line)
            .map(AnnotationText::text)
            .unwrap_or(&[])
            .to_vec();
        let mut style_bytes = styles.to_vec();
        style_bytes.resize(text.len(), 0);
        self.per_line.insert(
            line,
            AnnotationText::PerByte {
                text,
                styles: style_bytes,
            },
        );
    }

    /// The per-byte styles of the line's annotation, when per-byte.
    pub fn styles(&self, line: usize) -> Option<&[u8]> {
        match self.per_line.get(&line) {
            Some(AnnotationText::PerByte { styles, .. }) => Some(styles),
            _ => None,
        }
    }

    /// True when the annotation uses per-byte styles (upstream
    /// `MultipleStyles`).
    pub fn multiple_styles(&self, line: usize) -> bool {
        matches!(
            self.per_line.get(&line),
            Some(AnnotationText::PerByte { .. })
        )
    }

    /// The number of display lines the annotation spans (upstream `Lines`:
    /// `count('\n') + 1`, zero without an annotation).
    pub fn lines(&self, line: usize) -> usize {
        self.per_line.get(&line).map_or(0, |annotation| {
            annotation.text().iter().filter(|&&b| b == b'\n').count() + 1
        })
    }

    /// Removes every annotation (upstream `ClearAll`).
    pub fn clear_all(&mut self) {
        self.per_line.clear();
    }

    /// Line-index maintenance for inserted lines.
    pub fn insert_lines(&mut self, at_line: usize, count: usize) {
        if count == 0 {
            return;
        }
        let shifted: Vec<(usize, AnnotationText)> = self
            .per_line
            .range(at_line..)
            .map(|(&l, v)| (l, v.clone()))
            .collect();
        for (l, v) in shifted {
            self.per_line.remove(&l);
            self.per_line.insert(l + count, v);
        }
    }

    /// Line-index maintenance for removed lines.
    pub fn remove_lines(&mut self, first: usize, count: usize) {
        if count == 0 {
            return;
        }
        let last = first + count;
        let removed: Vec<usize> = self.per_line.range(first..last).map(|(&l, _)| l).collect();
        for l in removed {
            self.per_line.remove(&l);
        }
        let shifted: Vec<(usize, AnnotationText)> = self
            .per_line
            .range(last..)
            .map(|(&l, v)| (l, v.clone()))
            .collect();
        for (l, v) in shifted {
            self.per_line.remove(&l);
            self.per_line.insert(l - count, v);
        }
    }
}

/// Fold expansion state per line, sparse; untracked lines are expanded.
#[derive(Debug, Default)]
pub struct FoldExpanded {
    expanded: BTreeMap<usize, bool>,
}

impl FoldExpanded {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_expanded(&mut self, line: usize, expanded: bool) {
        self.expanded.insert(line, expanded);
    }

    /// Untracked lines are expanded, like the upstream view state.
    pub fn is_expanded(&self, line: usize) -> bool {
        self.expanded.get(&line).copied().unwrap_or(true)
    }

    pub fn insert_lines(&mut self, at_line: usize, count: usize) {
        let shifted: Vec<(usize, bool)> = self
            .expanded
            .range(at_line..)
            .map(|(&l, &v)| (l, v))
            .collect();
        for (l, v) in shifted {
            self.expanded.remove(&l);
            self.expanded.insert(l + count, v);
        }
    }

    pub fn remove_lines(&mut self, first: usize, count: usize) {
        if count == 0 {
            return;
        }
        let last = first + count;
        let removed: Vec<usize> = self.expanded.range(first..last).map(|(&l, _)| l).collect();
        for l in removed {
            self.expanded.remove(&l);
        }
        let shifted: Vec<(usize, bool)> =
            self.expanded.range(last..).map(|(&l, &v)| (l, v)).collect();
        for (l, v) in shifted {
            self.expanded.remove(&l);
            self.expanded.insert(l - count, v);
        }
    }
}

#[cfg(test)]
mod annotation_tests {
    use super::*;

    #[test]
    fn set_get_and_clear() {
        let mut annotations = Annotations::new();
        annotations.set_text(2, b"note\nsecond");
        assert_eq!(annotations.text(2), Some(b"note\nsecond".as_slice()));
        assert_eq!(annotations.lines(2), 2);
        assert_eq!(annotations.style(2), 0);
        annotations.set_style(2, 7);
        assert_eq!(annotations.style(2), 7);
        annotations.set_text(2, b"changed");
        assert_eq!(annotations.text(2), Some(b"changed".as_slice()));
        assert_eq!(annotations.style(2), 7, "SetText keeps the style");
        annotations.set_text(2, b"");
        assert_eq!(annotations.text(2), Some(&[][..]), "empty text clears");
        assert_eq!(annotations.style(2), 7, "the style slot survives");
        assert_eq!(
            annotations.lines(2),
            1,
            "an empty annotation spans one display line (upstream)"
        );
    }

    #[test]
    fn per_byte_styles() {
        let mut annotations = Annotations::new();
        annotations.set_text(1, b"abc");
        annotations.set_styles(1, &[3, 4]);
        assert_eq!(annotations.text(1), Some(b"abc".as_slice()));
        assert!(annotations.multiple_styles(1));
        assert_eq!(annotations.style(1), INDIVIDUAL_STYLES);
        assert_eq!(annotations.styles(1), Some(&[3, 4, 0][..]), "filled with 0");
        annotations.set_style(1, 2);
        assert!(!annotations.multiple_styles(1), "back to a single style");
        assert_eq!(annotations.style(1), 2);
    }

    #[test]
    fn annotation_lines_shift_with_edits() {
        let mut annotations = Annotations::new();
        annotations.set_text(1, b"keep");
        annotations.insert_lines(1, 1);
        assert_eq!(annotations.text(1), None);
        assert_eq!(annotations.text(2), Some(b"keep".as_slice()));
        // Removing the annotated line drops its annotation.
        annotations.remove_lines(2, 1);
        assert_eq!(annotations.text(1), None);
        annotations.set_text(1, b"keep");
        annotations.clear_all();
        assert_eq!(annotations.text(1), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_handles_are_sequential() {
        let mut markers = LineMarkers::new();
        let h1 = markers.add_mark(0, 1).unwrap();
        let h2 = markers.add_mark(0, 2).unwrap();
        let h3 = markers.add_mark(3, 1).unwrap();
        assert_eq!((h1, h2, h3), (1, 2, 3));
        assert_eq!(markers.mark_value(0), 0b110);
        assert_eq!(markers.mark_value(3), 0b10);
        assert_eq!(markers.mark_value(1), 0);
        assert_eq!(markers.number_from_line(0, 0), Some(1));
        assert_eq!(markers.number_from_line(0, 1), Some(2));
        assert_eq!(markers.number_from_line(0, 2), None);
        assert_eq!(markers.handle_from_line(0, 0), Some(1));
        assert_eq!(markers.line_from_handle(3), Some(3));
        assert_eq!(markers.line_from_handle(99), None);
    }

    #[test]
    fn marker_removal_variants() {
        let mut markers = LineMarkers::new();
        markers.add_mark(0, 1);
        markers.add_mark(0, 1);
        markers.add_mark(0, 2);
        assert!(markers.delete_mark(0, 1), "removes one matching");
        assert_eq!(markers.mark_value(0), 0b110, "one 1 and the 2 remain");
        assert!(markers.delete_all_marks(1));
        assert_eq!(markers.mark_value(0), 0b100);
        assert!(markers.delete_all_marks(-1));
        assert_eq!(markers.mark_value(0), 0);
        assert!(!markers.delete_all_marks(-1));
    }

    #[test]
    fn marker_next_previous_are_inclusive() {
        let mut markers = LineMarkers::new();
        markers.add_mark(2, 0);
        markers.add_mark(5, 1);
        markers.add_mark(7, 1);
        assert_eq!(markers.marker_next(2, 0b10), Some(5));
        assert_eq!(markers.marker_next(2, 0b1), Some(2));
        assert_eq!(markers.marker_next(6, 0b10), Some(7));
        assert_eq!(markers.marker_next(8, 0b10), None);
        assert_eq!(markers.marker_previous(7, 0b10), Some(7));
        assert_eq!(markers.marker_previous(6, 0b10), Some(5));
        assert_eq!(
            markers.marker_previous(5, 0b1),
            Some(2),
            "line 2 has marker 0"
        );
        assert_eq!(markers.marker_previous(1, 0b1), None);
    }

    #[test]
    fn removed_line_markers_merge_into_line_above() {
        let mut markers = LineMarkers::new();
        markers.add_mark(1, 3);
        markers.add_mark(3, 4);
        markers.add_mark(3, 5);
        // Lines 1..=3 removed: both sets merge into line 0.
        markers.remove_lines(1, 3);
        assert_eq!(markers.mark_value(0), (1 << 3) | (1 << 4) | (1 << 5));
        assert_eq!(markers.mark_value(1), 0);
        // Handles keep pointing at the merged line.
        assert_eq!(markers.line_from_handle(1), Some(0));
    }

    #[test]
    fn fold_level_flags_and_defaults() {
        let mut folds = FoldLevels::new();
        assert_eq!(folds.get_level(0), FOLD_LEVEL_BASE);
        assert_eq!(folds.get_level(99), FOLD_LEVEL_BASE);
        let header = FOLD_LEVEL_BASE | 1 | FOLD_LEVEL_HEADER_FLAG;
        assert_eq!(folds.set_level(0, header, 5), FOLD_LEVEL_BASE);
        assert_eq!(folds.set_level(0, FOLD_LEVEL_BASE, 5), header);
        assert!(level_is_header(header));
        // The base level is part of the number, like upstream.
        assert_eq!(level_number(header), FOLD_LEVEL_BASE | 1);
    }

    #[test]
    fn fold_levels_shift_with_lines() {
        let mut folds = FoldLevels::new();
        folds.set_level(1, FOLD_LEVEL_BASE | 2 | FOLD_LEVEL_HEADER_FLAG, 4);
        // Split line 1 into two: both parts keep the level.
        folds.insert_lines(2, 1, 1);
        assert_eq!(folds.get_level(1), folds.get_level(2));
        // Remove lines 1..=2 (not reaching the end): header merges into 0.
        folds.remove_lines(1, 2);
        assert!(level_is_header(folds.get_level(0)));
    }

    #[test]
    fn removing_last_line_clears_header_flag() {
        let mut folds = FoldLevels::new();
        folds.set_level(0, FOLD_LEVEL_BASE | FOLD_LEVEL_HEADER_FLAG, 3);
        folds.set_level(1, FOLD_LEVEL_BASE | FOLD_LEVEL_HEADER_FLAG, 3);
        // Remove the last line: the new last line (1) loses its header flag.
        folds.remove_lines(2, 1);
        assert_eq!(folds.get_level(2), FOLD_LEVEL_BASE, "out of range");
        assert_eq!(folds.get_level(1), FOLD_LEVEL_BASE);
        assert!(
            level_is_header(folds.get_level(0)),
            "line 0 was not removed; its header stays"
        );
    }

    #[test]
    fn line_states_track_and_shift() {
        let mut states = LineStates::new();
        assert_eq!(states.get_line_state(0), 0);
        assert_eq!(states.set_line_state(2, 42, 5), 0);
        assert_eq!(states.get_line_state(2), 42);
        assert_eq!(states.set_line_state(2, 7, 5), 42);
        assert_eq!(states.max_line_state(), 5);
        states.insert_lines(1, 1, 2);
        assert_eq!(states.get_line_state(1), 7, "inherits the split line");
        assert_eq!(states.get_line_state(3), 7, "shifted");
        states.remove_lines(1, 1);
        assert_eq!(states.get_line_state(2), 7);
    }
}
