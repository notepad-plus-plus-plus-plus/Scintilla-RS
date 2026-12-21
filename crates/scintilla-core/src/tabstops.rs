//! Per-line explicit tab stops (upstream `EditView`'s `ldTabstops`).
//!
//! `SCI_ADDTABSTOP` declares a column where the renderer draws a tab
//! stop for one specific line; `SCI_GETNEXTTABSTOP` walks them in order.
//! Lines with no explicit stops use the global tab width.

use std::collections::BTreeMap;

/// Explicit tab-stop columns per line.
#[derive(Debug, Clone, Default)]
pub struct TabStops {
    per_line: BTreeMap<usize, Vec<i32>>,
}

impl TabStops {
    /// `SCI_CLEARTABSTOPS`: drops the line's stops. Returns true when
    /// anything changed (upstream notifies only then).
    pub fn clear(&mut self, line: usize) -> bool {
        self.per_line.remove(&line).is_some()
    }

    /// `SCI_ADDTABSTOP`: adds a column to the line. Returns true when
    /// newly added (upstream ignores duplicates).
    pub fn add(&mut self, line: usize, column: i32) -> bool {
        let stops = self.per_line.entry(line).or_default();
        if stops.contains(&column) {
            false
        } else {
            stops.push(column);
            stops.sort_unstable();
            true
        }
    }

    /// The explicit stops registered for `line`, sorted ascending
    /// (used by the wrap layout's tab expansion).
    pub fn stops_for(&self, line: usize) -> Vec<usize> {
        self.per_line
            .get(&line)
            .map(|stops| stops.iter().map(|&c| c as usize).collect())
            .unwrap_or_default()
    }

    /// `SCI_GETNEXTTABSTOP`: the first stop after `column`, else 0.
    pub fn next(&self, line: usize, column: i32) -> i32 {
        self.per_line
            .get(&line)
            .and_then(|stops| stops.iter().find(|&&c| c > column))
            .copied()
            .unwrap_or(0)
    }

    /// Removes the lines `[line, line+count)`, shifting the tail down.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_clear_next() {
        let mut ts = TabStops::default();
        assert!(ts.add(3, 40));
        assert!(!ts.add(3, 40), "duplicate ignored");
        assert!(ts.add(3, 80));
        assert_eq!(ts.next(3, 0), 40);
        assert_eq!(ts.next(3, 40), 80);
        assert_eq!(ts.next(3, 80), 0, "none past the last");
        assert_eq!(ts.next(4, 0), 0, "other lines have none");
        assert!(ts.clear(3));
        assert!(!ts.clear(3), "second clear: nothing changed");
        assert_eq!(ts.next(3, 0), 0);
    }

    #[test]
    fn shifts_follow_edits() {
        let mut ts = TabStops::default();
        ts.add(2, 30);
        ts.insert_lines(2, 3);
        assert_eq!(ts.next(5, 0), 30, "shifted to line 5");
        assert_eq!(ts.next(2, 0), 0);
        ts.remove_lines(2, 3);
        assert_eq!(ts.next(2, 0), 30, "shifted back");
    }
}
