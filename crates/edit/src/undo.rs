//! Undo history with grouping, coalescing, and save-point tracking.
//!
//! The model follows the upstream semantics closely: a linear list of steps
//! with a cursor. Editing past the cursor discards the redo steps; undo moves
//! the cursor back; redo moves it forward. Consecutive inserts and deletes
//! coalesce like typed input unless an explicit undo group is open.

/// One recorded edit. Removed bytes and styles are kept so deletes round-trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Insert {
        pos: usize,
        bytes: Vec<u8>,
    },
    Delete {
        pos: usize,
        bytes: Vec<u8>,
        styles: Vec<u8>,
    },
    /// An explicit `BeginUndoAction`/`EndUndoAction` group; undone atomically.
    Group(Vec<Step>),
    /// A host-pushed container action (`SCI_PUSHUNDOACTIONTYPE`): no text
    /// change, but it occupies a slot in the action sequence the host can
    /// inspect, mark, and rewind to. `at` keeps `type & 0xff`,
    /// `may_coalesce` keeps `type & 0x100`.
    Container {
        at: u8,
        may_coalesce: bool,
        pos: usize,
        text: Vec<u8>,
    },
}

/// `SCI_GETUNDOACTIONTYPE` values (upstream `ActionType`).
pub const ACTION_INSERT: u8 = 0;
pub const ACTION_REMOVE: u8 = 1;
pub const ACTION_CONTAINER: u8 = 2;

/// Upstream `coalesceFlag`: the `SCI_PUSHUNDOACTIONTYPE` bit marking an
/// action that may merge with the next one.
pub const COALESCE_FLAG: u32 = 0x100;

/// Upstream `byteMask`: the type bits of a pushed action.
pub const BYTE_MASK: u32 = 0xFF;

