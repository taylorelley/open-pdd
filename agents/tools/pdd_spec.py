#!/usr/bin/env python3
"""Helpers for reviewing an open-pdd formal spec before review R2.

Usage:
  pdd_spec.py check   <crate>   mechanical checks on the spec and its contract
                                bindings, before review R2
  pdd_spec.py formal  <crate>   the spec with every comment removed, plus the
                                contracts: the input for independent
                                back-translation
  pdd_spec.py decisions <crate> the R2 pack's main part: one section and one
                                decision per requirement, with its formal
                                definitions, what is proved about it and its
                                worked examples, without proof bodies
  pdd_spec.py table   <crate>   markdown table of every spec item
  pdd_spec.py pack    <crate> <template>
                                write (or refresh) <crate>/spec-review.md from
                                the template, filling the check output and the
                                decisions between their markers and keeping
                                everything else as it is

The contracts are the `[[contract]]` entries in the crate's open-pdd.toml
(docs/cli.md section 3): for each public core function, the exact `requires`
and `ensures` clauses, each a call to a spec fn in a spec file. The CLI's
`contract` gate checks that the code states exactly these; this script checks
the spec side before any code exists: every clause calls a spec fn that
exists, every contract has a satisfiability lemma (and a precondition witness
where it has `requires`), every formalised
requirement has an example, and every spec item has plain English and an ID.

For Kani the spec items are the plain functions in the spec files, and for C the
ACSL predicates and logic functions. Examples and satisfiability lemmas are
checked for Verus only; for the others the check says so, and a reviewer looks.
"""

import html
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


def mask_comments(text: str, keep_line_comments: bool = False, literals: list | None = None) -> str:
    """Blank out Rust comments, keeping every newline so line numbers hold.

    Handles line comments, nested block comments, string literals (with
    escapes), raw strings and char literals, so a comment marker inside a
    string, or a `/*` inside a line comment, is not taken as syntax. With
    keep_line_comments, `//` comments (including `///` docs) are kept and only
    block comments are blanked. If `literals` is a list, the (start, end)
    offsets of each string and char literal in the returned text are appended
    to it.
    """
    out, i, n = [], 0, len(text)
    pos = 0  # length of the output so far

    def emit(piece: str, literal: bool = False) -> None:
        nonlocal pos
        if literal and literals is not None:
            literals.append((pos, pos + len(piece)))
        out.append(piece)
        pos += len(piece)

    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            emit(text[i:j] if keep_line_comments else "")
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
            emit(re.sub(r"[^\n]", " ", text[i:j]))
            i = j
        elif (m := re.match(r'b?r(#*)"', text[i:i + 260])) and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            close = '"' + m.group(1)
            j = text.find(close, i + m.end())
            j = n if j < 0 else j + len(close)
            emit(text[i:j], literal=True)
            i = j
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            emit(text[i:j + 1], literal=True)
            i = j + 1
        elif c == "'" and (m := re.match(r"'(\\.[^']*|[^'\\])'", text[i:i + 12])):
            emit(m.group(0), literal=True)
            i += m.end()
        else:
            emit(c)
            i += 1
    return "".join(out)


def strip_comments(text: str, drop_blank: bool = False) -> str:
    """The text with comments removed and trailing spaces trimmed.

    Only whitespace outside string literals is trimmed, and with drop_blank
    only blank lines outside literals are dropped, so a literal such as
    "a   \n\n  b" keeps its value.
    """
    spans: list = []
    masked = mask_comments(text, literals=spans)
    inside = bytearray(len(masked) + 1)
    for a, b in spans:
        inside[a:b] = b"\x01" * (b - a)
    out, start = [], 0
    for line in masked.split("\n"):
        end = start + len(line)
        k = end
        while k > start and masked[k - 1] in " \t\r" and not inside[k - 1]:
            k -= 1
        kept = masked[start:k]
        in_literal = any(inside[start:end + 1])
        if not (drop_blank and not kept.strip() and not in_literal):
            out.append(kept)
        start = end + 1
    return "\n".join(out)


