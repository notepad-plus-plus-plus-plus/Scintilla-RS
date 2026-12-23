//! Lexer-instance contract (upstream `ILexer5` through
//! `LexInterface`/`LexState`): attaching a lexer through
//! `Editor::set_lexer` (the crate equivalent of `SCI_SETILEXER`)
//! switches the whole lexer surface from the documented no-instance
//! fallbacks to instance-backed answers: `SCI_GETLEXER`,
//! `SCI_GETLEXERLANGUAGE`, `SCI_GETNAMEDSTYLES` (-1 without), the
//! style-naming strings, `SCI_COLOURISE` styling + folding through
//! the instance, and word-list installation.

use notepadrust_edit::document::Document;
use notepadrust_edit::{Editor, LexerInstance, MessageIO};

const SET_TEXT: u32 = 2181;
const SET_KEYWORDS: u32 = 4005;
const SET_PROPERTY: u32 = 4004;
const GET_PROPERTY: u32 = 4008;
const GET_PROPERTY_INT: u32 = 4010;
const GET_END_STYLED: u32 = 2028;
const START_STYLING: u32 = 2032;
const SET_STYLING: u32 = 2033;
const GET_LEXER: u32 = 4002;
const COLOURISE: u32 = 4003;
const GET_LEXER_LANGUAGE: u32 = 4012;
const PROPERTY_NAMES: u32 = 4014;
const PROPERTY_TYPE: u32 = 4015;
const DESCRIBE_PROPERTY: u32 = 4016;
const DESCRIBE_KEYWORD_SETS: u32 = 4017;
const GET_NAMED_STYLES: u32 = 4029;
const NAME_OF_STYLE: u32 = 4030;
const TAGS_OF_STYLE: u32 = 4031;
const DESCRIPTION_OF_STYLE: u32 = 4032;
const STYLE_AT: u32 = 2010;
const GET_FOLD_LEVEL: u32 = 2223;

fn attach() -> Editor {
    let mut ed = Editor::new();
    ed.set_lexer(Box::new(TestLexer::new()));
    ed
}

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, text: &[u8]) -> isize {
    let mut t = text.to_vec();
    t.push(0);
    let mut io = MessageIO::new(&t, &mut []);
    editor.dispatch(msg, wparam, 0, &mut io)
}

fn set_text(editor: &mut Editor, text: &[u8]) {
    send_text(editor, SET_TEXT, 0, text);
}

/// A test lexer: keywords style as 5, everything else 0; braces raise
/// the fold level when the `fold` property is enabled (upstream's
/// universal `fold` gate); two named styles.
struct TestLexer {
    keywords: Vec<String>,
    fold: bool,
    fold_value: String,
}

impl TestLexer {
    fn new() -> Self {
        Self {
            keywords: Vec::new(),
            fold: false,
            fold_value: String::new(),
        }
    }
}

impl LexerInstance for TestLexer {
    fn name(&self) -> &str {
        "testlang"
    }

    fn identifier(&self) -> i32 {
        151 // SCLEX_LATEX-like arbitrary id
    }

    fn word_list_set(&mut self, n: usize, keywords: &str) -> isize {
        if n != 0 {
            return -1;
        }
        self.keywords = keywords.split_whitespace().map(str::to_owned).collect();
        0
    }

    fn lex(&mut self, start: usize, len: usize, init_style: u8, doc: &mut Document) {
        let bytes = doc.bytes_range(start, start + len);
        for (i, &byte) in bytes.iter().enumerate() {
            let style = if byte == b'{' || byte == b'}' { 2 } else { 0 };
            let _ = style;
            doc.set_style_at(start + i, if byte == b'{' || byte == b'}' { 2 } else { 0 });
        }
        let _ = init_style;
        // Keyword styling on whole words.
        let text = String::from_utf8_lossy(&bytes).into_owned();
        for word in &self.keywords {
            let mut from = 0;
            while let Some(at) = text[from..].find(word.as_str()) {
                let abs = start + from + at;
                let end = abs + word.len();
                let before_ok =
                    abs == start || !text.as_bytes()[abs - start - 1].is_ascii_alphabetic();
                let after_ok = end - start >= text.len()
                    || !text.as_bytes()[end - start].is_ascii_alphabetic();
                if before_ok && after_ok {
                    for p in abs..end {
                        doc.set_style_at(p, 5);
                    }
                }
                from = from + at + word.len();
            }
        }
    }

