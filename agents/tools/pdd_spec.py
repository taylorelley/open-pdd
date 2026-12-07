#!/usr/bin/env python3
"""Helpers for the open-pdd formal spec (src/spec.rs) and its contracts.

Usage:
  pdd_spec.py check   <crate>   mechanical checks on spec.rs before review R2
  pdd_spec.py formal  <crate>   spec.rs with every comment removed, plus the
                                CONTRACT lines: the input for independent
                                back-translation
  pdd_spec.py table   <crate>   markdown table of spec items for the R2 pack
  pdd_spec.py binding <crate>   check that each public function in
                                src/verified.rs states exactly the contract
                                its CONTRACT line in spec.rs names

A CONTRACT line in spec.rs looks like:

  // CONTRACT: fn f(a: u16, b: u32) -> (r: Option<u16>) requires pre_f(a, b) ensures post_f(a, b, r)

`requires ...` is optional. The matching function in verified.rs must have
the same parameters and return binding, `requires spec::pre_f(a, b)` (if
any) and `ensures spec::post_f(a, b, r)`, and nothing else in those clauses.

These are text checks on Verus source, written to be simple enough to read
in full. `binding` is a stand-in for the open-pdd `contract` gate, which
should read the contract from Verus itself (docs/architecture.md, stage 5).
"""

import pathlib
import re
import sys

REQ_HEADING = re.compile(r"^#{2,4}\s+([A-Z]{2,}-\d+[a-z]?)\b", re.M)
ID_CITE = re.compile(r"\[([A-Z]{2,}-\d+[a-z]?)\]")
CONTRACT = re.compile(
    r"^\s*//\s*CONTRACT:\s*fn\s+(?P<name>\w+)\s*\((?P<params>[^)]*)\)\s*->\s*\((?P<ret>[^)]*(?:\([^)]*\))?[^)]*)\)"
    r"(?:\s+requires\s+(?P<pre>.+?))?\s+ensures\s+(?P<post>.+?)\s*$", re.M)
FN_DEF = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(open|closed)\s+)?(spec|proof)\s+fn\s+(\w+)", re.M)
ESCAPES = re.compile(r"\bassume\s*\(|\badmit\s*\(|external_body|external_fn_specification|"
                     r"assume_specification|verifier::external\b|verifier\(external|#\s*\[\s*verifier::|"
                     r"\bunsafe\b|\buninterp\b")


def strip_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return "\n".join(re.sub(r"//.*$", "", line).rstrip() for line in text.splitlines())


def squash(s: str) -> str:
    return re.sub(r"\s+", "", s).replace("spec::", "").replace("crate::", "").rstrip(",")


def read_crate(crate: pathlib.Path):
    intent = (crate / "intent.md").read_text() if (crate / "intent.md").exists() else ""
    spec_path = crate / "src" / "spec.rs"
    if not spec_path.exists():
        sys.exit(f"{spec_path} not found")
    return set(REQ_HEADING.findall(intent)), spec_path.read_text()


def spec_items(spec: str):
    """Yield (kind, name, doc_lines, start_line) for each spec/proof fn."""
    lines = spec.splitlines()
    for m in FN_DEF.finditer(spec):
        line_no = spec.count("\n", 0, m.start())
        doc = []
        i = line_no - 1
        while i >= 0 and (lines[i].strip().startswith("///") or lines[i].strip().startswith("#[")):
            if lines[i].strip().startswith("///"):
                doc.insert(0, lines[i].strip()[3:].strip())
            i -= 1
        yield m.group(2), m.group(3), doc, line_no + 1


def item_text(spec: str, start_line: int) -> str:
    """The item from its `fn` line to the matching closing brace, comments removed."""
    lines = spec.splitlines()[start_line - 1:]
    out, depth, seen = [], 0, False
    for line in lines:
        code = re.sub(r"//.*$", "", line)
        out.append(code.rstrip())
        depth += code.count("{") - code.count("}")
        seen = seen or "{" in code
        if seen and depth <= 0:
            break
    return "\n".join(l for l in out if l.strip())


def contracts(spec: str) -> dict[str, dict]:
    out = {}
    for m in CONTRACT.finditer(spec):
        out[m.group("name")] = {k: (m.group(k) or "").strip() for k in ("params", "ret", "pre", "post")}
    return out


