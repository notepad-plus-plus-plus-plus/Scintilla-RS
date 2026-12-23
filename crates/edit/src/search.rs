//! Search primitives behind the target and `SearchNext`/`SearchPrev` APIs.
//!
//! Flags mirror the upstream `FindOption` values exactly
//! (`SCFIND_WHOLE_WORD = 0x2`, `SCFIND_MATCH_CASE = 0x4`,
//! `SCFIND_WORD_START = 0x00100000`, `SCFIND_REGEXP = 0x00200000`,
//! `SCFIND_POSIX = 0x00400000`, `SCFIND_CXX11REGEX = 0x00800000`).

use fancy_regex::{BytesMode, Captures, Regex, RegexBuilder};

// The engine's search API is built on the approved first-party regex
// engine; re-exporting the compiled-expression type keeps the API's own
// return values nameable by consumers without a direct dependency.
pub use fancy_regex::Regex as EngineRegex;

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

/// First index in `hay` where `needle` occurs. With `match_case` the
/// bytes compare exactly; otherwise the comparison folds case —
/// ASCII through the byte table, and Unicode through the full
/// `CaseConvert` fold (upstream `CaseFolderUnicode`), so `straße`
/// matches `STRASSE` and `µ` matches `μ`. The fold can change byte
/// lengths (ß -> ss), so the case-insensitive path folds both buffers
/// incrementally while tracking where each folded byte came from.
fn find_literal(hay: &[u8], needle: &[u8], match_case: bool) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if match_case {
        return hay.windows(needle.len()).position(|w| w == needle);
    }
    let hay_ascii = hay.iter().all(|&b| b < 0x80);
    let needle_ascii = needle.iter().all(|&b| b < 0x80);
    if hay_ascii && needle_ascii {
        // Pure ASCII: byte folding is exact and fastest.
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
        return None;
    }
    // Unicode path: incremental fold-match. The needle is folded whole;
    // the haystack is folded one character at a time on demand and
    // compared against the folded needle directly, with no
    // whole-document materialization. A match may begin at any folded byte
    // of a character's fold (the folded byte stream is what the needle
    // matches against), and every folded byte of one character maps back
    // to that character's start offset, which is the reported position.
    let folded_needle = crate::charcase::convert(needle, crate::charcase::CaseConversion::Fold);
    if folded_needle.is_empty() {
        return None;
    }
    let first = folded_needle[0];
    let mut buf = FoldBuf([0u8; FOLD_BUF_LEN]);
    let mut i = 0;
    while i < hay.len() {
        let (flen, consumed) = fold_char_at(hay, i, hay.len(), &mut buf);
        let cand = FoldCandidate {
            hay,
            i,
            consumed,
            flen,
            buf: &buf,
        };
        for (fo, &b) in buf.0[..flen].iter().enumerate() {
            if b == first && fold_matches_from(&cand, fo, &folded_needle, hay.len()) {
                return Some(i);
            }
        }
        i += consumed;
    }
    None
}

/// Scratch size for one character's case fold. The longest supported fold
/// is a few bytes (complex-table folds are at most 4; a symmetric fold maps
/// to one code point, at most 4 UTF-8 bytes).
const FOLD_BUF_LEN: usize = 24;

/// One character's fold buffer.
struct FoldBuf([u8; FOLD_BUF_LEN]);

/// Folds the character starting at `i` into `buf`, returning
/// `(folded_byte_count, source_bytes_consumed)`. This is exactly the
/// per-character step the materializing implementation performed: the
/// complex-table scan keeps its table order and its first-match-wins rule,
/// entries with an empty fold consume their original bytes and emit
/// nothing, undecodable lead bytes fall back to a single raw byte, and a
/// code point without a fold mapping copies its raw sequence.
fn fold_char_at(hay: &[u8], i: usize, end: usize, buf: &mut FoldBuf) -> (usize, usize) {
    debug_assert!(i < end);
    // The region ends at `end`: a character crossing it folds as its
    // truncated prefix exactly like the previous implementation, which
    // folded the sliced search region.
    let region = &hay[i..end];
    let b0 = region[0];
    // ASCII fast path: every complex-table original begins with a
    // multibyte lead, so ASCII never matches it; its fold is the
    // one-byte lowercase.
    if b0 < 0x80 {
        buf.0[0] = b0.to_ascii_lowercase();
        return (1, 1);
    }
    for &(orig, fold, _, _) in crate::casetables::COMPLEX {
        if region.starts_with(orig) {
            buf.0[..fold.len()].copy_from_slice(fold);
            return (fold.len(), orig.len());
        }
    }
    let (cp, len) = match decode_seq(region, 0) {
        Some(pair) => pair,
        None => (region[0] as u32, 1),
    };
    match crate::charcase::fold_codepoint(cp) {
        Some(mapped) => {
            let mut n = 0;
            encode_cp_into(mapped, &mut buf.0, &mut n);
            (n, len)
        }
        None => {
            let n = len.min(FOLD_BUF_LEN);
            buf.0[..n].copy_from_slice(&region[..n]);
            (n, len)
        }
    }
}

