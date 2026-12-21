//! The lexer-interface storage (`SCI_SETPROPERTY` family, upstream
//! `DocumentLexState` / Lexilla's `PropSetSimple`).
//!
//! Scintilla-RS is a pure engine: it stores the properties and keyword
//! lists the host sets so the Lexilla-RS instance can read them through
//! the crate API, but no lexing happens here.

use std::collections::BTreeMap;

/// One allocated sub-style block (upstream `SUBSTYLE` bookkeeping in
/// the lexers: `SubStylesStart(styleBase)` ..= `+length`).
#[derive(Debug, Clone, Default)]
pub struct SubStyleBlock {
    /// The base style this block refines (e.g. `SCE_C_IDENTIFIER`).
    pub base: i32,
    /// How many styles were allocated in this block.
    pub length: i32,
    /// `SCI_SETIDENTIFIERS` words for the first slot of the block,
    /// space-separated like upstream's keyword lists.
    pub identifiers: String,
}

/// The property bag + keyword lists + sub-style allocations
/// (upstream lex state).
#[derive(Debug, Clone, Default)]
pub struct LexState {
    /// `SCI_SETPROPERTY` key/value pairs.
    props: BTreeMap<String, String>,
    /// `SCI_SETKEYWORDS` word lists, keyed by the 0..=8 list index.
    keywords: BTreeMap<usize, String>,
    /// `SCI_SETLEXERLANGUAGE` name.
    lexer_language: String,
    /// The allocated sub-style blocks, keyed by their first style id.
    sub_styles: BTreeMap<i32, SubStyleBlock>,
    /// The distance from a base style to its secondary styles
    /// (`SCI_DISTANCETOSECONDARYSTYLES`; lexers that support secondary
    /// styles report their spacing, 0 when unsupported).
    distance_to_secondary: i32,
}

impl LexState {
    /// `SCI_SETPROPERTY(key, value)`.
    pub fn set_prop(&mut self, key: &str, value: &str) {
        self.props.insert(key.to_string(), value.to_string());
    }

    /// `SCI_GETPROPERTY` / `GETPROPERTYEXPANDED`: the value, or "".
    pub fn prop(&self, key: &str) -> &str {
        self.props.get(key).map_or("", String::as_str)
    }

    /// `SCI_GETPROPERTYINT`: the parsed value, or the default.
    pub fn prop_int(&self, key: &str, default: i32) -> i32 {
        self.props
            .get(key)
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(default)
    }

    /// `SCI_SETKEYWORDS(list, words)`.
    pub fn set_keywords(&mut self, list: usize, words: &str) {
        self.keywords.insert(list, words.to_string());
    }

    /// The word list `list`, or "".
    pub fn keywords(&self, list: usize) -> &str {
        self.keywords.get(&list).map_or("", String::as_str)
    }

    /// `SCI_SETLEXERLANGUAGE`.
    pub fn set_lexer_language(&mut self, name: &str) {
        self.lexer_language = name.to_string();
    }

    /// `SCI_GETLEXERLANGUAGE`.
    pub fn lexer_language(&self) -> &str {
        &self.lexer_language
    }

    /// `SCI_ALLOCATESUBSTYLES(styleBase, numberStyles)`: allocates a
    /// block of `numberStyles` ids after the last allocated style and
    /// records it against `styleBase`. Returns the first allocated id,
    /// or -1 without a lexer (`STYLE_DEFAULT` refuses, matching the
    /// upstream contract that the lexer owns the allocation).
    pub fn allocate_sub_styles(&mut self, style_base: i32, number_styles: i32) -> i32 {
        if self.lexer_language.is_empty() || number_styles <= 0 {
            return -1;
        }
        // Sub-styles live after the lexer's base styles: upstream puts
        // them past the last allocated block, starting at 128.
        let next = self
            .sub_styles
            .last_key_value()
            .map_or(128, |(k, v)| *k + v.length);
        self.sub_styles.insert(
            next,
            SubStyleBlock {
                base: style_base,
                length: number_styles,
                identifiers: String::new(),
            },
        );
        next
    }

