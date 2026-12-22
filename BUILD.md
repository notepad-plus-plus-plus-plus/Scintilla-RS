# Build Edit

Edit is a plain Rust workspace with no platform-specific dependencies, so
it builds and tests on any host with a Rust toolchain.

## Prerequisites

1. Rust stable **1.85 or newer** (edition 2024) via [rustup](https://rustup.rs/).
   The pinned `rust-toolchain.toml` selects the channel automatically.
2. Git.

Verify the toolchain:

```sh
rustc --version   # 1.85 or newer
cargo --version
```

## Build and test

Run from the repository root:

```sh
cargo build --workspace --all-targets
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
```

Keep `Cargo.lock` committed so local and CI builds resolve the same dependency
graph. The dependency set is intentionally small (`fancy-regex`, `thiserror`); do not
add dependencies without a concrete requirement recorded in `AGENTS.md`.

## Case-conversion tables

The case-conversion data in `crates/edit/src/casetables.rs` is generated from
the Unicode Character Database, not maintained by hand. To re-verify the
checked-in tables against a UCD text-file directory (download one release from
<https://www.unicode.org/Public/>, e.g. `17.0.0/ucd`, containing
`UnicodeData.txt`, `SpecialCasing.txt`, and `CaseFolding.txt`):

```sh
python3 scripts/extract_case_tables.py --verify crates/edit/src/casetables.rs --ucd-dir <ucd-dir>
```

Without `--ucd-dir` the script uses the host Python's `unicodedata` (the UCD
version the host Python ships). Regenerate the file with `--write` after
adopting a newer Unicode release, then run the full test suite.

## CI

GitHub Actions runs `fmt`, `clippy -D warnings`, and the test suite on Linux and
Windows for pushes to `develop` and pull requests targeting `develop`. A library
crate does not publish application releases; there is no release pipeline yet.

## Benchmarks

`crates/edit/benches/` holds a dependency-free benchmark harness for the
large-document search paths (10 MiB mixed ASCII/Unicode corpus by default).
Run it after performance-sensitive changes and record before/after numbers
in the pull request:

```sh
cargo bench -p notepadrust-edit
```

`BENCH_MB=<n>` overrides the corpus size (useful for quick comparisons). The
harness skips itself in debug builds, so `cargo test --all-targets` is never
slowed down by it. Timing numbers are informational; the harness never
fails a build.