/// A candidate character the fold-match is anchored at.
struct FoldCandidate<'a> {
    hay: &'a [u8],
    /// Source offset of the character.
    i: usize,
    /// Bytes the character consumed in the source.
    consumed: usize,
    /// Folded byte count of the character.
    flen: usize,
    /// The character's fold bytes (`buf.0[0..flen]`).
    buf: &'a FoldBuf,
}

/// Does the folded needle match the folded byte stream starting at folded
/// offset `fo` inside the candidate's fold? The remainder continues with
/// the folds of the following characters, bounded at `end` (the search
/// region's end).
fn fold_matches_from(
    cand: &FoldCandidate<'_>,
    fo: usize,
    folded_needle: &[u8],
    end: usize,
) -> bool {
    let mut n = 0; // folded-needle index
    let mut k = fo; // position inside the candidate's fold
    while k < cand.flen && n < folded_needle.len() {
        if folded_needle.get(n) != Some(&cand.buf.0[k]) {
            return false;
        }
        n += 1;
        k += 1;
    }
    if n == folded_needle.len() {
        // The match window ends inside this character's fold; the rest of
        // the fold lies after the window and never participates.
        return true;
    }
    let mut j = cand.i + cand.consumed;
    let mut next = FoldBuf([0u8; FOLD_BUF_LEN]);
    loop {
        if j >= end {
            return false;
        }
        let (f2, c2) = fold_char_at(cand.hay, j, end, &mut next);
        let mut k = 0;
        while k < f2 && n < folded_needle.len() {
            if folded_needle.get(n) != Some(&next.0[k]) {
                return false;
            }
            n += 1;
            k += 1;
        }
        if n == folded_needle.len() {
            return true;
        }
        j += c2;
    }
}

/// Decodes one UTF-8 sequence (upstream `UnicodeFromUTF8`); leads that
/// are really continuation bytes return None so the caller treats the
/// byte as opaque.
fn decode_seq(bytes: &[u8], i: usize) -> Option<(u32, usize)> {
    let b0 = *bytes.get(i)?;
    match b0 {
        0x00..=0x7F => Some((b0 as u32, 1)),
        0xC0..=0xDF => {
            let b1 = *bytes.get(i + 1)?;
            Some((((b0 & 0x1F) as u32) << 6 | (b1 & 0x3F) as u32, 2))
        }
        0xE0..=0xEF => {
            let b1 = *bytes.get(i + 1)?;
            let b2 = *bytes.get(i + 2)?;
            Some((
                ((b0 & 0x0F) as u32) << 12 | ((b1 & 0x3F) as u32) << 6 | (b2 & 0x3F) as u32,
                3,
            ))
        }
        0xF0..=0xF7 => {
            let b1 = *bytes.get(i + 1)?;
            let b2 = *bytes.get(i + 2)?;
            let b3 = *bytes.get(i + 3)?;
            Some((
                ((b0 & 0x07) as u32) << 18
                    | ((b1 & 0x3F) as u32) << 12
                    | ((b2 & 0x3F) as u32) << 6
                    | (b3 & 0x3F) as u32,
                4,
            ))
        }
        _ => None,
    }
}

