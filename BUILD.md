# Build Scintilla-RS

Scintilla-RS is a plain Rust workspace with no platform-specific dependencies, so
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
graph. The dependency set is intentionally small (`regex`, `thiserror`); do not
add dependencies without a concrete requirement recorded in `AGENTS.md`.

## CI

GitHub Actions runs `fmt`, `clippy -D warnings`, and the test suite on Linux and
Windows for pushes to `develop` and pull requests targeting `develop`. A library
crate does not publish application releases; there is no release pipeline yet.
