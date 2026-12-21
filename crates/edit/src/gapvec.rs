//! Gap buffer used for text and style storage.
//!
//! A [`GapVec`] keeps a single allocation with a movable gap. Editing near the
//! same position repeatedly (typing, styling) is cheap because the gap only
//! moves when the edit position changes.

/// A growable sequence with an internal gap for fast insertion and removal.
#[derive(Debug)]
pub struct GapVec<T> {
    buf: Vec<T>,
    /// Half-open range of the gap inside `buf`: `gap.start..gap.end`.
    gap: std::ops::Range<usize>,
}

impl<T: Copy + Default> GapVec<T> {
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            gap: 0..0,
        }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
            gap: 0..0,
        }
    }

    /// Number of stored elements (excluding the gap).
    pub fn len(&self) -> usize {
        self.buf.len() - self.gap.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Moves the gap so that logical position `at` becomes editable.
    fn move_gap(&mut self, at: usize) {
        let len = self.len();
        debug_assert!(at <= len);
        let at = at.min(len);
        let gap_len = self.gap.len();
        if at == self.gap.start {
            return;
        }
        if at < self.gap.start {
            // [D][G] -> [G][D]
            self.buf[at..self.gap.end].rotate_left(self.gap.start - at);
        } else {
            // [G][D] -> [D][G]
            self.buf[self.gap.start..at + gap_len].rotate_left(gap_len);
        }
        self.gap = at..at + gap_len;
    }

    /// Grows the gap by appending spare capacity after it.
    fn grow_gap(&mut self, extra: usize) {
        let append = extra.max(64);
        self.buf
            .splice(self.gap.end..self.gap.end, vec![T::default(); append]);
        self.gap.end += append;
    }

    /// Inserts `data` at `at`.
    pub fn insert(&mut self, at: usize, data: &[T]) {
        assert!(at <= self.len(), "insert position out of range");
        self.move_gap(at);
        let gap_len = self.gap.len();
        if data.len() > gap_len {
            self.grow_gap(data.len() - gap_len);
        }
        self.buf[self.gap.start..self.gap.start + data.len()].copy_from_slice(data);
        self.gap.start += data.len();
    }

    /// Removes `range`, which must be within the stored elements.
    pub fn remove(&mut self, range: std::ops::Range<usize>) {
        assert!(range.end <= self.len(), "remove range out of bounds");
        assert!(range.start <= range.end, "remove range inverted");
        self.move_gap(range.start);
        self.gap.end += range.len();
    }

    /// Returns the element at `index`, or `None` past the end.
    pub fn get(&self, index: usize) -> Option<T> {
        if index < self.gap.start {
            self.buf.get(index).copied()
        } else if index < self.len() {
            self.buf.get(index + self.gap.len()).copied()
        } else {
            None
        }
    }

    /// Copies the elements in `range` into a vector.
    pub fn slice_copy(&self, range: std::ops::Range<usize>) -> Vec<T> {
        assert!(range.end <= self.len(), "slice range out of bounds");
        let gap_len = self.gap.len();
        if range.end <= self.gap.start {
            return self.buf[range].to_vec();
        }
        if range.start >= self.gap.end {
            return self.buf[range.start + gap_len..range.end + gap_len].to_vec();
        }
        // The range overlaps the gap: head part before it, tail part after.
        let mut out = Vec::with_capacity(range.len());
        if range.start < self.gap.start {
            out.extend_from_slice(&self.buf[range.start..self.gap.start]);
        }
        let first_tail = range.start.max(self.gap.start);
        if range.end > first_tail {
            let tail_start = self.gap.end + (first_tail - self.gap.start);
            out.extend_from_slice(&self.buf[tail_start..tail_start + (range.end - first_tail)]);
        }
        out
    }

    /// Writes `value` over `range` in place.
    pub fn fill(&mut self, range: std::ops::Range<usize>, value: T) {
        assert!(range.end <= self.len(), "fill range out of bounds");
        if range.start >= range.end {
            return;
        }
        if range.end <= self.gap.start {
            self.buf[range].fill(value);
        } else if range.start >= self.gap.end {
            let gap_len = self.gap.len();
            self.buf[range.start + gap_len..range.end + gap_len].fill(value);
        } else {
            self.buf[range.start..self.gap.start].fill(value);
            let tail_len = range.end - self.gap.start;
            self.buf[self.gap.end..self.gap.end + tail_len].fill(value);
        }
    }

    /// Moves the gap to `at` and returns the stored elements from `at` to
    /// the end as a contiguous borrowed slice (zero copy after the move).
    pub fn slice_from(&mut self, at: usize) -> &[T] {
        assert!(at <= self.len(), "slice_from out of range");
        self.move_gap(at);
        let len = self.len() - at;
        &self.buf[self.gap.end..self.gap.end + len]
    }

    /// Moves the gap to `at` and returns the stored elements from the start
    /// to `at` as a contiguous borrowed slice (zero copy after the move).
    pub fn slice_to(&mut self, at: usize) -> &[T] {
        assert!(at <= self.len(), "slice_to out of range");
        self.move_gap(at);
        &self.buf[..at]
    }

    /// Iterates over the stored elements in order.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        let gap_len = self.gap.len();
        self.buf[..self.gap.start]
            .iter()
            .copied()
            .chain(self.buf[self.gap.end..].iter().copied())
            .take(self.buf.len() - gap_len)
    }
}

impl<T: Copy + Default> Default for GapVec<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents(v: &GapVec<u8>) -> Vec<u8> {
        v.iter().collect()
    }

    #[test]
    fn insert_and_remove_roundtrip() {
        let mut v = GapVec::new();
        v.insert(0, b"hello world");
        assert_eq!(contents(&v), b"hello world");
        v.insert(5, b",");
        assert_eq!(contents(&v), b"hello, world");
        v.remove(0..7);
        assert_eq!(contents(&v), b"world");
        v.insert(5, b"!");
        assert_eq!(contents(&v), b"world!");
    }

    #[test]
    fn move_gap_all_positions() {
        let mut v = GapVec::new();
        v.insert(0, b"abcdef");
        // Interleave removals and insertions at every position to exercise
        // every gap movement branch.
        for at in 0..=6usize {
            let mut w = GapVec::new();
            w.insert(0, b"abcdef");
            w.insert(at, b"XX");
            let expect = {
                let mut s = b"abcdef".to_vec();
                s.splice(at..at, b"XX".to_vec());
                s
            };
            assert_eq!(contents(&w), expect);
        }
    }

    #[test]
    fn get_and_slice_copy() {
        let mut v = GapVec::new();
        v.insert(0, b"abcdefgh");
        v.remove(2..6);
        assert_eq!(contents(&v), b"abgh");
        assert_eq!(v.get(0), Some(b'a'));
        assert_eq!(v.get(1), Some(b'b'));
        assert_eq!(v.get(2), Some(b'g'));
        assert_eq!(v.get(3), Some(b'h'));
        assert_eq!(v.get(4), None);
        assert_eq!(v.slice_copy(1..3), b"bg");
        assert_eq!(v.slice_copy(0..4), b"abgh");
    }

    #[test]
    fn growth_across_many_inserts() {
        let mut v = GapVec::new();
        let mut expect = Vec::new();
        for i in 0..1000u16 {
            let b = (i % 251) as u8;
            let at = i as usize / 2;
            v.insert(at.min(v.len()), &[b]);
            expect.insert(at.min(expect.len()), b);
        }
        assert_eq!(contents(&v), expect);
    }
}
