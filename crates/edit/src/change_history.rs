//! Change history (upstream `ChangeHistory.cxx`): tracks per-position insert
//! editions and deletion markers so hosts can show which lines were edited,
//! saved, or reverted.
//!
//! Editions are the upstream constants (`changeOriginal` …
//! `changeRevertedToChange`); deletion sets record one of them and render as
//! the bit flags `1 << (edition - 1)`. The upstream implementation keeps a
//! separate reversion log that is folded into the main log here: the combined
//! values that upstream's `EditionAt` computes are stored directly, which is
//! the same observable state for the reachable flows (the reversion log's
//! extra lifetime around detached undo is not modelled).

use crate::runstyles::RunStyles;
use std::collections::BTreeMap;

/// Unchanged text (upstream `changeOriginal`).
pub const CHANGE_ORIGINAL: i32 = 0;
/// Text restored by undoing an edit made before any change (upstream
/// `changeRevertedOriginal`).
pub const CHANGE_REVERTED_ORIGINAL: i32 = 1;
/// Text at the save point (upstream `changeSaved`).
pub const CHANGE_SAVED: i32 = 2;
/// Text edited since the save point (upstream `changeModified`).
pub const CHANGE_MODIFIED: i32 = 3;
/// Text restored by undoing an edit made after a change (upstream
/// `changeRevertedToChange`).
pub const CHANGE_REVERTED_TO_CHANGE: i32 = 4;

/// Deletion marker bits (upstream `bitRevertedToOriginal` …
/// `bitRevertedToModified`); edition 1..4 map to these.
pub const BIT_REVERTED_TO_ORIGINAL: u32 = 1;
pub const BIT_SAVED: u32 = 2;
pub const BIT_MODIFIED: u32 = 4;
pub const BIT_REVERTED_TO_MODIFIED: u32 = 8;

/// Marker the reverted-to-origin bit maps to (upstream
/// `MarkerOutline::HistoryRevertedToOrigin`); the other bits are consecutive.
pub const MARKER_HISTORY_BASE: u32 = 21;

/// One recorded deletion: the marker edition plus the per-byte insert
/// editions of the deleted text, restored when the deletion is undone
/// (upstream saves the span in the change stack and restores it in
/// `PopDeletion`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletionRecord {
    pub edition: i32,
    /// Per-byte insert editions of the deleted span.
    pub saved: Vec<i32>,
}

#[derive(Debug, Default)]
pub struct ChangeHistory {
    enabled: bool,
    insert_edition: RunStyles,
    delete_edition: BTreeMap<usize, Vec<DeletionRecord>>,
    length: usize,
}

pub fn bit_for(edition: i32) -> u32 {
    if (1..=4).contains(&edition) {
        1u32 << (edition - 1)
    } else {
        0
    }
}

