#!/usr/bin/env python3
"""Regenerate and verify the engine's Unicode case-conversion tables.

The tables in `crates/edit/src/casetables.rs` are generated from the
Unicode Character Database (UCD): for every code point the full
uppercase, lowercase, and case-fold mappings are taken and encoded as

- `SYMMETRIC_RANGES` / `SYMMETRIC_SINGLES` — 1:1 lower/upper pairs
  whose conversion round-trips, whose fold equals the lowercase
  mapping, and whose code points are the pair's own members, grouped
  into arithmetic progressions (lower, upper, count, pitch) plus
  leftover single pairs,
- `COMPLEX` — everything else: conversions that change length, are
  asymmetric, or are keyed by a third spelling (titlecase digraphs,
  U+212B ANGSTROM SIGN, ...). Each entry is
  (original UTF-8, fold, upper, lower); an empty field means the
  conversion is the identity.

Data sources:
  * default — the host Python's `unicodedata` module (offline; UCD
    15.0.0 for CPython 3.12),
  * `--ucd-dir DIR` — the UCD text files `UnicodeData.txt`,
    `SpecialCasing.txt`, and `CaseFolding.txt` (download one version's
    directory from https://www.unicode.org/Public/ and pass it here to
    regenerate against a newer Unicode release than the host Python).

`--verify` decodes the checked-in Rust tables and compares them entry
by entry against the generated data, so the file can never silently
drift from the data it claims to be generated from.

Usage:
  python3 scripts/extract_case_tables.py --verify crates/edit/src/casetables.rs
  python3 scripts/extract_case_tables.py --verify ... --ucd-dir /path/ucd
  python3 scripts/extract_case_tables.py --write crates/edit/src/casetables.rs
  python3 scripts/extract_case_tables.py            # print the Rust file
"""

from __future__ import annotations

import argparse
import re
import sys
import unicodedata
from pathlib import Path

SURROGATE_FIRST, SURROGATE_LAST = 0xD800, 0xDFFF
CODEPOINT_MAX = 0x110000

# A full mapping table: code point -> (upper, lower, fold) as strings.
# Absent code points convert to themselves (the engine's identity
# fallthrough for unassigned characters and invalid bytes).
Mappings = dict[int, tuple[str, str, str]]


def mappings_from_unicodedata() -> Mappings:
    table: Mappings = {}
    for cp in range(CODEPOINT_MAX):
        if SURROGATE_FIRST <= cp <= SURROGATE_LAST:
            continue
        ch = chr(cp)
        up, lo, fold = ch.upper(), ch.lower(), ch.casefold()
        if up != ch or lo != ch or fold != ch:
            table[cp] = (up, lo, fold)
    return table


