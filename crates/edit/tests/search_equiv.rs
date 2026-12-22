//! Old-vs-new search equivalence: the case-insensitive Unicode fold path
//! and the backward scan were rewritten for performance (the previous
//! implementation materialized a folded copy of the whole haystack, and
//! the backward search re-folded the remaining haystack once per match).
//! This test pins the rewritten functions against verbatim copies of the
//! previous algorithms across a deterministic random corpus: every match
//! position, length, error, and None must be identical.
//!
//! The legacy copies live only in this file and are never used by the
//! engine.

use notepadrust_edit::search::{
    Match, default_word_chars, find_backward, find_forward, find_option,
};

// ---------------------------------------------------------------------
// Verbatim legacy implementation (search.rs before the incremental
// fold-match rewrite).
// ---------------------------------------------------------------------

fn legacy_decode_seq(bytes: &[u8], i: usize) -> Option<(u32, usize)> {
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

fn legacy_encode_cp(cp: u32, out: &mut Vec<u8>) {
    if cp < 0x80 {
        out.push(cp as u8);
    } else if cp < 0x800 {
        out.push(0xC0 | (cp >> 6) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    } else if cp < 0x10000 {
        out.push(0xE0 | (cp >> 12) as u8);
        out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    } else {
        out.push(0xF0 | (cp >> 18) as u8);
        out.push(0x80 | ((cp >> 12) & 0x3F) as u8);
        out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    }
}

fn legacy_encoded_len(cp: u32) -> usize {
    match cp {
        0..=0x7F => 1,
        0x80..=0x7FF => 2,
        0x800..=0xFFFF => 3,
        _ => 4,
    }
}

/// The previous materializing literal search.
fn legacy_find_literal(hay: &[u8], needle: &[u8], match_case: bool) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if match_case {
        return hay.windows(needle.len()).position(|w| w == needle);
    }
    let hay_ascii = hay.iter().all(|&b| b < 0x80);
    let needle_ascii = needle.iter().all(|&b| b < 0x80);
    if hay_ascii && needle_ascii {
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
    let folded_needle = notepadrust_edit::charcase::convert(
        needle,
        notepadrust_edit::charcase::CaseConversion::Fold,
    );
    if folded_needle.is_empty() {
        return None;
    }
    let mut folded_hay = Vec::with_capacity(hay.len());
    let mut offsets = Vec::with_capacity(hay.len());
    let mut i = 0;
    while i < hay.len() {
        let mut j = i;
        let mut advanced = false;
        for &(orig, fold, _, _) in notepadrust_edit::casetables::COMPLEX {
            if hay[i..].starts_with(orig) {
                folded_hay.extend_from_slice(fold);
                for _ in 0..fold.len() {
                    offsets.push(i);
                }
                j = i + orig.len();
                advanced = true;
                break;
            }
        }
        if !advanced {
            let (cp, len) = match legacy_decode_seq(hay, i) {
                Some(pair) => pair,
                None => (hay[i] as u32, 1),
            };
            match notepadrust_edit::charcase::fold_codepoint(cp) {
                Some(mapped) => {
                    legacy_encode_cp(mapped, &mut folded_hay);
                    for _ in 0..legacy_encoded_len(mapped) {
                        offsets.push(i);
                    }
                }
                None => {
                    folded_hay.extend_from_slice(&hay[i..i + len]);
                    for _ in 0..len {
                        offsets.push(i);
                    }
                }
            }
            j = i + len;
        }
        i = j;
    }
    folded_hay
        .windows(folded_needle.len())
        .position(|w| w == folded_needle)
        .and_then(|pos| offsets.get(pos).copied())
}

fn legacy_is_word_byte(b: u8, word_chars: &[bool; 256]) -> bool {
    word_chars[b as usize]
}

fn legacy_boundary_ok(
    hay: &[u8],
    start: usize,
    end: usize,
    word_chars: &[bool; 256],
    word_start_only: bool,
) -> bool {
    let before = start.checked_sub(1).and_then(|i| hay.get(i)).copied();
    let after = hay.get(end).copied();
    let is_word = |b: Option<u8>| b.is_some_and(|b| legacy_is_word_byte(b, word_chars));
    if !word_start_only && (is_word(before) || is_word(after)) {
        return false;
    }
    if word_start_only && is_word(before) {
        return false;
    }
    true
}

/// The previous forward search (literal paths only; regex is unchanged).
fn legacy_find_forward(
    hay: &[u8],
    from: usize,
    needle: &[u8],
    flags: u32,
    word_chars: &[bool; 256],
) -> Option<Match> {
    if from > hay.len() {
        return None;
    }
    let region = &hay[from..];
    let map = |m: Match| Match {
        start: m.start + from,
        end: m.end + from,
    };
    let match_case = flags & find_option::MATCH_CASE != 0;
    let boundary_flags = flags & (find_option::WHOLE_WORD | find_option::WORD_START);
    let word_start_only = boundary_flags == find_option::WORD_START;
    let mut cursor = 0usize;
    while let Some(offset) = legacy_find_literal(&region[cursor..], needle, match_case) {
        let start = cursor + offset;
        let end = start + needle.len();
        if boundary_flags == 0
            || legacy_boundary_ok(region, start, end, word_chars, word_start_only)
        {
            return Some(map(Match { start, end }));
        }
        cursor = start + 1;
    }
    None
}

/// The previous backward search (literal paths only; regex is unchanged).
fn legacy_find_backward(
    hay: &[u8],
    to: usize,
    needle: &[u8],
    flags: u32,
    word_chars: &[bool; 256],
) -> Option<Match> {
    if to == 0 {
        return None;
    }
    if needle.len() > to {
        return None;
    }
    let match_case = flags & find_option::MATCH_CASE != 0;
    let boundary_flags = flags & (find_option::WHOLE_WORD | find_option::WORD_START);
    let word_start_only = boundary_flags == find_option::WORD_START;
    let mut cursor = 0usize;
    let mut best: Option<Match> = None;
    while cursor <= to.saturating_sub(needle.len()) {
        let Some(offset) = legacy_find_literal(&hay[cursor..to], needle, match_case) else {
            break;
        };
        let start = cursor + offset;
        let end = start + needle.len();
        if boundary_flags == 0 || legacy_boundary_ok(hay, start, end, word_chars, word_start_only) {
            best = Some(Match { start, end });
        }
        cursor = start + 1;
    }
    best
}

// ---------------------------------------------------------------------
// Deterministic corpus and comparison.
// ---------------------------------------------------------------------

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }
}

