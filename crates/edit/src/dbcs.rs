//! Multi-byte character classification (upstream `UniConversion.cxx` /
//! `Document.cxx`): byte-width and validity of UTF-8 sequences, and
//! the code-page model that drives character-based navigation.
//!
//! Upstream `Document` carries a `dbcsCodePage` (0 = single-byte,
//! `SC_CP_UTF8` = UTF-8, or a real DBCS page with lead-byte tables);
//! every character-based operation branches on it. The engine stores
//! validated UTF-8, so the widths here are the UTF-8 branch of that
//! model; the DBCS-code-page accessor keeps the wire contract and
//! rejects non-UTF-8 pages the way upstream rejects unknown ones.

/// `SC_CP_UTF8` (65001).
pub const CP_UTF8: i32 = 65001;

const UTF8_MASK_WIDTH: u8 = 0x7;

/// Byte width of a UTF-8 lead byte (upstream `UTF8BytesOfLead`):
/// 1 for ASCII and invalid leads (0x80-0xBF, 0xF5-0xFF), 2 for
/// C2-DF, 3 for E0-EF, 4 for F0-F4.
const UTF8_BYTES_OF_LEAD: [u8; 256] = {
    let mut t = [1u8; 256];
    let mut i = 0xC2;
    while i <= 0xDF {
        t[i] = 2;
        i += 1;
    }
    let mut i = 0xE0;
    while i <= 0xEF {
        t[i] = 3;
        i += 1;
    }
    let mut i = 0xF0;
    while i <= 0xF4 {
        t[i] = 4;
        i += 1;
    }
    t
};

/// Upstream `UTF8MaxBytes`.
pub const UTF8_MAX_BYTES: usize = 4;

/// Public wrapper: a continuation byte.
pub fn is_trail_pub(byte: u8) -> bool {
    is_trail(byte)
}

/// Public wrapper: a multi-byte lead byte.
pub fn is_lead_pub(byte: u8) -> bool {
    is_lead(byte)
}

/// Public wrapper: `(width, valid)` of the first character.
pub fn classify_pub(bytes: &[u8]) -> (usize, bool) {
    classify(bytes)
}

/// Public wrapper: `(start, end)` of the character containing the
/// trail byte at `pos`, when the sequence is good UTF-8.
pub fn in_good_utf8_pub(bytes: &[u8], pos: usize) -> Option<(usize, usize)> {
    in_good_utf8(bytes, pos)
}

/// A lead byte at the start of a multi-byte sequence.
fn is_lead(byte: u8) -> bool {
    UTF8_BYTES_OF_LEAD[usize::from(byte)] > 1
}

