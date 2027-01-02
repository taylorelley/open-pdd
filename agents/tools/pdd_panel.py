#!/usr/bin/env python3
"""Read open-pdd's state for the TUI panels, and run the non-recording actions.

Usage:
  pdd_panel.py crates    [--root DIR]
  pdd_panel.py status    [CRATE ...] [--root DIR] [--json | --all]
  pdd_panel.py run       CRATE [fast|all|GATE ...]
  pdd_panel.py show      CRATE ITEM
  pdd_panel.py receipt   CRATE
  pdd_panel.py statusline [--root DIR]      (reads Claude Code's status JSON on stdin)

This is the agent-neutral core behind the open-pdd panels in Claude Code
(a mod: .claude/skills/pdd-panel) and OpenCode (a TUI plugin:
.opencode/plugins/pdd-panel.tsx). The views only draw what this prints and
call it back; docs/agents.md section 3.4 describes them.

  crates      every crate under the project root (a directory holding
              open-pdd.toml or intent.md), as JSON.
  status      per crate: stage and next step (the /pdd-status table),
              reviews R1 to R3 and R7, locked files and pdd.lock, requirements and
              their evidence labels, the trusted register and its sign-offs,
              change requests and agent proposals, the receipt, problems the
              approvals check found, the last gate run, and the actions a
              person can take. A short text with the next step by default,
              every item with --all, JSON with --json. `open-pdd status` is this.
  run         run the gates (pdd_gates.py --json) and keep the result in the
              crate's results directory (pdd/results/panel-gates.json, not
              tracked) so status can show it. `fast` (the default) is every
              gate that applies except mutate; `all` adds mutate.
  show        the text of one item: a requirement (its ID), a register entry
              (TCB-nn), a change request (CR-nnn) with its proposal diff, a
              gate's full output (gate:NAME), intent, register, receipt, or a
              review's files (R1, R2, R3, R7).
  receipt     regenerate receipt.md with `open-pdd receipt` (a generated
              file, never evidence on its own).
  statusline  one short line for Claude Code's classic status line.

Nothing here records an approval, a sign-off or a decision, and nothing
writes a locked file. Those stay with `pdd_approve.py tui`, which the views
call directly and only from a person's own press or typed code (see
pdd_approve.py and docs/agents.md section 3.1). The status JSON lists those
acts under "actions" with the exact `pdd_approve.py tui` arguments, so the
views do not build them.
"""

import contextlib
import datetime
import hashlib
import json
import os
import pathlib
import re
import signal
import subprocess
import sys
import time
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import pdd_approve as approvals  # noqa: E402  (read-only helpers: no recording function is called here)
import pdd_gates as gates  # noqa: E402

SKIP_DIRS = {".git", "target", "node_modules", ".opencode", ".claude", "pdd", "__pycache__", ".verus"}
CACHE = "panel-gates.json"
FAST = [g for g in gates.ORDER if g != "mutate"]


# ---------------------------------------------------------------- finding things

def project_root(start: pathlib.Path) -> pathlib.Path:
    try:
        out = subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=start, capture_output=True,
                             text=True, check=True)
        return pathlib.Path(out.stdout.strip())
    except (subprocess.CalledProcessError, FileNotFoundError, NotADirectoryError):
        return start


def find_crates(root: pathlib.Path) -> list[pathlib.Path]:
    out = []
    for dirpath, dirnames, filenames in os.walk(root):
        here = pathlib.Path(dirpath)
        dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS and not d.startswith(".")
                             and not (d == "workflow" and here.name == "agents"))
        if "open-pdd.toml" in filenames or ("intent.md" in filenames and "Cargo.toml" in filenames):
            out.append(pathlib.Path(dirpath))
            dirnames[:] = [d for d in dirnames if d not in ("src", "tests", "change-requests")]
    return out