/// Token alphabet chosen to hit the fold corners: the sharp s (length
/// changing), the micro sign (byte-value-changing), sigma (final form),
/// the dotted I (multi-byte fold with a combining byte), the dotless i
/// (complex-table entry with an EMPTY fold — consumed, emitted as
/// nothing), a 4-byte code point, lone continuation bytes, a truncated
/// lead, and plain ASCII of both cases.
const TOKENS: &[&[u8]] = &[
    b"a",
    b"A",
    b"s",
    b"S",
    b"e",
    b" ",
    b"ss",
    b"i",
    b"x",
    b"\xC3\x9F",
    b"\xC3\x84",
    b"\xC3\xA4",
    b"\xC2\xB5",
    b"\xCE\xA3",
    b"\xCF\x82",
    b"\xC4\xB0",
    b"\xC4\xB1",
    b"\xF0\x9F\x92\xA9",
    b"\x80",
    b"\xC3",
    b"ss",
    b"\xE2\x84\xA6",
    b"\xC5\xBF",
    b"\xE2\x84",
];

fn random_bytes(rng: &mut Lcg, tokens: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..tokens {
        out.extend_from_slice(TOKENS[(rng.next() as usize) % TOKENS.len()]);
    }
    out
}

fn compare(hay: &[u8], from: usize, to: usize, needle: &[u8], flags: u32, wc: &[bool; 256]) {
    let new_fwd = find_forward(hay, from, needle, flags, wc).ok().flatten();
    let boundary_flags = flags & (find_option::WHOLE_WORD | find_option::WORD_START);
    let word_start_only = boundary_flags == find_option::WORD_START;
    let legacy_may_panic = needle.is_empty() && boundary_flags != 0 && !word_start_only;
    if legacy_may_panic {
        // The previous forward search PANICKED once every boundary position
        // was rejected (the cursor walked past the region end); the rewrite
        // returns not-found. When the legacy walk instead found an accepted
        // position, the results must still agree.
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let old_fwd =
            std::panic::catch_unwind(|| legacy_find_forward(hay, from, needle, flags, wc));
        std::panic::set_hook(prev_hook);
        match old_fwd {
            Ok(old_fwd) => assert_eq!(
                new_fwd, old_fwd,
                "forward mismatch: hay={hay:?} from={from} needle={needle:?} flags={flags:#x}"
            ),
            Err(_) => assert_eq!(
                new_fwd, None,
                "legacy forward panicked on the fully rejected boundary walk; \
                 the rewrite must return not-found: hay={hay:?} from={from} flags={flags:#x}"
            ),
        }
    } else {
        let old_fwd = legacy_find_forward(hay, from, needle, flags, wc);
        assert_eq!(
            new_fwd, old_fwd,
            "forward mismatch: hay={hay:?} from={from} needle={needle:?} flags={flags:#x}"
        );
    }
    let new_bwd = find_backward(hay, to, needle, flags, wc).ok().flatten();
    let old_bwd = legacy_find_backward(hay, to, needle, flags, wc);
    assert_eq!(
        new_bwd, old_bwd,
        "backward mismatch: hay={hay:?} to={to} needle={needle:?} flags={flags:#x}"
    );
}