def cmd_check(crate: pathlib.Path) -> int:
    reqs, spec = read_crate(crate)
    problems, notes = [], []
    spec_fns = {name for kind, name, _, _ in spec_items(spec) if kind == "spec"}
    cited = set()
    for kind, name, doc, line in spec_items(spec):
        ids = set(ID_CITE.findall(" ".join(doc)))
        cited |= ids
        if not doc:
            problems.append(f"spec.rs:{line}: {kind} fn {name} has no /// comment in plain English")
        elif not ids:
            problems.append(f"spec.rs:{line}: {kind} fn {name} cites no requirement ID like [ABC-01]")
        for i in sorted(ids - reqs):
            problems.append(f"spec.rs:{line}: {name} cites {i}, which intent.md does not define")
    cs = contracts(spec)
    raw_contract_lines = [l for l in spec.splitlines() if "CONTRACT:" in l]
    if len(raw_contract_lines) != len(cs):
        problems.append(f"{len(raw_contract_lines)} CONTRACT lines but only {len(cs)} parse; "
                        "expected: // CONTRACT: fn f(a: T) -> (r: R) [requires pre_f(a)] ensures post_f(a, r)")
    if not cs:
        problems.append("spec.rs has no CONTRACT lines")
    used_preds = set()
    proof_fns = {name for kind, name, _, _ in spec_items(spec) if kind == "proof"}
    for name, c in cs.items():
        for part in ("pre", "post"):
            if not c[part]:
                continue
            pred = re.fullmatch(r"(\w+)\s*\(([^()]*)\)", c[part])
            if not pred or pred.group(1) not in spec_fns:
                problems.append(f"CONTRACT {name}: {part} must be one call to a spec fn in spec.rs "
                                f"with plain arguments, got '{c[part]}'")
                continue
            used_preds.add(pred.group(1))
        if f"sat_{name}" not in proof_fns:
            problems.append(f"CONTRACT {name}: no satisfiability lemma `proof fn sat_{name}`")
    for f in sorted(spec_fns):
        if re.match(r"(pre|post)_", f) and f not in used_preds:
            problems.append(f"spec fn {f} looks like a contract predicate but no CONTRACT uses it")
    examples = [(name, doc) for kind, name, doc, _ in spec_items(spec) if kind == "proof" and name.startswith("example_")]
    example_ids = set()
    for _, doc in examples:
        example_ids |= set(ID_CITE.findall(" ".join(doc)))
    for r in sorted(cited - example_ids):
        problems.append(f"{r}: formalised in spec.rs but has no example_ proof fn citing it")
    for r in sorted(reqs - cited):
        notes.append(f"{r}: not cited in spec.rs (fine only if it is planned as tested)")
    code = strip_comments(spec)
    for n, line in enumerate(code.splitlines(), 1):
        if ESCAPES.search(line):
            problems.append(f"spec.rs:{n}: escape hatch or verifier switch in the spec: {line.strip()}")
    if re.search(r"^\s*(?:pub\s+)?fn\s", code, re.M):
        problems.append("spec.rs contains an exec fn; implementation belongs in verified.rs")
    for n in notes:
        print(f"note: {n}")
    if problems:
        print("Spec check FAILED:")
        for p in problems:
            print(f"  - {p}")
        return 1
    print(f"Spec check passed: {len(cs)} contracts, {len(spec_fns)} spec fns, {len(examples)} examples, "
          f"{len(cited)} requirements formalised.")
    return 0


def cmd_formal(crate: pathlib.Path) -> int:
    _, spec = read_crate(crate)
    cs = contracts(spec)
    print("# Formal text of the spec (all comments removed)\n")
    print("## Contracts of the public functions\n")
    for name, c in cs.items():
        line = f"fn {name}({c['params']}) -> ({c['ret']})"
        if c["pre"]:
            line += f"\n    requires {c['pre']}"
        line += f"\n    ensures {c['post']}"
        print("```rust\n" + line + "\n```\n")
    print("## Spec definitions, examples and lemmas\n")
    body = strip_comments(spec)
    body = "\n".join(l for l in body.splitlines() if l.strip())
    print("```rust\n" + body + "\n```")
    return 0


def cmd_table(crate: pathlib.Path) -> int:
    _, spec = read_crate(crate)
    print("| Requirement | Item | Formal text | Author's English |")
    print("|---|---|---|---|")
    for kind, name, doc, line in spec_items(spec):
        ids = ", ".join(sorted(set(ID_CITE.findall(" ".join(doc))))) or "**none**"
        english = re.sub(r"\[[A-Z]{2,}-\d+[a-z]?\]\s*", "", " ".join(doc)).replace("|", "\\|")
        formal = item_text(spec, line).replace("|", "\\|").replace("\n", "<br>")
        print(f"| {ids} | `{kind} fn {name}` | <code>{formal}</code> | {english} |")
    for name, c in contracts(spec).items():
        pre = f" requires {c['pre']}" if c["pre"] else ""
        print(f"| (contract) | `fn {name}` | <code>fn {name}({c['params']}) -> ({c['ret']}){pre} "
              f"ensures {c['post']}</code> | see the predicates above |")
    return 0


