//! Indicator decorations over the document (upstream `Decoration.cxx`).
//!
//! One [`RunStyles`] per indicator id, plus the host-visible indicator
//! attributes (style, colour, under-flag). Decoration values shift with
//! document edits; empty decorations are dropped, exactly like the upstream
//! `DecorationList`.
//!
//! Attribute values are stored so hosts can set and read them; rendering
//! belongs to the view layer.

use crate::runstyles::{FillResult, RunStyles};

/// Upstream `IndicatorNumbers::Ime`: indicators at or above this id are
/// input-method decorations and are excluded from `SCI_INDICATORALLONFOR`.
pub const INDICATOR_IME: usize = 32;

/// Upstream `IndicatorNumbers::Max`: the highest indicator id.
pub const INDICATOR_MAX: usize = 43;

/// Host-visible attributes of one indicator (upstream `Indicator` in
/// `Indicator.h` / `ViewStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndicatorAttributes {
    /// `IndicatorStyle` value (upstream default `Plain`).
    pub style: i32,
    /// Fill colour as `0xRRGGBB` (upstream default black).
    pub fore: u32,
    /// Draw under the text instead of over it.
    pub under: bool,
    /// Hover style (`SCI_INDICSETHOVERSTYLE`; defaults to the plain style).
    pub hover_style: i32,
    /// Hover fill colour as `0xRRGGBB` (`SCI_INDICSETHOVERFORE`).
    pub hover_fore: u32,
    /// `SCI_INDICSETFLAGS` bits (squash/outline behaviour for the view).
    pub flags: i32,
    /// Stroke width fraction (`SCI_INDICSETSTROKEWIDTH`; 100 = 1px).
    pub stroke_width: i32,
    /// Fill alpha (`SCI_INDICSETALPHA`; 0..=255, default 30? upstream
    /// SC_ALPHA_NOALPHA=0, the view default is opaque via alpha 255).
    pub alpha: i32,
    /// Outline alpha (`SCI_INDICSETOUTLINEALPHA`).
    pub outline_alpha: i32,
}

impl Default for IndicatorAttributes {
    fn default() -> Self {
        Self {
            style: 0,
            fore: 0,
            under: false,
            hover_style: 0,
            hover_fore: 0,
            flags: 0,
            // Upstream defaults the stroke width to 100 (1 pixel).
            stroke_width: 100,
            alpha: 255,
            outline_alpha: 255,
        }
    }
}
#[derive(Debug, Default)]
pub struct Decorations {
    current_indicator: usize,
    current_value: i32,
    length: usize,
    /// Sorted by indicator id.
    list: Vec<(usize, RunStyles)>,
    attributes: Vec<IndicatorAttributes>,
}

impl Decorations {
    pub fn new() -> Self {
        Self {
            current_indicator: 0,
            // Upstream SetCurrentValue clamps 0 to 1.
            current_value: 1,
            length: 0,
            list: Vec::new(),
            attributes: vec![IndicatorAttributes::default(); INDICATOR_MAX + 1],
        }
    }

    pub fn current_indicator(&self) -> usize {
        self.current_indicator
    }

    pub fn set_current_indicator(&mut self, indicator: usize) {
        self.current_indicator = indicator;
        // Upstream resets the fill value so hosts start with 1 again.
        self.current_value = 1;
    }

    pub fn current_value(&self) -> i32 {
        self.current_value
    }

    pub fn set_current_value(&mut self, value: i32) {
        self.current_value = if value == 0 { 1 } else { value };
    }

    fn slot(&self, indicator: usize) -> Option<usize> {
        self.list.iter().position(|&(id, _)| id == indicator)
    }

    /// Sets `value` over `[position, position + fill_length)` on the current
    /// indicator, creating the decoration on demand and dropping it when it
    /// becomes empty (upstream `DecorationList::FillRange`).
    pub fn fill_range(&mut self, position: usize, value: i32, fill_length: usize) -> FillResult {
        let indicator = self.current_indicator;
        let slot = match self.slot(indicator) {
            Some(slot) => slot,
            None => {
                let mut rs = RunStyles::new();
                rs.insert_space(0, self.length);
                let at = self.list.partition_point(|&(id, _)| id < indicator);
                self.list.insert(at, (indicator, rs));
                self.list
                    .iter()
                    .position(|&(id, _)| id == indicator)
                    .expect("just inserted")
            }
        };
        let result = self.list[slot].1.fill_range(position, value, fill_length);
        if self.list[slot].1.is_empty() {
            self.list.remove(slot);
        }
        result
    }

    /// Shifts decoration values for an insertion (upstream `InsertSpace`).
    pub fn insert_space(&mut self, position: usize, insert_length: usize) {
        self.length += insert_length;
        for (_, rs) in &mut self.list {
            rs.insert_space(position, insert_length);
        }
    }

