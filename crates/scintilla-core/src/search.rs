//! Search primitives behind the target and `SearchNext`/`SearchPrev` APIs.
//!
//! Flags mirror the upstream `FindOption` values exactly
//! (`SCFIND_WHOLE_WORD = 0x2`, `SCFIND_MATCH_CASE = 0x4`,
//! `SCFIND_WORD_START = 0x00100000`, `SCFIND_REGEXP = 0x00200000`,
//! `SCFIND_POSIX = 0x00400000`, `SCFIND_CXX11REGEX = 0x00800000`).

use regex::bytes::{Captures, Regex, RegexBuilder};

/// `SCFIND_*` bit values. Keep identical to the upstream header.
pub mod find_option {
    pub const NONE: u32 = 0x0;
    pub const WHOLE_WORD: u32 = 0x2;
    pub const MATCH_CASE: u32 = 0x4;
    pub const WORD_START: u32 = 0x0010_0000;
    pub const REG_EXP: u32 = 0x0020_0000;
    pub const POSIX: u32 = 0x0040_0000;
    pub const CXX11_REGEX: u32 = 0x0080_0000;
}

/// Is `b` a word character under the active word set.
pub fn is_word_byte(b: u8, word_chars: &[bool; 256]) -> bool {
    word_chars[b as usize]
}

/// Default word-character table: alphanumeric ASCII, `_`, and bytes >= 0x80
/// (multi-byte UTF-8 sequences count as word characters, like upstream).
pub fn default_word_chars() -> [bool; 256] {
    let mut table = [false; 256];
    for b in 0..=255u8 {
        table[b as usize] = b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    }
    table
}

/// A located match: byte offsets into the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchError(pub String);

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// First index in `hay` where `needle` occurs, honouring ASCII case folding.
fn find_literal(hay: &[u8], needle: &[u8], match_case: bool) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > hay.len() {
        return None;
    }
    if match_case {
        return hay.windows(needle.len()).position(|w| w == needle);
    }
    let fold = |b: u8| b.to_ascii_lowercase();
    let first = fold(needle[0]);
    let mut start = 0;
    while start + needle.len() <= hay.len() {
        let candidate = hay[start..]
            .iter()
            .position(|&b| fold(b) == first)
            .map(|offset| start + offset)?;
        if candidate + needle.len() > hay.len() {
            start = candidate + 1;
            continue;
        }
        if hay[candidate..candidate + needle.len()]
            .iter()
            .zip(needle.iter())
            .all(|(a, b)| fold(*a) == fold(*b))
        {
            return Some(candidate);
        }
        start = candidate + 1;
    }
    None
}

/// Boundary check for whole-word / word-start flags.
///
/// Whole-word requires both edges of the match to touch non-word characters
/// (or the document edges). Word-start only constrains the leading edge.
fn boundary_ok(
    hay: &[u8],
    start: usize,
    end: usize,
    word_chars: &[bool; 256],
    word_start_only: bool,
) -> bool {
    let before = start.checked_sub(1).and_then(|i| hay.get(i)).copied();
    let after = hay.get(end).copied();
    let is_word = |b: Option<u8>| b.is_some_and(|b| is_word_byte(b, word_chars));
    if !word_start_only && (is_word(before) || is_word(after)) {
        return false;
    }
    if word_start_only && is_word(before) {
        return false;
    }
    true
}

/// Compiles a regex under the Scintilla flags. `POSIX` and `CXX11REGEX`
/// select the same engine; upstream syntax differences are documented in the
/// README. Case insensitivity is applied unless `MATCH_CASE` is set.
pub fn compile_regex(pattern: &[u8], flags: u32) -> Result<Regex, SearchError> {
    let pattern =
        std::str::from_utf8(pattern).map_err(|_| SearchError("pattern is not UTF-8".into()))?;
    let mut source = String::with_capacity(pattern.len() + 8);
    if flags & find_option::MATCH_CASE == 0 {
        source.push_str("(?i)");
    }
    source.push_str(pattern);
    RegexBuilder::new(&source)
        .size_limit(10 << 20)
        .dfa_size_limit(10 << 20)
        .build()
        .map_err(|e| SearchError(e.to_string()))
}

