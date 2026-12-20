# AGENTS.md

This file is the engineering contract for Scintilla-RS. Read it before every task.

## Project identity

- Product: Scintilla-RS
- Repository: https://github.com/notepad-plus-plus-plus-plus/Scintilla-RS
- Parent project: [Notepad++++](https://github.com/notepad-plus-plus-plus-plus/notepad-plus-plus-plus-plus)
- Reference interface: the Scintilla editing component message API
- Implementation: Rust, safe only
- Current status: library engine, no platform frontend; no stable release is claimed

Scintilla-RS is an independent implementation of the Scintilla message interface
for the Notepad++++ project. The upstream Scintilla source code is a specification
reference only. Do not copy Scintilla source code, binaries, artwork, or bundled
assets, and do not imply affiliation with or endorsement by the Scintilla project.
Lexilla-RS (lexers) is a separate repository; do not implement lexers here.

## Compatibility contract

Message numbers are compatibility-critical. `SCI_*` values must match the
`Message` enum in the `include/ScintillaMessages.h` header that Notepad++ bundles
(the upstream Scintilla header shipped with Notepad++), for example
`SCI_GETTEXT = 2182` and `SCI_ADDTEXT = 2001`. The same applies to auxiliary
constants (`FindOption`, `EOLMode`, `CpUtf8 = 65001`) from the bundled
`ScintillaTypes.h` / `Scintilla.h`.

- Never invent or renumber a message value. When adding messages, take the number
  from the upstream header and record it in `messages.rs`.
- `crates/scintilla-core/tests/compatibility.rs` locks every implemented number.
  Extend that test with every new message; a failing number is a regression.
- Where upstream behaviour is observable (return values, NUL-termination rules,
  which text operations are blocked when read-only), match it. Where a choice is
  genuinely free or depends on unavailable platform behaviour, implement a
  reasonable behaviour and document the choice at the call site.

## Branch and release policy

- `main` is the stable branch. The repository owner merges reviewed `develop`
  changes into `main` manually. Agents must not commit, push, merge into, rebase,
  reset, or force-push `main`.
- `develop` is the active integration branch. All routine development is based on
  the latest `develop`.
- Short-lived task branches are allowed. Use neutral, task-based names such as
  `feature/message-dispatch`, `feature/undo-groups`, `fix/line-index-crlf`.
- Never use branch names containing `agent`, `worker`, `bot`, `ai`, `glm`, an
  instance number, or a person's name. Branch names describe the engineering
  change, not who or what performed it.
- Worker changes are delivered as pull requests targeting `develop`.
- Never force-push a shared branch. Never discard unknown local modifications.

The repository may start with no commits. The initial scaffold commit is the
initial `main` commit; create `develop` from it and continue development there.
The owner sets `develop` as the GitHub default branch in Settings → General.

This is a library crate. It has no release pipeline yet; CI runs on every push to
`develop` and on pull requests.

## Start every task with repository inspection

1. Confirm the repository root and read this file.
2. Run `git status --short --branch`, `git branch --show-current`, and
   `git remote -v`.
3. Inspect tracked modifications and untracked files. Preserve existing work.
4. Confirm the current branch is `develop` or a task branch based on `develop`.
5. Inspect the relevant code, tests, and manifests before changing APIs.
6. Keep the change within the requested scope.

Do not infer project structure or dependency APIs from filenames. Read the actual
manifests and code. Do not run destructive cleanup, reset, clean, or
history-rewriting commands as a shortcut.

## Technology and architecture

### Rust-only, safe-only

The crate is pure Rust. `unsafe` is forbidden workspace-wide
(`[workspace.lints.rust] unsafe_code = "forbid"`). A future C-ABI adapter crate
(for hosts that integrate through `SendMessage`-style calls, or for Notepad++
host plumbing that requires it) may hold isolated `unsafe`; that requires its own
crate, a documented invariant for every unsafe block, and a written justification
for why no safe alternative exists. Core logic stays safe.

### Workspace boundaries

Keep the workspace small:

- `crates/scintilla-core`: the document engine — storage, edits, undo, styles,
  line indexing, search, and the message interface. Platform-independent; no
  filesystem, no threads, no GUI.

Do not add crates or layers without a concrete requirement. Do not add file I/O,
encoding conversion, or asynchronous behaviour to the engine: hosts own documents
on disk and worker threads.

### Storage and correctness

- Text bytes and style bytes live in parallel gap buffers with a maintained
  line-start index, mirroring the upstream architecture in safe Rust.
- Documents are UTF-8, code page 65001. Positions are byte offsets. Edits that
  would start or end inside a multi-byte sequence are rejected; invalid UTF-8 is
  never stored or silently replaced.
- Preserve LF, CRLF, and CR line endings. Any of the three terminates a line
  regardless of the document's EOL mode; the mode governs conversion and display
  semantics only. Detect and keep mixed line endings; convert only on an explicit
  `SCI_CONVERTEOLS`.
- Undo history records removed bytes and styles so deleted text round-trips
  exactly.
- No `unwrap()` in fallible paths; errors carry context.

### Dependencies

`regex` (regex search) and `thiserror` (error types) are the current external
dependencies. Keep the dependency set minimal; justify every addition in the PR
description. Do not pin or upgrade dependencies casually; keep `Cargo.lock`
committed.

## Code and test standards

- Make focused changes. Preserve working behaviour.
- Avoid speculative features. Implement messages that are useful now and testable.
- Test every behaviour claim: edits, boundaries, line endings, undo round-trips,
  styling across edits, search flags, dispatch routing, and regressions.
- Message numbers are locked by `tests/compatibility.rs`; extend it with every new
  message.
- Keep comments useful. Do not narrate obvious code.
- Do not reformat, rename, or delete unrelated files.

Expected checks:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
```

Run narrow tests while iterating, then the full relevant workspace checks before
integration. Report only checks actually executed. Use the statuses Passed,
Failed, Not run, or Blocked.

## Four-instance development protocol

There are four GLM instances: one main coordinator and three workers. Their roles
are assigned explicitly by the human operator in the first instruction of each
task. Never infer a role from instance identity, chat history, or which instance
started first.

### Explicit role selection is mandatory

- **Main role:** the operator says, exactly or unambiguously, `You are main,
  continue development`.
- **Worker role:** the operator says, exactly or unambiguously, `You are worker,
  continue development` and supplies the worker task prompt prepared by the main
  instance.

Read and classify this instruction before doing repository work. Do not silently
promote yourself to main or demote yourself to worker. If the role instruction is
missing or contradictory, ask the operator which role to take. Do not create
prompts, branches, or code changes until the role is clear.

When one instance performs a complete task alone (no other instances are working
on this repository), it works directly on `develop` or a task branch and follows
the change standards in this file.

### Main role: coordinator

Only an instance explicitly assigned the **main** role coordinates other
instances or prepares worker prompts. The main instance owns root files
(`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`), `.github/workflows/**`,
`README.md`, `BUILD.md`, and this file, and reviews and integrates worker PRs
into `develop`.

### Worker role: execute only the assigned task

An instance explicitly assigned the **worker** role must never prepare prompts for
other instances or assume ownership of the main lane. The worker task prompt
supplied by the main instance is the assignment and source of scope:

1. Confirm the exact task, permitted paths, and acceptance criteria.
2. Check open PRs and branches so the task is not already being done; report
   conflicts instead of competing.
3. Create a neutral task branch from the latest `develop` head.
4. Modify only the permitted paths.
5. Run formatting and relevant tests. Do not claim checks that were not run.
6. Commit with a short factual subject and open a pull request targeting
   `develop`.
7. Report changed files, checks and results, PR link, and unresolved questions.

## Git identity, commits, and public content

When configuring local Git identity, use:

- Name: `Abasing`
- Email: `zaminpro2.0@gmail.com`

Do not print, store, or commit access tokens, passwords, private keys, cookies, or
authentication data. Never copy credentials from another project or from local
environment files.

Use short factual commit subjects, for example:

- `Add document core with gap buffers`
- `Implement undo grouping`
- `Add message dispatch layer`
- `Lock message numbers with compatibility tests`

Avoid essay-length commit bodies, inflated claims, AI attribution, and
unnecessary co-author trailers. Do not commit unrelated files, temporary output,
build caches, agent prompts, private handoff transcripts, AI-generated status
diaries, or secrets.

## Completion report

Report briefly:

- What changed and why.
- Files affected.
- Build and test commands actually run, with results.
- Branch, commit, and PR/push status.
- Remaining limitations or blockers.

Do not claim host-application integration, Windows runtime support, or full
message-coverage parity with upstream Scintilla until implemented and tested.

## Engineering principle

Understand the current code. Keep the design coherent. Make a small, testable
change. Verify it. Then continue.