def mappings_from_ucd_dir(ucd_dir: Path) -> Mappings:
    """Build the full mapping table from UCD text files.

    UnicodeData.txt provides the simple (1:1) upper/lower mappings,
    SpecialCasing.txt the unconditional multi-character full mappings,
    and CaseFolding.txt the full case folds (status F, else C).
    Locale- and context-conditional entries (Turkish I, Lithuanian
    dots, Greek final sigma) are excluded: the engine applies no
    locale, and the fold table carries the sigma fold itself.
    """
    simple_upper: dict[int, str] = {}
    simple_lower: dict[int, str] = {}

    text = (ucd_dir / "UnicodeData.txt").read_text(encoding="utf-8")
    lines = text.splitlines()
    i = 0
    while i < len(lines):
        fields = lines[i].split(";")
        cp = int(fields[0], 16)
        name = fields[1]
        up_field, lo_field = fields[12], fields[13]
        if name.startswith("<") and name.endswith("First>"):
            last_fields = lines[i + 1].split(";")
            last_cp = int(last_fields[0], 16)
            if up_field or lo_field:
                for member in range(cp, last_cp + 1):
                    if up_field:
                        simple_upper[member] = chr(int(up_field, 16))
                    if lo_field:
                        simple_lower[member] = chr(int(lo_field, 16))
            i += 2
            continue
        if up_field:
            simple_upper[cp] = chr(int(up_field, 16))
        if lo_field:
            simple_lower[cp] = chr(int(lo_field, 16))
        i += 1

    def hex_to_str(field: str) -> str:
        return "".join(chr(int(word, 16)) for word in field.split())

    full_upper: dict[int, str] = {}
    full_lower: dict[int, str] = {}
    for raw in (ucd_dir / "SpecialCasing.txt").read_text(encoding="utf-8").splitlines():
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        fields = [f.strip() for f in line.split(";")]
        cp, lower, upper, condition = (
            int(fields[0], 16),
            fields[1],
            fields[3],
            fields[4],
        )
        if condition:
            continue
        if lower:
            full_lower[cp] = hex_to_str(lower)
        if upper:
            full_upper[cp] = hex_to_str(upper)

    full_fold: dict[int, str] = {}
    simple_fold: dict[int, str] = {}
    for raw in (ucd_dir / "CaseFolding.txt").read_text(encoding="utf-8").splitlines():
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        cp_s, status, mapping = [f.strip() for f in line.split(";")][:3]
        cp = int(cp_s, 16)
        if status == "F":
            full_fold[cp] = hex_to_str(mapping)
        elif status == "C":
            simple_fold[cp] = hex_to_str(mapping)

    table: Mappings = {}
    for cp in range(CODEPOINT_MAX):
        if SURROGATE_FIRST <= cp <= SURROGATE_LAST:
            continue
        ch = chr(cp)
        up = full_upper.get(cp) or simple_upper.get(cp) or ch
        lo = full_lower.get(cp) or simple_lower.get(cp) or ch
        fold = full_fold.get(cp) or simple_fold.get(cp) or ch
        if up != ch or lo != ch or fold != ch:
            table[cp] = (up, lo, fold)
    return table


def build_tables(mappings: Mappings):
    """Derive (ranges, singles, complex) from a full mapping table."""
    pair_map: dict[int, int] = {}  # lower -> upper for symmetric pairs
    complex_entries: list[tuple[int, bytes, bytes, bytes]] = []

    def mapped_upper(cp: int) -> str:
        return mappings.get(cp, (chr(cp),) * 3)[0]

    def mapped_lower(cp: int) -> str:
        return mappings.get(cp, (chr(cp),) * 3)[1]

    for cp in range(CODEPOINT_MAX):
        if SURROGATE_FIRST <= cp <= SURROGATE_LAST:
            continue
        ch = chr(cp)
        up_s, lo_s, fold_s = mappings.get(cp, (ch, ch, ch))

        symmetric_simple = (
            len(up_s) == 1
            and len(lo_s) == 1
            and lo_s != up_s
            # The two members round-trip through each other ...
            and mapped_upper(ord(lo_s)) == up_s
            and mapped_lower(ord(up_s)) == lo_s
            # ... the lower member is already lowercase ...
            and mapped_lower(ord(lo_s)) == lo_s
            # ... the fold is the lowercase mapping ...
            and fold_s == lo_s
            # ... and this code point is one of the pair's members.
            # Third spellings (titlecase digraphs, U+212B ANGSTROM
            # SIGN, ...) are keyed by neither member and need their
            # own complex entry.
            and cp in (ord(lo_s), ord(up_s))
        )
        if symmetric_simple:
            pair_map[ord(lo_s)] = ord(up_s)
            continue

        participates = up_s != ch or lo_s != ch or fold_s != ch
        if participates:
            complex_entries.append(
                (
                    cp,
                    fold_s.encode("utf-8") if fold_s != ch else b"",
                    up_s.encode("utf-8") if up_s != ch else b"",
                    lo_s.encode("utf-8") if lo_s != ch else b"",
                )
            )

    pairs = sorted(pair_map.items())
    ranges, singles = group_pairs(pairs)
    complex_entries.sort()
    return ranges, singles, complex_entries