    /// Shifts decoration values for a deletion, dropping empty decorations
    /// (upstream `DeleteRange` / `DeleteAnyEmpty`).
    pub fn delete_range(&mut self, position: usize, delete_length: usize) {
        self.length -= delete_length.min(self.length);
        for (_, rs) in &mut self.list {
            rs.delete_range(position, delete_length);
        }
        self.list.retain(|(_, rs)| !rs.is_empty());
    }

    /// Bit mask of indicators with a non-zero value at `position`; IME and
    /// higher ids are excluded (upstream `AllOnFor`).
    pub fn all_on_for(&self, position: usize) -> i32 {
        let mut mask = 0;
        for &(id, ref rs) in &self.list {
            if rs.value_at(position) != 0 && id < INDICATOR_IME {
                mask |= 1 << id;
            }
        }
        mask
    }

    /// Value of one indicator at `position`; zero without a decoration.
    pub fn value_at(&self, indicator: usize, position: usize) -> i32 {
        self.slot(indicator)
            .map_or(0, |slot| self.list[slot].1.value_at(position))
    }

    /// Start of the run containing `position` for one indicator.
    pub fn start(&self, indicator: usize, position: usize) -> usize {
        self.slot(indicator)
            .map_or(0, |slot| self.list[slot].1.start_run(position))
    }

    /// End of the run containing `position` for one indicator.
    pub fn end(&self, indicator: usize, position: usize) -> usize {
        self.slot(indicator)
            .map_or(0, |slot| self.list[slot].1.end_run(position))
    }

    /// Indicator attribute access; ids above `INDICATOR_MAX` are ignored.
    pub fn set_attribute(
        &mut self,
        indicator: usize,
        apply: impl FnOnce(&mut IndicatorAttributes),
    ) {
        if let Some(slot) = self.attributes.get_mut(indicator) {
            apply(slot);
        }
    }

    pub fn attribute(&self, indicator: usize) -> Option<IndicatorAttributes> {
        self.attributes.get(indicator).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_creates_and_clear_drops_decoration() {
        let mut decorations = Decorations::new();
        decorations.insert_space(0, 20);
        decorations.set_current_indicator(1);
        assert_eq!(decorations.value_at(1, 4), 0);
        let result = decorations.fill_range(2, 3, 4);
        assert!(result.changed);
        assert_eq!(decorations.value_at(1, 4), 3);
        assert_eq!(decorations.value_at(1, 8), 0);
        // Clear the whole span: the decoration disappears again.
        decorations.fill_range(2, 0, 4);
        assert_eq!(decorations.value_at(1, 4), 0);
    }

    #[test]
    fn all_on_for_skips_ime_range() {
        let mut decorations = Decorations::new();
        decorations.insert_space(0, 10);
        decorations.set_current_indicator(1);
        decorations.fill_range(0, 1, 5);
        decorations.set_current_indicator(33);
        decorations.fill_range(0, 1, 5);
        assert_eq!(decorations.all_on_for(0), 0b10, "indicator 33 excluded");
    }

    #[test]
    fn values_shift_with_edits() {
        let mut decorations = Decorations::new();
        decorations.insert_space(0, 20);
        decorations.set_current_indicator(2);
        decorations.fill_range(4, 9, 4); // [4, 8)
        decorations.insert_space(5, 3); // insert inside the run
        assert_eq!(decorations.value_at(2, 4), 9);
        assert_eq!(decorations.value_at(2, 8), 9, "run extended");
        assert_eq!(decorations.value_at(2, 11), 0);
        decorations.delete_range(3, 2); // delete before the run
        assert_eq!(decorations.value_at(2, 3), 9, "run shifted back");
        assert_eq!(decorations.value_at(2, 7), 9, "run now ends at 9");
        assert_eq!(decorations.value_at(2, 9), 0);
    }

    #[test]
    fn attributes_have_upstream_defaults() {
        let mut decorations = Decorations::new();
        let attrs = decorations.attribute(0).expect("in range");
        assert_eq!(attrs.style, 0, "Plain");
        assert_eq!(attrs.fore, 0, "black");
        assert!(!attrs.under);
        decorations.set_attribute(5, |a| {
            a.style = 2;
            a.fore = 0x00FF00;
            a.under = true;
        });
        let attrs = decorations.attribute(5).expect("in range");
        assert_eq!(attrs.style, 2);
        assert_eq!(attrs.fore, 0x00FF00);
        assert!(attrs.under);
        assert!(decorations.attribute(44).is_none(), "above INDICATOR_MAX");
    }

    #[test]
    fn current_value_clamps_zero_to_one() {
        let mut decorations = Decorations::new();
        decorations.set_current_value(0);
        assert_eq!(decorations.current_value(), 1);
        decorations.set_current_value(4);
        assert_eq!(decorations.current_value(), 4);
    }
}