def design_properties(crate: pathlib.Path, cfg: dict) -> list[dict]:
    """The properties of the protocol design that `[design]` claims, with their comment and Quint text."""
    how = {"veil": "proved for every size, by Veil", "tlc": "every state of a small instance searched, by TLC"}
    out: dict[tuple[str, str], dict] = {}
    for c in cfg.get("design", {}).get("check", []):
        f = crate / c["file"]
        if c.get("expect", "holds") != "holds" or c.get("method") not in how or not f.exists():
            continue
        lines = f.read_text().splitlines()
        for name in [*c.get("invariants", []), *c.get("temporal", [])]:
            at = next((i for i, l in enumerate(lines) if re.match(rf"\s*(pure\s+)?(val|def|temporal)\s+{name}\b", l)), None)
            if at is None:
                continue
            start = at
            while start and lines[start - 1].strip().startswith("///"):
                start -= 1
            end = at + 1
            while end < len(lines) and lines[end].strip() and not lines[end].strip().startswith("///") \
                    and lines[end].rstrip() != "}":
                end += 1
            p = out.setdefault((c["file"], name), {
                "name": name, "where": f"{c['file']}:{at + 1}", "how": [],
                "doc": " ".join(l.strip()[3:].strip() for l in lines[start:at]), "text": "\n".join(lines[at:end])})
            p["how"].append(f"{how[c['method']]} (`{c['main']}`)")
    return list(out.values())


def squash(s: str) -> str:
    return re.sub(r"\s+", "", s).replace("spec::", "").replace("crate::", "").rstrip(",")


def load_config(crate: pathlib.Path) -> dict:
    p = crate / "open-pdd.toml"
    if not p.exists():
        sys.exit(f"{p} not found (see docs/cli.md section 3)")
    return tomllib.loads(p.read_text())


def input_files(cfg: dict) -> tuple[str, list[str]]:
    """The requirements file and the spec files that the configuration names."""
    return (cfg.get("requirements", {}).get("file", "intent.md"),
            cfg.get("sources", {}).get("spec", ["src/spec.rs"]))


class SpecText(str):
    """The spec files joined, which remembers which file each line came from."""
    starts: list[tuple[int, str]] = []

    def at(self, line: int) -> str:
        start, name = max((s for s in self.starts if s[0] <= line), default=(1, "spec"))
        return f"{name}:{line - start + 1}"


def prover_of(cfg: dict) -> str:
    return cfg.get("backend", {}).get("prover", "verus")


def read_crate(crate: pathlib.Path):
    requirements, specs = input_files(load_config(crate))
    intent_file = crate / requirements
    intent = intent_file.read_text() if intent_file.exists() else ""
    text, starts = "", []
    for s in specs:
        sp = crate / s
        if not sp.exists():
            sys.exit(f"{sp} not found")
        starts.append((text.count("\n") + 1, s))
        text += sp.read_text() + "\n"
    spec = SpecText(text)
    spec.starts = starts
    return set(REQ_HEADING.findall(intent)), spec


def spec_items(spec: str):
    """Yield (kind, name, doc_lines, start_line) for each spec/proof fn."""
    spec = mask_comments(spec, keep_line_comments=True)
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


PLAIN_FN = re.compile(r"^\s*pub(?:\([^)]*\))?\s+(?:const\s+)?fn\s+(\w+)", re.M)
ACSL_DEF = re.compile(r"\b(?:predicate|logic\s+[\w ]+?)\s+(\w+)\s*(?:\{[^}]*\}\s*)?(?:\([^)]*\))?\s*=[^;]*;", re.S)


