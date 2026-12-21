use scintilla_core::wrap::*;
fn p(width: isize, state: i32) -> WrapParams {
    WrapParams {
        wrap_state: state,
        wrap_width: width,
        visual_flags: 0,
        indent_mode: WRAP_INDENT_SAME,
        visual_start_indent: 4,
        indent_size: 4,
        tab_width: 8,
        tab_stops: vec![],
        ave_char_width: 10,
        space_width: 10,
    }
}
fn main() {
    let w = WidthTable::uniform(10);
    for bytes in [b"aaa bbb ccc ddd".as_slice(), b"aaaaabbbbbccccc".as_slice()] {
        let pos = byte_positions(bytes, &w, 8, &[]);
        for width in [300, 200, 160, 100, 80, 50] {
            println!(
                "{:?} w={} word={} char={}",
                String::from_utf8_lossy(bytes),
                width,
                wrap_display_lines(bytes, &pos, &p(width, WRAP_WORD)),
                wrap_display_lines(bytes, &pos, &p(width, WRAP_CHAR))
            );
        }
    }
}
