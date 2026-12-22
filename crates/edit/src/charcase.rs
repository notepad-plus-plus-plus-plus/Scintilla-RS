//! Unicode case conversion over UTF-8 (the conversion surface behind
//! `SCI_UPPERCASE`, `SCI_LOWERCASE`, and case-insensitive search).
//! Three conversions are supported: `fold` (case-insensitive search
//! and compare), `upper` (`SCI_UPPERCASE`), and `lower`
//! (`SCI_LOWERCASE`).
//!
//! The data in [`crate::casetables`] is generated from the Unicode
//! Character Database — symmetric ranges and singletons for the 1:1
//! mappings, the complex table for everything whose conversion
//! changes length or is asymmetric (`ß -> SS`, `µ -> μ`, Greek final
//! sigma, …). ASCII stays ASCII: the byte tables hit first and the
//! Unicode paths only run on multibyte sequences, so the byte-level
//! search fast path keeps its table while non-ASCII input falls
//! through to the full mappings.

use crate::casetables::{COMPLEX, SYMMETRIC_RANGES, SYMMETRIC_SINGLES};

/// The three case conversions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseConversion {
    /// Case folding: canonicalises for comparison (μ == µ).
    Fold,
    /// Uppercase (`SCI_UPPERCASE`).
    Upper,
    /// Lowercase (`SCI_LOWERCASE`).
    Lower,
}

/// Decodes one UTF-8 sequence from `bytes` starting at `i`, returning
/// the code point and the byte length.
fn decode_utf8(bytes: &[u8], i: usize) -> Option<(u32, usize)> {
    let b0 = *bytes.get(i)?;
    Some(match b0 {
        0x00..=0x7F => (b0 as u32, 1),
        0xC0..=0xDF => {
            let b1 = *bytes.get(i + 1)?;
            (((b0 & 0x1F) as u32) << 6 | (b1 & 0x3F) as u32, 2)
        }
        0xE0..=0xEF => {
            let b1 = *bytes.get(i + 1)?;
            let b2 = *bytes.get(i + 2)?;
            (
                ((b0 & 0x0F) as u32) << 12 | ((b1 & 0x3F) as u32) << 6 | (b2 & 0x3F) as u32,
                3,
            )
        }
        0xF0..=0xF7 => {
            let b1 = *bytes.get(i + 1)?;
            let b2 = *bytes.get(i + 2)?;
            let b3 = *bytes.get(i + 3)?;
            (
                ((b0 & 0x07) as u32) << 18
                    | ((b1 & 0x3F) as u32) << 12
                    | ((b2 & 0x3F) as u32) << 6
                    | (b3 & 0x3F) as u32,
                4,
            )
        }
        // Continuation or invalid lead: treat as one opaque byte so a
        // malformed document still round-trips.
        _ => (b0 as u32, 1),
    })
}