def items_of(spec: str, prover: str) -> list[dict]:
    """Every spec item: kind (spec, proof), name, doc (English), line, text, statement."""
    if prover == "verus":
        return [{"kind": k, "name": n, "doc": " ".join(d), "line": l, "text": item_text(spec, l),
                 "statement": item_text(spec, l, body=k == "spec")} for k, n, d, l in spec_items(spec)]
    out, lines = [], spec.splitlines()
    for m in (PLAIN_FN if prover == "kani" else ACSL_DEF).finditer(spec):
        line = spec.count("\n", 0, m.start() + len(m.group(0)) - len(m.group(0).lstrip())) + 1
        doc, i = [], line - 2
        while i >= 0 and re.match(r"\s*(///|//|\*(?!/)|/\*(?!@))", lines[i]):
            doc.insert(0, re.sub(r"^\s*(///?|/?\*+)\s?|\s*\*/\s*$", "", lines[i]).strip())
            i -= 1
        text = item_text(spec, line) if prover == "kani" else m.group(0).strip()
        out.append({"kind": "spec", "name": m.group(1), "doc": " ".join(doc), "line": line, "text": text,
                    "statement": text})
    return out


CLAUSE_KW = re.compile(r"\b(requires|ensures|recommends|decreases|returns|opens_invariants|no_unwind)\b")


def item_text(spec: str, start_line: int, body: bool = True) -> str:
    """The item from its `fn` line to the closing brace of its body, comments removed.
    Without `body`, only what it states: everything before the body.

    Braces inside a `requires`/`ensures` expression (`if b { .. } else { .. }`)
    do not end the item: the body is the first `{` outside brackets that comes
    before any contract clause, or, once a clause has begun, that starts a line
    or follows a `,`.
    """
    spans: list = []
    code = strip_comments(spec)
    mask_comments(code, literals=spans)
    inside = bytearray(len(code) + 1)
    for a, b in spans:
        inside[a:b] = b"\x01" * (b - a)
    starts = [0] + [m.end() for m in re.finditer("\n", code)]
    begin = starts[start_line - 1] if start_line - 1 < len(starts) else len(code)
    i, parens, clause, body_at = begin, 0, False, None
    while i < len(code):
        c = code[i]
        if inside[i]:
            i += 1
            continue
        if c in "([":
            parens += 1
        elif c in ")]":
            parens -= 1
        elif c == ";" and parens == 0:
            break  # a body-less item such as `spec fn f(x: u8) -> bool;`
        elif parens == 0 and not clause and CLAUSE_KW.match(code, i) and (i == 0 or not (code[i - 1].isalnum() or code[i - 1] == "_")):
            clause = True
        elif c == "{" and parens == 0:
            before = code[begin:i].rstrip(" \t")
            line_start = before == "" or before.endswith("\n")
            if not clause or line_start or before.endswith(","):
                body_at = i
                break
            depth = 1  # a block inside a clause expression: skip to its end
            i += 1
            while i < len(code) and depth:
                if not inside[i]:
                    depth += {"{": 1, "}": -1}.get(code[i], 0)
                i += 1
            continue
        i += 1
    end = i
    if body_at is not None and not body:
        return strip_comments(code[begin:body_at], drop_blank=True)
    if body_at is not None:
        depth, j = 0, body_at
        while j < len(code):
            if not inside[j]:
                depth += {"{": 1, "}": -1}.get(code[j], 0)
                if depth == 0:
                    break
            j += 1
        end = j
    nl = code.find("\n", end)
    return strip_comments(code[begin:len(code) if nl < 0 else nl], drop_blank=True)


def contracts(crate: pathlib.Path) -> list[dict]:
    return load_config(crate).get("contract", [])