def group_pairs(pairs):
    """Greedy arithmetic-progression grouping, pitch >= 1.

    A run continues while both sides advance by the same pitch; the
    first two members fix it. Remaining pairs become singles.
    """
    ranges: list[tuple[int, int, int, int]] = []
    singles: list[tuple[int, int]] = []
    i = 0
    n = len(pairs)
    while i < n:
        lo, up = pairs[i]
        if i + 1 < n:
            pitch = pairs[i + 1][0] - lo
            step_up = pairs[i + 1][1] - up
            if pitch > 0 and pitch == step_up:
                count = 2
                j = i + 2
                while (
                    j < n
                    and pairs[j][0] - pairs[j - 1][0] == pitch
                    and pairs[j][1] - pairs[j - 1][1] == pitch
                ):
                    count += 1
                    j += 1
                ranges.append((lo, up, count, pitch))
                i = j
                continue
        singles.append((lo, up))
        i += 1
    return ranges, singles


# ---------------------------------------------------------------------------
# Rust file rendering and decoding
# ---------------------------------------------------------------------------

HEADER = """//! Case-conversion tables generated from the Unicode Character
//! Database (UCD {ucd}; see `scripts/extract_case_tables.py` for the
//! generator and its `--verify` mode). Lower/upper pairs are encoded
//! as symmetric ranges plus singletons; anything whose conversion
//! changes length or is asymmetric lives in the complex table.
"""


def rust_bytes(data: bytes) -> str:
    if not data:
        return 'b""'
    out = 'b"'
    for byte in data:
        if 0x20 <= byte < 0x7F and byte not in (0x22, 0x5C):
            out += chr(byte)
        else:
            out += "\\x%02x" % byte
    return out + '"'


def render(ranges, singles, complex_entries, ucd_label: str) -> str:
    lines = [HEADER.format(ucd=ucd_label), ""]
    lines.append("/// (lower, upper, length, pitch) quads: `lower+j` maps to")
    lines.append("/// `upper+j` for j stepping by pitch over length*pitch.")
    lines.append("pub const SYMMETRIC_RANGES: &[(u32, u32, u32, u32)] = &[")
    for lo, up, count, pitch in ranges:
        lines.append("    (%d, %d, %d, %d)," % (lo, up, count, pitch))
    lines.append("];")
    lines.append("")
    lines.append("/// Two-code-point lower/upper pairs outside the ranges.")
    lines.append("pub const SYMMETRIC_SINGLES: &[(u32, u32)] = &[")
    for lo, up in singles:
        lines.append("    (%d, %d)," % (lo, up))
    lines.append("];")
    lines.append("")
    lines.append("/// (original UTF-8, fold, upper, lower) for the complex cases")
    lines.append("/// (multi-byte results, fold differing from lower, etc.).")
    lines.append("pub type ComplexCase = (&'static [u8], &'static [u8], &'static [u8], &'static [u8]);")
    lines.append("")
    lines.append("pub const COMPLEX: &[ComplexCase] = &[")
    for orig, fold, up, lo in complex_entries:
        lines.append(
            "    (%s, %s, %s, %s),"
            % (
                rust_bytes(chr(orig).encode("utf-8")),
                rust_bytes(fold),
                rust_bytes(up),
                rust_bytes(lo),
            )
        )
    lines.append("];")
    return "\n".join(lines) + "\n"


def unescape(lit: str) -> bytes:
    assert lit.startswith('b"') and lit.endswith('"'), lit
    body = lit[2:-1]
    out = bytearray()
    i = 0
    while i < len(body):
        if body[i] == "\\":
            if body[i + 1] == "x":
                out.append(int(body[i + 2 : i + 4], 16))
                i += 4
            else:
                raise ValueError("unexpected escape in %r" % lit)
        else:
            out.append(ord(body[i]))
            i += 1
    return bytes(out)


