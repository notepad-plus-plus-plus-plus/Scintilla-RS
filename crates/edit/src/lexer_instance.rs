//! Lexer-instance contract (upstream `ILexer5` as consumed through
//! `LexInterface`/`LexState`): the operations the engine asks of an
//! attached lexer. The Syntax crate implements this trait for
//! each of its lexers and attaches one through `Editor::set_lexer`,
//! taking the place of upstream's `SCI_SETILEXER` pointer handoff —
//! raw C pointers cannot cross the message boundary.

use crate::document::Document;

/// One attached lexer (upstream `ILexer5`): version, language name,
/// word-list notification, lexing, folding, style metadata, and
/// properties. All methods have upstream `LexState` no-instance
/// fallbacks; `LexState` itself provides them when no lexer is
/// attached.
pub trait LexerInstance {
    /// Upstream `ILexer5::Version`: the interface ABI number the
    /// instance was built against (`lvRelease5 = 3`, per the
    /// reference `ILexer.h`: `lvRelease4 = 2, lvRelease5 = 3`).
    fn version(&self) -> i32 {
        3
    }

    /// Upstream `GetName`: the lexer's language name (matches the
    /// `SCI_SETLEXERLANGUAGE` namespace, e.g. "cpp").
    fn name(&self) -> &str;

    /// Upstream `GetIdentifier`: the integer lexer id
    /// (`SCLEX_*`).
    fn identifier(&self) -> i32;

    /// Upstream `WordListSet(n, keywords)`: installs word list `n`.
    /// Returns the first position at which the document's styling
    /// becomes invalid (0 restyles everything), or -1 when the list is
    /// not supported.
    fn word_list_set(&mut self, n: usize, keywords: &str) -> isize;

    /// Upstream `Lex(start, len, init_style, document)`: style
    /// `len` bytes from `start`, starting from the style byte at
    /// `start - 1` (0 at the document start).
    fn lex(&mut self, start: usize, len: usize, init_style: u8, doc: &mut Document);

    /// Upstream `Fold(start, len, init_style, document)`: set fold
    /// levels over the same range.
    fn fold(&mut self, start: usize, len: usize, init_style: u8, doc: &mut Document);

    /// Upstream `NamedStyles`: the total style count the lexer uses
    /// (base styles plus its allocated sub-styles).
    fn named_styles(&self) -> i32;

    /// Upstream `NameOfStyle(style)`.
    fn name_of_style(&self, style: i32) -> String;

    /// Upstream `TagsOfStyle(style)`.
    fn tags_of_style(&self, style: i32) -> String;

    /// Upstream `DescriptionOfStyle(style)`.
    fn description_of_style(&self, style: i32) -> String;

    /// Upstream `PropertyNames`: the newline-separated property keys.
    fn property_names(&self) -> String {
        String::new()
    }

    /// Upstream `PropertyType(name)`: 0 boolean, 1 integer, 2 string
    /// (`SC_TYPE_*`).
    fn property_type(&self, _name: &str) -> i32 {
        2
    }

    /// Upstream `DescribeProperty`.
    fn describe_property(&self, _name: &str) -> String {
        String::new()
    }

    /// Upstream `PropertySet(key, value)`: installs a property value in
    /// the instance. Returns the first position at which the
    /// document's styling becomes invalid (`0` restyles everything),
    /// or `-1` when the property is not supported by the instance
    /// (the upstream Lexilla lexers return -1 for unknown names; the
    /// PropSet-based ones return 0 whenever the stored value
    /// actually changed).
    fn property_set(&mut self, _key: &str, _value: &str) -> isize {
        -1
    }

    /// Upstream `PropertyGet(key)`: the last value set for the
    /// property, or `""` when the name is unknown or was never set
    /// (upstream never returns null).
    fn property_get(&self, _key: &str) -> String {
        String::new()
    }

    /// Upstream `DescribeWordListSets`.
    fn describe_word_list_sets(&self) -> String {
        String::new()
    }

    /// Upstream `LineEndTypesSupported`: bit set of the virtual-space
    /// line ends the lexer can produce (`SUPPORTED_LINEENDS_*`).
    fn line_end_types_supported(&self) -> i32 {
        0
    }
}