    fn fold(&mut self, start: usize, len: usize, _init_style: u8, doc: &mut Document) {
        // Upstream shape: the universal `fold` property gates the whole
        // folder; nothing is written when it is off.
        if !self.fold {
            return;
        }
        // Naive brace folding (upstream shape: a header raises the
        // following lines): every line's level is the number of open
        // braces when the line begins.
        let bytes = doc.bytes_range(start, start + len);
        let base_level = 0x400;
        let mut level = base_level;
        let mut line = doc.line_from_position(start);
        doc.set_fold_level(line, level);
        for &byte in &bytes {
            match byte {
                b'\n' => {
                    line += 1;
                    doc.set_fold_level(line, level);
                }
                b'{' => level += 1,
                b'}' => level -= 1,
                _ => {}
            }
        }
    }

    fn named_styles(&self) -> i32 {
        6
    }

    fn name_of_style(&self, style: i32) -> String {
        match style {
            0 => "default".to_string(),
            2 => "operator".to_string(),
            5 => "keyword".to_string(),
            _ => String::new(),
        }
    }

    fn tags_of_style(&self, style: i32) -> String {
        if style == 5 {
            "keyword".to_string()
        } else {
            String::new()
        }
    }

    fn description_of_style(&self, style: i32) -> String {
        if style == 5 {
            "Keywords".to_string()
        } else {
            String::new()
        }
    }

    fn property_names(&self) -> String {
        "fold\n".to_string()
    }

    fn property_type(&self, name: &str) -> i32 {
        if name == "fold" {
            0 // SC_TYPE_BOOLEAN
        } else {
            2
        }
    }

    fn describe_property(&self, name: &str) -> String {
        if name == "fold" {
            "Set to 1 to enable folding, 0 to disable it.".to_string()
        } else {
            String::new()
        }
    }

    fn property_set(&mut self, key: &str, value: &str) -> isize {
        if key == "fold" {
            self.fold = value.trim().parse::<i32>().map(|v| v != 0).unwrap_or(false);
            self.fold_value = value.to_string();
            0
        } else {
            -1
        }
    }

    fn property_get(&self, key: &str) -> String {
        if key == "fold" {
            self.fold_value.clone()
        } else {
            String::new()
        }
    }

    fn describe_word_list_sets(&self) -> String {
        "Primary keywords\r\n".to_string()
    }
}

#[test]
fn no_lexer_fallbacks() {
    let mut ed = Editor::new();
    set_text(&mut ed, b"{ hi }");
    // No instance: GetLexer 0, NamedStyles -1, empty metadata.
    assert_eq!(send(&mut ed, GET_LEXER, 0, 0), 0);
    assert_eq!(send(&mut ed, GET_NAMED_STYLES, 0, 0), -1);
    // Colourise without an instance is upstream's container path: no
    // styling happens here.
    send(&mut ed, COLOURISE, 0, -1);
    assert_eq!(send(&mut ed, STYLE_AT, 0, 0), 0);
}