/// Finds the next match of `needle` in `hay[from..]` honouring the flags.
pub fn find_forward(
    hay: &[u8],
    from: usize,
    needle: &[u8],
    flags: u32,
    word_chars: &[bool; 256],
) -> Result<Option<Match>, SearchError> {
    if from > hay.len() {
        return Ok(None);
    }
    let region = &hay[from..];
    let map = |m: Match| Match {
        start: m.start + from,
        end: m.end + from,
    };
    if flags & find_option::REG_EXP != 0 {
        let re = compile_regex(needle, flags)?;
        return Ok(re.find(region).map(|m| {
            map(Match {
                start: m.start(),
                end: m.end(),
            })
        }));
    }
    let match_case = flags & find_option::MATCH_CASE != 0;
    let boundary_flags = flags & (find_option::WHOLE_WORD | find_option::WORD_START);
    let word_start_only = boundary_flags == find_option::WORD_START;
    let mut cursor = 0usize;
    while let Some(offset) = find_literal(&region[cursor..], needle, match_case) {
        let start = cursor + offset;
        let end = start + needle.len();
        if boundary_flags == 0 || boundary_ok(region, start, end, word_chars, word_start_only) {
            return Ok(Some(map(Match { start, end })));
        }
        cursor = start + 1;
    }
    Ok(None)
}

/// Finds the last match of `needle` in `hay[..to]`, used by `SearchPrev`.
pub fn find_backward(
    hay: &[u8],
    to: usize,
    needle: &[u8],
    flags: u32,
    word_chars: &[bool; 256],
) -> Result<Option<Match>, SearchError> {
    if to == 0 || needle.len() > to {
        return Ok(None);
    }
    if flags & find_option::REG_EXP != 0 {
        let re = compile_regex(needle, flags)?;
        return Ok(re.find_iter(&hay[..to]).last().map(|m| Match {
            start: m.start(),
            end: m.end(),
        }));
    }
    let match_case = flags & find_option::MATCH_CASE != 0;
    let boundary_flags = flags & (find_option::WHOLE_WORD | find_option::WORD_START);
    let word_start_only = boundary_flags == find_option::WORD_START;
    let mut cursor = 0usize;
    let mut best: Option<Match> = None;
    while cursor <= to.saturating_sub(needle.len()) {
        let Some(offset) = find_literal(&hay[cursor..to], needle, match_case) else {
            break;
        };
        let start = cursor + offset;
        let end = start + needle.len();
        if boundary_flags == 0 || boundary_ok(hay, start, end, word_chars, word_start_only) {
            best = Some(Match { start, end });
        }
        cursor = start + 1;
    }
    Ok(best)
}

