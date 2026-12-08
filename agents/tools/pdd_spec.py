#!/usr/bin/env python3
"""Helpers for reviewing an open-pdd formal spec before review R2.

Usage:
  pdd_spec.py check   <crate>   mechanical checks on the spec and its contract
                                bindings, before review R2
  pdd_spec.py formal  <crate>   the spec with every comment removed, plus the
                                contracts: the input for independent
                                back-translation
  pdd_spec.py table   <crate>   markdown table of spec items for the R2 pack
  pdd_spec.py pack    <crate> <template>
                                write (or refresh) <crate>/spec-review.md from
                                the template, filling the check output and the
                                clause table between their markers and keeping
                                everything else as it is

The contracts are the `[[contract]]` entries in the crate's open-pdd.toml
(docs/cli.md section 3): for each public core function, the exact `requires`
and `ensures` clauses, each a call to a spec fn in a spec file. The CLI's
`contract` gate checks that the code states exactly these; this script checks
the spec side before any code exists: every clause calls a spec fn that
exists, every contract has a satisfiability lemma (and, if it has a
precondition, a lemma that the precondition can be met), every formalised
requirement has an example, and every spec item has plain English and an ID.
"""

import pathlib
import re
import sys
import tomllib

REQ_HEADING = re.compile(r"^#{2,4}\s+([A-Z]{2,}-\d+[a-z]?)\b", re.M)
ID_CITE = re.compile(r"\[([A-Z]{2,}-\d+[a-z]?)\]")
FN_DEF = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(open|closed)\s+)?(spec|proof)\s+fn\s+(\w+)", re.M)
ESCAPES = re.compile(r"\bassume\s*\(|\badmit\s*\(|external_body|external_fn_specification|"
                     r"assume_specification|verifier::external\b|verifier\(external|#\s*\[\s*verifier::|"
                     r"\bunsafe\b|\buninterp\b")


CHAR_LIT = re.compile(r"'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]{1,6}\}|.)|[^\\'\n])'")
RAW_STR = re.compile(r'b?r(#*)"')


def mask_comments(text: str, line: bool = True, block: bool = True) -> str:
    """Blank out Rust comments, keeping every newline so line numbers stay put.

    Rust-aware: block comments nest, and `//` or `/*` inside a string, raw
    string or char literal is not a comment. line=False keeps line comments
    (so `///` doc comments survive); block=False keeps block comments.
    """
    out, i, n = [], 0, len(text)

    def ident(k: int) -> bool:
        return k >= 0 and (text[k].isalnum() or text[k] == "_")

    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i) if line else text[i:j])
            i = j
        elif text.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            chunk = text[i:j]
            out.append(re.sub(r"[^\n]", " ", chunk) if block else chunk)
            i = j
        elif (m := RAW_STR.match(text, i)) and not ident(i - 1):
            end = text.find('"' + m.group(1), m.end())
            j = n if end < 0 else end + 1 + len(m.group(1))
            out.append(text[i:j])
            i = j
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            out.append(text[i:j + 1])
            i = j + 1
        elif c == "'" and (m := CHAR_LIT.match(text, i)):
            out.append(m.group(0))
            i = m.end()
        else:
            out.append(c)
            i += 1
    return "".join(out)


def strip_comments(text: str) -> str:
    return "\n".join(line.rstrip() for line in mask_comments(text).splitlines())


def squash(s: str) -> str:
    return re.sub(r"\s+", "", s).replace("spec::", "").replace("crate::", "").rstrip(",")


def load_config(crate: pathlib.Path) -> dict:
    p = crate / "open-pdd.toml"
    if not p.exists():
        sys.exit(f"{p} not found (see docs/cli.md section 3)")
    return tomllib.loads(p.read_text())


def read_crate(crate: pathlib.Path):
    cfg = load_config(crate)
    intent_file = crate / cfg.get("requirements", {}).get("file", "intent.md")
    intent = intent_file.read_text() if intent_file.exists() else ""
    specs = cfg.get("sources", {}).get("spec", ["src/spec.rs"])
    text = ""
    for s in specs:
        sp = crate / s
        if not sp.exists():
            sys.exit(f"{sp} not found")
        text += sp.read_text() + "\n"
    return set(REQ_HEADING.findall(intent)), text


def spec_items(spec: str):
    """Yield (kind, name, doc_lines, start_line) for each spec/proof fn.

    Declarations and doc comments inside block comments are not part of the
    spec Verus sees, so they are blanked out first (line numbers kept).
    """
    spec = mask_comments(spec, line=False)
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
    lines = mask_comments(spec).splitlines()[start_line - 1:]
    out, depth, seen = [], 0, False
    for line in lines:
        code = line
        out.append(code.rstrip())
        depth += code.count("{") - code.count("}")
        seen = seen or "{" in code
        if seen and depth <= 0:
            break
    return "\n".join(l for l in out if l.strip())


def contracts(crate: pathlib.Path) -> list[dict]:
    return load_config(crate).get("contract", [])