/// A continuation byte: 0b10xxxxxx (upstream `UTF8IsTrailByte`).
fn is_trail(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

/// The first character in `bytes` (upstream `UTF8Classify`): returns
/// `(width, valid)` where invalid sequences still advance by one byte
/// except the non-characters U+FFFE/U+FFFF/U+FDD0..FDEF and the
/// *FFFE/*FFFF four-byte forms, which keep their full width but are
/// flagged invalid. Overlong encodings, surrogates, and values
/// beyond U+10FFFF are invalid with width 1.
pub fn classify(bytes: &[u8]) -> (usize, bool) {
    let Some(&first) = bytes.first() else {
        return (0, true);
    };
    if first < 0x80 {
        return (1, true); // ASCII
    }
    let width = UTF8_BYTES_OF_LEAD[usize::from(first)] as usize;
    if width == 1 || width > bytes.len() {
        // Invalid lead byte, or truncated at the document end.
        return (1, false);
    }
    if !is_trail(bytes[1]) {
        return (1, false); // Invalid trail byte
    }
    match width {
        2 => (2, true),
        3 => {
            if !is_trail(bytes[2]) {
                return (1, false);
            }
            // Overlong: E0 80..9F
            if first == 0xE0 && bytes[1] & 0xE0 == 0x80 {
                return (1, false);
            }
            // Surrogate: ED A0..BF
            if first == 0xED && bytes[1] & 0xE0 == 0xA0 {
                return (1, false);
            }
            // Non-characters keep their width but are invalid.
            if first == 0xEF && bytes[1] == 0xBF && matches!(bytes[2], 0xBE | 0xBF) {
                // U+FFFE / U+FFFF
                return (3, false);
            }
            if first == 0xEF
                && bytes[1] == 0xB7
                && (bytes[2] & 0xF0 == 0x90 || bytes[2] & 0xF0 == 0xA0)
            {
                // U+FDD0 .. U+FDEF
                return (3, false);
            }
            (3, true)
        }
        _ => {
            if !is_trail(bytes[2]) || !is_trail(bytes[3]) {
                return (1, false);
            }
            // *FFFE / *FFFF non-character
            if bytes[1] & 0xF == 0xF && bytes[2] == 0xBF && matches!(bytes[3], 0xBE | 0xBF) {
                return (4, false);
            }
            if first == 0xF4 && bytes[1] > 0x8F {
                // Beyond U+10FFFF
                return (1, false);
            }
            if first == 0xF0 && bytes[1] & 0xF0 == 0x80 {
                // Overlong
                return (1, false);
            }
            (4, true)
        }
    }
}

/// The width of the character starting at `pos` in `bytes` (upstream
/// `UTF8DrawBytes`): invalid sequences advance one byte.
pub fn draw_width(bytes: &[u8]) -> usize {
    let (w, valid) = classify(bytes);
    if valid {
        w & UTF8_MASK_WIDTH as usize
    } else {
        1
    }
}

/// True when the UTF-8 sequence at the start of `bytes` is a
/// well-formed character (upstream `UTF8IsValid` for one character).
pub fn is_valid_char(bytes: &[u8]) -> bool {
    let (w, valid) = classify(bytes);
    valid && w > 0
}

/// Upstream `Document::InGoodUTF8`: when the byte at `pos` is a trail
/// byte, find its character's `[start, end)` and check the whole
/// sequence classifies as valid. Returns `(start, end)` when good.
fn in_good_utf8(bytes: &[u8], pos: usize) -> Option<(usize, usize)> {
    const UTF8_MAX_BYTES: usize = 4;
    let mut trail = pos;
    while trail > 0 && pos - trail < UTF8_MAX_BYTES && is_trail(bytes[trail - 1]) {
        trail -= 1;
    }
    let start = if trail > 0 { trail - 1 } else { trail };
    let lead = bytes.get(start).copied().unwrap_or(0);
    let width = UTF8_BYTES_OF_LEAD[usize::from(lead)] as usize;
    if width == 1 {
        return None;
    }
    // `pos` must sit within the lead's trail bytes.
    if pos - start > width - 1 {
        return None;
    }
    let available = bytes.len().min(start + width) - start;
    let (w, valid) = classify(&bytes[start..start + available]);
    if !valid || w != width {
        return None;
    }
    Some((start, start + width))
}

/// Upstream `Document::MovePositionOutsideChar`: snap `pos` off the
/// middle of a multi-byte character. A position on a lead byte or an
/// isolated trail byte is already valid and never moves; a trail byte
/// inside a good sequence snaps to the sequence's start (moving
/// backward) or end (moving forward). `check_line_end` also fuses a
/// CRLF pair into one character.
pub fn move_position_outside_char(
    bytes: &[u8],
    pos: usize,
    move_direction: bool,
    check_line_end: bool,
) -> usize {
    if pos == 0 {
        return 0;
    }
    if pos >= bytes.len() {
        return bytes.len();
    }
    if check_line_end && pos >= 1 && bytes[pos - 1] == b'\r' && bytes[pos] == b'\n' {
        return if move_direction { pos + 1 } else { pos - 1 };
    }
    // UTF-8 branch of the upstream dbcsCodePage check.
    if is_trail(bytes[pos]) {
        if let Some((start, end)) = in_good_utf8(bytes, pos) {
            return if move_direction { end } else { start };
        }
        // Isolated trail byte: a valid intercharacter position.
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_widths() {
        assert_eq!(classify(b"a"), (1, true));
        assert_eq!(classify(b"\xC2\xA9"), (2, true)); // ©
        assert_eq!(classify(b"\xE2\x82\xAC"), (3, true)); // €
        assert_eq!(classify(b"\xF0\x9F\x98\x80"), (4, true)); // 😀
        // Invalid lead bytes.
        assert_eq!(classify(b"\x80"), (1, false));
        assert_eq!(classify(b"\xFF"), (1, false));
        // Truncated at the end.
        assert_eq!(classify(b"\xE2\x82"), (1, false));
        // Bad trail.
        assert_eq!(classify(b"\xC2a"), (1, false));
        // Overlong / surrogate.
        assert_eq!(classify(b"\xE0\x80\x80"), (1, false));
        assert_eq!(classify(b"\xED\xA0\x80"), (1, false));
        // Beyond U+10FFFF.
        assert_eq!(classify(b"\xF4\x90\x80\x80"), (1, false));
        // Non-characters keep their width, flagged invalid.
        assert_eq!(classify(b"\xEF\xBF\xBE"), (3, false)); // U+FFFE
        assert_eq!(classify(b"\xEF\xB7\x90"), (3, false)); // U+FDD0
        assert_eq!(classify(b"\xF0\x9F\xBF\xBE"), (4, false)); // *FFFE
        assert_eq!(classify(b""), (0, true));
    }

    #[test]
    fn draw_width_invalid_steps_one() {
        assert_eq!(draw_width(b"\xF0\x9F\x98\x80"), 4);
        assert_eq!(draw_width(b"\xFF\xFF"), 1);
        assert_eq!(draw_width(b"a"), 1);
    }

    #[test]
    fn outside_char_snaps() {
        let doc = b"a\xE2\x82\xACz"; // a € z
        // The € spans 1..4; positions 2 and 3 are trail bytes.
        assert_eq!(move_position_outside_char(doc, 2, true, false), 4);
        assert_eq!(move_position_outside_char(doc, 3, true, false), 4);
        assert_eq!(move_position_outside_char(doc, 3, false, false), 1);
        // The lead byte at 1 and the boundary at 4 never move.
        assert_eq!(move_position_outside_char(doc, 1, true, false), 1);
        assert_eq!(move_position_outside_char(doc, 4, true, false), 4);
        assert_eq!(move_position_outside_char(doc, 4, false, false), 4);
        // The CR of a CRLF fuses when check_line_end is set.
        let crlf = b"a\r\nb";
        assert_eq!(move_position_outside_char(crlf, 2, true, true), 3);
        assert_eq!(move_position_outside_char(crlf, 2, false, true), 1);
        assert_eq!(
            move_position_outside_char(crlf, 2, true, false),
            2,
            "without the check, 2 is valid"
        );
        // Isolated trail byte: already a valid position.
        let bad = b"ab\x82c";
        assert_eq!(move_position_outside_char(bad, 2, true, false), 2);
        assert_eq!(move_position_outside_char(bad, 2, false, false), 2);
        // Range clamps.
        assert_eq!(move_position_outside_char(doc, 0, false, false), 0);
        assert_eq!(move_position_outside_char(doc, 9, true, false), 5);
    }
}
