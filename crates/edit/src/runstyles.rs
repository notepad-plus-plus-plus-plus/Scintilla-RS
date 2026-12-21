//! Sparse value runs over positions (upstream `RunStyles`).
//!
//! This is an equivalent of the upstream partition-based structure with the
//! same observable behaviour for the indicator messages:
//!
//! - [`RunStyles::fill_range`] returns the *trimmed* changed range: parts of
//!   the request that already hold the requested value are excluded, exactly
//!   like the upstream `FillResult`.
//! - Insertions inherit the value at (or before) the insertion point; a
//!   deletion makes the deleted span take the value of the run that started
//!   at its end, mirroring the upstream `InsertSpace` / `DeleteRange` run
//!   arithmetic.
//! - `start_run` / `end_run` report the run containing a position.

/// Result of a [`RunStyles::fill_range`]: whether anything changed and the
/// range that actually changed (possibly trimmed from the request).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillResult {
    pub changed: bool,
    pub position: usize,
    pub fill_length: usize,
}

/// Sparse run map. `bounds` holds sorted `(start, value)` boundaries that
/// terminate every run, including zero-value terminators after non-zero
/// runs; positions before the first boundary hold 0. Normalisation removes
/// boundaries that repeat the value before them, so an all-zero region has
/// no boundaries at all (the upstream "empty" condition).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunStyles {
    bounds: Vec<(usize, i32)>,
    /// Tracked span length (the document length for decorations).
    length: usize,
}

impl RunStyles {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn length(&self) -> usize {
        self.length
    }

    /// True when no run differs from the default value (upstream
    /// `Runs() == 1 && AllSameAs(0)`).
    pub fn is_empty(&self) -> bool {
        self.bounds.is_empty()
    }

    /// Drops boundaries that repeat the value before them, merging runs.
    fn normalize(&mut self) {
        let mut running = 0i32;
        self.bounds.retain(|&(_, value)| {
            if value == running {
                false
            } else {
                running = value;
                true
            }
        });
    }

    fn boundary_index_before(&self, pos: usize) -> Option<usize> {
        self.bounds
            .partition_point(|&(start, _)| start <= pos)
            .checked_sub(1)
    }

    /// The value in effect at `pos`.
    pub fn value_at(&self, pos: usize) -> i32 {
        self.boundary_index_before(pos)
            .map_or(0, |i| self.bounds[i].1)
    }

    /// Start of the run containing `pos`.
    pub fn start_run(&self, pos: usize) -> usize {
        self.boundary_index_before(pos)
            .map_or(0, |i| self.bounds[i].0)
    }

    /// End (exclusive) of the run containing `pos`.
    pub fn end_run(&self, pos: usize) -> usize {
        match self.bounds.iter().find(|&&(start, _)| start > pos) {
            Some(&(start, _)) => start,
            None => self.length,
        }
    }

    /// Sets `fill_length` positions from `position` to `value`. The request
    /// is trimmed where positions already hold the requested value; the
    /// result reports the range that actually changed.
    pub fn fill_range(&mut self, position: usize, value: i32, fill_length: usize) -> FillResult {
        let no_change = FillResult {
            changed: false,
            position,
            fill_length,
        };
        if fill_length == 0 || position >= self.length {
            return no_change;
        }
        let end = (position + fill_length).min(self.length);

        // Find the first and last positions in [position, end) whose value
        // differs from `value`; that is the trimmed changed range.
        let mut first_diff: Option<usize> = None;
        let mut last_diff = 0usize;
        for pos in position..end {
            if self.value_at(pos) != value {
                if first_diff.is_none() {
                    first_diff = Some(pos);
                }
                last_diff = pos;
            }
        }
        let Some(changed_start) = first_diff else {
            return no_change;
        };
        let changed_end = last_diff + 1;

        // The value that continues after the filled span.
        let value_after = self.value_at(changed_end);

        // Drop the boundaries strictly inside the changed span, then set the
        // span's own boundary and the continuation boundary.
        self.bounds
            .retain(|&(start, _)| !(start > changed_start && start < changed_end));
        match self
            .bounds
            .iter()
            .position(|&(start, _)| start == changed_start)
        {
            Some(i) => self.bounds[i].1 = value,
            None => {
                let at = self
                    .bounds
                    .partition_point(|&(start, _)| start < changed_start);
                self.bounds.insert(at, (changed_start, value));
            }
        }
        if changed_end < self.length {
            match self
                .bounds
                .iter()
                .position(|&(start, _)| start == changed_end)
            {
                Some(i) => self.bounds[i].1 = value_after,
                None => {
                    let at = self
                        .bounds
                        .partition_point(|&(start, _)| start < changed_end);
                    self.bounds.insert(at, (changed_end, value_after));
                }
            }
        }
        self.normalize();
        FillResult {
            changed: true,
            position: changed_start,
            fill_length: changed_end - changed_start,
        }
    }

    /// Sets one position to `value` (upstream `SetValueAt`).
    pub fn set_value_at(&mut self, pos: usize, value: i32) {
        self.fill_range(pos, value, 1);
    }