def exec_fns(src: str):
    """Yield (name, params, ret, sections) for each `pub fn` (exec) in a verus! file."""
    code = strip_comments(src)
    for m in re.finditer(r"^\s*pub\s+fn\s+(\w+)\s*", code, re.M):
        i, depth = m.end(), 0
        # parameters
        if code[i] != "(":
            continue
        start = i
        while True:
            ch = code[i]
            depth += (ch in "([") - (ch in ")]")
            i += 1
            if depth == 0:
                break
        params = code[start + 1:i - 1]
        # header up to the body brace at depth 0
        j, depth = i, 0
        while j < len(code):
            ch = code[j]
            if ch in "([":
                depth += 1
            elif ch in ")]":
                depth -= 1
            elif ch == "{" and depth == 0:
                break
            j += 1
        header = code[i:j]
        rm = re.match(r"\s*->\s*\((.*?)\)\s*(?=requires|ensures|returns|decreases|$)", header, re.S)
        ret = rm.group(1) if rm else ""
        sections = {}
        for kw, body in re.findall(r"\b(requires|ensures|returns|decreases|recommends|opens_invariants)\b(.*?)(?=\b(?:requires|ensures|returns|decreases|recommends|opens_invariants)\b|$)", header, re.S):
            sections[kw] = split_top(body)
        yield m.group(1), params, ret, sections


def split_top(s: str) -> list[str]:
    parts, depth, cur = [], 0, ""
    for ch in s:
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
        if ch == "," and depth == 0:
            parts.append(cur)
            cur = ""
        else:
            cur += ch
    parts.append(cur)
    return [p.strip() for p in parts if p.strip()]


def cmd_binding(crate: pathlib.Path) -> int:
    _, spec = read_crate(crate)
    cs = contracts(spec)
    vpath = crate / "src" / "verified.rs"
    if not vpath.exists():
        print(f"Binding check FAILED:\n  - {vpath} not found")
        return 1
    problems, seen = [], set()
    for name, params, ret, sections in exec_fns(vpath.read_text()):
        if name not in cs:
            problems.append(f"verified.rs: pub fn {name} has no CONTRACT line in spec.rs "
                            "(make it private, or add a contract through review R2)")
            continue
        seen.add(name)
        c = cs[name]
        if squash(params) != squash(c["params"]):
            problems.append(f"{name}: parameters '{params.strip()}' differ from CONTRACT '{c['params']}'")
        if squash(ret) != squash(c["ret"]):
            problems.append(f"{name}: return '{ret.strip()}' differs from CONTRACT '{c['ret']}'")
        want_pre = [squash(c["pre"])] if c["pre"] else []
        want_post = [squash(c["post"])]
        got_pre = [squash(x) for x in sections.get("requires", [])]
        got_post = [squash(x) for x in sections.get("ensures", [])]
        if got_pre != want_pre:
            problems.append(f"{name}: requires {sections.get('requires', [])} must be exactly "
                            f"[{c['pre'] or ''}] from the locked spec")
        if got_post != want_post:
            problems.append(f"{name}: ensures {sections.get('ensures', [])} must be exactly "
                            f"[{c['post']}] from the locked spec")
        for kw in ("returns", "recommends"):
            if kw in sections:
                problems.append(f"{name}: '{kw}' is not allowed on a contracted function")
    for name in sorted(set(cs) - seen):
        problems.append(f"CONTRACT {name}: no pub fn {name} in verified.rs")
    if problems:
        print("Binding check FAILED:")
        for p in problems:
            print(f"  - {p}")
        return 1
    print(f"Binding check passed: {len(cs)} public functions use exactly their locked contracts.")
    return 0


def main() -> int:
    if len(sys.argv) != 3 or sys.argv[1] not in ("check", "formal", "table", "binding"):
        print(__doc__)
        return 2
    return {"check": cmd_check, "formal": cmd_formal, "table": cmd_table,
            "binding": cmd_binding}[sys.argv[1]](pathlib.Path(sys.argv[2]))


if __name__ == "__main__":
    sys.exit(main())
