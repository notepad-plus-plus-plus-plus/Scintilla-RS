//! Wire-format mirrors of the upstream message structs.
//!
//! Upstream passes these structs through pointers (`lParam` pointing at a
//! `Sci_TextRange` and friends). This engine is a library without pointer
//! semantics, so the struct travels as little-endian bytes in the
//! `MessageIO` input buffer and the result struct or text is written to the
//! output buffer. Layouts match the upstream C struct field order so a
//! future C-ABI shim can transcode pointers to buffer slices directly:
//!
//! - `Sci_CharacterRange` (32-bit): `[cpMin: i32][cpMax: i32]` — 8 bytes
//! - `Sci_CharacterRangeFull` (64-bit): `[cpMin: i64][cpMax: i64]` — 16 bytes
//! - `Sci_TextRange` / `Sci_TextRangeFull` (`SCI_GETTEXTRANGE` /
//!   `SCI_GETTEXTRANGEFULL`): the character range in `io.input`, the text
//!   written NUL-terminated into `io.output`
//! - `Sci_TextToFind` / `Sci_TextToFindFull` (`SCI_FINDTEXT` /
//!   `SCI_FINDTEXTFULL`): `wParam` carries the search flags, `io.input` is
//!   the character range followed by the NUL-terminated pattern, and the
//!   match range is written to `io.output` on success

/// Size of a 32-bit `Sci_CharacterRange` on the wire.
pub const CHARACTER_RANGE_SIZE: usize = 8;

/// Size of a 64-bit `Sci_CharacterRangeFull` on the wire.
pub const CHARACTER_RANGE_FULL_SIZE: usize = 16;

/// Parses a 32-bit `[cpMin: i32][cpMax: i32]` prefix into positions.
pub fn parse_char_range32(bytes: &[u8]) -> Option<(usize, isize)> {
    if bytes.len() < CHARACTER_RANGE_SIZE {
        return None;
    }
    let cp_min = i32::from_le_bytes(bytes[0..4].try_into().ok()?) as isize;
    let cp_max = i32::from_le_bytes(bytes[4..8].try_into().ok()?) as isize;
    Some((cp_min.max(0) as usize, cp_max))
}

/// Parses a 64-bit `[cpMin: i64][cpMax: i64]` prefix into positions.
pub fn parse_char_range_full(bytes: &[u8]) -> Option<(usize, isize)> {
    if bytes.len() < CHARACTER_RANGE_FULL_SIZE {
        return None;
    }
    let cp_min = i64::from_le_bytes(bytes[0..8].try_into().ok()?) as isize;
    let cp_max = i64::from_le_bytes(bytes[8..16].try_into().ok()?) as isize;
    Some((cp_min.max(0) as usize, cp_max))
}

/// Writes a 32-bit character range, returning the byte count written.
pub fn write_char_range32(out: &mut [u8], start: usize, end: usize) -> usize {
    if out.len() < CHARACTER_RANGE_SIZE {
        return 0;
    }
    out[0..4].copy_from_slice(&(start as i32).to_le_bytes());
    out[4..8].copy_from_slice(&(end as i32).to_le_bytes());
    CHARACTER_RANGE_SIZE
}

/// Writes a 64-bit character range, returning the byte count written.
pub fn write_char_range_full(out: &mut [u8], start: usize, end: usize) -> usize {
    if out.len() < CHARACTER_RANGE_FULL_SIZE {
        return 0;
    }
    out[0..8].copy_from_slice(&(start as i64).to_le_bytes());
    out[8..16].copy_from_slice(&(end as i64).to_le_bytes());
    CHARACTER_RANGE_FULL_SIZE
}

/// The trailing `CharacterRange` of `SCI_FORMATRANGE`'s `RangeToFormat`
/// struct. The struct is `hdc`, `hdcTarget` (two pointer-sized words),
/// `rc` and `rcPage` (four `i32`s each), then the range; the leading
/// printer fields are inert headless, so only the range is parsed and
/// the offset differs by pointer width, which the caller passes.
pub fn parse_format_range_tail(bytes: &[u8], pointer_width: usize) -> Option<(usize, isize)> {
    // 2 pointers + 2 rectangles (4 i32 each).
    let offset = 2 * pointer_width + 2 * 16;
    let tail = bytes.get(offset..)?;
    parse_char_range32(tail)
}

/// The trailing `CharacterRangeFull` for `SCI_FORMATRANGEFULL`
/// (`RangeToFormatFull`).
pub fn parse_format_range_full_tail(bytes: &[u8], pointer_width: usize) -> Option<(usize, isize)> {
    let offset = 2 * pointer_width + 2 * 16;
    let tail = bytes.get(offset..)?;
    parse_char_range_full(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range32_round_trip() {
        let mut buf = [0u8; 8];
        write_char_range32(&mut buf, 6, 10);
        assert_eq!(parse_char_range32(&buf), Some((6, 10)));
    }

    #[test]
    fn range_full_round_trip_and_negative() {
        let mut buf = [0u8; 16];
        write_char_range_full(&mut buf, usize::MAX, 10);
        let (min, max) = parse_char_range_full(&buf).expect("parses");
        assert_eq!(max, 10);
        // usize::MAX as i64 is -1: the parser clamps negative starts to 0,
        // which is also the "to the document end" sentinel's safe reading.
        assert_eq!(min, 0);
    }

    #[test]
    fn short_buffers_fail() {
        assert_eq!(parse_char_range32(&[0u8; 7]), None);
        assert_eq!(parse_char_range_full(&[0u8; 15]), None);
        let mut out = [0u8; 7];
        assert_eq!(write_char_range32(&mut out, 0, 0), 0);
    }
}
