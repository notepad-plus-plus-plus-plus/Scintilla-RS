//! Host-visible style, margin, and marker definition tables.
//!
//! Upstream keeps these in `ViewStyle`; this engine stores the definitions
//! so hosts (and a future renderer) read back what they set. Document
//! styling bytes (`styles` in `Document`) index into the style table.

/// Highest style index (`STYLE_MAX`).
pub const STYLE_MAX: usize = 255;

/// The default style index (`STYLE_DEFAULT`).
pub const STYLE_DEFAULT: usize = 32;

/// `SC_FONT_SIZE_MULTIPLIER`: fractional sizes are multiplied by this.
pub const FONT_SIZE_MULTIPLIER: i32 = 100;

/// `SC_WEIGHT_NORMAL`.
pub const WEIGHT_NORMAL: i32 = 400;

/// `SC_WEIGHT_BOLD`.
pub const WEIGHT_BOLD: i32 = 700;

/// `SC_CASE_MIXED`.
pub const CASE_MIXED: i32 = 0;

/// Number of margins (`SC_MAX_MARGIN`).
pub const SC_MAX_MARGIN: usize = 5;

/// `SC_MASK_FOLDERS`: the default margin mask.
pub const MASK_FOLDERS: u32 = 0xFE0_0000;

/// `SC_MARGIN_SYMBOL`.
pub const MARGIN_SYMBOL: i32 = 0;

/// One style definition (`StyleAttributes`-shaped fields of upstream
/// `ViewStyle`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleDefinition {
    /// Foreground colour as `0xRRGGBB`.
    pub fore: u32,
    /// Background colour as `0xRRGGBB`.
    pub back: u32,
    /// Bold flag (drives `weight` when set through `SCI_STYLESETBOLD`).
    pub bold: bool,
    pub italic: bool,
    /// `SCI_STYLESETSIZEFRACTIONAL` value (default size 10 × 100).
    pub size_fractional: i32,
    /// Font face name bytes.
    pub font: Vec<u8>,
    /// The style fills to the end of the line.
    pub eol_filled: bool,
    pub underline: bool,
    /// `SC_CASE_*` value (default mixed).
    pub case: i32,
    /// `SC_CHARSET_*` value (default 0).
    pub character_set: i32,
    /// `SC_WEIGHT_*` value (default normal).
    pub weight: i32,
    /// The style acts as a hotspot.
    pub hotspot: bool,
    /// `SCI_STYLESETCHECKMONOSPACED` flag.
    pub check_monospaced: bool,
    /// `SCI_STYLESETVISIBLE` flag (default on).
    pub visible: bool,
    /// `SCI_STYLESETCHANGEABLE` flag (default on).
    pub changeable: bool,
    /// `SCI_STYLESETSTRETCH` (`FontStretch`).
    pub stretch: i32,
    /// `SCI_STYLESETINVISIBLEREPRESENTATION` bytes.
    pub invisible_representation: Vec<u8>,
}

impl Default for StyleDefinition {
    fn default() -> Self {
        Self {
            fore: 0,
            back: 0xFF_FF_FF,
            bold: false,
            italic: false,
            size_fractional: 10 * FONT_SIZE_MULTIPLIER,
            font: Vec::new(),
            eol_filled: false,
            underline: false,
            case: CASE_MIXED,
            character_set: 0,
            weight: WEIGHT_NORMAL,
            hotspot: false,
            check_monospaced: false,
            visible: true,
            changeable: true,
            stretch: 0,
            invisible_representation: Vec::new(),
        }
    }
}

/// The 256 style definitions, indexable by the document styling bytes.
#[derive(Debug, Clone)]
pub struct StyleTable {
    styles: Vec<StyleDefinition>,
}

impl Default for StyleTable {
    fn default() -> Self {
        Self {
            styles: vec![StyleDefinition::default(); STYLE_MAX + 1],
        }
    }
}

impl StyleTable {
    pub fn get(&self, style: usize) -> &StyleDefinition {
        &self.styles[style.min(STYLE_MAX)]
    }

    pub fn get_mut(&mut self, style: usize) -> &mut StyleDefinition {
        let style = style.min(STYLE_MAX);
        &mut self.styles[style]
    }

    /// Upstream `StyleClearAll`: every style becomes a copy of the default.
    pub fn clear_all(&mut self) {
        let default = self.styles[STYLE_DEFAULT].clone();
        for style in &mut self.styles {
            *style = default.clone();
        }
    }

    /// Upstream `StyleResetDefault`: the default style returns to its
    /// initial definition.
    pub fn reset_default(&mut self) {
        self.styles[STYLE_DEFAULT] = StyleDefinition::default();
    }
}

/// One margin definition (upstream `Margin`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarginDefinition {
    /// `SC_MARGIN_*` value.
    pub margin_type: i32,
    /// Width in pixels.
    pub width: isize,
    /// Marker mask shown in this margin.
    pub mask: u32,
    /// Clicks in this margin send `SCN_MARGINCLICK`.
    pub sensitive: bool,
    /// `SC_CURSOR*` value for the margin.
    pub cursor: i32,
    /// Background colour for `SC_MARGIN_COLOUR` margins.
    pub back: u32,
}

impl Default for MarginDefinition {
    fn default() -> Self {
        Self {
            margin_type: MARGIN_SYMBOL,
            width: 0,
            mask: MASK_FOLDERS,
            sensitive: false,
            cursor: -1,
            back: 0,
        }
    }
}