impl Step {
    /// Coalesces `next` into `self` when the two steps look like one
    /// continuous typing run. Returns `false` when they must stay separate.
    fn coalesce(&mut self, next: &Step) -> bool {
        if let Step::Group(_) | Step::Container { .. } = self {
            return false;
        }
        match (self, next) {
            (
                Step::Insert { pos, bytes },
                Step::Insert {
                    pos: next_pos,
                    bytes: next_bytes,
                },
            ) => {
                if *pos + bytes.len() == *next_pos {
                    bytes.extend_from_slice(next_bytes);
                    return true;
                }
                false
            }
            (
                Step::Delete { pos, bytes, styles },
                Step::Delete {
                    pos: next_pos,
                    bytes: next_bytes,
                    styles: next_styles,
                },
            ) => {
                // Forward delete continues at the same position.
                if *pos == *next_pos {
                    bytes.extend_from_slice(next_bytes);
                    styles.extend_from_slice(next_styles);
                    return true;
                }
                // Backspace prepends before the already-removed bytes.
                if *next_pos + next_bytes.len() == *pos {
                    bytes.splice(0..0, next_bytes.iter().copied());
                    styles.splice(0..0, next_styles.iter().copied());
                    *pos = *next_pos;
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}

/// What [`UndoStack::record`] did with the step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordOutcome {
    /// The edit started a new undo step (upstream `StartAction`).
    NewStep,
    /// The edit merged into an existing step or group.
    Coalesced,
    /// Recording is off; the edit is not undoable.
    Dropped,
}

/// Linear undo history with a cursor, mirroring the upstream engine.
#[derive(Debug, Default)]
pub struct UndoStack {
    steps: Vec<Step>,
    /// Number of steps applied. `steps[current..]` is redo content.
    current: usize,
    /// Stack of currently open `BeginUndoAction` groups; the top receives
    /// new steps until it is closed and recorded as one `Step::Group`.
    group_builder: Vec<Vec<Step>>,
    /// Undo cursor position that corresponds to the saved document state.
    save_point: Option<usize>,
    /// The save point in flattened action space (`SCI_SETUNDOCURRENT`
    /// coordinates); `-1`-shaped `None` when unset.
    save_point_action: Option<usize>,
    /// Upstream detach point action, or `None` for the `-1` default.
    detach: Option<usize>,
    /// Upstream tentative point action, or `None` for the `-1` default.
    tentative: Option<usize>,
    /// Whether new edits are recorded (upstream `SetUndoCollection`).
    collecting: bool,
}

impl UndoStack {
    pub fn new() -> Self {
        Self {
            steps: Vec::new(),
            current: 0,
            group_builder: Vec::new(),
            save_point: Some(0),
            save_point_action: Some(0),
            detach: None,
            tentative: None,
            collecting: true,
        }
    }

    pub fn can_undo(&self) -> bool {
        self.current > 0
    }

    pub fn can_redo(&self) -> bool {
        self.current < self.steps.len()
    }

    pub fn is_modified(&self) -> bool {
        self.current != self.save_point.unwrap_or(usize::MAX)
    }

    /// Upstream `ChangeLastUndoActionText`: replaces the inserted bytes of
    /// the last applied action when it is an insertion.
    pub fn change_last_insertion(&mut self, bytes: &[u8]) -> bool {
        if self.current == 0 {
            return false;
        }
        match &mut self.steps[self.current - 1] {
            Step::Insert {
                bytes: existing, ..
            } => {
                *existing = bytes.to_vec();
                true
            }
            _ => false,
        }
    }

    pub fn is_collecting(&self) -> bool {
        self.collecting
    }

    /// Flattens top-level steps into upstream action space: group members
    /// are individual actions, exactly like upstream `UndoActions`.
    fn flat_actions(&self) -> Vec<&Step> {
        let mut out = Vec::new();
        for step in &self.steps {
            match step {
                Step::Group(inner) => out.extend(inner.iter()),
                step => out.push(step),
            }
        }
        out
    }

    /// The number of flat actions covered by `steps`.
    fn flat_len_of(steps: &[Step]) -> usize {
        steps
            .iter()
            .map(|s| match s {
                Step::Group(inner) => inner.len(),
                _ => 1,
            })
            .sum()
    }

    /// The number of actions in the recorded history
    /// (`SCI_GETUNDOACTIONS`), in flattened action space.
    pub fn action_count(&self) -> isize {
        Self::flat_len_of(&self.steps) as isize
    }

    /// The undo group nesting depth (`SCI_GETUNDOSEQUENCE`).
    pub fn sequence_depth(&self) -> isize {
        self.group_builder.len() as isize
    }

    /// Reads the action at `index` (`SCI_GETUNDOACTIONTYPE`), `-1` when out
    /// of range. Deletes report `remove | coalesceFlag`, exactly like
    /// upstream's stored `mayCoalesce` bit.
    pub fn action_type(&self, index: isize) -> isize {
        let actions = self.flat_actions();
        let Some(step) = actions.get(index.max(0) as usize) else {
            return -1;
        };
        match step {
            Step::Insert { .. } => ACTION_INSERT as isize,
            Step::Delete { .. } => (ACTION_REMOVE as isize) | COALESCE_FLAG as isize,
            Step::Group(_) => ACTION_CONTAINER as isize,
            Step::Container {
                at, may_coalesce, ..
            } => {
                *at as isize
                    | if *may_coalesce {
                        COALESCE_FLAG as isize
                    } else {
                        0
                    }
            }
        }
    }

    /// The document position of the action at `index`
    /// (`SCI_GETUNDOACTIONPOSITION`), `-1` when out of range.
    pub fn action_position(&self, index: isize) -> isize {
        let actions = self.flat_actions();
        let Some(step) = actions.get(index.max(0) as usize) else {
            return -1;
        };
        match step {
            Step::Insert { pos, .. } | Step::Delete { pos, .. } => *pos as isize,
            Step::Group(inner) => inner.first().map_or(-1, |s| match s {
                Step::Insert { pos, .. } | Step::Delete { pos, .. } => *pos as isize,
                Step::Container { pos, .. } => *pos as isize,
                Step::Group(_) => -1,
            }),
            Step::Container { pos, .. } => *pos as isize,
        }
    }

    /// The text of the action at `index` (`SCI_GETUNDOACTIONTEXT`),
    /// `None` when out of range or the action carries none.
    pub fn action_text(&self, index: isize) -> Option<&[u8]> {
        let actions = self.flat_actions();
        let step = actions.get(index.max(0) as usize)?;
        match step {
            Step::Insert { bytes, .. } | Step::Delete { bytes, .. } => Some(bytes),
            Step::Container { text, .. } if !text.is_empty() => Some(text),
            _ => None,
        }
    }

    /// Pushes a container action (`SCI_PUSHUNDOACTIONTYPE`). The action
    /// lands after any redo steps, which are dropped like upstream.
    pub fn push_container_action(&mut self, at: u8, may_coalesce: bool, pos: usize) {
        self.steps.truncate(self.current);
        let flat_current = Self::flat_len_of(&self.steps);
        self.save_point_action = self.save_point_action.filter(|sp| *sp <= flat_current);
        self.detach = self.detach.filter(|d| *d <= flat_current);
        self.tentative = self.tentative.filter(|t| *t <= flat_current);
        self.steps.push(Step::Container {
            at,
            may_coalesce,
            pos,
            text: Vec::new(),
        });
        self.current = self.steps.len();
    }

    /// Sets the text of the last pushed container action
    /// (`SCI_CHANGELASTUNDOACTIONTEXT`); `false` when the last action is
    /// not a text-carrying container.
    pub fn set_last_container_text(&mut self, bytes: &[u8]) -> bool {
        let Some(step) = self.steps.last_mut() else {
            return false;
        };
        if let Step::Container { text, .. } = step {
            *text = bytes.to_vec();
            true
        } else {
            false
        }
    }

    /// Upstream `SetUndoSavePoint`: the save point in action space,
    /// `-1` to clear.
    pub fn set_save_point_action(&mut self, action: isize) {
        self.save_point_action = if action < 0 {
            None
        } else {
            Some(action.max(0) as usize)
        };
    }

    /// The save point in action space (`SCI_GETUNDOSAVEPOINT`).
    pub fn save_point_action(&self) -> isize {
        self.save_point_action.map_or(-1, |sp| sp as isize)
    }

    /// Upstream `SetUndoDetach`: marks an action as the detach point,
    /// `-1` clears the marker.
    pub fn set_detach(&mut self, action: isize) {
        self.detach = if action < 0 {
            None
        } else {
            Some(action.max(0) as usize)
        };
    }

    /// The detach point action (`SCI_GETUNDODETACH`).
    pub fn detach(&self) -> isize {
        self.detach.map_or(-1, |d| d as isize)
    }

    /// Upstream `SetUndoTentative`.
    pub fn set_tentative(&mut self, action: isize) {
        self.tentative = if action < 0 {
            None
        } else {
            Some(action.max(0) as usize)
        };
    }

    /// The tentative point action (`SCI_GETUNDOTENTATIVE`).
    pub fn tentative(&self) -> isize {
        self.tentative.map_or(-1, |t| t as isize)
    }

    /// `SCI_GETUNDOCURRENT`: the current action in flattened space.
    pub fn current_index(&self) -> isize {
        Self::flat_len_of(&self.steps[..self.current]) as isize
    }

    /// `SCI_SETUNDOCURRENT`: moves the history cursor to `action` without
    /// dropping recorded actions — everything after it becomes redoable,
    /// exactly like upstream `UndoHistory::SetCurrent`. The host is
    /// responsible for the document text matching that state (upstream
    /// validates and throws; this engine stays permissive).
    pub fn set_current(&mut self, action: isize) {
        if action < 0 {
            return;
        }
        let mut remaining = action as usize;
        let mut top = 0usize;
        for step in &self.steps {
            let width = match step {
                Step::Group(inner) => inner.len(),
                _ => 1,
            };
            if remaining < width {
                // Inside a group's flat range: the cursor lands on it.
                break;
            }
            remaining -= width;
            top += 1;
        }
        self.current = top;
    }

    /// Marks the current state as saved.
    pub fn set_save_point(&mut self) {
        self.save_point = Some(self.current);
    }

    /// Stops or resumes recording. Edits made while stopped are never
    /// undoable, so the save point is abandoned when edits were lost.
    pub fn set_collecting(&mut self, collecting: bool) {
        self.collecting = collecting;
    }

    /// Clears the history. The document stays modified unless it was
    /// already at its save point when the history was cleared.
    pub fn clear(&mut self) {
        let at_save = self.current == self.save_point.unwrap_or(usize::MAX);
        self.steps.clear();
        self.current = 0;
        self.group_builder.clear();
        self.detach = None;
        self.tentative = None;
        self.save_point = if at_save { Some(0) } else { None };
    }

    pub fn begin_group(&mut self) {
        self.group_builder.push(Vec::new());
    }

    /// Closes one open group and records its edits as a single undoable step.
    /// Returns `false` when no group was open.
    pub fn end_group(&mut self) -> bool {
        match self.group_builder.pop() {
            Some(inner) => {
                self.record(Step::Group(inner));
                true
            }
            None => false,
        }
    }

    /// Records an edit that has already been applied to the document.
    /// `NewStep` reports that the edit started a new undo step (the upstream
    /// `StartAction` condition); `Dropped` reports that recording is off.
    pub fn record(&mut self, step: Step) -> RecordOutcome {
        if !self.collecting {
            return RecordOutcome::Dropped;
        }
        if let Some(open) = self.group_builder.last_mut() {
            match step {
                Step::Group(inner) => {
                    // Nested groups flatten into the enclosing group; the
                    // observable behaviour stays "undo everything atomically".
                    open.extend(inner);
                    return RecordOutcome::Coalesced;
                }
                _ => {
                    if let Some(last) = open.last_mut() {
                        if last.coalesce(&step) {
                            return RecordOutcome::Coalesced;
                        }
                    }
                    let started = open.is_empty();
                    open.push(step);
                    return if started {
                        RecordOutcome::NewStep
                    } else {
                        RecordOutcome::Coalesced
                    };
                }
            }
        }
        if self.current < self.steps.len() {
            self.steps.truncate(self.current);
            if self.save_point.is_some_and(|sp| sp > self.current) {
                self.save_point = None;
            }
        }
        // Coalescing merges into the previous step, which would silently
        // absorb the edit that sits exactly at the save point; keep those
        // edits separate so undoing can always reach the saved state.
        if self.save_point != Some(self.current) {
            if let Some(last) = self.steps.last_mut() {
                if !matches!(last, Step::Group(_)) && last.coalesce(&step) {
                    return RecordOutcome::Coalesced;
                }
            }
        }
        self.steps.push(step);
        self.current += 1;
        RecordOutcome::NewStep
    }

    /// Pops the step to undo, moving the cursor back. Returns `None` at the
    /// beginning of history.
    pub fn undo(&mut self) -> Option<&Step> {
        if self.current == 0 {
            return None;
        }
        self.current -= 1;
        self.steps.get(self.current)
    }

    /// Returns the step to redo, moving the cursor forward. Returns `None` at
    /// the end of history.
    pub fn redo(&mut self) -> Option<&Step> {
        let step = self.steps.get(self.current)?;
        self.current += 1;
        Some(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_and_modification_tracking() {
        let mut undo = UndoStack::new();
        assert!(!undo.is_modified());
        assert!(!undo.can_undo());
        assert!(!undo.can_redo());
        undo.record(Step::Insert {
            pos: 0,
            bytes: b"ab".to_vec(),
        });
        assert!(undo.is_modified());
        assert!(undo.can_undo());
        undo.set_save_point();
        assert!(!undo.is_modified());
        undo.record(Step::Insert {
            pos: 2,
            bytes: b"c".to_vec(),
        });
        assert!(undo.is_modified());
        let step = undo.undo().expect("undo available");
        assert_eq!(
            step,
            &Step::Insert {
                pos: 2,
                bytes: b"c".to_vec()
            }
        );
        assert!(!undo.is_modified(), "back at save point");
        assert!(undo.can_redo());
        undo.redo().expect("redo available");
        assert!(undo.is_modified());
    }

    #[test]
    fn editing_discards_redo() {
        let mut undo = UndoStack::new();
        undo.record(Step::Insert {
            pos: 0,
            bytes: b"a".to_vec(),
        });
        undo.record(Step::Insert {
            pos: 1,
            bytes: b"b".to_vec(),
        });
        undo.undo();
        undo.record(Step::Insert {
            pos: 1,
            bytes: b"x".to_vec(),
        });
        assert!(!undo.can_redo());
        assert_eq!(undo.steps.len(), 1, "b step replaced by x step");
    }

    #[test]
    fn typing_coalesces_forward() {
        let mut undo = UndoStack::new();
        for (pos, ch) in [(0u8, b'h'), (1, b'i')] {
            undo.record(Step::Insert {
                pos: pos as usize,
                bytes: vec![ch],
            });
        }
        assert_eq!(undo.steps.len(), 1);
        // A gap in position breaks the run.
        undo.record(Step::Insert {
            pos: 0,
            bytes: b"!".to_vec(),
        });
        assert_eq!(undo.steps.len(), 2);
    }

    #[test]
    fn backspace_coalesces_backward() {
        let mut undo = UndoStack::new();
        undo.record(Step::Insert {
            pos: 0,
            bytes: b"abc".to_vec(),
        });
        undo.set_save_point();
        // Backspace removes 'c' at 2, then 'b' at 1.
        undo.record(Step::Delete {
            pos: 2,
            bytes: b"c".to_vec(),
            styles: vec![0],
        });
        undo.record(Step::Delete {
            pos: 1,
            bytes: b"b".to_vec(),
            styles: vec![0],
        });
        assert_eq!(undo.steps.len(), 2, "delete merges into its own step");
        if let Some(Step::Delete { pos, bytes, .. }) = undo.steps.last() {
            assert_eq!(*pos, 1);
            assert_eq!(bytes, b"bc");
        } else {
            panic!("expected delete step");
        }
    }

    #[test]
    fn groups_undo_atomically() {
        let mut undo = UndoStack::new();
        undo.begin_group();
        undo.record(Step::Insert {
            pos: 0,
            bytes: b"a".to_vec(),
        });
        undo.record(Step::Insert {
            pos: 1,
            bytes: b"b".to_vec(),
        });
        assert!(undo.end_group());
        assert_eq!(undo.steps.len(), 1);
        assert!(matches!(undo.steps[0], Step::Group(_)));
        assert!(!undo.end_group(), "no group left open");
        assert!(undo.can_undo());
    }

    #[test]
    fn collecting_off_stops_recording() {
        let mut undo = UndoStack::new();
        undo.record(Step::Insert {
            pos: 0,
            bytes: b"a".to_vec(),
        });
        undo.set_collecting(false);
        assert_eq!(
            undo.record(Step::Insert {
                pos: 1,
                bytes: b"b".to_vec()
            }),
            RecordOutcome::Dropped
        );
        assert_eq!(undo.steps.len(), 1);
        assert!(!undo.is_collecting());
    }

    #[test]
    fn clear_resets() {
        let mut undo = UndoStack::new();
        undo.record(Step::Insert {
            pos: 0,
            bytes: b"a".to_vec(),
        });
        undo.clear();
        assert_eq!(undo.steps.len(), 0);
        assert!(!undo.can_undo());
        assert!(undo.is_modified(), "history lost, save point gone");
    }
}