def cmd_check(crate: pathlib.Path) -> int:
    reqs, spec = read_crate(crate)
    problems, notes = [], []
    spec_fns = {name for kind, name, _, _ in spec_items(spec) if kind == "spec"}
    cited = set()
    uncited_spec = []
    for kind, name, doc, line in spec_items(spec):
        ids = set(ID_CITE.findall(" ".join(doc)))
        cited |= ids
        if not doc:
            problems.append(f"spec.rs:{line}: {kind} fn {name} has no /// comment in plain English")
        elif not ids and kind == "proof":
            problems.append(f"spec.rs:{line}: proof fn {name} cites no requirement ID like [ABC-01]")
        elif not ids:
            uncited_spec.append((line, name))
        for i in sorted(ids - reqs):
            problems.append(f"spec.rs:{line}: {name} cites {i}, which intent.md does not define")
    cs = contracts(crate)
    if not cs:
        problems.append("open-pdd.toml has no [[contract]] entries")
    used_preds = set()
    proof_fns = {name for kind, name, _, _ in spec_items(spec) if kind == "proof"}
    for c in cs:
        name = c.get("fn", "?")
        if c.get("req") and c["req"] not in reqs:
            problems.append(f"contract {name}: req {c['req']} is not defined in intent.md")
        if not c.get("ensures"):
            problems.append(f"contract {name}: no ensures clauses")
        for part in ("requires", "ensures"):
            for clause in c.get(part, []):
                pred = re.fullmatch(r"\s*(\w+)\s*\(([^()]*)\)\s*", clause)
                if not pred or pred.group(1) not in spec_fns:
                    problems.append(f"contract {name}: {part} clause '{clause}' must be one call to a "
                                    "spec fn in the spec files, with plain arguments")
                    continue
                used_preds.add(pred.group(1))
        if f"sat_{name}" not in proof_fns:
            problems.append(f"contract {name}: no satisfiability lemma `proof fn sat_{name}` in the spec")
        if c.get("requires") and f"sat_{name}_pre" not in proof_fns:
            problems.append(f"contract {name}: has a precondition but no lemma `proof fn sat_{name}_pre` "
                            f"proving some input meets it (otherwise sat_{name} holds vacuously)")
    for line, f in uncited_spec:
        if f in used_preds:
            problems.append(f"spec.rs:{line}: spec fn {f} is a contract predicate but cites no requirement ID")
        else:
            notes.append(f"spec.rs:{line}: spec fn {f} cites no requirement ID (fine for shared vocabulary)")
    for f in sorted(spec_fns):
        if re.match(r"(pre|post)_|.*_(pre|post)$", f) and f not in used_preds:
            problems.append(f"spec fn {f} looks like a contract predicate but no [[contract]] uses it")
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
    print("# Formal text of the spec (all comments removed)\n")
    print("## Contracts of the public functions\n")
    for c in contracts(crate):
        lines = [f"fn {c.get('fn')}"]
        if c.get("requires"):
            lines.append("    requires " + ", ".join(c["requires"]))
        lines.append("    ensures " + ", ".join(c.get("ensures", [])))
        print("```rust\n" + "\n".join(lines) + "\n```\n")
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
    for c in contracts(crate):
        pre = (" requires " + ", ".join(c["requires"])) if c.get("requires") else ""
        post = ", ".join(c.get("ensures", []))
        print(f"| {c.get('req', '')} | `fn {c.get('fn')}` (contract) | <code>{pre} ensures {post}</code> "
              "| see the spec fns it calls |")
    return 0


def cmd_pack(crate: pathlib.Path, template: pathlib.Path) -> int:
    import contextlib
    import io
    out = crate / "spec-review.md"
    text = out.read_text() if out.exists() else template.read_text().replace("<crate>", crate.name)
    for marker, fn in (("check", cmd_check), ("table", cmd_table)):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            fn(crate)
        start, end = f"<!-- pdd:{marker} -->", f"<!-- /pdd:{marker} -->"
        if start not in text or end not in text:
            print(f"{out}: markers {start} ... {end} not found; section not filled")
            continue
        a, b = text.index(start) + len(start), text.index(end)
        body = buf.getvalue().strip()
        if marker == "check":
            body = "```\n" + body + "\n```"
        text = text[:a] + "\n" + body + "\n" + text[b:]
    out.write_text(text)
    print(f"Wrote {out}: mechanical check and clause table filled; the other sections are for the author.")
    return 0


def main() -> int:
    if len(sys.argv) == 4 and sys.argv[1] == "pack":
        return cmd_pack(pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]))
    if len(sys.argv) != 3 or sys.argv[1] not in ("check", "formal", "table"):
        print(__doc__)
        return 2
    return {"check": cmd_check, "formal": cmd_formal, "table": cmd_table}[sys.argv[1]](pathlib.Path(sys.argv[2]))


if __name__ == "__main__":
    sys.exit(main())