def cmd_check_other(crate: pathlib.Path, prover: str) -> int:
    """The check for Kani and C: what can be said about the spec from its text."""
    reqs, spec = read_crate(crate)
    items = items_of(spec, prover)
    names = {i["name"] for i in items}
    problems = [f"{spec.at(i['line'])}: {i['name']} has no comment in plain English" for i in items if not i["doc"]]
    cited = set(ID_CITE.findall(spec))
    problems += [f"{i} is cited in the spec but not defined in the requirements file" for i in sorted(cited - reqs)]
    cs = contracts(crate)
    if not cs:
        problems.append("open-pdd.toml has no [[contract]] entries")
    for c in cs:
        name = c.get("fn", "?")
        cited |= {c["req"]} if c.get("req") else set()
        if c.get("req") and c["req"] not in reqs:
            problems.append(f"contract {name}: req {c['req']} is not defined in the requirements file")
        if not c.get("ensures"):
            problems.append(f"contract {name}: no ensures clauses")
        for clause in [*c.get("requires", []), *c.get("ensures", [])] if prover == "kani" else []:
            if not names & set(re.findall(r"(\w+)\s*\(", clause)):
                problems.append(f"contract {name}: clause '{clause}' calls no function in the spec files")
    for r_ in sorted(reqs - cited):
        print(f"note: {r_}: neither cited in the spec nor bound to a contract (fine only if it is planned as tested)")
    print("note: worked examples and satisfiability are not checked for this prover; the reviewer looks for "
          "preconditions nothing meets and clauses that are always true")
    if problems:
        print("Spec check FAILED:")
        for p in problems:
            print(f"  - {p}")
        return 1
    print(f"Spec check passed: {len(cs)} contracts, {len(items)} spec definitions.")
    return 0


def cmd_check(crate: pathlib.Path) -> int:
    prover = prover_of(load_config(crate))
    if prover != "verus":
        return cmd_check_other(crate, prover)
    reqs, spec = read_crate(crate)
    problems, notes = [], []
    spec_fns = {name for kind, name, _, _ in spec_items(spec) if kind == "spec"}
    cited = set()
    uncited_spec = []
    for kind, name, doc, line in spec_items(spec):
        ids = set(ID_CITE.findall(" ".join(doc)))
        cited |= ids
        if not doc:
            problems.append(f"{spec.at(line)}: {kind} fn {name} has no /// comment in plain English")
        elif not ids and kind == "proof":
            problems.append(f"{spec.at(line)}: proof fn {name} cites no requirement ID like [ABC-01]")
        elif not ids:
            uncited_spec.append((line, name))
        for i in sorted(ids - reqs):
            problems.append(f"{spec.at(line)}: {name} cites {i}, which intent.md does not define")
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
                pred = re.fullmatch(r"\s*(?:(?:crate|spec|self|super)\s*::\s*)*(\w+)\s*\(([^()]*)\)\s*", clause)
                if not pred or pred.group(1) not in spec_fns:
                    problems.append(f"contract {name}: {part} clause '{clause}' must be one call to a "
                                    "spec fn in the spec files, with plain arguments")
                    continue
                used_preds.add(pred.group(1))
        if f"sat_{name}" not in proof_fns:
            problems.append(f"contract {name}: no satisfiability lemma `proof fn sat_{name}` in the spec")
        if c.get("requires") and f"sat_{name}_pre" not in proof_fns:
            problems.append(f"contract {name}: has a precondition but no lemma `proof fn sat_{name}_pre` "
                            "proving some input meets it (otherwise sat_" + name + " holds vacuously)")
    for line, f in uncited_spec:
        if f in used_preds:
            problems.append(f"{spec.at(line)}: spec fn {f} is a contract predicate but cites no requirement ID")
        else:
            notes.append(f"{spec.at(line)}: spec fn {f} cites no requirement ID (fine for shared vocabulary)")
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
            problems.append(f"{spec.at(n)}: escape hatch or verifier switch in the spec: {line.strip()}")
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
    body = strip_comments(spec, drop_blank=True)
    print("```rust\n" + body + "\n```")
    return 0