#[test]
fn equivalence_against_legacy_corpus() {
    let wc = default_word_chars();
    let mut rng = Lcg(0xE0E0_E0E0_1234_5678);
    let flag_sets = [
        0u32,
        find_option::MATCH_CASE,
        find_option::WHOLE_WORD,
        find_option::WORD_START,
        find_option::MATCH_CASE | find_option::WHOLE_WORD,
        find_option::MATCH_CASE | find_option::WORD_START,
    ];
    for case in 0..12_000 {
        let hay_tokens = (rng.next() % 24) as usize;
        let hay = random_bytes(&mut rng, hay_tokens);
        let needle_tokens = (rng.next() % 4) as usize;
        let needle = random_bytes(&mut rng, needle_tokens);
        let flags = flag_sets[(rng.next() as usize) % flag_sets.len()];
        // Forward search may start anywhere; backward ends anywhere.
        let from = (rng.next() as usize) % (hay.len() + 1);
        let to = (rng.next() as usize) % (hay.len() + 1);
        if case % 1_000 == 0 {
            // Progress-friendly: also exercise whole-region searches.
            compare(&hay, 0, hay.len(), &needle, flags, &wc);
        }
        compare(&hay, from, to, &needle, flags, &wc);
    }
}

#[test]
fn equivalence_targeted_corners() {
    let wc = default_word_chars();
    let doc = |s: &[u8]| s.to_vec();
    let whole = |d: &[u8]| d.len();
    // The classic length-changing fold: strasse matches Straße.
    let d = doc(b"ein Stra\xC3\x9Fe hier");
    compare(&d, 0, whole(&d), b"strasse", 0, &wc);
    let d = doc(b"STRASSE stra\xC3\x9Fe");
    compare(&d, 0, whole(&d), b"stra\xC3\x9Fe", 0, &wc);
    // Micro sign folds to Greek mu (byte-value change).
    let d = doc(b"\xC2\xB5meter \xCE\xBC-C2");
    compare(&d, 0, whole(&d), b"\xCE\xBC", 0, &wc);
    compare(&d, 0, whole(&d), b"\xC2\xB5", 0, &wc);
    // Sigma: capital, final and lowercase fold together.
    let d = doc(b"\xCE\xA3\xCF\x82\xCF\x83");
    compare(&d, 0, whole(&d), b"\xCF\x83", 0, &wc);
    // Dotted capital I folds to i + combining dot (three bytes).
    let d = doc(b"\xC4\xB0stanbul");
    compare(&d, 0, whole(&d), b"i", 0, &wc);
    compare(&d, 0, whole(&d), b"i\xCC\x87", 0, &wc);
    // Dotless i: complex entry with an EMPTY fold — consumed, folded to
    // nothing. A needle can never match inside it, and neighbours join.
    let d = doc(b"ab\xC4\xB1cd");
    compare(&d, 0, whole(&d), b"abc", 0, &wc);
    compare(&d, 0, whole(&d), b"\xC4\xB1", 0, &wc);
    compare(&d, 0, whole(&d), b"\xC4\xB1", find_option::MATCH_CASE, &wc);
    // Needle folding to nothing must not match.
    compare(b"xyz", 0, 3, b"", 0, &wc);
    // Lone continuation bytes and truncated leads stay opaque.
    let d = doc(b"a\x80b\xC3c");
    compare(&d, 0, whole(&d), b"a\x80b", 0, &wc);
    compare(&d, 0, whole(&d), b"b\xC3c", 0, &wc);
    // Whitespace and word boundaries around multibyte characters.
    let d = doc(b"stra\xC3\x9Fe strasse");
    compare(&d, 0, whole(&d), b"strasse", find_option::WHOLE_WORD, &wc);
    let d = doc(b"\xC4\xB0 i");
    compare(&d, 0, whole(&d), b"i", find_option::WHOLE_WORD, &wc);
    // Backward sweeps bounded mid-character: the folded match must end
    // inside the searched region, exactly like the previous implementation.
    let d = doc(b"ss Stra\xC3\x9Fe ss");
    compare(&d, 0, whole(&d), b"strasse", 0, &wc);
    compare(&d, 0, 9, b"strasse", 0, &wc);
    compare(&d, 0, 8, b"strasse", 0, &wc);
    compare(&d, 0, 4, b"strasse", 0, &wc);
    // Case-sensitive control path unchanged.
    let d = doc(b"abc abc");
    compare(&d, 0, whole(&d), b"abc", find_option::MATCH_CASE, &wc);
    compare(&d, 3, whole(&d), b"abc", find_option::MATCH_CASE, &wc);
    // Empty needle: forward matches at the start, backward at the end.
    let d = doc(b"abc");
    compare(&d, 0, whole(&d), b"", 0, &wc);
    compare(b"", 0, 0, b"", 0, &wc);
}