#[test]
fn attach_switches_the_surface_to_instance_answers() {
    let mut ed = Editor::new();
    ed.set_lexer(Box::new(TestLexer::new()));
    set_text(&mut ed, b"{ hi }");
    assert_eq!(send(&mut ed, GET_LEXER, 0, 0), 151);
    let mut out = [0u8; 32];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(GET_LEXER_LANGUAGE, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"testlang");
    assert_eq!(send(&mut ed, GET_NAMED_STYLES, 0, 0), 6);
    assert_eq!(send(&mut ed, NAME_OF_STYLE, 5, 0), 0, "writes below");
    let mut out = [0u8; 32];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(NAME_OF_STYLE, 5, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"keyword");
    let mut out = [0u8; 32];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(TAGS_OF_STYLE, 5, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"keyword");
    let mut out = [0u8; 64];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(DESCRIPTION_OF_STYLE, 5, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"Keywords");
    // Unknown style: empty name (upstream returns "").
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(NAME_OF_STYLE, 99, 0, &mut io) as usize;
    assert_eq!(n, 0);
}

#[test]
fn colourise_styles_and_folds_through_the_instance() {
    let mut ed = attach();
    // Folding is gated by the universal `fold` property (upstream
    // `LexerSimple::Fold`/`LexState::PropSet`): enable it through
    // `SCI_SETPROPERTY` first.
    let mut io = MessageIO::new(b"fold\x001\x00", &mut []);
    ed.dispatch(SET_PROPERTY, 0, 0, &mut io);
    // Keywords installed after attach (upstream SetWordList).
    send_text(&mut ed, SET_KEYWORDS, 0, b"hi");
    set_text(&mut ed, b"{\nhi\n}\nafter");
    send(&mut ed, COLOURISE, 0, -1);
    // '{' styles as operator (2), "hi" as keyword (5), '}' operator.
    assert_eq!(send(&mut ed, STYLE_AT, 0, 0), 2);
    assert_eq!(send(&mut ed, STYLE_AT, 2, 0), 5);
    assert_eq!(send(&mut ed, STYLE_AT, 3, 0), 5);
    assert_eq!(send(&mut ed, STYLE_AT, 5, 0), 2);
    // Fold levels (the naive lexer's rule: a line's level is the
    // open-brace count at the line's start): line 0 at base, line 1
    // inside the brace, line 2 still inside (the '}' is ON it), and
    // line 3 back at base.
    assert_eq!(send(&mut ed, GET_FOLD_LEVEL, 0, 0) & 0xFFF, 0x400);
    assert_eq!(send(&mut ed, GET_FOLD_LEVEL, 1, 0) & 0xFFF, 0x401);
    assert_eq!(send(&mut ed, GET_FOLD_LEVEL, 2, 0) & 0xFFF, 0x401);
    assert_eq!(send(&mut ed, GET_FOLD_LEVEL, 3, 0) & 0xFFF, 0x400);
}

#[test]
fn property_catalog_flows_from_the_instance() {
    let mut ed = attach();
    let mut out = [0u8; 64];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(PROPERTY_NAMES, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"fold\n");
    let mut io = MessageIO::new(b"fold\0", &mut []);
    assert_eq!(ed.dispatch(PROPERTY_TYPE, 0, 0, &mut io), 0, "boolean");
    let mut out = [0u8; 64];
    let mut io = MessageIO::new(b"fold\0", &mut out);
    let n = ed.dispatch(DESCRIBE_PROPERTY, 0, 0, &mut io) as usize;
    assert_eq!(
        &io.output[..n],
        b"Set to 1 to enable folding, 0 to disable it."
    );
    let mut out = [0u8; 64];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(DESCRIBE_KEYWORD_SETS, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"Primary keywords\r\n");
}