/// Encodes a code point as UTF-8 into `buf` starting at index `n`.
fn encode_cp_into(cp: u32, buf: &mut [u8], n: &mut usize) {
    if cp < 0x80 {
        buf[*n] = cp as u8;
        *n += 1;
    } else if cp < 0x800 {
        buf[*n] = 0xC0 | (cp >> 6) as u8;
        buf[*n + 1] = 0x80 | (cp & 0x3F) as u8;
        *n += 2;
    } else if cp < 0x10000 {
        buf[*n] = 0xE0 | (cp >> 12) as u8;
        buf[*n + 1] = 0x80 | ((cp >> 6) & 0x3F) as u8;
        buf[*n + 2] = 0x80 | (cp & 0x3F) as u8;
        *n += 3;
    } else {
        buf[*n] = 0xF0 | (cp >> 18) as u8;
        buf[*n + 1] = 0x80 | ((cp >> 12) & 0x3F) as u8;
        buf[*n + 2] = 0x80 | ((cp >> 6) & 0x3F) as u8;
        buf[*n + 3] = 0x80 | (cp & 0x3F) as u8;
        *n += 4;
    }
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

/// Compiles a regex under the classic search flags. `POSIX` and
/// `CXX11REGEX` select the same engine (the approved `fancy-regex`,
/// supporting backreferences and look-around); syntax differences are
/// documented in the README. Case insensitivity is applied unless
/// `MATCH_CASE` is set. Documents are UTF-8, but the haystack is matched as
/// bytes with Unicode-aware classes so slices never need re-validation at
/// their edges and offsets stay byte offsets.
pub fn compile_regex(pattern: &[u8], flags: u32) -> Result<Regex, SearchError> {
    let pattern =
        std::str::from_utf8(pattern).map_err(|_| SearchError("pattern is not UTF-8".into()))?;
    RegexBuilder::new(pattern)
        .case_insensitive(flags & find_option::MATCH_CASE == 0)
        .bytes_mode(BytesMode::UnicodeBytes)
        .delegate_size_limit(10 << 20)
        .delegate_dfa_size_limit(10 << 20)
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
        let found = re.find(region).map_err(|e| SearchError(e.to_string()))?;
        return Ok(found.map(|m| {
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
        // An empty needle with boundary flags walks one position per
        // rejection; without this bound the walk runs past the region end
        // and panics on the next slice (a crash reachable from
        // SearchNext with an empty pattern and whole-word flags).
        if cursor > region.len() {
            return Ok(None);
        }
    }
    Ok(None)
}

/// Finds the last match of `needle` in `hay[..to]`, used by `SearchPrev`.
///
/// Structure matches the previous implementation exactly — successive
/// forward searches from a cursor that advances one byte past each found
/// match's start, because the Unicode fold stream is segmented from the
/// cursor and a different starting byte can re-align sequences near the
/// region boundary. What changed is the per-pass cost: each pass folds
/// only up to the first match (the previous implementation materialized
/// and folded the entire remaining region before searching it), so the
/// whole loop is linear in the region size and allocates nothing.
pub fn find_backward(
    hay: &[u8],
    to: usize,
    needle: &[u8],
    flags: u32,
    word_chars: &[bool; 256],
) -> Result<Option<Match>, SearchError> {
    if to == 0 {
        return Ok(None);
    }
    if flags & find_option::REG_EXP != 0 {
        let re = compile_regex(needle, flags)?;
        let found = re
            .find_iter(&hay[..to])
            .last()
            .transpose()
            .map_err(|e| SearchError(e.to_string()))?;
        return Ok(found.map(|m| Match {
            start: m.start(),
            end: m.end(),
        }));
    }
    if needle.len() > to {
        return Ok(None);
    }
    let match_case = flags & find_option::MATCH_CASE != 0;
    let boundary_flags = flags & (find_option::WHOLE_WORD | find_option::WORD_START);
    let word_start_only = boundary_flags == find_option::WORD_START;
    let accepts = |start: usize, end: usize| {
        boundary_flags == 0 || boundary_ok(hay, start, end, word_chars, word_start_only)
    };
    if needle.is_empty() {
        // The empty needle matches at every position 0..=to; the rightmost
        // boundary-accepted one wins.
        for p in (0..=to).rev() {
            if accepts(p, p) {
                return Ok(Some(Match { start: p, end: p }));
            }
        }
        return Ok(None);
    }
    let mut cursor = 0usize;
    let mut best: Option<Match> = None;
    while cursor <= to - needle.len() {
        let Some(offset) = find_literal(&hay[cursor..to], needle, match_case) else {
            break;
        };
        let start = cursor + offset;
        let end = start + needle.len();
        if accepts(start, end) {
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
pub fn owned_captures(caps: &Captures<'_, [u8]>) -> Vec<Option<Vec<u8>>> {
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
        let caps = re
            .captures(hay.as_slice())
            .expect("search executed")
            .expect("match");
        let caps = owned_captures(&caps);
        assert_eq!(expand_replacement(b"\\2:\\1", &caps), b"host:user");
        assert_eq!(expand_replacement(b"\\0", &caps), b"user@host");
        assert_eq!(expand_replacement(b"a\\b", &caps), b"ab");
        assert_eq!(expand_replacement(b"\\9", &caps), b"");
    }

    #[test]
    fn regex_backreference() {
        let hay = b"hey hey you";
        let wc = default_word_chars();
        let m = find_forward(hay, 0, b"(\\w+) \\1", find_option::REG_EXP, &wc)
            .unwrap()
            .unwrap();
        assert_eq!(
            (m.start, m.end),
            (0, 7),
            "backreference matches the doubled word"
        );
        // From offset 5 the next hit is "y y" inside "hey you": a
        // backreference repeats the captured text; word boundaries are
        // not implied.
        let m = find_forward(hay, 5, b"(\\w+) \\1", find_option::REG_EXP, &wc)
            .unwrap()
            .unwrap();
        assert_eq!(
            (m.start, m.end),
            (6, 9),
            "backreference matches the literal repeat inside the next word"
        );
        // From past that match only "you" remains; no repeated pair exists.
        assert!(
            find_forward(hay, 9, b"(\\w+) \\1", find_option::REG_EXP, &wc)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn regex_backreference_backward() {
        let hay = b"ab ab cd cd";
        let wc = default_word_chars();
        let m = find_backward(hay, hay.len(), b"(\\w+) \\1", find_option::REG_EXP, &wc)
            .unwrap()
            .unwrap();
        assert_eq!((m.start, m.end), (6, 11), "backward regex honours backrefs");
        // A regex match may be shorter than the pattern; the literal
        // too-long-needle guard must not reject the regex path.
        let m = find_backward(b"ab ab", 5, b"(\\w+) \\1", find_option::REG_EXP, &wc)
            .unwrap()
            .unwrap();
        assert_eq!(
            (m.start, m.end),
            (0, 5),
            "regex shorter than its pattern still matches"
        );
    }

    #[test]
    fn regex_lookahead() {
        let hay = b"foo bar foobar";
        let wc = default_word_chars();
        // "foo" followed by "bar" — lookahead consumes nothing.
        let m = find_forward(hay, 0, b"foo(?=bar)", find_option::REG_EXP, &wc)
            .unwrap()
            .unwrap();
        assert_eq!((m.start, m.end), (8, 11));
    }

    #[test]
    fn regex_unicode_case_fold() {
        // 'É' (C3 89) folds to 'é' (C3 A9): the engine folds Unicode
        // case, keeping the diacritic (simple case folding, as
        // user-visible search expects).
        let hay = b"\xC3\x89clair"; // Éclair
        let wc = default_word_chars();
        let m = find_forward(hay, 0, b"\xC3\xA9clair", find_option::REG_EXP, &wc)
            .unwrap()
            .unwrap();
        assert_eq!((m.start, m.end), (0, 7), "é matches É case-insensitively");
        let m = find_forward(
            hay,
            0,
            b"\xC3\xA9clair",
            find_option::REG_EXP | find_option::MATCH_CASE,
            &wc,
        )
        .unwrap();
        assert!(m.is_none(), "MATCH_CASE keeps É distinct from é");
    }

    #[test]
    fn regex_rejects_invalid_patterns() {
        let hay = b"text";
        let wc = default_word_chars();
        // Unbalanced group and trailing backslash fail to compile.
        assert!(find_forward(hay, 0, b"(", find_option::REG_EXP, &wc).is_err());
        assert!(find_forward(hay, 0, b"a\\", find_option::REG_EXP, &wc).is_err());
        // A pattern that is not valid UTF-8 is rejected, not silently coerced.
        assert!(find_forward(hay, 0, b"\xFF", find_option::REG_EXP, &wc).is_err());
    }
}
