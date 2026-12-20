//! Scratch: replicate rect_extend_grows_by_line_and_column exactly.
use scintilla_core::{Editor, MessageIO};

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

#[test]
fn scratch_exact() {
    let mut ed = Editor::new();
    send_text(&mut ed, 2181, 0, 0, b"alpha\nbeta\ngamma\n\0");
    send(&mut ed, 2031, 2, 0); // LF line ends
    send(&mut ed, 2160, 2, 2);
    send(&mut ed, 2426, 0, 0);
    println!(
        "A: count={} rc={} ra={}",
        send(&mut ed, 2570, 0, 0),
        send(&mut ed, 2589, 0, 0),
        send(&mut ed, 2591, 0, 0)
    );
    send(&mut ed, 2429, 0, 0);
    println!("B: rc={}", send(&mut ed, 2589, 0, 0));
    send(&mut ed, 2591, 0, 0); // a read between
    println!("C: rc={}", send(&mut ed, 2589, 0, 0));
}
