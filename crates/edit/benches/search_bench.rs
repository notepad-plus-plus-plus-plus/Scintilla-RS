//! Search benchmarks over a large document, stable Rust, no external
//! dependencies (`harness = false`; run with `cargo bench -p
//! notepadrust-edit`). The harness prints a measurement table; it never
//! fails a build. Use it to record before/after numbers for
//! performance-sensitive changes (see AGENTS.md: performance claims need
//! reproducible measurements).
//!
//! Timing method: one warmup run, then the median of three measured runs.
//! The document is deterministic (a fixed LCG), so runs are comparable
//! across commits and machines only when the machine is otherwise idle.

use std::time::Instant;

use notepadrust_edit::search::{find_backward, find_forward, find_option};
use notepadrust_edit::{Editor, MessageIO};

/// Deterministic small LCG so the corpus never depends on the rand crate.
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

const WORDS: &[&str] = &[
    "the", "quick", "brown", "fox", "jumps", "over", "lazy", "dog", "editor", "text", "line",
    "word", "byte", "char", "style", "undo", "redo", "search", "find", "fold",
];

const UNICODE_WORDS: &[&str] = &[
    "Straße",
    "STRASSE",
    "café",
    "CAFÉ",
    "µ",
    "σ",
    "Σ",
    "İ",
    "naïve",
    "Aujourd'hui",
    "χάρτης",
    "Wörterbuch",
    " Überraschung",
    "λ/2",
    "epsilon≈ε",
];