def requirement_text(crate: pathlib.Path) -> list[tuple[str, str]]:
    """(ID, text) of each requirement, in order."""
    f = crate / input_files(load_config(crate))[0]
    text = re.sub(r"<!--.*?-->", "", f.read_text() if f.exists() else "", flags=re.S)
    out, lines = [], text.splitlines()
    for i, line in enumerate(lines):
        m = REQ_HEADING.match(line)
        if m:
            end = next((j for j in range(i + 1, len(lines)) if re.match(r"#+\s", lines[j])), len(lines))
            head = line.lstrip("# ")[len(m.group(1)):].strip(" :.-")
            out.append((m.group(1), "\n".join([*([head] if head else []), *lines[i + 1:end]]).strip()))
    return out


def cmd_decisions(crate: pathlib.Path) -> int:
    """One section per requirement: its text, what the spec says, and one decision."""
    cfg = load_config(crate)
    prover = prover_of(cfg)
    _, spec = read_crate(crate)
    items = items_of(spec, prover)
    cs = contracts(crate)
    reqs = requirement_text(crate)
    lang = "c" if cfg.get("backend", {}).get("language") == "c" else "rust"
    bound = {f for c in cs for cl in [*c.get("requires", []), *c.get("ensures", [])] for f in re.findall(r"(\w+)\s*\(", cl)}

    def ids(i: dict) -> set[str]:
        return set(ID_CITE.findall(i["doc"]))

    def english(i: dict) -> str:
        return re.sub(r"\[[A-Z]{2,}-\d+[a-z]?\]\s*", "", i["doc"]).strip()

    defs = [i for i in items if i["kind"] == "spec"]
    shared = [i for i in defs if not ids(i)]
    one_case = [i for i in items if i["kind"] == "proof" and i["name"].startswith(("example_", "sat_"))]
    lemmas = [i for i in items if i["kind"] == "proof" and i not in one_case]
    size = lambda xs: sum(len(i["statement"].splitlines()) for i in xs)
    print(f"{len(reqs)} requirements, one decision each. The formal text to read is {size(defs)} lines of definitions"
          + (f" and {size(lemmas)} lines of lemma statements" if lemmas else "")
          + ". Proof bodies are left out: the prover checks those.\n")
    if shared:
        print("### Shared vocabulary\n\nUsed below and tied to no single requirement.\n")
        for i in shared:
            print(f"- {english(i) or '**no English**'} ({spec.at(i['line'])})\n\n```{lang}\n{i['text']}\n```\n")
    designed = design_properties(crate, cfg)
    shown: dict[str, str] = {}  # each definition and lemma in full once, then by name
    for rid, text in reqs:
        mine = [i for i in defs if rid in ids(i)]
        con = [c for c in cs if c.get("req") == rid]
        # A contract of another requirement may call this one's definitions.
        via = [c for c in cs if c not in con and {i["name"] for i in mine}
               & {f for cl in [*c.get("requires", []), *c.get("ensures", [])] for f in re.findall(r"(\w+)\s*\(", cl)}]
        lem = [i for i in lemmas if rid in ids(i)]
        ex = [i for i in one_case if rid in ids(i)]
        print(f"### {rid}\n\n**The requirement**\n")
        print("\n".join("> " + l if l else ">" for l in text.splitlines()) + "\n")
        about = [d for d in designed if rid in ID_CITE.findall(d["doc"])]
        for d in about:
            print(f"- In the protocol design, {'; '.join(d['how'])}. This is about the design, not the code: "
                  f"{re.sub(ID_CITE.pattern + chr(92) + 's*', '', d['doc'])} ({d['where']})\n\n```quint\n{d['text']}\n```\n")
        if not (mine or con or lem or about):
            label = next(iter(re.findall(r"(?im)^\**evidence:?\**:?\s*(\w+)", text)), "")
            print(f"**Nothing formal states this requirement.**{' It is planned as ' + label + '.' if label else ''} "
                  "Is that right?\n")
        for i in [i for i in mine if i["name"] not in shown]:
            print(f"- {english(i) or '**no English**'} ({spec.at(i['line'])})\n\n```{lang}\n{i['text']}\n```\n")
        seen = [f"`{i['name']}` (under {shown[i['name']]})" for i in mine + lem if i["name"] in shown]
        if seen:
            print(f"- Also, shown above: {', '.join(seen)}")
        for c in con + via:
            pre = f" given {', '.join(f'`{x}`' for x in c['requires'])}" if c.get("requires") else ""
            print(f"- Promised by `{c.get('fn')}`{pre}: {', '.join(f'`{x}`' for x in c.get('ensures', []))}"
                  + ("" if c in con else f" (bound under {c.get('req')})"))
        loose = [i["name"] for i in mine if i["name"] not in bound and not
                 any(re.search(rf"\b{i['name']}\b", o["text"]) for o in items if o is not i)]
        if loose:
            print(f"- **Used by nothing, so it promises nothing:** {', '.join(loose)}")
        lem = [i for i in lem if i["name"] not in shown]
        shown.update({i["name"]: rid for i in mine + lem if i["name"] not in shown})
        if lem:
            print(f"\nProved about it:\n\n```{lang}\n" + "\n".join(i["statement"] for i in lem) + "\n```")
        if ex:
            print(f"\n<details><summary>{len(ex)} worked example(s), each one case</summary>\n\n```{lang}\n"
                  + "\n".join(i["statement"] for i in ex) + "\n```\n</details>")
        print(f"\n**Decision {rid}:** does the formal text say this, no more and no less? "
              "`[ ] yes   [ ] no:`\n")
    return 0