def parse_rust_tables(text: str):
    """Decode the checked-in tables into comparable sets."""
    quad_section = text.split("pub const SYMMETRIC_RANGES", 1)[1].split("];", 1)[0]
    quads = [
        tuple(int(x) for x in m)
        for m in re.findall(r"\((\d+),\s*(\d+),\s*(\d+),\s*(\d+)\)", quad_section)
    ]
    singles_section = text.split("pub const SYMMETRIC_SINGLES", 1)[1].split("];", 1)[0]
    singles = {
        (int(a), int(b))
        for a, b in re.findall(r"\((\d+),\s*(\d+)\)", singles_section)
    }

    ranges = set()
    for lo, up, count, pitch in quads:
        for j in range(count):
            ranges.add((lo + j * pitch, up + j * pitch))

    complex_section = text.split("pub const COMPLEX", 1)[1]
    literal = re.findall(r'b"(?:\\x[0-9a-fA-F]{2}|[^"\\])*"', complex_section)
    if len(literal) % 4:
        raise ValueError("complex literals not a multiple of 4")
    complex_set = set()
    for k in range(0, len(literal), 4):
        complex_set.add(
            (
                unescape(literal[k]),
                unescape(literal[k + 1]),
                unescape(literal[k + 2]),
                unescape(literal[k + 3]),
            )
        )
    return ranges, singles, complex_set


def describe_diffs(checked_in, generated, label) -> list[str]:
    problems: list[str] = []
    names = ["SYMMETRIC (pair set)", "COMPLEX"]
    for name, a, b in zip(names, checked_in, generated):
        in_checked_not_generated = sorted(a - b)
        in_generated_not_checked = sorted(b - a)
        if in_checked_not_generated:
            problems.append(
                "%s: %d checked-in entries absent from %s; first: %s"
                % (name, len(in_checked_not_generated), label, in_checked_not_generated[:5])
            )
        if in_generated_not_checked:
            problems.append(
                "%s: %d %s entries absent from checked-in tables; first: %s"
                % (name, len(in_generated_not_checked), label, in_generated_not_checked[:5])
            )
    return problems


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--verify", metavar="RUST_FILE", help="compare against the checked-in tables")
    ap.add_argument("--write", metavar="RUST_FILE", help="write the generated Rust file")
    ap.add_argument(
        "--ucd-dir",
        metavar="DIR",
        help="UCD text-file directory (UnicodeData.txt, SpecialCasing.txt, CaseFolding.txt)",
    )
    args = ap.parse_args()

    if args.ucd_dir:
        mappings = mappings_from_ucd_dir(Path(args.ucd_dir))
        label = "UCD text files in %s" % args.ucd_dir
    else:
        mappings = mappings_from_unicodedata()
        label = "UCD %s (host unicodedata)" % unicodedata.unidata_version

    ranges, singles, complex_entries = build_tables(mappings)
    rendered = render(ranges, singles, complex_entries, label)

    if args.write:
        Path(args.write).write_text(rendered, encoding="utf-8")
        print("wrote %s (%s)" % (args.write, label))
        return 0

    if args.verify:
        text = Path(args.verify).read_text(encoding="utf-8")
        checked = parse_rust_tables(text)
        checked_sets = (checked[0] | checked[1], checked[2])
        generated_pairs = set(
            (lo + j * pitch, up + j * pitch)
            for lo, up, count, pitch in ranges
            for j in range(count)
        ) | set(singles)
        generated_complex = {
            (chr(o).encode("utf-8"), f, u, l)
            for o, f, u, l in complex_entries
        }
        problems = describe_diffs(checked_sets, (generated_pairs, generated_complex), label)
        if problems:
            for p in problems:
                print("MISMATCH:", p)
            return 1
        pair_count = sum(count for _, _, count, _ in ranges) + len(singles)
        print(
            "OK: checked-in tables match %s (%d symmetric pairs, %d complex entries)"
            % (label, pair_count, len(complex_entries))
        )
        return 0

    sys.stdout.write(rendered)
    return 0


if __name__ == "__main__":
    sys.exit(main())