/// Expands an upstream `SCI_REPLACETARGETRE` template using the captures of
/// the last regex match: `\0`..`\9` refer to captures, `\\` is a literal
/// backslash, anything else is copied verbatim.
///
/// `captures` holds one entry per capture group, `None` for groups that did
/// not participate in the match.
pub fn expand_replacement(template: &[u8], captures: &[Option<Vec<u8>>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < template.len() {
        match template[i] {
            b'\\' if i + 1 < template.len() => {
                let next = template[i + 1];
                if next.is_ascii_digit() {
                    if let Some(Some(text)) = captures.get((next - b'0') as usize) {
                        out.extend_from_slice(text);
                    }
                } else {
                    out.push(next);
                }
                i += 2;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

/// Extracts the capture groups of `caps` into the owned form used by
/// [`expand_replacement`].
pub fn owned_captures(caps: &Captures<'_>) -> Vec<Option<Vec<u8>>> {
    caps.iter()
        .map(|c| c.map(|c| c.as_bytes().to_vec()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_case_variants() {
        let hay = b"Hello World hello";
        let wc = default_word_chars();
        let m = find_forward(hay, 0, b"hello", 0, &wc).unwrap().unwrap();
        assert_eq!((m.start, m.end), (0, 5), "case-insensitive matches first");
        let m = find_forward(hay, 0, b"hello", find_option::MATCH_CASE, &wc)
            .unwrap()
            .unwrap();
        assert_eq!((m.start, m.end), (12, 17), "case-sensitive skips Hello");
    }

    #[test]
    fn whole_word_filtering() {
        let hay = b"cat catalog cat";
        let wc = default_word_chars();
        let flags = find_option::WHOLE_WORD;
        let m = find_forward(hay, 0, b"cat", flags, &wc).unwrap().unwrap();
        assert_eq!((m.start, m.end), (0, 3));
        let m = find_forward(hay, m.end, b"cat", flags, &wc)
            .unwrap()
            .unwrap();
        assert_eq!((m.start, m.end), (12, 15));
        // Searching from inside "catalog" skips it and lands on the last one.
        let m = find_forward(hay, 4, b"cat", flags, &wc).unwrap().unwrap();
        assert_eq!((m.start, m.end), (12, 15));
        // "atalog" never appears as a whole word.
        assert!(
            find_forward(hay, 0, b"atalog", flags, &wc)
                .unwrap()
                .is_none(),
        );
        // "catalog" itself is a whole word.
        let m = find_forward(hay, 0, b"catalog", flags, &wc)
            .unwrap()
            .unwrap();
        assert_eq!((m.start, m.end), (4, 11));
    }

    #[test]
    fn word_start_flag() {
        let hay = b"there fore";
        let wc = default_word_chars();
        // "here" inside "there" is rejected by WORD_START at offset 1.
        assert!(
            find_forward(hay, 0, b"here", find_option::WORD_START, &wc)
                .unwrap()
                .is_none()
        );
        let m = find_forward(hay, 0, b"here", 0, &wc).unwrap().unwrap();
        assert_eq!((m.start, m.end), (1, 5));
    }

    #[test]
    fn regex_basic() {
        let hay = b"foo123bar456";
        let wc = default_word_chars();
        let flags = find_option::REG_EXP;
        let m = find_forward(hay, 0, b"[0-9]+", flags, &wc)
            .unwrap()
            .unwrap();
        assert_eq!((m.start, m.end), (3, 6));
    }

    #[test]
    fn regex_case_insensitive() {
        let hay = b"ABC abc";
        let wc = default_word_chars();
        let flags = find_option::REG_EXP;
        let m = find_forward(hay, 0, b"abc", flags, &wc).unwrap().unwrap();
        assert_eq!((m.start, m.end), (0, 3));
    }

    #[test]
    fn backward_finds_rightmost() {
        let hay = b"abab";
        let wc = default_word_chars();
        let m = find_backward(hay, 4, b"ab", 0, &wc).unwrap().unwrap();
        assert_eq!((m.start, m.end), (2, 4));
        let m = find_backward(hay, 3, b"ab", 0, &wc).unwrap().unwrap();
        assert_eq!((m.start, m.end), (0, 2));
        assert!(find_backward(hay, 1, b"ab", 0, &wc).unwrap().is_none());
    }

    #[test]
    fn replacement_expansion() {
        let re = compile_regex(b"(\\w+)@(\\w+)", 0).unwrap();
        let hay = b"user@host";
        let caps = re.captures(hay).expect("match");
        let caps = owned_captures(&caps);
        assert_eq!(expand_replacement(b"\\2:\\1", &caps), b"host:user");
        assert_eq!(expand_replacement(b"\\0", &caps), b"user@host");
        assert_eq!(expand_replacement(b"a\\b", &caps), b"ab");
        assert_eq!(expand_replacement(b"\\9", &caps), b"");
    }
}
