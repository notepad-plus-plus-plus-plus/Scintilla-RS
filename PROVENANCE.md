# Licensing and provenance — Edit

## License

Original code in this repository is licensed under your choice of
**MIT** or **Apache-2.0** ([LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE)).

## Provenance record

| Material | Files | Provenance | License |
| --- | --- | --- | --- |
| Original Rust code | everything except the rows below | independently written for this project | MIT OR Apache-2.0 |
| `SCI_*` message numbers, `SCFIND_*` flag values | `crates/edit/src/messages.rs`, `crates/edit/src/search.rs` | numeric compatibility identifiers required for host interoperability | facts, not copyrightable expression |
| Case-conversion data | `crates/edit/src/casetables.rs` | generated from the Unicode Character Database (Unicode 17.0.0) by `scripts/extract_case_tables.py`; the script's `--verify` mode re-proves the checked-in tables against the UCD text files on demand | Unicode data © Unicode, Inc., under the [Unicode License](https://www.unicode.org/license.txt); the Rust encoding is first-party |
| Behavioural test expectations | `crates/edit/tests/**` | written against the documented behaviour of the classic editing-component message interface | MIT OR Apache-2.0 |
| Retained dependencies | `crates/edit/Cargo.toml` | third-party crates pulled from crates.io at reviewed, lockfile-pinned versions: `fancy-regex` 0.22 (regex engine for `SCFIND_REGEXP` search, the ecosystem's approved engine choice), `thiserror` 2 (error-enum derive). Transitive: `regex-automata`, `regex-syntax`, `bit-set`, `bit-vec`, `aho-corasick`, `memchr`, `syn`, `quote`, `proc-macro2`, `unicode-ident` | MIT (fancy-regex); `Unlicense OR MIT` (aho-corasick, memchr); `MIT OR Apache-2.0` (thiserror, regex-automata, regex-syntax, bit-set, bit-vec, syn, quote, proc-macro2); `(MIT OR Apache-2.0) AND Unicode-3.0` (unicode-ident) |

## Notes

- This repository contains **no third-party source code**. Vendored or copied
  engine code is absent by policy; the retained dependencies above are
  consumed through Cargo at lockfile-pinned versions, each carrying its own
  permissive license, and every dependency addition or removal is recorded
  in this file. The message
  numbers and flag values it dispatches follow the widely documented
  editing-component message interface so host code can be ported without
  changes; numeric identifiers are not copyrightable expression. The
  case-conversion data in `casetables.rs` carries no third-party
  expression either: it is generated from the Unicode Character
  Database's case-mapping facts and stays re-verifiable against them
  through the committed generator.
- No upstream project is affiliated with, endorsing, or sponsoring this
  repository.
- If a future contribution introduces third-party material, it must be
  recorded in this file at the same time, with file list, origin and
  license.

## Decision record

The repository previously had **no license file**. The MIT OR Apache-2.0
pair was chosen to match the ecosystem's other first-party repositories
(EncodeDetect original code) so the projects share one licensing posture.
This is an original-code license declaration for code written for this
project; it is not an inheritance from any upstream project.