/// Encodes a code point as UTF-8.
fn encode_utf8(cp: u32, out: &mut Vec<u8>) {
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

/// The symmetric (1:1 code point) mapping for `cp` under `conversion`,
/// if the tables hold one.
fn symmetric_conversion(cp: u32, conversion: CaseConversion) -> Option<u32> {
    let want_lower = matches!(conversion, CaseConversion::Lower | CaseConversion::Fold);
    for &(lower, upper, length, pitch) in SYMMETRIC_RANGES {
        // lower+j <-> upper+j for j stepping by pitch over length*pitch.
        let span = length * pitch;
        if cp >= lower && cp < lower + span {
            let j = cp - lower;
            if j % pitch == 0 {
                return Some(if want_lower { lower + j } else { upper + j });
            }
            // Inside a range but off the pitch: no mapping.
            return None;
        }
        if cp >= upper && cp < upper + span {
            let j = cp - upper;
            if j % pitch == 0 {
                return Some(if want_lower { lower + j } else { upper + j });
            }
            return None;
        }
    }
    for &(lower, upper) in SYMMETRIC_SINGLES {
        if cp == lower {
            return Some(if want_lower { lower } else { upper });
        }
        if cp == upper {
            return Some(if want_lower { lower } else { upper });
        }
    }
    None
}

/// The complex-table mapping for the sequence at `bytes[i..]`, if any.
/// Returns the converted bytes and the consumed length.
fn complex_conversion(
    bytes: &[u8],
    i: usize,
    conversion: CaseConversion,
) -> Option<(&'static [u8], usize)> {
    for &(orig, fold, upper, lower) in COMPLEX {
        if bytes[i..].starts_with(orig) {
            let out = match conversion {
                CaseConversion::Fold => fold,
                CaseConversion::Upper => upper,
                CaseConversion::Lower => lower,
            };
            // An empty field means this conversion is the identity
            // for this character, so the lookup falls through to the
            // symmetric tables (and finally to a raw byte copy).
            if out.is_empty() {
                return None;
            }
            return Some((out, orig.len()));
        }
    }
    None
}

/// Converts `bytes` under `conversion`, UTF-8 aware. Malformed
/// sequences pass through unchanged, byte for byte.
pub fn convert(bytes: &[u8], conversion: CaseConversion) -> Vec<u8> {
    // ASCII fast path first: every ASCII byte with a mapping is
    // handled by the symmetric tables, so only multibyte leads enter
    // the Unicode walk.
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            match (conversion, b) {
                (CaseConversion::Upper, b'a'..=b'z') => out.push(b - 32),
                (CaseConversion::Lower, b'A'..=b'Z') => out.push(b + 32),
                (CaseConversion::Fold, b'A'..=b'Z') => out.push(b + 32),
                _ => out.push(b),
            }
            i += 1;
            continue;
        }
        // Multibyte: complex table first (it can change length), then
        // the symmetric mapping.
        if let Some((conv, consumed)) = complex_conversion(bytes, i, conversion) {
            out.extend_from_slice(conv);
            i += consumed;
            continue;
        }
        if let Some((cp, len)) = decode_utf8(bytes, i) {
            match symmetric_conversion(cp, conversion) {
                Some(mapped) if mapped != cp => {
                    encode_utf8(mapped, &mut out);
                    i += len;
                }
                _ => {
                    // Identity (or no mapping): copy the raw sequence
                    // byte for byte so stray lead/continuation bytes
                    // never grow or shrink.
                    out.extend_from_slice(&bytes[i..i + len]);
                    i += len;
                }
            }
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

/// The 1:1 code-point fold for `cp` (search support): the symmetric
/// tables' fold side, or None when the fold is the identity or the
/// character lives in the complex table (callers handle those
/// separately through [`convert`]). ASCII letters fold here too.
pub fn fold_codepoint(cp: u32) -> Option<u32> {
    if cp < 0x80 {
        let b = cp as u8;
        return if b.is_ascii_uppercase() {
            Some(b.to_ascii_lowercase() as u32)
        } else {
            None
        };
    }
    symmetric_conversion(cp, CaseConversion::Fold)
}

/// The per-byte fold table for the byte-level search fast path: every
/// byte maps to its folded self, ASCII-only at this level (multibyte
/// sequences fold through [`convert`] at the search layer when the
/// pattern is not pure ASCII).
pub fn fold_byte_table() -> [u8; 256] {
    let mut table = [0u8; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = i as u8;
        if (i as u8).is_ascii_uppercase() {
            *slot = i as u8 + 32;
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(s: &str, c: CaseConversion) -> String {
        String::from_utf8(convert(s.as_bytes(), c)).unwrap()
    }

    #[test]
    fn ascii_passthrough_and_mapping() {
        assert_eq!(
            conv("Hello, World!", CaseConversion::Upper),
            "HELLO, WORLD!"
        );
        assert_eq!(conv("HELLO", CaseConversion::Lower), "hello");
        assert_eq!(conv("HeLLo", CaseConversion::Fold), "hello");
    }

    #[test]
    fn latin1_symmetric_range() {
        // U+00E0 (à) <-> U+00C0 (À): inside the 224,192,23,1 quad.
        assert_eq!(conv("\u{00e0}", CaseConversion::Upper), "\u{00c0}");
        assert_eq!(conv("\u{00c0}", CaseConversion::Lower), "\u{00e0}");
        // ß uppercases to SS via the complex table.
        assert_eq!(conv("\u{00df}", CaseConversion::Upper), "SS");
        // µ folds to μ (complex), but lowercases to itself per upstream
        // (the complex lower field is empty).
        assert_eq!(conv("\u{00b5}", CaseConversion::Fold), "\u{03bc}");
        assert_eq!(conv("\u{00b5}", CaseConversion::Lower), "\u{00b5}");
    }

    #[test]
    fn greek_and_cyrillic() {
        // Greek α-ω range: fold lowercases.
        assert_eq!(
            conv("\u{03b1}\u{03a9}", CaseConversion::Fold),
            "\u{03b1}\u{03c9}"
        );
        // Cyrillic а-я <-> А-Я.
        assert_eq!(
            conv("\u{0430}\u{044f}", CaseConversion::Upper),
            "\u{0410}\u{042f}"
        );
        // Final sigma: Σ folds to σ.
        assert_eq!(conv("\u{03c2}", CaseConversion::Fold), "\u{03c3}");
    }

    #[test]
    fn length_changing_and_identity() {
        // İ uppercases to itself per upstream (empty upper field means
        // identity, so the complex lookup falls through) but folds to
        // i + combining dot.
        assert_eq!(conv("\u{0130}", CaseConversion::Fold), "i\u{0307}");
        // Identities round-trip.
        assert_eq!(
            conv("123 \u{4e2d}\u{6587}", CaseConversion::Upper),
            "123 \u{4e2d}\u{6587}"
        );
        // Bytes with no case mapping pass through untouched, whatever
        // their role in a (possibly malformed) sequence.
        let inert = b"a\x80b\xfe";
        let folded = convert(inert, CaseConversion::Fold);
        // 0xFE is the lead of Þ (U+00FE), which folds to itself; the
        // continuation byte has no mapping either. So the whole array
        // must round-trip byte for byte under fold.
        assert_eq!(folded, inert.to_vec());
    }

    #[test]
    fn titlecase_digraphs_reach_the_complex_table() {
        // The titlecase spellings (ǅ, ǈ, ǋ, ǲ) are keyed by neither
        // member of their lower/upper pair, so the symmetric tables
        // never see them and the complex table carries them.
        assert_eq!(conv("\u{01c5}", CaseConversion::Fold), "\u{01c6}");
        assert_eq!(conv("\u{01c5}", CaseConversion::Upper), "\u{01c4}");
        assert_eq!(conv("\u{01c5}", CaseConversion::Lower), "\u{01c6}");
        assert_eq!(conv("\u{01c8}", CaseConversion::Upper), "\u{01c7}");
        assert_eq!(conv("\u{01cb}", CaseConversion::Upper), "\u{01ca}");
        assert_eq!(conv("\u{01f2}", CaseConversion::Upper), "\u{01f1}");
        // The pair members themselves stay symmetric.
        assert_eq!(conv("\u{01c6}", CaseConversion::Upper), "\u{01c4}");
    }

    #[test]
    fn third_spellings_and_length_changes() {
        // ŉ folds to ʼn and uppercases to ʼN; lowercases to itself.
        assert_eq!(conv("\u{0149}", CaseConversion::Fold), "\u{02bc}n");
        assert_eq!(conv("\u{0149}", CaseConversion::Upper), "\u{02bc}N");
        assert_eq!(conv("\u{0149}", CaseConversion::Lower), "\u{0149}");
        // ſ (long s) folds to s.
        assert_eq!(conv("\u{017f}", CaseConversion::Fold), "s");
        assert_eq!(conv("\u{017f}", CaseConversion::Upper), "S");
        // The Angstrom sign is a third spelling of the (å, Å) pair:
        // lower/fold reach å, uppercase is itself.
        assert_eq!(conv("\u{212b}", CaseConversion::Fold), "\u{00e5}");
        assert_eq!(conv("\u{212b}", CaseConversion::Lower), "\u{00e5}");
        assert_eq!(conv("\u{212b}", CaseConversion::Upper), "\u{212b}");
    }

    #[test]
    fn newest_script_additions_convert() {
        // Armenian ա -> Ա and Georgian Mtavruli ა -> Ა from the
        // symmetric ranges.
        assert_eq!(conv("\u{0561}", CaseConversion::Upper), "\u{0531}");
        assert_eq!(conv("\u{10d0}", CaseConversion::Upper), "\u{1c90}");
        // Unicode 17.0 additions prove the table version: Beria Erfe
        // small -> capital, Cyrillic Tje, Latin S with diagonal stroke.
        assert_eq!(conv("\u{16ebb}", CaseConversion::Upper), "\u{16ea0}");
        assert_eq!(conv("\u{1c8a}", CaseConversion::Upper), "\u{1c89}");
        assert_eq!(conv("\u{a7cd}", CaseConversion::Upper), "\u{a7cc}");
    }
}
