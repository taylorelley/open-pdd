#!/usr/bin/env python3
"""Write an evidence record: what was checked, with which inputs, and the result.

Called by verify.sh after the check has passed. The record has no dates, so
the same inputs always give the same bytes and `git diff` shows a change.
"""
import hashlib
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

RECORDS = {
    "PROOF-0001": {
        "tool": "Lean 4.35.0, with Quint 0.35.1 (Veil) and Aeneas nightly-2026.10.22",
        "checked": [
            "grant.neverTwo_holds: the design never has two controllers, for any number of sectors",
            "grant.neverLost_holds: the design never loses control, for any number of sectors",
            "Link.step_follows_design: every step of the translated Rust code is a step of the design",
            "Link.rust_never_two [CG-01]: no two of sectors 0 to 7 running the translated Rust code both have control",
            "Link.rust_never_lost [CG-04]: some sector has control, or a grant sent would be accepted",
        ],
        "result": "proved, on the axioms propext, Classical.choice and Quot.sound only",
        "limits": "About the Lean translation of src/verified.rs, not the compiled code. See TCB-04 and TCB-07.",
        "inputs": [
            "design/grant.qnt",
            "design/grant_proofs.lean",
            "link/ControlGrant.lean",
            "link/Refinement.lean",
            "link/lakefile.lean",
            "link/lake-manifest.json",
            "core/src/spec.rs",
            "core/src/verified.rs",
            "pins.env",
        ],
    },
    "RUN-0001": {
        "tool": "TLC, run by Quint 0.35.1",
        "checked": [
            "controlReturns [CG-05]: with the fairness of takeAny, control always comes back",
            "controlReturnsUnfair: without it, TLC finds a counterexample, as expected",
        ],
        "result": "no violation in the complete state space of grant_3",
        "limits": "3 sectors and at most 4 handovers. Not a proof for larger systems.",
        "inputs": ["design/grant.qnt", "pins.env"],
    },
}


def main():
    name = sys.argv[1]
    record = dict(RECORDS[name])
    record["id"] = name
    record["inputs"] = {
        p: hashlib.sha256((ROOT / p).read_bytes()).hexdigest() for p in record["inputs"]
    }
    out = ROOT / "core" / "evidence" / f"{name}.json"
    out.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    print(f"wrote {out.relative_to(ROOT)}")


main()