impl ChangeHistory {
    /// Upstream `CellBuffer::ChangeHistorySet`: disabling destroys the
    /// history, enabling starts it empty.
    pub fn set_enabled(&mut self, enabled: bool, length: usize) {
        self.enabled = enabled;
        self.clear(length);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Upstream `ChangeLog::Clear`.
    pub fn clear(&mut self, length: usize) {
        self.insert_edition = RunStyles::new();
        self.delete_edition.clear();
        self.length = length;
        self.insert_edition.insert_space(0, length);
    }

    fn shift_deletions(&mut self, position: usize, amount: isize) {
        if amount == 0 {
            return;
        }
        let moved: Vec<(usize, Vec<DeletionRecord>)> = self
            .delete_edition
            .range(position..)
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        for (key, _) in &moved {
            self.delete_edition.remove(key);
        }
        for (key, value) in moved {
            let new_key = (key as isize + amount).max(0) as usize;
            self.delete_edition.insert(new_key, value);
        }
    }

    fn push_deletion_at(&mut self, position: usize, record: DeletionRecord) {
        self.delete_edition
            .entry(position)
            .or_default()
            .push(record);
    }

    /// Upstream `ChangeLog::CollapseRange`: deletion entries inside the
    /// deleted span move to its start.
    fn collapse_range(&mut self, position: usize, delete_length: usize) {
        let max = position + delete_length;
        let inner: Vec<usize> = self
            .delete_edition
            .range(position + 1..=max)
            .map(|(k, _)| *k)
            .collect();
        for key in inner {
            if let Some(records) = self.delete_edition.remove(&key) {
                self.delete_edition
                    .entry(position)
                    .or_default()
                    .extend(records);
            }
        }
    }

    /// A user insertion (upstream `ChangeHistory::Insert` with
    /// `collectingUndo`, `beforeSave` false in this engine).
    pub fn insert(&mut self, position: usize, insert_length: usize) {
        if !self.enabled || insert_length == 0 {
            return;
        }
        self.insert_edition.insert_space(position, insert_length);
        self.shift_deletions(position, insert_length as isize);
        self.length += insert_length;
        self.insert_edition
            .fill_range(position, CHANGE_MODIFIED, insert_length);
    }

    /// A user deletion (upstream `ChangeHistory::DeleteRangeSavingHistory`):
    /// the span's editions are saved with the deletion record for a later
    /// undo, the span is removed, and a modified deletion marker is pushed at
    /// the deletion position.
    pub fn delete(&mut self, position: usize, delete_length: usize, saved: Vec<i32>) {
        if !self.enabled || delete_length == 0 {
            return;
        }
        self.collapse_range(position, delete_length);
        self.insert_edition.delete_range(position, delete_length);
        self.shift_deletions(position + delete_length, -(delete_length as isize));
        self.length -= delete_length;
        // Upstream preserves the entry at the deletion start across the
        // sparse-vector delete; the collapse above already moved inner
        // entries there.
        self.push_deletion_at(
            position,
            DeletionRecord {
                edition: CHANGE_MODIFIED,
                saved,
            },
        );
    }

    /// Undo of an insertion: the span is removed and a reverted-to-origin
    /// deletion marker is pushed (upstream `DeleteRange` with `reverting`).
    pub fn undo_insert(&mut self, position: usize, delete_length: usize) {
        if !self.enabled || delete_length == 0 {
            return;
        }
        self.insert_edition.delete_range(position, delete_length);
        self.shift_deletions(position + delete_length, -(delete_length as isize));
        self.length -= delete_length;
        self.push_deletion_at(
            position,
            DeletionRecord {
                edition: CHANGE_REVERTED_ORIGINAL,
                saved: Vec::new(),
            },
        );
    }

    /// Undo of a deletion: space opens, the saved editions of the deleted
    /// text come back, and the span shows reverted states (upstream
    /// `UndoDeleteStep` plus the reversion overlay of `EditionAt`).
    pub fn undo_delete(&mut self, position: usize, insert_length: usize) {
        if !self.enabled || insert_length == 0 {
            return;
        }
        self.insert_edition.insert_space(position, insert_length);
        self.shift_deletions(position, insert_length as isize);
        self.length += insert_length;
        // Upstream `PopDeletion`: the entry at the deletion start moved
        // forward by the insertion; extract and pop one record.
        let record = self
            .delete_edition
            .get_mut(&(position + insert_length))
            .and_then(|set| if set.is_empty() { None } else { set.pop() });
        if let Some(record) = record {
            // Restore the saved editions, overlaid with the reverted state.
            let mut run_start = position;
            let mut run_value: Option<i32> = None;
            for (i, saved) in record.saved.iter().enumerate() {
                let value = if *saved == CHANGE_ORIGINAL {
                    CHANGE_REVERTED_ORIGINAL
                } else {
                    CHANGE_REVERTED_TO_CHANGE
                };
                if run_value == Some(value) {
                    continue;
                }
                if let Some(previous) = run_value {
                    self.insert_edition
                        .fill_range(run_start, previous, position + i - run_start);
                }
                run_start = position + i;
                run_value = Some(value);
            }
            if let Some(value) = run_value {
                let end = position + record.saved.len();
                self.insert_edition
                    .fill_range(run_start, value, end - run_start);
            }
        }
    }

    /// Redo of an insertion: the text returns as modified and the
    /// reverted-to-origin deletion marker from the undo is popped.
    pub fn redo_insert(&mut self, position: usize, insert_length: usize) {
        if !self.enabled || insert_length == 0 {
            return;
        }
        self.insert_edition.insert_space(position, insert_length);
        self.shift_deletions(position, insert_length as isize);
        self.length += insert_length;
        self.insert_edition
            .fill_range(position, CHANGE_MODIFIED, insert_length);
        // The insertion space shifted the reverted deletion record from the
        // undo forward by the insert length; pop it there.
        let shifted = position + insert_length;
        if let Some(set) = self.delete_edition.get_mut(&shifted) {
            if !set.is_empty() && set.last().unwrap().edition == CHANGE_REVERTED_ORIGINAL {
                set.pop();
            }
            if set.is_empty() {
                self.delete_edition.remove(&shifted);
            }
        }
    }

    /// Redo of a deletion re-records it like a user deletion; the caller
    /// snapshots the span's current editions.
    pub fn redo_delete(&mut self, position: usize, delete_length: usize, saved: Vec<i32>) {
        self.delete(position, delete_length, saved);
    }

    /// Upstream `ChangeLog::SetSavePoint`: modified becomes saved everywhere.
    pub fn set_save_point(&mut self) {
        if !self.enabled {
            return;
        }
        let mut start = 0;
        while start < self.length {
            let end = self.insert_edition.end_run(start);
            if self.insert_edition.value_at(start) == CHANGE_MODIFIED {
                self.insert_edition
                    .fill_range(start, CHANGE_SAVED, end - start);
            }
            start = end;
        }
        for records in self.delete_edition.values_mut() {
            for record in records {
                if record.edition == CHANGE_MODIFIED {
                    record.edition = CHANGE_SAVED;
                }
            }
        }
    }

    /// Upstream `EditionAt`: the insert edition at a position.
    pub fn edition_at(&self, pos: usize) -> i32 {
        if !self.enabled || pos >= self.length {
            return CHANGE_ORIGINAL;
        }
        self.insert_edition.value_at(pos)
    }

    /// The end of the edition run containing `pos` (upstream
    /// `EditionEndRun`).
    pub fn edition_end_run(&self, pos: usize) -> usize {
        self.insert_edition.end_run(pos).min(self.length)
    }

    /// Upstream `EditionDeletesAt`: the deletion bit flags at a position.
    pub fn edition_deletes_at(&self, pos: usize) -> u32 {
        if !self.enabled {
            return 0;
        }
        self.delete_edition
            .get(&pos)
            .map(|set| set.iter().fold(0u32, |bits, r| bits | bit_for(r.edition)))
            .unwrap_or(0)
    }

    /// The next position strictly after `pos` carrying a deletion marker
    /// (upstream `EditionNextDelete`, which advances the `GetMark` walk).
    pub fn edition_next_delete(&self, pos: usize) -> usize {
        match self.delete_edition.range(pos + 1..).next() {
            Some((key, _)) => *key,
            None => self.length + 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_marks_modified_then_save_point_saves() {
        let mut history = ChangeHistory::default();
        history.set_enabled(true, 0);
        history.insert(0, 10);
        assert_eq!(history.edition_at(0), CHANGE_MODIFIED);
        assert_eq!(history.edition_at(9), CHANGE_MODIFIED);
        history.set_save_point();
        assert_eq!(history.edition_at(0), CHANGE_SAVED);
        // A further edit is modified again.
        history.insert(5, 3);
        assert_eq!(history.edition_at(5), CHANGE_MODIFIED);
        assert_eq!(history.edition_at(2), CHANGE_SAVED);
    }

    #[test]
    fn deletion_records_and_restores_on_undo() {
        let mut history = ChangeHistory::default();
        history.set_enabled(true, 0);
        history.insert(0, 6);
        // Delete bytes 2..5, snapshotting their editions.
        let saved: Vec<i32> = (2..5).map(|p| history.edition_at(p)).collect();
        assert_eq!(saved, vec![CHANGE_MODIFIED; 3]);
        history.delete(2, 3, saved);
        assert_eq!(history.length, 3);
        assert_eq!(history.edition_deletes_at(2), BIT_MODIFIED);
        // Undo: space returns, the record is popped and restored.
        history.undo_delete(2, 3);
        assert_eq!(history.length, 6);
        assert_eq!(history.edition_deletes_at(2), 0);
        // The restored span shows reverted-to-change (it had an edition).
        assert_eq!(history.edition_at(3), CHANGE_REVERTED_TO_CHANGE);
        // Redo: modified again with the deletion marker back.
        let saved: Vec<i32> = (2..5).map(|p| history.edition_at(p)).collect();
        history.redo_delete(2, 3, saved);
        assert_eq!(history.length, 3);
        assert_eq!(history.edition_deletes_at(2), BIT_MODIFIED);
    }

    #[test]
    fn undo_insert_marks_reverted_to_origin() {
        let mut history = ChangeHistory::default();
        history.set_enabled(true, 0);
        history.insert(0, 4);
        history.undo_insert(0, 4);
        assert_eq!(history.length, 0);
        assert_eq!(history.edition_deletes_at(0), BIT_REVERTED_TO_ORIGINAL);
        // Redo brings the text back as modified and drops the marker.
        history.redo_insert(0, 4);
        assert_eq!(history.edition_at(0), CHANGE_MODIFIED);
        assert_eq!(history.edition_deletes_at(0), 0);
    }

    #[test]
    fn undo_of_original_text_shows_reverted_to_origin() {
        let mut history = ChangeHistory::default();
        history.set_enabled(true, 0);
        // Text with no edition (pre-existing), then deleted, then undone.
        history.set_enabled(false, 0);
        history.set_enabled(true, 10);
        let saved: Vec<i32> = (3..6).map(|p| history.edition_at(p)).collect();
        assert_eq!(saved, vec![CHANGE_ORIGINAL; 3]);
        history.delete(3, 3, saved);
        history.undo_delete(3, 3);
        assert_eq!(history.edition_at(4), CHANGE_REVERTED_ORIGINAL);
    }

    #[test]
    fn disabling_resets_history() {
        let mut history = ChangeHistory::default();
        history.set_enabled(true, 0);
        history.insert(0, 5);
        history.set_enabled(false, 5);
        assert!(!history.is_enabled());
        assert_eq!(history.edition_at(0), CHANGE_ORIGINAL);
        history.set_enabled(true, 5);
        assert_eq!(history.edition_at(0), CHANGE_ORIGINAL);
    }
}
