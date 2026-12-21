//! Unicode general-category classification (upstream
//! `CharacterCategoryMap.cxx`). `categorise` is a line-for-line port
//! of upstream `CategoriseCharacter`: a binary search over the packed
//! ascending range table. `word_character_class` applies upstream
//! `Document::WordCharacterClass`'s UTF-8 mapping — letters, numbers,
//! and marks are words; separators, controls, and unassigned are
//! space; punctuation and symbols are punctuation. CJK text and
//! other DBCS bytes stay word characters through the byte-level
//! fallback in `CharClassify`, exactly as upstream handles non-UTF-8
//! code pages.

use crate::charcategorytables::CAT_RANGES;

/// The upstream `CharacterCategory` values (0..=29, enum order).
pub mod category {
    pub const CC_LU: u8 = 0;
    pub const CC_LL: u8 = 1;
    pub const CC_LT: u8 = 2;
    pub const CC_LM: u8 = 3;
    pub const CC_LO: u8 = 4;
    pub const CC_MN: u8 = 5;
    pub const CC_MC: u8 = 6;
    pub const CC_ME: u8 = 7;
    pub const CC_ND: u8 = 8;
    pub const CC_NL: u8 = 9;
    pub const CC_NO: u8 = 10;
    pub const CC_PC: u8 = 11;
    pub const CC_PD: u8 = 12;
    pub const CC_PS: u8 = 13;
    pub const CC_PE: u8 = 14;
    pub const CC_PI: u8 = 15;
    pub const CC_PF: u8 = 16;
    pub const CC_PO: u8 = 17;
    pub const CC_SM: u8 = 18;
    pub const CC_SC: u8 = 19;
    pub const CC_SK: u8 = 20;
    pub const CC_SO: u8 = 21;
    pub const CC_ZS: u8 = 22;
    pub const CC_ZL: u8 = 23;
    pub const CC_ZP: u8 = 24;
    pub const CC_CC: u8 = 25;
    pub const CC_CF: u8 = 26;
    pub const CC_CS: u8 = 27;
    pub const CC_CO: u8 = 28;
    pub const CC_CN: u8 = 29;
}

const SHIFT_CATEGORY: u32 = 5;
const MASK_CATEGORY: u32 = 0x1F;
const MAX_UNICODE: u32 = 0x10_FFFF;