/// The five margin definitions.
#[derive(Debug, Clone)]
pub struct MarginTable {
    margins: Vec<MarginDefinition>,
    /// The number of margins shown (`SCI_SETMARGINS`).
    count: usize,
}

impl Default for MarginTable {
    fn default() -> Self {
        Self {
            margins: vec![MarginDefinition::default(); SC_MAX_MARGIN],
            // Upstream ViewStyle starts with one margin shown.
            count: 1,
        }
    }
}

impl MarginTable {
    pub fn get(&self, margin: usize) -> &MarginDefinition {
        &self.margins[margin.min(SC_MAX_MARGIN - 1)]
    }

    pub fn get_mut(&mut self, margin: usize) -> &mut MarginDefinition {
        let margin = margin.min(SC_MAX_MARGIN - 1);
        &mut self.margins[margin]
    }

    /// Upstream `SetMargins`: change the number of shown margins.
    pub fn set_visible_count(&mut self, count: usize) {
        self.count = count.min(SC_MAX_MARGIN);
    }

    /// Upstream `GetMargins`: the number of shown margins.
    pub fn visible_count(&self) -> usize {
        self.count
    }
}

/// One marker definition (upstream `Marker`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerDefinition {
    /// `SC_MARK_*` symbol.
    pub symbol: i32,
    /// Foreground colour as `0xRRGGBB`.
    pub fore: u32,
    /// Background colour as `0xRRGGBB`.
    pub back: u32,
    /// Selected-state background (`SCI_MARKERSETBACKSELECTED`).
    pub back_selected: u32,
    /// Stroke width fraction (`SCI_MARKERSETSTROKEWIDTH`, 100 = 1px).
    pub stroke_width: i32,
    /// `SC_ALPHA_*` value (`SCI_MARKERSETALPHA`; NoAlpha resets to
    /// opaque + base layer like upstream).
    pub alpha: i32,
    /// `Layer` value (`SCI_MARKERSETLAYER`).
    pub layer: i32,
    /// `SCI_MARKERENABLEHIGHLIGHT` flag (enabled by default upstream).
    pub highlight: bool,
    /// RGBA image pixel bytes (`SCI_MARKERDEFINERGBAIMAGE`,
    /// `SCI_REGISTERRGBAIMAGE`) with the declared width/height.
    pub rgba_image: Vec<u8>,
    /// RGBA image width in pixels (set via `SCI_RGBAIMAGESETWIDTH`).
    pub rgba_width: i32,
    /// RGBA image height in pixels.
    pub rgba_height: i32,
    /// XPM image bytes for `SCI_MARKERDEFINEPIXMAP`.
    pub pixmap: Vec<u8>,
}

impl Default for MarkerDefinition {
    fn default() -> Self {
        Self {
            // Upstream defaults the marker symbols to SC_MARK_CIRCLE.
            symbol: 2,
            fore: 0,
            back: 0xFF_FF_FF,
            back_selected: 0,
            stroke_width: 100,
            alpha: 256,
            layer: 0,
            highlight: true,
            rgba_image: Vec::new(),
            rgba_width: 0,
            rgba_height: 0,
            pixmap: Vec::new(),
        }
    }
}

/// The 32 marker definitions (`MARKER_MAX` + 1).
#[derive(Debug, Clone)]
pub struct MarkerTable {
    defs: Vec<MarkerDefinition>,
}

impl MarkerTable {
    pub fn get(&self, marker: usize) -> &MarkerDefinition {
        &self.defs[marker.min(crate::perline::MARKER_MAX as usize)]
    }

    pub fn get_mut(&mut self, marker: usize) -> &mut MarkerDefinition {
        let marker = marker.min(crate::perline::MARKER_MAX as usize);
        &mut self.defs[marker]
    }
}

impl std::default::Default for MarkerTable {
    fn default() -> Self {
        Self {
            defs: vec![MarkerDefinition::default(); crate::perline::MARKER_MAX as usize + 1],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_defaults_and_clear_all() {
        let mut table = StyleTable::default();
        assert_eq!(table.get(STYLE_DEFAULT).size_fractional, 1000);
        assert_eq!(table.get(STYLE_DEFAULT).weight, WEIGHT_NORMAL);
        table.get_mut(STYLE_DEFAULT).fore = 0x112233;
        table.clear_all();
        assert_eq!(table.get(200).fore, 0x112233, "every style copied");
        table.reset_default();
        assert_eq!(table.get(STYLE_DEFAULT).fore, 0);
    }

    #[test]
    fn margin_bounds_and_counts() {
        let mut table = MarginTable::default();
        table.get_mut(SC_MAX_MARGIN + 10).width = 20;
        assert_eq!(table.get(SC_MAX_MARGIN + 10).width, 20, "clamped to 4");
        assert_eq!(table.visible_count(), 1);
        table.set_visible_count(2);
        assert_eq!(table.visible_count(), 2);
    }

    #[test]
    fn marker_table_clamps() {
        let mut table = MarkerTable::default();
        table.get_mut(crate::perline::MARKER_MAX as usize).symbol = 9;
        assert_eq!(table.get(crate::perline::MARKER_MAX as usize).symbol, 9);
        // Oversized indexes clamp to the same modified entry.
        assert_eq!(table.get(usize::MAX).symbol, 9, "clamped to MARKER_MAX");
        assert_eq!(
            table.get(0).symbol,
            2,
            "an untouched marker keeps its default"
        );
    }
}
