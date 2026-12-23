# Changelog

All notable changes to this library are documented here. The format
follows the usual "sections per release" convention; versions match
the workspace `version`.

## [0.2.0] — 2026-12-23

### Added

- `LexerInstance::property_set`/`property_get` — the missing halves of
  the upstream `ILexer5` property surface. `SCI_SETPROPERTY` now
  forwards values to the attached instance (upstream
  `LexState::PropSet`) in addition to the container property bag, and
  marks the document modified from the first styling-invalid position
  the instance reports (`pdoc->ModifiedAt` semantics).
- `LexState::property_set`/`property_get` forwarders mirroring
  upstream `LexState::PropSet`/`PropGet`.
- `Document::modified_at` (upstream `Document::ModifiedAt`: the
  styled-to position moves back so styling restarts there).
- `SCI_GETPROPERTY`/`SCI_GETPROPERTYEXPANDED`/`SCI_GETPROPERTYINT` now
  consult the attached instance first (upstream `PropGet`), falling
  back to the container property bag for the container-lexing path
  (no instance, or properties set before attach).
- `SCI_SETKEYWORDS` marks the document modified from the
  `WordListSet` first-modification position, as upstream
  `LexState::SetWordList` does.

### Fixed

- `LexerInstance::version` default: `lvRelease5` is `3`, not `2`
  (verified against the reference `ILexer.h`:
  `lvRelease4 = 2, lvRelease5 = 3`); the doc comment stated the wrong
  value and the default returned it.

## [0.1.0] — 2026-12-22

Initial release of the standalone engine.