def config(crate: pathlib.Path) -> dict:
    try:
        return tomllib.loads((crate / "open-pdd.toml").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def results_dir(crate: pathlib.Path, cfg: dict | None = None) -> pathlib.Path:
    cfg = config(crate) if cfg is None else cfg
    return crate / cfg.get("results", {}).get("dir", "pdd/results")


def read(p: pathlib.Path) -> str:
    try:
        return p.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""


def sha256(p: pathlib.Path) -> str | None:
    try:
        return hashlib.sha256(p.read_bytes()).hexdigest()
    except OSError:
        return None


def existing_cli(root: pathlib.Path) -> list[str] | None:
    """The open-pdd CLI if it is already there. Unlike pdd_gates.find_cli, never builds it (status must be quick)."""
    if os.environ.get("OPEN_PDD"):
        return [os.environ["OPEN_PDD"]]
    from shutil import which
    if which("open-pdd"):
        return ["open-pdd"]
    for build in ("release", "debug"):
        p = root / "target" / build / "open-pdd"
        if p.exists():
            return [str(p)]
    return None


# ---------------------------------------------------------------- reading a crate

def requirements(crate: pathlib.Path, cfg: dict) -> list[dict]:
    text = read(crate / cfg.get("requirements", {}).get("file", "intent.md"))
    lines = text.splitlines()
    out = []
    for i, line in enumerate(lines):
        m = re.match(r"#{2,4}\s+([A-Z][A-Z0-9]*-\d+[a-z]?)\b\s*(.*)$", line.strip())
        if not m:
            continue
        rid = m.group(1)
        if rid.startswith("TCB-") or rid.startswith("CR-"):
            continue
        rng = approvals.section(text, rid)
        body = lines[rng[0] + 1:rng[1]] if rng else []
        first = next((b.strip() for b in body if b.strip() and not b.strip().lower().startswith("evidence")), "")
        ev = next((re.sub(r"(?i)^\**evidence:?\**:?\s*", "", b.strip()).strip("* ").lower()
                   for b in body if re.match(r"(?i)\**evidence", b.strip())), "")
        out.append({"id": rid, "title": m.group(2).strip() or first[:120], "evidence": ev or "missing"})
    return out


def register(crate: pathlib.Path, cfg: dict) -> list[dict]:
    text = read(crate / cfg.get("register", {}).get("file", "trusted.md"))
    out = []
    for m in re.finditer(r"^#+\s+(TCB-\d+)\b", text, re.M):
        rid = m.group(1)
        rng = approvals.section(text, rid)
        body = text.splitlines()[rng[0] + 1:rng[1]] if rng else []

        def field(name: str) -> str:
            for b in body:
                mm = re.match(rf"[-*]\s*\*\*{name}:?\*\*:?\s*(.*)$", b.strip(), re.I)
                if mm:
                    return mm.group(1).strip()
            return ""
        signoff = field("Sign-?off")
        pending = not signoff.replace("_pending_", "").strip()
        out.append({"id": rid, "what": field("What"), "covers": field("Covers requirement"),
                    "signoff": "" if pending else signoff, "pending": pending})
    return out


def change_requests(crate: pathlib.Path) -> list[dict]:
    d = crate / "change-requests"
    out = []
    for p in sorted(d.glob("CR-*.md")) if d.is_dir() else []:
        text = read(p)
        status = approvals.cr_status(text) or "open"
        title = next((l[2:].strip() for l in text.splitlines() if l.startswith("# ")), p.stem)
        title = re.sub(rf"^{re.escape(p.stem)}:\s*", "", title)
        prop = d / f"{p.stem}.proposal.json"
        files, stale = [], []
        if prop.exists():
            try:
                pj = json.loads(read(prop))
                for f, e in sorted(pj.get("files", {}).items()):
                    files.append(f)
                    if sha256(crate / f) != e.get("base_sha256"):
                        stale.append(f)
            except ValueError:
                stale.append(prop.name)
        out.append({"id": p.stem, "title": title, "status": status,
                    "open": status.lower().split(" ")[0] in ("open", ""),
                    "proposal": prop.exists(), "files": files, "stale": stale})
    return out


def reviews(crate: pathlib.Path) -> tuple[list[dict], dict]:
    data = approvals.load(crate) if (crate / "approvals.json").exists() else {"approvals": []}
    latest = approvals.locked_files(data)
    signed = {}
    for rec in data.get("approvals", []):
        for f in rec.get("files", {}):
            signed[approvals.norm(f)] = "signature" in rec
    out = []
    for review in approvals.DEFAULT_FILES:
        rows = []
        for f in approvals.review_files(crate, latest, review):
            rec = latest.get(f)
            now = sha256(crate / f)
            if rec is None:
                state = "not approved" if now else "missing"
            elif now is None:
                state = "missing"
            elif now != rec["sha256"]:
                state = "changed"
            else:
                state = "approved"
            rows.append({"file": f, "state": state, "exists": now is not None, "recorded": rec is not None,
                         **({k: rec[k] for k in ("approver", "date", "via", "simulated", "autonomous")} if rec else {}),
                         "signed": signed.get(f, False)})
        # A file that was approved and has since gone counts as changed: the review
        # no longer holds, so it needs a change request and re-review.
        present = [r for r in rows if r["exists"] or r["recorded"]]
        if any(r["state"] == "changed" or (r["state"] == "missing" and r["recorded"]) for r in rows):
            state = "changed"
        elif present and all(r["state"] == "approved" for r in present):
            state = ("agent-approved" if any(r.get("autonomous") for r in present) else
                     "simulated" if any(r.get("simulated") for r in present) else "approved")
        elif not any(r["exists"] for r in rows):
            state = "not started"
        else:
            state = "pending"
        out.append({"review": review, "state": state, "files": rows})
    return out, data


def lock_state(crate: pathlib.Path, cfg: dict) -> dict:
    p = crate / cfg.get("lock", {}).get("file", "pdd.lock")
    if not p.exists():
        return {"present": False, "files": []}
    rows = []
    for line in read(p).splitlines():
        parts = line.split(None, 1)
        if len(parts) == 2 and not line.lstrip().startswith("#"):
            f = parts[1].strip()
            now = sha256(crate / f)
            rows.append({"file": f, "state": "missing" if now is None else
                         ("match" if now == parts[0] else "changed")})
    return {"present": True, "files": rows}


def gate_cache(crate: pathlib.Path, cfg: dict) -> dict | None:
    """The last gate results a panel kept."""
    p = results_dir(crate, cfg) / CACHE
    try:
        return json.loads(read(p)) if p.exists() else None
    except ValueError:
        return None


def design_inputs(cfg: dict) -> list[str]:
    """The files that `[design]` names, and where it keeps traces."""
    design = cfg.get("design", {})
    traces = design.get("traces", {})
    return [f for c in [*design.get("check", []), traces] for f in (c.get("file"), c.get("proofs"), c.get("dir")) if f]


def design_needed(crate: pathlib.Path, cfg: dict) -> bool:
    """Whether the intent says so (`Protocol design: needed, because ...`), as the trace gate reads it."""
    text = read(crate / cfg.get("requirements", {}).get("file", "intent.md"))
    return bool(re.search(r"(?mi)^\**Protocol design:?\**:?\s*\**needed\b", text))


def last_changed(crate: pathlib.Path, cfg: dict) -> float:
    """When anything a gate reads last changed."""
    src = cfg.get("sources", {})
    names = ["open-pdd.toml", "Cargo.toml", cfg.get("requirements", {}).get("file", "intent.md"),
             cfg.get("register", {}).get("file", "trusted.md"), cfg.get("lock", {}).get("file", "pdd.lock"),
             cfg.get("mutate", {}).get("file", "mutants.json"), src.get("src", "src"), *design_inputs(cfg),
             *src.get("spec", []), *src.get("core", []), *src.get("tests", ["tests"])]
    newest = 0.0
    for n in names:
        p = crate / n
        for f in [p, *p.rglob("*")] if p.is_dir() else [p]:
            with contextlib.suppress(OSError):
                newest = max(newest, f.stat().st_mtime)
    return newest


CLI_STATUS = {"pass": "passed", "fail": "FAILED", "skipped": "skipped"}


def when_ran(g: dict, cache: dict) -> tuple[float, float]:
    """When the run that gave a kept result started and ended."""
    if "started" in g and "ended" in g:
        return g["started"], g["ended"]
    try:  # kept by an older version: a whole second, and only the end
        at = datetime.datetime.fromisoformat(g.get("earlier") or cache.get("ran_at") or "").timestamp() + 1
    except ValueError:
        at = 0.0
    return at, at


def gate_results(crate: pathlib.Path, cfg: dict, stale: bool = False) -> dict | None:
    """The newest result of each gate: what a panel kept, or what `open-pdd
    check` left in the results directory since. A result older than the files
    it was about says nothing about them, so it is left out, unless `stale`
    asks for it (to read what the last run said)."""
    cache = gate_cache(crate, cfg)
    changed = 0.0 if stale else last_changed(crate, cfg)
    found, ended = {}, {}
    for g in (cache or {}).get("gates", []):
        start, end = when_ran(g, cache)
        if "gate" in g and start >= changed:
            found[g["gate"]], ended[g["gate"]] = g, end
    newest = 0.0
    for gate in gates.CLI:
        p = results_dir(crate, cfg) / f"{gate}.json"
        try:
            when, r = p.stat().st_mtime, json.loads(read(p))
        except (OSError, ValueError):
            continue
        if when <= max(changed, ended.get(gate, 0.0)) or r.get("awaiting_approval") or r.get("status") not in CLI_STATUS:
            continue
        newest = max(newest, when)
        found[gate] = {"gate": gate, "status": CLI_STATUS[r["status"]], "why": r.get("summary", ""),
                       "summary": r.get("summary", ""), "findings": r.get("findings", [])}
    if not found:
        return None
    newest = max([newest, *ended.values()])
    at = datetime.datetime.fromtimestamp(newest).astimezone().isoformat(timespec="seconds")
    rows = sorted(found.values(), key=lambda g: gates.ORDER.index(g["gate"]) if g["gate"] in gates.ORDER else 99)
    return {**(cache or {"crate": crate.name}), "gates": rows, "ran_at": at,
            "status": gates.overall(g.get("status") for g in rows)}


def receipt_state(crate: pathlib.Path, root: pathlib.Path, cfg: dict) -> dict:
    p = crate / "receipt.md"
    if not p.exists():
        return {"present": False, "state": "missing"}
    cli = existing_cli(root)
    if cli is None:
        return {"present": True, "state": "unknown", "why": "open-pdd CLI not built"}
    try:
        proc = subprocess.run(cli + ["--config", os.path.relpath(crate, root), "receipt", "--check"], cwd=root,
                              capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return {"present": True, "state": "unknown", "why": str(exc)}
    return {"present": True, "state": "current" if proc.returncode == 0 else "stale",
            "why": (proc.stdout + proc.stderr).strip()[-400:]}


def gate_status(cache: dict | None, gate: str) -> str | None:
    for g in (cache or {}).get("gates", []):
        if g.get("gate") == gate:
            return g.get("status")
    return None


def flagged_mutants(cache: dict | None) -> int:
    """Mutants the mutate gate caught only through a private check (contract_failure: false):
    the CLI reports them as warnings, and a person reviews them before stage 6 is done."""
    for g in (cache or {}).get("gates", []):
        if g.get("gate") == "mutate":
            return sum(1 for f in g.get("findings", [])
                       if f.get("severity") == "warning" and "private invariant" in f.get("message", ""))
    return 0


def stage(crate: pathlib.Path, cfg: dict, revs: list[dict], crs: list[dict], lock: dict,
          cache: dict | None, receipt: dict, autonomous: bool = False, r7: dict | None = None) -> dict:
    """The /pdd-status table (agents/workflow/steps/09-status.md), in code."""
    have = gates.stage_files(crate)
    rv = {r["review"]: r for r in revs}
    name = crate.name
    changed = [f["file"] for r in revs for f in r["files"]
               if f["state"] == "changed" or (f["state"] == "missing" and f.get("recorded"))]
    changed += [f["file"] for f in lock["files"] if f["state"] != "match" and f["file"] not in changed]
    open_crs = [c["id"] for c in crs if c["open"]]

    settled = ("approved", "simulated") + (("agent-approved",) if autonomous else ())

    def st(sid, label, nxt, who="agent", blocked=False):
        if autonomous and sid in ("decision", "R1", "R2", "R3", "lock", "blocked"):
            nxt, who = "the agent decides with pdd_auto.py (/pdd-auto)", "agent"
        elif autonomous and sid == "6m" and who == "person":
            nxt, who = "the agent inspects the flagged mutants", "agent"
        return {"id": sid, "label": label, "next": nxt, "who": who, "blocked": blocked}

    if changed:
        return st("blocked", f"Blocked: {', '.join(changed)} changed since approval",
                  "raise a change request (/pdd-change-request), then a person re-reviews", blocked=True)
    if open_crs:
        return st("decision", f"Waiting on a decision: {', '.join(open_crs)}",
                  f"a person accepts or rejects {open_crs[0]}", who="person", blocked=True)
    if not have["intent.md"]:
        return st("1", "Stage 1: no intent.md yet", "/pdd-intent")
    qs = approvals.open_questions(crate)
    if qs:
        return st("1", f"Stage 1: intent.md has {len(qs)} open question(s)", "answer them, then /pdd-intent")
    if not requirements(crate, cfg):
        return st("1", "Stage 1: intent.md has no requirements yet", "/pdd-intent")
    if rv["R1"]["state"] not in settled:
        return st("R1", "Waiting on review R1 (requirements)", f"a person reviews and approves R1 for {name}",
                  who="person")
    if design_needed(crate, cfg) and "design" not in cfg:
        return st("1d", "Stage 1d: no protocol design yet", "/pdd-design")
    if "design" in cfg and gate_status(cache, "design") == "FAILED" and rv["R2"]["state"] not in settled:
        return st("1d", "Stage 1d: the protocol design fails its checks", "/pdd-design")
    if not have["src/spec.rs"]:
        return st("2", "Stage 2: no spec yet", "/pdd-spec")
    if not (crate / "spec-review.md").exists() and rv["R2"]["state"] not in settled:
        return st("2a", "Stage 2a: spec not checked", "/pdd-spec-check")
    if rv["R2"]["state"] not in settled:
        return st("R2", "Waiting on review R2 (spec)", f"a person reviews and approves R2 for {name}",
                  who="person")
    if not approvals.stage_reached(crate, "trusted.md"):
        return st("3", "Stage 3: no trusted register yet", "/pdd-boundary")
    if rv["R3"]["state"] not in settled:
        return st("R3", "Waiting on review R3 (trusted register)", f"a person reviews and approves R3 for {name}",
                  who="person")
    if not lock["present"]:
        return st("lock", "Waiting on the lock", f"the approver runs open-pdd --config {name} lock", who="person")
    if not have["src/verified.rs"]:
        return st("4", "Stages 4 and 5: no verified code yet", "/pdd-prove")
    if cache is None or gate_status(cache, "verify") is None:
        return st("gates", "Stages 4 to 8: gates not run from the panel yet", "run the gates", who="anyone")
    for g in ("verify", "contract", "escape-hatch"):
        if gate_status(cache, g) == "FAILED":
            return st("4", f"Stages 4 and 5: {g} failing", "/pdd-prove")
    if gate_status(cache, "trace") == "FAILED":
        return st("4", "Stages 4 to 6: trace failing", "/pdd-prove for proved requirements, /pdd-tests for tested")
    if gate_status(cache, "test") == "FAILED" or not have["mutants.json"]:
        return st("6", "Stage 6: tests or mutants missing or failing", "/pdd-tests")
    if gate_status(cache, "mutate") == "FAILED":
        return st("6", "Stage 6: a mutant survived, was invalid or was missed",
                  "change request against the clause, or fix the mutant (/pdd-tests)")
    if gate_status(cache, "mutate") != "passed":
        return st("6m", "Stage 6: mutation not run", "run the mutate gate; a person reviews flagged mutants",
                  who="anyone")
    if flagged_mutants(cache):
        return st("6m", f"Stage 6: {flagged_mutants(cache)} mutant(s) caught only by a private check",
                  "a person reviews the flagged mutants", who="person")
    failed = [g.get("gate") for g in cache.get("gates", []) if g.get("status") == "FAILED"]
    if failed:
        return st("gates", f"Failing: {', '.join(failed)}", "open the failing gate's findings and fix the cause",
                  who="anyone", blocked=True)
    if r7 and r7["state"] in ("not recorded", "out of date"):
        why = "not recorded" if r7["state"] == "not recorded" else f"out of date: {', '.join(r7['changed'])}"
        if autonomous:
            return st("R7", f"Waiting on code review R7 ({why})", "the agent reads the unproved code and records R7 "
                      "with pdd_auto.py (/pdd-auto)")
        return st("R7", f"Waiting on code review R7 ({why})",
                  f"a person reads {', '.join(r7['files'])} and records R7", who="person")
    if receipt["state"] in ("missing", "stale"):
        return st("8", f"Stage 8: receipt {receipt['state']}", "/pdd-receipt")
    pending = [g.get("gate") for g in cache.get("gates", []) if g.get("status") == "skipped"]
    if pending:
        return st("done*", f"Gates pass; not run here: {', '.join(pending)}", "run them where the tools are",
                  who="anyone")
    if receipt["state"] != "current":
        return st("done*", "Gates pass; receipt not checked here", "open the panel to check the receipt",
                  who="anyone")
    return st("done", "All gates pass and the receipt is current", "nothing; a person reviews the receipt",
              who="person")


def actions(crate_arg: str, revs: list[dict], reg: list[dict], crs: list[dict], lock: dict, cfg: dict,
            autonomous: bool = False, r7: dict | None = None, all_ok: bool = False) -> list[dict]:
    """What a person can do now. Recording acts list `pdd_approve.py tui` arguments (without code=).
    In autonomous mode they are `optional`: a person may still decide, but nothing waits for it."""
    out = [{"id": "run:fast", "kind": "run", "label": "Run gates", "args": ["run", crate_arg, "fast"]},
           {"id": "run:mutate", "kind": "run", "label": "Run mutation (slow)", "args": ["run", crate_arg, "mutate"],
            "slow": True},
           {"id": "receipt", "kind": "receipt", "label": "Generate receipt", "args": ["receipt", crate_arg]}]
    reg_locked = any(f["file"] == "trusted.md" and f["state"] in ("approved", "changed")
                     for r in revs for f in r["files"]) or any(f["file"].endswith("trusted.md")
                                                               for f in lock["files"])
    if all_ok:
        out.append({"id": "approve:ALL", "kind": "approve", "human_only": True, "optional": True,
                    "label": "Approve R1, R2 and R3 together", "tui": [crate_arg, "ALL"]})
    for r in revs:
        if any(f["exists"] for f in r["files"]) and r["state"] != "approved":
            out.append({"id": f"approve:{r['review']}", "kind": "approve", "human_only": True,
                        "label": f"Approve {r['review']}", "tui": [crate_arg, r["review"]]})
    if r7 and r7["state"] in ("not recorded", "out of date") and \
            any(r["review"] == "R3" and r["state"] not in ("not started", "pending") for r in revs):
        out.append({"id": "approve:R7", "kind": "approve", "human_only": True,
                    "label": "Record code review R7", "tui": [crate_arg, "R7"]})
    if not reg_locked:
        for e in reg:
            if e["pending"]:
                out.append({"id": f"signoff:{e['id']}", "kind": "signoff", "human_only": True,
                            "label": f"Sign off {e['id']}", "tui": [crate_arg, e["id"]]})
    for c in crs:
        if c["open"]:
            for d in ("accept", "reject"):
                if d == "accept" and c["stale"]:
                    continue
                out.append({"id": f"{d}:{c['id']}", "kind": "decide", "human_only": True,
                            "label": f"{d.capitalize()} {c['id']}", "tui": [crate_arg, c["id"], d]})
    return [{**a, "optional": True} if autonomous and a.get("human_only") else a for a in out]


def crate_status(crate: pathlib.Path, root: pathlib.Path, with_receipt: bool = True) -> dict:
    cfg = config(crate)
    revs, data = reviews(crate)
    reg = register(crate, cfg)
    crs = change_requests(crate)
    lock = lock_state(crate, cfg)
    cache = gate_results(crate, cfg)
    if with_receipt:
        receipt = receipt_state(crate, root, cfg)
    else:
        there = (crate / "receipt.md").exists()
        receipt = {"present": there, "state": "unchecked" if there else "missing"}
    problems = []
    if (crate / "approvals.json").exists() or (crate / "src" / "spec.rs").exists():
        _, problems = approvals.check(crate, allow_simulated=True, split_waiting=True)
    rel = os.path.relpath(crate, root)
    project = cfg.get("project", {})
    autonomous = approvals.human_mode_reason(crate) is None
    r7 = approvals.code_review_state(crate, data)
    light = not (data.get("approvals") or lock["present"] or approvals.independence_required(crate)
                 or approvals.signatures_required(crate)) and gates.stage_files(crate)["src/spec.rs"] and \
        approvals.stage_reached(crate, "trusted.md")
    st = stage(crate, cfg, revs, crs, lock, cache, receipt, autonomous, r7)
    lock_only = lock["present"] and not data.get("approvals") and not tools_installed(root)
    if lock_only:
        # `open-pdd lock` without the agent tools: the lock is the approval, and it names nobody.
        locked = [dict(r, state="approved") if r["state"] == "pending" else r for r in revs]
        st = stage(crate, cfg, locked, crs, lock, cache, receipt, autonomous, None)
        problems = []
    st["command"] = command(st, rel, root, light, crs)
    return {
        "mode": "autonomous" if autonomous else "human",
        "path": rel,
        "name": project.get("name") or crate.name,
        "profile": project.get("profile") or "generic (default)",
        "signed_approvals_required": approvals.signatures_required(crate),
        "stage": st,
        "reviews": revs,
        "code_review": {k: r7[k] for k in ("state", "files", "changed")},
        "lock": lock,
        "lock_only": lock_only,
        "requirements": requirements(crate, cfg),
        "register": reg,
        "change_requests": crs,
        "decisions": data.get("decisions", []),
        "receipt": receipt,
        "gates": cache,
        "problems": problems,
        "actions": actions(rel, revs, reg, crs, lock, cfg, autonomous, r7, light),
    }


def tools_installed(root: pathlib.Path) -> bool:
    """Whether /pdd-approve is there to be typed. `open-pdd status` brings its
    own copy of this file, which says nothing about the project."""
    return not os.environ.get("OPEN_PDD_EMBEDDED") or any((root / d / "tools" / "pdd_approve.py").is_file() for d in ("pdd/agent", "agents"))


def command(st: dict, rel: str, root: pathlib.Path, light: bool, crs: list[dict]) -> str:
    """What to type next, exactly, or "" when there is nothing to type."""
    author = 'author="Name <email>"'
    sid = st["id"]
    if st["who"] == "agent" and sid in ("decision", "R1", "R2", "R3", "R7", "lock", "blocked"):
        return f"/pdd-auto {rel}" if sid != "blocked" or "pdd_auto" in st["next"] else f"/pdd-change-request {rel}"
    if sid in ("R1", "R2", "R3", "lock") and not tools_installed(root):
        return f"open-pdd lock {rel}"
    if sid == "R1" and light:
        return f"/pdd-approve {rel} ALL {author}"
    if sid in ("R1", "R2", "R3", "R7"):
        return f"/pdd-approve {rel} {sid} {author}"
    if sid == "lock":
        return f"open-pdd lock {rel}"
    if sid == "decision":
        return f"/pdd-approve {rel} {next(c['id'] for c in crs if c['open'])} accept (or reject)"
    if sid == "gates":
        return f"open-pdd check {rel} --all"
    if sid == "6m":
        return f"open-pdd check {rel} --gate mutate"
    if sid == "8":
        return f"open-pdd receipt {rel}"
    if sid in ("done", "done*"):
        return ""
    m = re.search(r"/pdd-[a-z-]+", st["next"])
    return f"{m.group(0)} {rel}" if m else ""


def status(root: pathlib.Path, crates: list[pathlib.Path], with_receipt: bool = True) -> dict:
    return {"tool": "pdd_panel", "root": str(root),
            "approve_command": ["python3", os.path.relpath(HERE / "pdd_approve.py", root), "tui"],
            "crates": [crate_status(c, root, with_receipt) for c in crates]}


# ---------------------------------------------------------------- text views

def decisions_waiting(c: dict) -> int:
    """Items waiting on a person (accept and reject of one CR count once)."""
    return len({a["tui"][1] for a in c["actions"] if a.get("human_only") and not a.get("optional")})


def summary_line(c: dict) -> str:
    g = c.get("gates") or {}
    failed = [x["gate"] for x in g.get("gates", []) if x.get("status") == "FAILED"]
    waiting = decisions_waiting(c)
    parts = [f"{c['path']}: {c['stage']['label']}"]
    if failed:
        parts.append(f"failing: {', '.join(failed)}")
    if waiting:
        parts.append(f"{waiting} decision(s) for a person")
    return "; ".join(parts)


DONE, WAITS, BROKEN, TODO = "\u2713", "\u25cf", "\u2717", "\u00b7"
REVIEW_NAMES = {"R1": "requirements", "R2": "spec", "R3": "trusted register"}


def steps(c: dict) -> list[tuple[str, str]]:
    """The workflow in one line: (step, mark)."""
    out = []
    locked = c["lock"]["present"] and not any(f["state"] != "match" for f in c["lock"]["files"])
    for r in c["reviews"]:
        mark = {"approved": DONE, "simulated": DONE, "agent-approved": DONE, "changed": BROKEN,
                "pending": WAITS}.get(r["state"], TODO)
        if mark == WAITS and locked and c["lock_only"]:
            mark = DONE  # locked without the agent tools: see crate_status
        out.append((REVIEW_NAMES[r["review"]], mark))
    marks = {"passed": DONE, "FAILED": BROKEN}
    out.append(("proof", marks.get(gate_status(c["gates"], "verify"), TODO)))
    out.append(("tests", marks.get(gate_status(c["gates"], "test"), TODO)))
    out.append(("receipt", {"current": DONE, "stale": BROKEN}.get(c["receipt"]["state"], TODO)))
    return out


def what_next(c: dict) -> str:
    """The next step in a sentence, naming files rather than stage codes."""
    st, n = c["stage"], len(c["requirements"])
    reqs = "requirement" if n == 1 else f"{n} requirements"
    files = {r["review"]: ", ".join(f["file"] for f in r["files"] if f["exists"]) for r in c["reviews"]}
    if st["id"] in files and st["who"] == "person":
        if " ALL " in st["command"] or st["command"].startswith("open-pdd"):
            return (f"Read the {reqs} (intent.md), the spec ({files['R2']}) and the trusted register "
                    "(trusted.md). If they say what you want, approve them")
        return {"R1": f"Read the {reqs} in {files['R1']}. If they say what you want, approve them",
                "R2": f"Read the spec ({files['R2']}). If it says what the requirements say, approve it",
                "R3": f"Read {files['R3']}: what is trusted without proof. If you accept it, approve it"}[st["id"]]
    if st["id"] == "lock":
        return "Lock the approved files"
    if st["id"] == "gates" and "not run" in st["label"]:
        return "Run every gate"
    if st["id"] == "8":
        return f"The receipt is {c['receipt']['state']}: write it"
    if st["id"] == "done":
        return "Nothing to do. All gates pass and the receipt is current; a person reads the receipt"
    return st["next"][:1].upper() + st["next"][1:]


def text_short(st: dict) -> str:
    """Each crate on a few lines: how far it is, what is wrong, and what to do next."""
    if not st["crates"]:
        return ("No open-pdd project here.\n"
                "Start one:  open-pdd init my-crate --starter")
    out = []
    for c in st["crates"]:
        head = f"{c['name']} ({c['path']})"
        if not c["profile"].startswith("generic"):
            head += f"  profile {c['profile']}"
        if c["mode"] == "autonomous":
            head += "  autonomous: the agent decides, and no person has reviewed it"
        simulated = [REVIEW_NAMES[r["review"]] for r in c["reviews"] if r["state"] == "simulated"]
        out += [head, "  " + "   ".join(f"{name} {mark}" for name, mark in steps(c))]
        if simulated:
            out.append(f"  Simulated, so not reviewed by anyone: {', '.join(simulated)}")
        failed = [g for g in (c["gates"] or {}).get("gates", []) if g.get("status") == "FAILED"]
        for g in failed:
            out.append(f"  {BROKEN} {g['gate']}: {g.get('summary') or g.get('why')}  (open-pdd explain {g['gate']})"
                       if g["gate"] in gates.CLI else f"  {BROKEN} {g['gate']} failed")
        # A review that only waits is already marked so above.
        out += [f"  {BROKEN} {p}" for p in c["problems"] if not re.search(r": no R\d approval recorded", p)]
        if c["stage"]["blocked"]:
            out.append(f"  {c['stage']['label']}")
        cmd = c["stage"]["command"]
        out.append(f"  Next: {what_next(c)}{':' if cmd else '.'}")
        if cmd:
            out.append(f"        {cmd}")
        out.append("")
    out.append(f"{DONE} done   {WAITS} waits for a person   {BROKEN} needs fixing   {TODO} not yet")
    return "\n".join(out)


def text_status(st: dict) -> str:
    out = []
    for c in st["crates"]:
        out.append(f"== {c['name']} ({c['path']}), profile {c['profile']}")
        out.append(f"Stage: {c['stage']['label']}")
        out.append(f"Next:  {c['stage']['next']}")
        for r in c["reviews"]:
            out.append(f"  {r['review']}: {r['state']}  " + ", ".join(f"{f['file']} {f['state']}" for f in r["files"]))
        out.append(f"  R7: {c['code_review']['state']}  " + ", ".join(
            c["code_review"]["changed"] or c["code_review"]["files"]))
        out.append(f"  lock: {'present' if c['lock']['present'] else 'none'}"
                   + "".join(f", {f['file']} {f['state']}" for f in c["lock"]["files"] if f["state"] != "match"))
        pending = [e["id"] for e in c["register"] if e["pending"]]
        out.append(f"  register: {len(c['register'])} entries, {len(pending)} not signed off")
        for cr in c["change_requests"]:
            out.append(f"  {cr['id']} ({cr['status']}){' with proposal' if cr['proposal'] else ''}: {cr['title']}")
        out.append(f"  receipt: {c['receipt']['state']}")
        if c["gates"]:
            out.append(f"  gates ({c['gates'].get('ran_at', '?')}): " + ", ".join(
                f"{g['gate']} {g['status']}" for g in c["gates"].get("gates", [])))
        for p in c["problems"]:
            out.append(f"  PROBLEM: {p}")
    return "\n".join(out)


# ---------------------------------------------------------------- actions

def run_gates(crate: pathlib.Path, root: pathlib.Path, which: list[str]) -> dict:
    which = which or ["fast"]
    names = FAST if which == ["fast"] else (gates.ORDER if which == ["all"] else which)
    for n in names:
        if n not in gates.ORDER:
            return {"error": f"unknown gate {n}; choose from fast, all, {', '.join(gates.ORDER)}"}
    cmd = [sys.executable, str(HERE / "pdd_gates.py"), os.path.relpath(crate, root), *names, "--json"]
    limit = float(os.environ.get("PDD_PANEL_TIMEOUT", "3600"))
    started = time.time()
    proc = subprocess.Popen(cmd, cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                            start_new_session=(os.name == "posix"))

    def stopped(signum, _frame):
        # A panel that gives up on this run (or is closed) stops us: stop the gates first,
        # since they run in their own process group.
        stop(proc)
        sys.exit(128 + signum)
    for sig in (signal.SIGTERM, getattr(signal, "SIGHUP", None)):
        if sig is not None:
            signal.signal(sig, stopped)
    try:
        out, err = proc.communicate(timeout=limit)
    except subprocess.TimeoutExpired:
        stop(proc)
        out, err = proc.communicate()
        return {"error": f"the gates did not finish within {limit:g} s and were stopped "
                         "(set PDD_PANEL_TIMEOUT to allow longer)", "output": (out + err)[-4000:]}
    proc = subprocess.CompletedProcess(cmd, proc.returncode, out, err)
    try:
        res = json.loads(proc.stdout)
    except ValueError:
        return {"error": "the gate runner did not print JSON", "output": (proc.stdout + proc.stderr)[-4000:]}
    res["ran_at"] = datetime.datetime.now().astimezone().isoformat(timespec="seconds")
    res["ran"] = which
    for g in res.get("gates", []):
        g.update(started=started, ended=time.time())
    # Keep earlier results for gates this run did not cover (say mutate after a fast run).
    cfg = config(crate)
    d = results_dir(crate, cfg)
    d.mkdir(parents=True, exist_ok=True)
    with cache_lock(d):
        return merge_cache(crate, cfg, d, res)


def merge_cache(crate: pathlib.Path, cfg: dict, d: pathlib.Path, res: dict) -> dict:
    prev = gate_cache(crate, cfg) or {}
    ran = {g["gate"] for g in res.get("gates", [])}
    kept = [dict(g, earlier=g.get("earlier") or prev.get("ran_at")) for g in prev.get("gates", [])
            if g.get("gate") not in ran]
    merged = dict(res, gates=sorted(res.get("gates", []) + kept, key=lambda g: gates.ORDER.index(g["gate"])
                                    if g["gate"] in gates.ORDER else 99))
    merged["status"] = gates.overall(g.get("status") for g in merged["gates"])
    tmp = d / f".{CACHE}.{os.getpid()}.tmp"
    tmp.write_text(json.dumps(merged, indent=2) + "\n")
    os.replace(tmp, d / CACHE)  # readers never see half a file
    return merged


@contextlib.contextmanager
def cache_lock(d: pathlib.Path):
    """Serialise read-merge-write of the gate cache across panels and processes."""
    with open(d / f"{CACHE}.lock", "a+b") as fh:
        if os.name == "posix":
            import fcntl
            fcntl.flock(fh, fcntl.LOCK_EX)
            yield
            return
        import msvcrt  # Windows: lock the lock file's first byte, waiting for it
        fh.seek(0)
        while True:
            try:
                msvcrt.locking(fh.fileno(), msvcrt.LK_LOCK, 1)
                break
            except OSError:  # LK_LOCK gives up after about 10 s; keep waiting
                continue
        try:
            yield
        finally:
            fh.seek(0)
            msvcrt.locking(fh.fileno(), msvcrt.LK_UNLCK, 1)


def stop(proc: subprocess.Popen) -> None:
    """Stop a gate run and everything it started (verifiers, cargo, tests)."""
    try:
        if os.name == "posix":
            os.killpg(proc.pid, signal.SIGKILL)
        else:  # Windows: taskkill /T stops the whole tree
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True)
    except OSError:
        pass


def show(crate: pathlib.Path, root: pathlib.Path, item: str) -> str:
    cfg = config(crate)
    up = item.upper()
    if up in (*approvals.DEFAULT_FILES, approvals.CODE_REVIEW):
        parts = []
        for f in approvals.review_scope(crate, up):
            parts.append(f"## {f}\n\n" + (read(crate / f) or "(missing)"))
        return "\n\n".join(parts)
    if up == "INTENT":
        return read(crate / cfg.get("requirements", {}).get("file", "intent.md")) or "(no intent.md)"
    if up in ("REGISTER", "TRUSTED"):
        return read(crate / cfg.get("register", {}).get("file", "trusted.md")) or "(no trusted.md)"
    if up == "RECEIPT":
        return read(crate / "receipt.md") or "(no receipt.md yet)"
    if item.lower().startswith("gate:"):
        name = item.split(":", 1)[1]
        for g in (gate_results(crate, cfg, stale=True) or {}).get("gates", []):
            if g.get("gate") == name:
                lines = [f"{name}: {g.get('status')} ({g.get('why', '')})", g.get("summary") or ""]
                lines += [f"- {f.get('severity')}: {f.get('location') or ''} {f.get('message')}"
                          for f in g.get("findings", [])]
                if g.get("output"):
                    lines += ["", "```", g["output"].rstrip(), "```"]
                return "\n".join(l for l in lines if l is not None)
        return f"No result for {name} yet: run the gates."
    if re.fullmatch(r"CR-\d+", up):
        p = crate / "change-requests" / f"{up}.md"
        if not p.exists():
            return f"No change request {up}."
        text = read(p)
        prop, _ = approvals.load_proposal(crate, up)
        if prop:
            text += "\n\n## Agent proposal (from the .proposal.json, not the .diff file)\n\n```diff\n" + \
                approvals.proposal_diff(crate, prop).rstrip("\n") + "\n```\n"
        return text
    if re.fullmatch(r"TCB-\d+", up):
        text = read(crate / cfg.get("register", {}).get("file", "trusted.md"))
        rng = approvals.section(text, up)
        return "\n".join(text.splitlines()[rng[0]:rng[1]]) if rng else f"No register entry {up}."
    text = read(crate / cfg.get("requirements", {}).get("file", "intent.md"))
    rng = approvals.section(text, item)
    if rng:
        return "\n".join(text.splitlines()[rng[0]:rng[1]])
    return f"Unknown item {item}: use a requirement ID, TCB-nn, CR-nnn, gate:NAME, R1, R2, R3, R7, intent, register or receipt."


def receipt(crate: pathlib.Path, root: pathlib.Path) -> dict:
    cli = gates.find_cli(root)
    if cli is None:
        return {"ok": False, "output": "open-pdd CLI not found (docs/cli.md section 1)"}
    proc = subprocess.run(cli + ["--config", os.path.relpath(crate, root), "receipt"], cwd=root,
                          capture_output=True, text=True)
    return {"ok": proc.returncode == 0, "output": (proc.stdout + proc.stderr).strip()}


def statusline(root: pathlib.Path) -> str:
    try:
        info = json.loads(sys.stdin.read() or "{}")
    except ValueError:
        info = {}
    cwd = pathlib.Path((info.get("workspace") or {}).get("current_dir") or info.get("cwd") or root)
    root = project_root(cwd)
    crates = find_crates(root)
    inside = [c for c in crates if cwd.resolve().is_relative_to(c.resolve())]
    crates = inside or crates
    if not crates:
        return ""
    if len(crates) > 1:
        st = [crate_status(c, root, with_receipt=False) for c in crates]
        waiting = sum(decisions_waiting(c) for c in st)
        blocked = sum(1 for c in st if c["stage"]["blocked"])
        return f"open-pdd: {len(st)} crates" + (f", {blocked} blocked" if blocked else "") + \
            (f", {waiting} decisions for a person" if waiting else "")
    return "open-pdd " + summary_line(crate_status(crates[0], root, with_receipt=False))


# ---------------------------------------------------------------- main

def main(argv: list[str]) -> int:
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__)
        return 0 if argv else 2
    cmd, rest = argv[0], argv[1:]
    as_json, in_full = "--json" in rest, "--all" in rest
    rest = [a for a in rest if a not in ("--json", "--all")]
    root = None
    if "--root" in rest:
        i = rest.index("--root")
        root = pathlib.Path(rest[i + 1]).resolve()
        del rest[i:i + 2]
    root = root or project_root(pathlib.Path.cwd())

    def crate_arg(s: str) -> pathlib.Path:
        # Paths in the status output are relative to the project root; accept those
        # as well as paths relative to where the panel was started.
        p = pathlib.Path(s)
        if not p.is_absolute():
            p = pathlib.Path.cwd() / p if (pathlib.Path.cwd() / p).is_dir() else root / p
        if not p.is_dir():
            raise SystemExit(f"{s} is not a directory: name the crate directory.")
        return p.resolve()

    if cmd == "crates":
        print(json.dumps([os.path.relpath(c, root) for c in find_crates(root)]))
    elif cmd == "status":
        crates = [crate_arg(c) for c in rest] or find_crates(root)
        st = status(root, crates)
        if not as_json and hasattr(sys.stdout, "reconfigure"):
            sys.stdout.reconfigure(errors="replace")  # a terminal without these marks shows ?
        print(json.dumps(st, indent=2) if as_json else text_status(st) if in_full else text_short(st))
    elif cmd == "run":
        if not rest:
            print("Usage: pdd_panel.py run CRATE [fast|all|GATE ...]")
            return 2
        res = run_gates(crate_arg(rest[0]), root, rest[1:])
        print(json.dumps(res, indent=2))
        return 1 if res.get("error") else 0
    elif cmd == "show":
        if len(rest) != 2:
            print("Usage: pdd_panel.py show CRATE ITEM")
            return 2
        print(show(crate_arg(rest[0]), root, rest[1]))
    elif cmd == "receipt":
        if len(rest) != 1:
            print("Usage: pdd_panel.py receipt CRATE")
            return 2
        res = receipt(crate_arg(rest[0]), root)
        print(json.dumps(res, indent=2) if as_json else res["output"])
        return 0 if res["ok"] else 1
    elif cmd == "statusline":
        print(statusline(root))
    else:
        print(f"unknown command {cmd}\n\n{__doc__}")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