/// The empty-needle whole-word walk previously crashed the forward search
/// (cursor past the region end); it must now report not-found, and the
/// boundary-accepted positions keep working.
#[test]
fn empty_needle_boundary_walk_fixed() {
    let wc = default_word_chars();
    // Every position of a word-char document is rejected by WHOLE_WORD:
    // not-found, no panic.
    assert_eq!(
        find_forward(b"abc", 0, b"", find_option::WHOLE_WORD, &wc)
            .ok()
            .flatten(),
        None
    );
    // A position between two spaces satisfies whole-word.
    assert_eq!(
        find_forward(b"a  b", 0, b"", find_option::WHOLE_WORD, &wc)
            .ok()
            .flatten(),
        Some(Match { start: 2, end: 2 })
    );
    // WORD_START only constrains the leading edge: the region start has
    // no leading byte, so the empty needle is accepted there.
    assert_eq!(
        find_forward(b"ab c", 0, b"", find_option::WORD_START, &wc)
            .ok()
            .flatten(),
        Some(Match { start: 0, end: 0 })
    );
    assert_eq!(
        find_forward(b"ab cd", 3, b"", find_option::WORD_START, &wc)
            .ok()
            .flatten(),
        Some(Match { start: 3, end: 3 })
    );
    // Without boundary flags the empty needle matches at the search start.
    assert_eq!(
        find_forward(b"abc", 2, b"", 0, &wc).ok().flatten(),
        Some(Match { start: 2, end: 2 })
    );

    // Through the message surface: SearchNext with an empty pattern and
    // whole-word flags used to panic the whole editor.
    use notepadrust_edit::{Editor, MessageIO};
    let mut ed = Editor::new();
    let mut io = MessageIO::new(b"ab cd\0", &mut []);
    ed.dispatch(2181, 0, 0, &mut io);
    let mut io = MessageIO::new(&[], &mut []);
    ed.dispatch(2366, 0, 0, &mut io); // SearchAnchor at 0
    let mut io = MessageIO::new(b"\0", &mut []);
    let found = ed.dispatch(2367, find_option::WHOLE_WORD as usize, 0, &mut io);
    assert_eq!(found, -1, "no crash, clean not-found");
}