#[test]
fn property_values_flow_to_the_instance_and_back() {
    let mut ed = attach();
    // SCI_SETPROPERTY forwards to the instance (upstream PropSet) and
    // stores in the container bag; SCI_GETPROPERTY reads the instance
    // value back.
    let mut io = MessageIO::new(b"fold\x001\x00", &mut []);
    ed.dispatch(SET_PROPERTY, 0, 0, &mut io);
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(b"fold\0", &mut out);
    let n = ed.dispatch(GET_PROPERTY, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"1");
    // Integer form parses the instance value (default 7 without it).
    let mut io = MessageIO::new(b"fold\0", &mut []);
    assert_eq!(ed.dispatch(GET_PROPERTY_INT, 0, 7, &mut io), 1);
    // An unknown property: the instance declines (-1), the container
    // bag still stores it and serves the read (container path).
    let mut io = MessageIO::new(b"unknown.key\0value\0", &mut []);
    ed.dispatch(SET_PROPERTY, 0, 0, &mut io);
    let mut out = [0u8; 32];
    let mut io = MessageIO::new(b"unknown.key\0", &mut out);
    let n = ed.dispatch(GET_PROPERTY, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"value");
}

#[test]
fn property_set_marks_styling_invalid_from_the_first_position() {
    // Style to the end through the container styling path so
    // SCI_GETENDSTYLED is nonzero, then let the instance report that
    // everything restyles (firstModification = 0): the document is
    // marked modified at 0, exactly like upstream's
    // `pdoc->ModifiedAt(firstModification)`.
    let mut ed = attach();
    set_text(&mut ed, b"{\nhi\n}\nafter");
    send(&mut ed, START_STYLING, 0, 0);
    send(&mut ed, SET_STYLING, 9, 0);
    assert_eq!(send(&mut ed, GET_END_STYLED, 0, 0), 9);
    let mut io = MessageIO::new(b"fold\x001\x00", &mut []);
    ed.dispatch(SET_PROPERTY, 0, 0, &mut io);
    assert_eq!(send(&mut ed, GET_END_STYLED, 0, 0), 0);
}

#[test]
fn word_list_set_marks_styling_invalid_from_the_first_position() {
    let mut ed = attach();
    set_text(&mut ed, b"{\nhi\n}\nafter");
    send(&mut ed, START_STYLING, 0, 0);
    send(&mut ed, SET_STYLING, 9, 0);
    assert_eq!(send(&mut ed, GET_END_STYLED, 0, 0), 9);
    // The fixture's WordListSet returns 0 (everything restyles).
    send_text(&mut ed, SET_KEYWORDS, 0, b"hi");
    assert_eq!(send(&mut ed, GET_END_STYLED, 0, 0), 0);
}

#[test]
fn fold_property_changes_folding_behaviour_through_the_instance() {
    // fold unset (the fixture default): styling happens, folding does not.
    let mut ed = attach();
    set_text(&mut ed, b"{\nhi\n}\nafter");
    send(&mut ed, COLOURISE, 0, -1);
    assert_eq!(send(&mut ed, STYLE_AT, 0, 0), 2, "styling happened");
    assert_eq!(
        send(&mut ed, GET_FOLD_LEVEL, 1, 0) & 0xFFF,
        0x400,
        "no folding without the fold property"
    );

    // fold=1 through SCI_SETPROPERTY: the same document now folds.
    let mut io = MessageIO::new(b"fold\x001\x00", &mut []);
    ed.dispatch(SET_PROPERTY, 0, 0, &mut io);
    send(&mut ed, COLOURISE, 0, -1);
    assert_eq!(send(&mut ed, GET_FOLD_LEVEL, 1, 0) & 0xFFF, 0x401);

    // fold=0 through SCI_SETPROPERTY takes effect on the instance: the
    // read-back reports it and a fresh document stays unfolded.
    let mut io = MessageIO::new(b"fold\x000\x00", &mut []);
    ed.dispatch(SET_PROPERTY, 0, 0, &mut io);
    let mut out = [0u8; 8];
    let mut io = MessageIO::new(b"fold\0", &mut out);
    let n = ed.dispatch(GET_PROPERTY, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"0");
    set_text(&mut ed, b"{\nhi\n}\nafter");
    send(&mut ed, COLOURISE, 0, -1);
    assert_eq!(
        send(&mut ed, GET_FOLD_LEVEL, 1, 0) & 0xFFF,
        0x400,
        "folding disabled by fold=0"
    );
}
