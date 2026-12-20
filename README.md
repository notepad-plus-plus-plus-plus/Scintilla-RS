<div align="center">

# Scintilla-RS

**A Rust editing component speaking the Scintilla message interface.**

The document engine behind [Notepad++++](https://github.com/notepad-plus-plus-plus-plus/notepad-plus-plus-plus-plus).

[![CI](https://github.com/notepad-plus-plus-plus-plus/Scintilla-RS/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/notepad-plus-plus-plus-plus/Scintilla-RS/actions/workflows/ci.yml)

</div>

Scintilla-RS is an independent, pure-Rust implementation of the classic Scintilla
editing-component API: a UTF-8 document model with per-byte styling, a persistent
undo history, line-index tracking, and the `SCI_*` message surface that host
applications use to drive an editor component.

It is part of the Notepad++++ project, where it serves as the platform-independent
editing engine that application crates and future platform adapters build on.

## Status

Early development. The engine core (document, undo, styling, search, and a growing
subset of the message interface) is implemented and tested. There is no platform
frontend yet: Scintilla-RS is currently a library, not a windowed control. Do not
assume message coverage beyond the messages listed in
[`crates/scintilla-core/src/messages.rs`](crates/scintilla-core/src/messages.rs).

## Design

- **Message compatibility.** Message numbers are the upstream Scintilla values
  (for example `SCI_GETTEXT = 2182`), taken from the `ScintillaMessages.h` header
  that Notepad++ bundles. A compatibility test locks every implemented number in
  place.
- **Safe Rust.** The workspace forbids `unsafe`. A future C-ABI adapter crate will
  isolate the unavoidable boundary code.
- **Upstream-shaped storage.** The document keeps text bytes and style bytes in
  parallel gap buffers with a maintained line-start index, mirroring the
  architecture of the original component in platform-independent form.
- **Text correctness.** Documents are UTF-8 (code page 65001). Edits are rejected
  at non-character boundaries; invalid UTF-8 is never stored or silently replaced.
  LF, CRLF, and CR line endings are preserved and convertible on request.

## Build

Rust 1.85 or newer (edition 2024).

```sh
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

See [BUILD.md](BUILD.md) for details.

## Contributing

Development happens on `develop`; pull requests should target it. Read
[AGENTS.md](AGENTS.md) before making changes.

## Project relationship

Scintilla-RS is an independent implementation of the Scintilla message interface.
Scintilla is a product of the Scintilla project (scintilla.org); this repository is
not affiliated with or endorsed by it, and it contains no Scintilla source code.