    /// `SCI_GETSUBSTYLESSTART(styleBase)`: the first id of the block
    /// allocated for `styleBase`, or -1.
    pub fn sub_styles_start(&self, style_base: i32) -> i32 {
        self.sub_styles
            .iter()
            .find(|(_, block)| block.base == style_base && block.length > 0)
            .map_or(-1, |(start, _)| *start)
    }

    /// `SCI_GETSUBSTYLESLENGTH(styleBase)`: the block's length, or 0.
    pub fn sub_styles_length(&self, style_base: i32) -> i32 {
        self.sub_styles
            .values()
            .find(|b| b.base == style_base && b.length > 0)
            .map_or(0, |b| b.length)
    }

    /// `SCI_FREESUBSTYLES`: drops every allocation.
    pub fn free_sub_styles(&mut self) {
        self.sub_styles.clear();
    }

    /// `SCI_SETIDENTIFIERS(style, identifiers)`: the space-separated
    /// words for the block starting at `style`.
    pub fn set_identifiers(&mut self, style: i32, identifiers: &str) {
        if let Some(block) = self.sub_styles.get_mut(&style) {
            block.identifiers = identifiers.to_string();
        }
    }

    /// `SCI_DISTANCETOSECONDARYSTYLES`.
    pub fn set_distance_to_secondary(&mut self, distance: i32) {
        self.distance_to_secondary = distance;
    }

    /// `SCI_DISTANCETOSECONDARYSTYLES`.
    pub fn distance_to_secondary_styles(&self) -> i32 {
        self.distance_to_secondary
    }

    /// `SCI_GETSUBSTYLEBASES`: the comma-separated base styles that
    /// have allocations.
    pub fn sub_style_bases(&self) -> String {
        let mut bases: Vec<i32> = self.sub_styles.values().map(|b| b.base).collect();
        bases.sort_unstable();
        bases.dedup();
        bases
            .iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    /// `SCI_GETSTYLEFROMSUBSTYLE(subStyle)`: the base style of the
    /// block containing `subStyle`, or `subStyle` itself when it is
    /// not a sub-style.
    pub fn style_from_sub_style(&self, sub_style: i32) -> i32 {
        for (start, block) in &self.sub_styles {
            if *start <= sub_style && sub_style < *start + block.length {
                return block.base;
            }
        }
        sub_style
    }

    /// `SCI_GETPRIMARYSTYLEFROMSTYLE(style)`: the primary style of a
    /// secondary style, or `style` itself when it has no primary.
    pub fn primary_style_from_style(&self, style: i32) -> i32 {
        for (start, block) in &self.sub_styles {
            if *start <= style && style < *start + block.length {
                return block.base;
            }
        }
        style
    }

    /// `SCI_GETNAMEDSTYLES`: the total style count (base styles plus
    /// every allocated sub-style).
    pub fn named_styles(&self) -> i32 {
        self.sub_styles.values().map(|b| b.length).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_and_ints() {
        let mut lex = LexState::default();
        assert_eq!(lex.prop("fold"), "");
        assert_eq!(lex.prop_int("fold", 1), 1, "default when unset");
        lex.set_prop("fold", "1");
        assert_eq!(lex.prop("fold"), "1");
        assert_eq!(lex.prop_int("fold", 0), 1);
        lex.set_prop("tab.timings.whitespace", " 42 ");
        assert_eq!(lex.prop_int("tab.timings.whitespace", 0), 42, "trimmed");
    }

    #[test]
    fn keywords_and_language() {
        let mut lex = LexState::default();
        lex.set_keywords(0, "if else while");
        lex.set_keywords(1, "int char");
        assert_eq!(lex.keywords(0), "if else while");
        assert_eq!(lex.keywords(1), "int char");
        assert_eq!(lex.keywords(5), "");
        lex.set_lexer_language("rust");
        assert_eq!(lex.lexer_language(), "rust");
    }
}