/// Corpus size in MiB: the `BENCH_MB` environment variable overrides the
/// default 10 (handy for quick before/after comparisons on slow paths).
fn bench_mib() -> usize {
    std::env::var("BENCH_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10)
        .clamp(1, 200)
}

/// Builds the corpus: ASCII prose with Unicode words sprinkled in so
/// case-insensitive searches actually take the Unicode fold path, and a
/// unique needle near the end.
fn build_document() -> Vec<u8> {
    let mib = bench_mib();
    let mut rng = Lcg(0x5EED);
    let mut doc = Vec::with_capacity((mib + 1) << 20);
    while doc.len() < mib * (1 << 20) {
        let words = 4 + (rng.next() % 6) as usize;
        for _ in 0..words {
            let word = WORDS[(rng.next() as usize) % WORDS.len()];
            doc.extend_from_slice(word.as_bytes());
            doc.push(b' ');
        }
        // ~1 in 3 lines carries a Unicode word.
        if rng.next() % 3 == 0 {
            doc.extend_from_slice(
                UNICODE_WORDS[(rng.next() as usize) % UNICODE_WORDS.len()].as_bytes(),
            );
            doc.push(b' ');
        }
        doc.push(b'\n');
    }
    doc.extend_from_slice(b"UNIQUE_NEEDLE_9A7C near the end\n");
    doc
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[samples.len() / 2]
}

fn ms(elapsed: f64) -> f64 {
    elapsed / 1_000_000.0
}

struct Row {
    name: String,
    median_ms: f64,
    megabytes: f64,
    note: String,
}

fn measure(name: &str, runs: usize, mb: f64, note: &str, mut f: impl FnMut() -> usize) -> Row {
    f(); // warmup
    let mut samples = Vec::with_capacity(runs);
    let mut hits = 0;
    for _ in 0..runs {
        let t0 = Instant::now();
        hits = f();
        samples.push(t0.elapsed().as_nanos() as f64);
    }
    let m = median(samples);
    let row = Row {
        name: name.to_string(),
        median_ms: ms(m),
        megabytes: mb,
        note: format!("{} | result={hits}", note),
    };
    print_row(&row);
    row
}

fn print_row(row: &Row) {
    let throughput = row.megabytes / (row.median_ms / 1000.0);
    println!(
        "{:<42} {:>10.2} {:>10.1}   {}",
        row.name, row.median_ms, throughput, row.note
    );
}

fn send(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize) -> isize {
    let mut io = MessageIO::new(&[], &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

fn send_text(editor: &mut Editor, msg: u32, wparam: usize, lparam: isize, text: &[u8]) -> isize {
    let mut io = MessageIO::new(text, &mut []);
    editor.dispatch(msg, wparam, lparam, &mut io)
}

/// One whole-document `SCI_SEARCHINTARGET` through the message surface.
fn search_in_target(editor: &mut Editor, len: usize, needle: &[u8], flags: usize) -> isize {
    send(editor, 2190, 0, 0); // SetTargetStart
    send(editor, 2192, len, 0); // SetTargetEnd
    send(editor, 2198, flags, 0); // SetSearchFlags
    let mut io = MessageIO::new(needle, &mut []);
    editor.dispatch(2197, needle.len(), 0, &mut io) // SearchInTarget
}

fn main() {
    // `cargo test --all-targets` executes harness-free benches in the debug
    // test profile; timing numbers there are meaningless, so the bench only
    // runs in optimized profiles (`cargo bench`).
    if cfg!(debug_assertions) {
        println!(
            "search_bench: skipped in debug builds; run with `cargo bench -p notepadrust-edit`"
        );
        return;
    }
    let doc = build_document();
    let doc_len = doc.len();
    let mb = doc_len as f64 / (1 << 20) as f64;
    println!("document: {} bytes ({mb:.1} MiB)", doc_len);

    let wc = notepadrust_edit::search::default_word_chars();
    let hay = doc.as_slice();

    println!("{:<42} {:>10} {:>10}", "scenario", "median ms", "MiB/s");
    println!("{}", "-".repeat(100));
    let mut rows: Vec<Row> = Vec::new();

    // ---- direct search-module costs (no message layer) -------------
    rows.push(measure(
        "forward cs, present",
        5,
        mb,
        "needle 'editor' (many hits)",
        || {
            find_forward(hay, 0, b"editor", find_option::MATCH_CASE, &wc)
                .unwrap()
                .map(|m| m.start)
                .unwrap_or(usize::MAX)
        },
    ));
    rows.push(measure(
        "forward cs, absent",
        3,
        mb,
        "full scan worst case",
        || {
            find_forward(hay, 0, b"zebra_not_present", find_option::MATCH_CASE, &wc)
                .unwrap()
                .is_none() as usize
        },
    ));
    rows.push(measure(
        "forward ci-ASCII, present",
        5,
        mb,
        "needle 'QUICK' (ASCII fold)",
        || {
            find_forward(hay, 0, b"QUICK", 0, &wc)
                .unwrap()
                .map(|m| m.start)
                .unwrap_or(usize::MAX)
        },
    ));
    rows.push(measure(
        "forward ci-Unicode fold, present",
        5,
        mb,
        "needle 'strasse' vs Straße (Unicode path)",
        || {
            find_forward(hay, 0, b"strasse", 0, &wc)
                .unwrap()
                .map(|m| m.start)
                .unwrap_or(usize::MAX)
        },
    ));
    rows.push(measure(
        "forward ci-Unicode fold, absent",
        3,
        mb,
        "Unicode path full-scan worst case",
        || {
            find_forward(hay, 0, b"stra\xDFe_not_present", 0, &wc)
                .unwrap()
                .is_none() as usize
        },
    ));
    rows.push(measure(
        "backward cs, many hits",
        3,
        mb,
        "rightmost 'editor' (K-match re-scan)",
        || {
            find_backward(hay, hay.len(), b"editor", find_option::MATCH_CASE, &wc)
                .unwrap()
                .map(|m| m.start)
                .unwrap_or(usize::MAX)
        },
    ));
    rows.push(measure(
        "backward ci, many hits",
        3,
        mb,
        "rightmost 'QUICK' (ASCII fold)",
        || {
            find_backward(hay, hay.len(), b"QUICK", 0, &wc)
                .unwrap()
                .map(|m| m.start)
                .unwrap_or(usize::MAX)
        },
    ));
    // 'cafe' does not fold-match 'café' (simple case folding keeps
    // diacritics), so this scenario measures the full-sweep worst case.
    rows.push(measure(
        "backward ci-Unicode fold, sweep",
        3,
        mb,
        "rightmost 'cafe' (Unicode path, full sweep)",
        || {
            find_backward(hay, hay.len(), b"cafe", 0, &wc)
                .unwrap()
                .map(|m| m.start)
                .unwrap_or(usize::MAX)
        },
    ));
    rows.push(measure(
        "regex forward, absent",
        3,
        mb,
        "SCFIND_REGEXP full scan + compile",
        || {
            find_forward(hay, 0, b"[0-9]+zzz", find_option::REG_EXP, &wc)
                .unwrap()
                .is_none() as usize
        },
    ));

    // ---- message-surface costs (Editor dispatch + slice_copy) -------
    let mut editor = Editor::new();
    let t0 = Instant::now();
    let mut nul = doc.clone();
    nul.push(0);
    send_text(&mut editor, 2181, 0, 0, &nul); // SetText
    let load_ms = ms(t0.elapsed().as_nanos() as f64);
    println!("load via SCI_SETTEXT: {load_ms:.2} ms");
    rows.push(Row {
        name: "load via SCI_SETTEXT".into(),
        median_ms: load_ms,
        megabytes: mb,
        note: format!(
            "doc {doc_len} bytes | length={}",
            send(&mut editor, 2006, 0, 0)
        ),
    });
    print_row(rows.last().unwrap());

    rows.push(measure(
        "SCI_SEARCHINTARGET cs, present",
        5,
        mb,
        "message surface incl. target slice_copy",
        || {
            search_in_target(
                &mut editor,
                doc_len,
                b"UNIQUE_NEEDLE_9A7C",
                find_option::MATCH_CASE as usize,
            )
            .max(0) as usize
        },
    ));
    rows.push(measure(
        "SCI_SEARCHINTARGET ci-Unicode, absent",
        3,
        mb,
        "Unicode path through the message surface",
        || search_in_target(&mut editor, doc_len, b"stra\xDFe_not_present", 0).max(0) as usize,
    ));
    rows.push(measure(
        "SCI_SEARCHNEXT cycle (10 presses)",
        3,
        mb / 10.0,
        "same pattern recompiled per press today",
        || {
            let mut found = 0;
            for _ in 0..10 {
                let mut io = MessageIO::new(b"the\0", &mut []);
                if editor.dispatch(2367, 0, 0, &mut io) >= 0 {
                    found += 1;
                }
                send(&mut editor, 2366, 0, 0); // SearchAnchor
            }
            found
        },
    ));
}