    /// Opens a gap of `insert_length` positions at `position`; the gap takes
    /// the value that was in effect just before it (zero at position 0).
    pub fn insert_space(&mut self, position: usize, insert_length: usize) {
        if insert_length == 0 || position > self.length {
            return;
        }
        for (start, _) in &mut self.bounds {
            if *start >= position {
                *start += insert_length;
            }
        }
        self.length += insert_length;
    }

    /// Closes `delete_length` positions at `position`; the span takes the
    /// value of the run that started at its end (upstream `DeleteRange`).
    pub fn delete_range(&mut self, position: usize, delete_length: usize) {
        if delete_length == 0 || position >= self.length {
            return;
        }
        let end = (position + delete_length).min(self.length);
        let value_at_end = self.value_at(end);
        self.bounds
            .retain(|&(start, _)| !(start >= position && start < end));
        for (start, _) in &mut self.bounds {
            if *start >= end {
                *start -= end - position;
            }
        }
        self.length -= end - position;
        // Resume the value that started at the old end, unless it merges.
        if position < self.length && self.value_at(position) != value_at_end {
            let at = self.bounds.partition_point(|&(start, _)| start < position);
            self.bounds.insert(at, (position, value_at_end));
        }
        self.normalize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_and_query_runs() {
        let mut rs = RunStyles::new();
        rs.insert_space(0, 20);
        // Value 3 over [2, 8).
        let result = rs.fill_range(2, 3, 6);
        assert_eq!(
            result,
            FillResult {
                changed: true,
                position: 2,
                fill_length: 6
            }
        );
        assert_eq!(rs.value_at(0), 0);
        assert_eq!(rs.value_at(2), 3);
        assert_eq!(rs.value_at(7), 3);
        assert_eq!(rs.value_at(8), 0);
        assert_eq!(rs.start_run(4), 2);
        assert_eq!(rs.end_run(4), 8);
        assert!(!rs.is_empty());
    }

    #[test]
    fn fill_range_trims_already_equal_positions() {
        let mut rs = RunStyles::new();
        rs.insert_space(0, 10);
        rs.fill_range(2, 3, 4); // [2, 6) = 3
        // Refill [0, 8) with 3: neither edge already holds 3, so upstream
        // reports the whole requested span as changed.
        let result = rs.fill_range(0, 3, 8);
        assert!(result.changed);
        assert_eq!(result.position, 0);
        assert_eq!(result.fill_length, 8);
        // Refilling a span whose edges already hold the value trims to the
        // differing middle: [1, 5) has 3 except [2, 4).
        rs.fill_range(2, 0, 2);
        let trimmed = rs.fill_range(1, 3, 4);
        assert_eq!(trimmed.position, 2);
        assert_eq!(trimmed.fill_length, 2, "edges already held 3");
        assert_eq!(rs.value_at(0), 3);
        assert_eq!(rs.value_at(2), 3);
        // Refill the same span again: nothing changes.
        let again = rs.fill_range(0, 3, 8);
        assert!(!again.changed);
    }

    #[test]
    fn clear_restores_default() {
        let mut rs = RunStyles::new();
        rs.insert_space(0, 10);
        rs.fill_range(1, 5, 4);
        let result = rs.fill_range(1, 0, 4);
        assert_eq!(
            result,
            FillResult {
                changed: true,
                position: 1,
                fill_length: 4
            }
        );
        assert!(rs.is_empty(), "zeroed decoration becomes empty");
        assert_eq!(rs.value_at(3), 0);
    }

    #[test]
    fn insert_inherits_value_before_the_point() {
        let mut rs = RunStyles::new();
        rs.insert_space(0, 10);
        rs.fill_range(4, 7, 2); // [4, 6) = 7
        // Insert two bytes at 5 (inside the run): run extends over the gap.
        rs.insert_space(5, 2);
        assert_eq!(rs.value_at(5), 7);
        assert_eq!(rs.value_at(7), 7);
        assert_eq!(rs.value_at(8), 0);
        // Insert at the run start: the value before (0) fills the gap.
        rs.insert_space(4, 3);
        assert_eq!(rs.value_at(4), 0);
        assert_eq!(rs.value_at(7), 7, "run shifted to 7");
        assert_eq!(rs.value_at(9), 7, "still inside the moved run");
        assert_eq!(rs.value_at(11), 0);
    }

    #[test]
    fn delete_takes_value_at_the_end() {
        let mut rs = RunStyles::new();
        rs.insert_space(0, 20);
        rs.fill_range(0, 1, 10);
        rs.fill_range(10, 2, 10);
        // Delete [5, 10): the run starting at 10 (value 2) slides to 5.
        rs.delete_range(5, 5);
        assert_eq!(rs.value_at(4), 1);
        assert_eq!(rs.value_at(5), 2);
        assert_eq!(rs.value_at(14), 2);
        assert_eq!(rs.length(), 15);
        // Delete across a run boundary: [4, 8) spans 1-run and 2-run parts.
        rs.delete_range(4, 4);
        assert_eq!(rs.value_at(3), 1);
        assert_eq!(rs.value_at(4), 2, "value from the old end resumes");
        assert_eq!(rs.length, 11);
    }
}