/// The general category of `character` (upstream
/// `CategoriseCharacter`; `ccCn` outside Unicode).
pub fn categorise(character: u32) -> u8 {
    if character > MAX_UNICODE {
        return category::CC_CN;
    }
    // baseValue is the first packed entry whose code point is >=
    // character; the category rides on the entry just before it.
    let base = (character << SHIFT_CATEGORY) | MASK_CATEGORY;
    // Lower bound over the packed ascending table.
    let mut lo = 0usize;
    let mut hi = CAT_RANGES.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if CAT_RANGES[mid] <= base {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    // lo == number of entries <= base; the category comes from the
    // last such entry (index 0 is the cp 0 sentinel).
    let idx = lo.saturating_sub(1);
    (CAT_RANGES[idx] & MASK_CATEGORY) as u8
}

/// Upstream `Document::WordCharacterClass` over the Unicode
/// categories, returning the Scintilla byte class:
/// 0 space, 1 new-line, 2 word, 3 punctuation (see `charclass`).
pub fn word_class(cp: u32) -> Option<u8> {
    use category::*;
    Some(match categorise(cp) {
        CC_ZL | CC_ZP => 1,
        CC_ZS | CC_CC | CC_CF | CC_CS | CC_CO | CC_CN => 0,
        CC_LU | CC_LL | CC_LT | CC_LM | CC_LO | CC_ND | CC_NL | CC_NO | CC_MN | CC_MC | CC_ME => 2,
        CC_PC | CC_PD | CC_PS | CC_PE | CC_PI | CC_PF | CC_PO | CC_SM | CC_SC | CC_SK | CC_SO => 3,
        _ => return None,
    })
}

/// Decodes the UTF-8 sequence at `bytes[i]`, returning the code point
/// and byte width (None for a stray continuation byte).
pub fn decode_utf8(bytes: &[u8], i: usize) -> Option<(u32, usize)> {
    let b0 = *bytes.get(i)?;
    Some(match b0 {
        0x00..=0x7F => (b0 as u32, 1),
        0xC2..=0xDF => {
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
        0xF0..=0xF4 => {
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
        _ => (b0 as u32, 1),
    })
}

/// Decodes the UTF-8 sequence at index `i` of a byte-lookup function
/// (no slice borrow needed). Returns the code point and width, or
/// None for a stray continuation / truncated sequence.
pub fn decode_utf8_at<F: Fn(usize) -> Option<u8>>(get: F, i: usize) -> Option<(u32, usize)> {
    let b0 = get(i)?;
    Some(match b0 {
        0x00..=0x7F => (b0 as u32, 1),
        0xC2..=0xDF => {
            let b1 = get(i + 1)?;
            (((b0 & 0x1F) as u32) << 6 | (b1 & 0x3F) as u32, 2)
        }
        0xE0..=0xEF => {
            let b1 = get(i + 1)?;
            let b2 = get(i + 2)?;
            (
                ((b0 & 0x0F) as u32) << 12 | ((b1 & 0x3F) as u32) << 6 | (b2 & 0x3F) as u32,
                3,
            )
        }
        0xF0..=0xF4 => {
            let b1 = get(i + 1)?;
            let b2 = get(i + 2)?;
            let b3 = get(i + 3)?;
            (
                ((b0 & 0x07) as u32) << 18
                    | ((b1 & 0x3F) as u32) << 12
                    | ((b2 & 0x3F) as u32) << 6
                    | (b3 & 0x3F) as u32,
                4,
            )
        }
        _ => (b0 as u32, 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_of_common_characters() {
        assert_eq!(categorise('a' as u32), category::CC_LL);
        assert_eq!(categorise('Z' as u32), category::CC_LU);
        assert_eq!(categorise('5' as u32), category::CC_ND);
        assert_eq!(categorise(' ' as u32), category::CC_ZS);
        assert_eq!(categorise('_' as u32), category::CC_PC);
        assert_eq!(categorise('+' as u32), category::CC_SM);
        assert_eq!(
            categorise('\u{4e2d}' as u32),
            category::CC_LO,
            "CJK ideograph"
        );
        assert_eq!(categorise('\u{0430}' as u32), category::CC_LL, "Cyrillic а");
        assert_eq!(
            categorise('\u{0301}' as u32),
            category::CC_MN,
            "combining acute"
        );
        assert_eq!(
            categorise(0x10_FFFF),
            category::CC_CN,
            "last code point unassigned"
        );
        assert_eq!(categorise(0x11_0000), category::CC_CN, "beyond Unicode");
    }

    #[test]
    fn word_classes_follow_document_mapping() {
        assert_eq!(word_class('a' as u32), Some(2), "letter");
        assert_eq!(word_class('\u{4e2d}' as u32), Some(2), "CJK is a word");
        assert_eq!(
            word_class('\u{0301}' as u32),
            Some(2),
            "combining mark is a word"
        );
        assert_eq!(word_class('7' as u32), Some(2), "digit");
        assert_eq!(word_class(' ' as u32), Some(0), "space");
        assert_eq!(
            word_class('\u{00A0}' as u32),
            Some(0),
            "NBSP is a separator"
        );
        assert_eq!(word_class('+' as u32), Some(3), "symbol punctuation");
        assert_eq!(word_class('(' as u32), Some(3), "open bracket");
        assert_eq!(word_class(0x2028), Some(1), "line separator is new-line");
    }

    #[test]
    fn binary_search_matches_upstream_packing() {
        // cp 0 is the table's sentinel: a control character.
        assert_eq!(categorise(0), category::CC_CC, "NUL is a control");
        // The last-unassigned gap before the surrogate block is Cn.
        assert_eq!(categorise(0xD7FF), category::CC_CN);
        // Surrogates are Cs.
        assert_eq!(categorise(0xD800), category::CC_CS);
        assert_eq!(categorise(0xE000), category::CC_CO, "private use");
    }
}
