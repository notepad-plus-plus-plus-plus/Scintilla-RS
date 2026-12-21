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
/// the fold level; one boolean property; two named styles.
struct TestLexer {
    keywords: Vec<String>,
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
            "This option has no effect.".to_string()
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
    ed.set_lexer(Box::new(TestLexer {
        keywords: Vec::new(),
    }));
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
    let mut ed = Editor::new();
    ed.set_lexer(Box::new(TestLexer { keywords: vec![] }));
    // Keywords installed after attach (upstream SetWordList).
    send_text(&mut ed, SET_KEYWORDS, 0, b"hi");
    set_text(&mut ed, b"{ hi }");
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
    let mut ed = Editor::new();
    ed.set_lexer(Box::new(TestLexer {
        keywords: Vec::new(),
    }));
    let mut out = [0u8; 64];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(PROPERTY_NAMES, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"fold\n");
    let mut io = MessageIO::new(b"fold\0", &mut []);
    assert_eq!(ed.dispatch(PROPERTY_TYPE, 0, 0, &mut io), 0, "boolean");
    let mut out = [0u8; 64];
    let mut io = MessageIO::new(b"fold\0", &mut out);
    let n = ed.dispatch(DESCRIBE_PROPERTY, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"This option has no effect.");
    let mut out = [0u8; 64];
    let mut io = MessageIO::new(&[], &mut out);
    let n = ed.dispatch(DESCRIBE_KEYWORD_SETS, 0, 0, &mut io) as usize;
    assert_eq!(&io.output[..n], b"Primary keywords\r\n");
}
