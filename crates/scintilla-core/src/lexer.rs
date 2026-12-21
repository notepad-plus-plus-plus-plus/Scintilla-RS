//! The lexer-interface storage (`SCI_SETPROPERTY` family, upstream
//! `DocumentLexState` / Lexilla's `PropSetSimple`).
//!
//! Scintilla-RS is a pure engine: it stores the properties and keyword
//! lists the host sets so the Lexilla-RS instance can read them through
//! the crate API, but no lexing happens here.

use std::collections::BTreeMap;

/// The property bag + keyword lists (upstream lex state).
#[derive(Debug, Clone, Default)]
pub struct LexState {
    /// `SCI_SETPROPERTY` key/value pairs.
    props: BTreeMap<String, String>,
    /// `SCI_SETKEYWORDS` word lists, keyed by the 0..=8 list index.
    keywords: BTreeMap<usize, String>,
    /// `SCI_SETLEXERLANGUAGE` name.
    lexer_language: String,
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
