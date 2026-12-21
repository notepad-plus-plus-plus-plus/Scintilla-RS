# AGENTS.md — Edit

Library-specific engineering rules for the Edit repository. The
ecosystem contract (`notepadrust/notepadrust` root `AGENTS.md`)
applies first; this file adds Edit-specific invariants.

## Identity

- Repository: `notepadrust/Edit`
- Crate: `notepadrust-edit` (directory `crates/edit`)
- Role: independent, embeddable Rust text-editing engine, designed to
  work with Syntax (the first-party lexical analysis engine).

## Invariants

- Platform independent: no filesystem, no threads, no GUI
  dependencies. `#![forbid(unsafe_code)]` stays.
- `SCI_*` message numbers and `SCFIND_*` flag values are
  compatibility-locked by `crates/edit/tests/compatibility.rs`; never
  renumber a message.
- The `LexerInstance` contract (`crates/edit/src/lexer_instance.rs`)
  is the integration point for Syntax's lexers
  (`Editor::set_lexer`). Changes to it must keep the Syntax crate
  compiling against the pinned revision.
- Do not absorb lexer implementations into this repository; lexical
  analysis lives in Syntax.
- Do not make the engine depend on application-specific UI components
  or configuration.

## Verification

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
```

Performance-sensitive changes (document, undo, search, selection)
should state their complexity characteristics in the PR description.

## Licensing

Original code is MIT OR Apache-2.0; see `PROVENANCE.md` for the
provenance record.
