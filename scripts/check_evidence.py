#!/usr/bin/env python3
"""Check the evidence chain for an open-pdd crate.

Usage: python3 scripts/check_evidence.py <crate-dir>

The crate directory must contain intent.md, trusted.md, receipt.md, src/ and
tests/. The script fails (exit 1) if any of these hold:

Traceability
  * a requirement in intent.md has no row in receipt.md;
  * receipt.md names a requirement that intent.md does not define;
  * a "proved" requirement is not cited in any verified source file;
  * a "tested" requirement is not cited in any test file;
  * source or tests cite a requirement ID that intent.md does not define.

Trusted computing base
  * a verified source file (one containing `verus!`) uses an escape hatch
    (assume, admit, external_body, ...) without a `TRUSTED: TCB-nn` tag on
    the same or the previous line, or with a tag not listed in trusted.md;
  * a source file outside `verus!` is not listed in trusted.md.

This is a cheap, conservative text check. It does not replace review of the
TCB register; it stops unregistered trust from slipping in unnoticed.
"""

import pathlib
import re
import sys

REQ_HEADING = re.compile(r"^#{2,4}\s+([A-Z]{2,}-\d+[a-z]?)\b", re.M)
REQ_CITE = re.compile(r"\[([A-Z]{2,}-\d+[a-z]?)\]")
TCB_HEADING = re.compile(r"^#{2,4}\s+(TCB-\d+)\b", re.M)
TCB_TAG = re.compile(r"TRUSTED:\s*(TCB-\d+)")
RECEIPT_ROW = re.compile(r"^\|\s*([A-Z]{2,}-\d+[a-z]?)\s*\|([^|]*)\|([^|]*)\|", re.M)

# Verus constructs that add unchecked assumptions to the proof.
ESCAPE_HATCHES = [
    r"\bassume\s*\(",
    r"\badmit\s*\(",
    r"external_body",
    r"external_fn_specification",
    r"assume_specification",
    r"verifier::external\b",
    r"verifier\(external",
    r"verifier::truncate",
    r"exec_allows_no_decreases_clause",
    r"verifier::spinoff_prover",  # not unsound, but flags unusual proof set-up
    r"\bunsafe\b",
]
ESCAPE_RE = re.compile("|".join(ESCAPE_HATCHES))


def strip_line_comment(line: str) -> str:
    idx = line.find("//")
    return line if idx < 0 else line[:idx]


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    crate = pathlib.Path(sys.argv[1])
    errors: list[str] = []

    intent = (crate / "intent.md").read_text()
    trusted = (crate / "trusted.md").read_text()
    receipt = (crate / "receipt.md").read_text()

    reqs = set(REQ_HEADING.findall(intent))
    tcbs = set(TCB_HEADING.findall(trusted))
    if not reqs:
        errors.append("intent.md defines no requirements (expected '### ID' headings)")

    rows = {m.group(1): m.group(3).strip().lower() for m in RECEIPT_ROW.finditer(receipt)
            if not m.group(1).startswith("TCB-")}

    src_files = sorted((crate / "src").rglob("*.rs"))
    test_files = sorted((crate / "tests").rglob("*.rs"))
    verified_cites: set[str] = set()
    other_cites: set[str] = set()
    test_cites: set[str] = set()

    for f in src_files:
        text = f.read_text()
        rel = f.relative_to(crate).as_posix()
        cites = set(REQ_CITE.findall(text))
        if "verus!" in text:
            verified_cites |= cites
            lines = text.splitlines()
            for n, line in enumerate(lines, 1):
                code = strip_line_comment(line)
                if not ESCAPE_RE.search(code):
                    continue
                window = line + "\n" + (lines[n - 2] if n > 1 else "")
                tag = TCB_TAG.search(window)
                if not tag:
                    errors.append(f"{rel}:{n}: escape hatch without 'TRUSTED: TCB-nn' tag: {line.strip()}")
                elif tag.group(1) not in tcbs:
                    errors.append(f"{rel}:{n}: {tag.group(1)} is not registered in trusted.md")
        else:
            other_cites |= cites
            if rel not in trusted:
                errors.append(f"{rel}: not inside verus! and not listed in trusted.md")

    for f in test_files:
        test_cites |= set(REQ_CITE.findall(f.read_text()))
        # Test names like fpv01_... also count as citations.
        for m in re.finditer(r"fn\s+([a-z]+)(\d+[a-z]?)_", f.read_text()):
            test_cites.add(f"{m.group(1).upper()}-{m.group(2)}")

    for r in sorted(reqs):
        if r not in rows:
            errors.append(f"{r}: defined in intent.md but missing from receipt.md")
            continue
        evidence = rows[r]
        if evidence.startswith("proved") and r not in verified_cites:
            errors.append(f"{r}: receipt says proved but no verified source cites [{r}]")
        if evidence.startswith("tested") and r not in test_cites:
            errors.append(f"{r}: receipt says tested but no test cites it")
        if not (evidence.startswith("proved") or evidence.startswith("tested")):
            errors.append(f"{r}: evidence must start with 'proved' or 'tested', got '{evidence}'")
    for r in sorted(set(rows) - reqs):
        errors.append(f"{r}: in receipt.md but not defined in intent.md")
    for r in sorted((verified_cites | other_cites | test_cites) - reqs):
        errors.append(f"{r}: cited in code or tests but not defined in intent.md")

    if errors:
        print("Evidence check FAILED:")
        for e in errors:
            print(f"  - {e}")
        return 1
    print(f"Evidence check passed: {len(reqs)} requirements, {len(tcbs)} TCB entries, "
          f"{len(src_files)} source files, {len(test_files)} test files.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