def cmd_table(crate: pathlib.Path) -> int:
    _, spec = read_crate(crate)
    print("| Requirement | Item | Formal text | Author's English |")
    print("|---|---|---|---|")
    for kind, name, doc, line in spec_items(spec):
        ids = ", ".join(sorted(set(ID_CITE.findall(" ".join(doc))))) or "**none**"
        english = re.sub(r"\[[A-Z]{2,}-\d+[a-z]?\]\s*", "", " ".join(doc)).replace("|", "\\|")
        formal = html.escape(item_text(spec, line), quote=False).replace("|", "\\|").replace("\n", "<br>")
        print(f"| {ids} | `{kind} fn {name}` | <code>{formal}</code> | {english} |")
    for c in contracts(crate):
        pre = (" requires " + ", ".join(c["requires"])) if c.get("requires") else ""
        post = ", ".join(c.get("ensures", []))
        pre, post = (html.escape(x, quote=False).replace("|", "\\|") for x in (pre, post))
        print(f"| {c.get('req', '')} | `fn {c.get('fn')}` (contract) | <code>{pre} ensures {post}</code> "
              "| see the spec fns it calls |")
    return 0


def cmd_pack(crate: pathlib.Path, template: pathlib.Path) -> int:
    import contextlib
    import io
    out = crate / "spec-review.md"
    text = out.read_text() if out.exists() else template.read_text().replace("<crate>", crate.name)
    # `decisions` is the template's main part; packs written earlier have `table`.
    main_part = "decisions" if "<!-- pdd:decisions -->" in text or "<!-- pdd:table -->" not in text else "table"
    for marker, fn in (("check", cmd_check), (main_part, cmd_decisions if main_part == "decisions" else cmd_table)):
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
    print(f"Wrote {out}: mechanical check and decisions filled; the other sections are for the author.")
    return 0


def main() -> int:
    if len(sys.argv) == 4 and sys.argv[1] == "pack":
        return cmd_pack(pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]))
    if len(sys.argv) != 3 or sys.argv[1] not in ("check", "formal", "table", "decisions"):
        print(__doc__)
        return 2
    return {"check": cmd_check, "formal": cmd_formal, "table": cmd_table,
            "decisions": cmd_decisions}[sys.argv[1]](pathlib.Path(sys.argv[2]))


if __name__ == "__main__":
    sys.exit(main())
