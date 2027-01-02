#!/usr/bin/env python3
"""Record and check review approvals that lock open-pdd artefacts.

Usage:
  pdd_approve.py approve <crate> --review R1|R2|R3|R7 --approver NAME --author NAME [--file F ...]
                         [--sign KEY [--signer PRINCIPAL]]
  pdd_approve.py tui     <crate> <target> [accept|reject] [key=value ...]
  pdd_approve.py status  <crate>
  pdd_approve.py verify  <crate> [--allow-simulated] [--require-code-review]

Add --simulated to `approve` to record a stand-in approval for a demo or a
test of the workflow (for example an agent driving an example end to end).
A simulated record is marked as such, locks files the same way, and is never
evidence: `verify` fails on it unless given --allow-simulated, and `status`
labels it SIMULATED.

`approve` is for people. It records, in <crate>/approvals.json, who approved
which files at which review, with each file's SHA-256. Recorded files are
locked: agent hooks refuse edits to them, and `verify` fails if any of them
has changed since its latest approval. Default files per review:

  R1  intent.md       (high-level requirements)
  R2  src/spec.rs     (formal spec: every file in `[sources] spec`) and
                      open-pdd.toml (contract bindings)
  R3  trusted.md      (trusted-boundary register)
  R7  every source and test file no prover checks (code review)

R7 is different: it records that a person read those files, with their hashes,
but does not lock them. They may change; then `verify` fails, because the
review no longer covers them, until R7 is recorded again. A file added later
counts as a change. Until there is an R7 record, `verify` says so as a note,
or fails with --require-code-review (use that for a release).

These review records sit beside the open-pdd CLI's own lock file
(pdd.lock, written by `open-pdd lock`, checked by the `spec-lock` gate; see
docs/cli.md). The CLI locks the approved set once, after R2 and R3; this
records who approved what at each review, and locks `intent.md` at R1 so
requirements cannot drift while they are formalised. After R3, the approver
also runs `open-pdd --config <crate> lock`.

`tui` is the same act, started by a person from inside a coding agent's TUI
with the human-only `/pdd-approve` command (docs/agents.md section 3). The
agent's own tools are refused it (guard hook, OpenCode permissions). Its
target is R1, R2, R3 or R7 (a review), ALL (R1, R2 and R3 in one act, for a
first approval under the generic profile), TCB-nn (sign off a trusted-register
entry), or CR-nnn with accept or reject (decide a change request; accepting
applies the agent's proposal, see pdd_change.py, records the approvals and
re-locks). `open-pdd review` (pdd_review.py) is the same act as
a guided session in a person's own terminal. This one works in two steps: without code=..., it records nothing and
prints what would be recorded and a confirmation code that is a hash of that
content; run again with code=<code> to record. Keys: code, author, approver
(default: git config user.name), note, sign (an SSH key; default
$PDD_SIGNING_KEY, or, where signing is required, git's SSH signing key), signer (default: git config
user.email). It always exits 0 and ends with a RESULT line, because the TUI
shows nothing of a failed shell block.

Signed approvals: with sign=KEY (or --sign), the record carries an SSH
signature (`ssh-keygen -Y sign`, namespace open-pdd-approval) over the whole
record. `verify` checks every signature against the allowed-signers file
`pdd/approvers` at the repository root. Signatures are required for a crate
whose open-pdd.toml sets a profile that requires them (do-278a, ed-109a,
ed-153, do-178c: SIGNED_PROFILES below), and for every crate when
pdd-agent.json sets "require_signed_approvals": true; then `verify` fails on
any unsigned approval, sign-off or decision. Use a key an agent cannot use
on its own, such as a FIDO2 security key (ed25519-sk), which needs a touch.

Independence: where the crate's profile is a standards profile (do-278a,
ed-109a, ed-153, do-178c: INDEPENDENT_PROFILES below), or pdd-agent.json sets
"require_independent_approvals": true, the approver must be someone other
than the author. Otherwise (the generic profile) a person may approve their
own work; the record is then marked "self_approved" and `verify` and `status`
report it.

Modes: pdd-agent.json sets "mode" to "human" (the default: everything above)
or "autonomous", where the agent records its own decisions with pdd_auto.py.
"autonomous_crates" (a list of crate paths or globs) makes only those crates
autonomous. Such records are marked "autonomous", name the agent and never a
person, and are reported by `verify` and `status`. In human mode `verify`
fails on any of them still in force, so switching back calls for a person's
review. A crate that needs independent or signed approvals is never
autonomous.

`verify` fails (exit 1) if any recorded file is missing or differs from its
approved hash, if an approval record names the same person as author and
approver where independence is required (or without marking it
self_approved where it is not), if the crate has moved past a review with no record of it, if a
file's latest approval was recorded at the wrong review (intent.md at R1,
src/spec.rs and open-pdd.toml at R2, trusted.md at R3), or if a signature is
missing where required or does not verify.

This is a convenience, not access control. A person (or an agent) with write
access to the repository can edit approvals.json; protect it with code owners
and branch protection, and keep approval records in the applicant's records
system. As a guard against accidents, `approve` refuses to run inside a
coding-agent session it can detect.
"""

import argparse
import contextlib
import datetime
import difflib
import fnmatch
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

DEFAULT_FILES = {"R1": ["intent.md"], "R2": ["src/spec.rs", "open-pdd.toml"], "R3": ["trusted.md"]}
# A review must be recorded once any artefact of a later stage exists.
REQUIRED_BY = {"R1": ["src/spec.rs"], "R2": ["trusted.md", "src/verified.rs"], "R3": ["src/verified.rs"]}
AGENT_ENV = ("CLAUDECODE", "OPENCODE", "OPENCODE_BIN_PATH", "AI_AGENT")
LOCK_NAME = "approvals.json"
NAMESPACE = "open-pdd-approval"
ALLOWED_SIGNERS = "pdd/approvers"
HERE = pathlib.Path(__file__).resolve().parent


def sha256(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load(crate: pathlib.Path) -> dict:
    if not crate.is_dir():
        # A mistyped crate path must not read as an unapproved (stage 1) crate.
        print(f"{crate} is not a directory: name the crate directory (the one holding intent.md).",
              file=sys.stderr)
        sys.exit(2)
    p = crate / LOCK_NAME
    if not p.exists():
        return {"approvals": []}
    return json.loads(p.read_text())


def write_safely(path: pathlib.Path, text: str) -> None:
    """Replace a file's content without following a link at its path.

    Writes a temporary file beside it and renames it into place, so a link
    planted at the destination is replaced, never written through.
    """
    path = pathlib.Path(path)
    if path.is_symlink():
        raise OSError(f"{path} is a symbolic link; refusing to write through it")
    if path.exists() and not path.is_file():
        raise OSError(f"{path} is not a regular file")
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            fh.write(text)
        if path.exists():
            os.chmod(tmp, path.stat().st_mode & 0o777)
        os.replace(tmp, path)
    except BaseException:
        if os.path.exists(tmp):
            os.unlink(tmp)
        raise


class ledger:
    """`with ledger(crate, writes, check) as data:` takes an exclusive lock on
    the crate directory, runs `check()` (which raises if anything confirmed
    has changed since), reads approvals.json and, on success, writes `writes`
    (crate-relative path to content) and the updated approvals.json as one
    unit: if any of those writes fails, every file is put back. Two decisions
    recorded at once therefore never lose one another's records."""

    def __init__(self, crate: pathlib.Path, writes: dict[str, str] | None = None, check=None):
        self.crate, self.writes, self.check = crate, dict(writes or {}), check

    def __enter__(self) -> dict:
        import fcntl
        self.fd = os.open(self.crate, os.O_RDONLY)
        fcntl.flock(self.fd, fcntl.LOCK_EX)
        try:
            if self.check:
                self.check()
            self.data = load(self.crate)
        except BaseException:
            fcntl.flock(self.fd, fcntl.LOCK_UN)
            os.close(self.fd)
            raise
        return self.data

    def __exit__(self, exc_type, exc, tb):
        import fcntl
        try:
            if exc_type is None:
                apply_files(self.crate, {**self.writes, LOCK_NAME: json.dumps(self.data, indent=2) + "\n"})
        finally:
            fcntl.flock(self.fd, fcntl.LOCK_UN)
            os.close(self.fd)
        return False


def norm(f: str) -> str:
    """One spelling per file: crate-relative, `/`-separated, no `./` or `a/../`."""
    return pathlib.PurePosixPath(os.path.normpath(f.replace("\\", "/"))).as_posix()


def locked_files(data: dict) -> dict[str, dict]:
    """Latest approval record for each locked file (equivalent spellings of a path count as one file)."""
    latest: dict[str, dict] = {}
    for rec in data.get("approvals", []):
        for f, h in rec.get("files", {}).items():
            latest[norm(f)] = {"sha256": h, "review": rec.get("review"), "approver": rec.get("approver"),
                               "date": rec.get("date"), "simulated": bool(rec.get("simulated")),
                               "via": rec.get("via", "shell"), "autonomous": bool(rec.get("autonomous"))}
    return latest


def cli_locked(crate: pathlib.Path) -> set[str]:
    """Files the open-pdd CLI's lock file (pdd.lock) lists, crate-relative."""
    p = crate / "pdd.lock"
    out = set()
    if p.exists():
        for line in p.read_text().splitlines():
            parts = line.split(None, 1)
            if len(parts) == 2 and not line.lstrip().startswith("#"):
                out.add(norm(parts[1].strip()))
    return out


def cli_lock_list(crate: pathlib.Path) -> set[str]:
    """What `[lock] files` in open-pdd.toml names: everything the lock covers."""
    return {norm(f) for f in crate_config(crate).get("lock", {}).get("files", [])}


def crate_config(crate: pathlib.Path) -> dict:
    import tomllib
    try:
        return tomllib.loads((crate / "open-pdd.toml").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def default_files(crate: pathlib.Path) -> dict[str, list[str]]:
    """The files each locking review covers. R2 covers every spec file the configuration names."""
    specs = crate_config(crate).get("sources", {}).get("spec")
    # A spec file outside the crate is locked by pdd.lock alone: reviews record files of this crate.
    specs = [norm(s) for s in specs if isinstance(s, str) and norm(s).split("/")[0] != ".."] \
        if isinstance(specs, list) else []
    return {**DEFAULT_FILES, "R2": [*(specs or ["src/spec.rs"]), "open-pdd.toml"]}


def owner_review(crate: pathlib.Path, f: str) -> str | None:
    return next((r for r, fs in default_files(crate).items() if f in fs), None)


CODE_REVIEW = "R7"
TITLES = {"R1": "requirements review", "R2": "spec review", "R3": "trust review", CODE_REVIEW: "code review"}


def title(review: str) -> str:
    """A review's name for people, with its short code."""
    return f"{TITLES[review]} ({review})"


LANGUAGE_EXTS = {"rust": (".rs",), "c": (".c", ".h")}


def code_review_files(crate: pathlib.Path) -> list[str]:
    """What R7 covers: every source that is not locked spec and not proved by
    Verus, and every test. The same rule as crates/open-pdd/src/receipt.rs
    (code_review_files); a test keeps them in step."""
    sys.path.insert(0, str(HERE))
    from pdd_spec import mask_comments
    cfg = crate_config(crate)
    backend = cfg.get("backend", {})
    exts = LANGUAGE_EXTS.get(backend.get("language", "rust"), (".rs",))
    verus = backend.get("prover", "verus") == "verus"
    sources = cfg.get("sources", {})
    specs = {norm(s) for s in sources.get("spec", ["src/spec.rs"])}

    def under(rel: str) -> list[pathlib.Path]:
        p = crate / rel
        return [p] if p.is_file() else sorted(x for x in p.rglob("*") if x.suffix in exts and x.is_file())

    out = set()
    for p in under(sources.get("src", "src")):
        rel = norm(os.path.relpath(p, crate))
        if rel in specs or verus and "verus!" in mask_comments(p.read_text(encoding="utf-8", errors="replace")):
            continue
        out.add(rel)
    for root in sources.get("tests", ["tests"]):
        out.update(norm(os.path.relpath(p, crate)) for p in under(root))
    return sorted(out)


def code_review_state(crate: pathlib.Path, data: dict | None = None) -> dict:
    """The latest R7 record against the files as they are: state is
    `none` (nothing to review), `not recorded`, `current` or `out of date`."""
    data = load(crate) if data is None else data
    now = {f: sha256(crate / f) for f in code_review_files(crate)}
    rec = next(iter(reversed(data.get("code_reviews", []))), None)
    if rec is None:
        return {"state": "not recorded" if now else "none", "files": sorted(now), "changed": [], "record": None}
    then = rec.get("files", {})
    changed = sorted(f for f in now.keys() | then.keys() if now.get(f) != then.get(f))
    return {"state": "out of date" if changed else "current", "files": sorted(now), "changed": changed,
            "record": rec}


def project_root(crate: pathlib.Path) -> pathlib.Path:
    try:
        out = subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=crate, capture_output=True,
                             text=True, check=True)
        return pathlib.Path(out.stdout.strip())
    except (subprocess.CalledProcessError, FileNotFoundError):
        return pathlib.Path.cwd()


def git_config(crate: pathlib.Path, key: str) -> str:
    try:
        return subprocess.run(["git", "config", "--get", key], cwd=crate, capture_output=True,
                              text=True).stdout.strip()
    except FileNotFoundError:
        return ""


# ---------------------------------------------------------------- identity

EMAIL = re.compile(r"[^\s<>@]+@[^\s<>@]+\.[^\s<>@]+")


def parse_person(s: str) -> tuple[str, str | None]:
    """'Name <email>', a bare email, or a bare name -> (name, email or None)."""
    s = (s or "").strip()
    m = re.fullmatch(r"(.*?)\s*<\s*([^<>]+?)\s*>", s)
    if m and EMAIL.fullmatch(m.group(2)):
        return m.group(1).strip(), m.group(2).lower()
    if EMAIL.fullmatch(s):
        return "", s.lower()
    return s, None


def _tokens(name: str, email: str | None) -> list[set[str]]:
    sets = []
    words = {w for w in re.split(r"[^0-9a-z]+", name.lower()) if w}
    if words:
        sets.append(words)
    if email:
        local = {w for w in re.split(r"[^0-9a-z]+", email.split("@")[0]) if w}
        if local:
            sets.append(local)
    return sets


def same_person(a: tuple[str, str | None], b: tuple[str, str | None]) -> bool:
    """True if two identities may be the same person.

    Emails decide when both are known and differ only if the names do not
    also overlap. Names (and the local part of an email) count as the same
    person when one's words are all among the other's, so "Taylor" matches
    "Taylor Elley" and "taylor.elley@example.org". Erring towards "same" is
    the safe side: a false match only means naming the person more fully.
    """
    if a[1] and b[1] and a[1] == b[1]:
        return True
    for x in _tokens(*a):
        for y in _tokens(*b):
            if x <= y or y <= x:
                return True
    return False


def record_people(rec: dict) -> tuple[tuple[str, str | None], tuple[str, str | None]]:
    appr = (str(rec.get("approver", "")), rec.get("approver_email") or rec.get("signer"))
    auth = (str(rec.get("author", "")), rec.get("author_email"))
    return appr, auth


# ---------------------------------------------------------------- signatures

class ConfigError(Exception):
    pass


def profile_of(toml_text: str) -> str | None:
    import tomllib
    try:
        project = tomllib.loads(toml_text).get("project", {})
    except tomllib.TOMLDecodeError:
        return None
    return project.get("profile") if isinstance(project, dict) else None


# Profiles whose data sets signed_approvals = true
# (crates/open-pdd/profiles/*.toml). A test keeps this list and the profile
# files in step.
SIGNED_PROFILES = ("do-278a", "ed-109a", "ed-153", "do-178c")


def agent_config(crate: pathlib.Path) -> dict:
    p = project_root(crate) / "pdd-agent.json"
    if not p.exists():
        return {}
    try:
        conf = json.loads(p.read_text())
    except ValueError as exc:
        raise ConfigError(f"pdd-agent.json is not valid JSON ({exc})")
    if not isinstance(conf, dict):
        raise ConfigError("pdd-agent.json must hold a JSON object")
    return conf


def signatures_required(crate: pathlib.Path, proposed_config: str | None = None) -> str | None:
    """Why this crate needs signed approvals, or None. With proposed_config,
    the configuration a pending change would install counts as well."""
    cfg = crate / "open-pdd.toml"
    current = profile_of(cfg.read_text()) if cfg.exists() else None
    if current in SIGNED_PROFILES:
        return f'the crate\'s profile is "{current}"'
    proposed = profile_of(proposed_config) if proposed_config is not None else None
    if proposed in SIGNED_PROFILES:
        return f'the proposed open-pdd.toml sets profile "{proposed}"'
    if agent_config(crate).get("require_signed_approvals") is True:
        return "pdd-agent.json sets require_signed_approvals"
    return None


# Profiles whose reviews must be independent (the approver is not the author).
# Every regulated profile lists independent reviews at each level
# (crates/open-pdd/profiles/*.toml, independent_reviews); a test keeps this
# list and the profile files in step. Under the generic profile a person may
# approve their own work: the record is marked self_approved and `verify` and
# `status` say so.
INDEPENDENT_PROFILES = SIGNED_PROFILES


def independence_required(crate: pathlib.Path, proposed_config: str | None = None) -> str | None:
    """Why approvals for this crate must come from someone other than the
    author, or None. With proposed_config, a pending configuration counts too."""
    cfg = crate / "open-pdd.toml"
    current = profile_of(cfg.read_text()) if cfg.exists() else None
    if current in INDEPENDENT_PROFILES:
        return f'the crate\'s profile is "{current}"'
    proposed = profile_of(proposed_config) if proposed_config is not None else None
    if proposed in INDEPENDENT_PROFILES:
        return f'the proposed open-pdd.toml sets profile "{proposed}"'
    if agent_config(crate).get("require_independent_approvals") is True:
        return "pdd-agent.json sets require_independent_approvals"
    return None


MODES = ("human", "autonomous")


def human_mode_reason(crate: pathlib.Path, proposed_config: str | None = None) -> str | None:
    """Why a person must decide for this crate, or None in autonomous mode."""
    conf = agent_config(crate)
    mode, crates = conf.get("mode", "human"), conf.get("autonomous_crates", [])
    if mode not in MODES:
        raise ConfigError(f'pdd-agent.json "mode" must be one of {", ".join(MODES)}, not {mode!r}')
    if not isinstance(crates, list) or not all(isinstance(c, str) for c in crates):
        raise ConfigError('pdd-agent.json "autonomous_crates" must be a list of crate paths')
    if mode != "autonomous":
        try:
            rel = crate.resolve().relative_to(project_root(crate).resolve()).as_posix()
        except ValueError:
            rel = None
        if rel is None or not any(fnmatch.fnmatchcase(rel, norm(c)) for c in crates):
            return "pdd-agent.json does not set autonomous mode for this crate"
    for need in (independence_required(crate, proposed_config), signatures_required(crate, proposed_config)):
        if need:
            return f"{need}, which needs a person's approval"
    return None


def payload(rec: dict) -> bytes:
    """The signed bytes: the whole record except its signature, in one canonical form."""
    body = {k: v for k, v in rec.items() if k != "signature"}
    return json.dumps(body, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def signing_key(crate: pathlib.Path, given: str | None, required: bool) -> str | None:
    """The SSH key to sign with: the one given, else $PDD_SIGNING_KEY, else
    (only where signing is required) git's SSH commit-signing key."""
    if given:
        return given
    if os.environ.get("PDD_SIGNING_KEY"):
        return os.environ["PDD_SIGNING_KEY"]
    if required and git_config(crate, "gpg.format") == "ssh":
        return git_config(crate, "user.signingkey") or None
    return None


def sign(rec: dict, key: str, principal: str) -> None:
    """Add an SSH signature over the record. Raises RuntimeError on failure."""
    if not shutil.which("ssh-keygen"):
        raise RuntimeError("ssh-keygen is not installed")
    rec["signer"] = principal
    with tempfile.TemporaryDirectory() as d:
        keyfile = key
        if key.startswith("key::"):  # git's literal-key form: the private key is in ssh-agent
            keyfile = os.path.join(d, "key.pub")
            pathlib.Path(keyfile).write_text(key[5:] + "\n")
        keyfile = os.path.expanduser(keyfile)
        msg = os.path.join(d, "record")
        pathlib.Path(msg).write_bytes(payload(rec))
        print(f"Signing with {key} (touch your security key now if it asks).", file=sys.stderr)
        proc = subprocess.run(["ssh-keygen", "-Y", "sign", "-q", "-f", keyfile, "-n", NAMESPACE, msg],
                              capture_output=True, text=True, timeout=120)
        if proc.returncode != 0:
            raise RuntimeError(f"ssh-keygen could not sign: {(proc.stderr or proc.stdout).strip()}")
        rec["signature"] = pathlib.Path(msg + ".sig").read_text()


def signer_matches(signer: str | None, rec: dict) -> bool:
    """A signed record's signer principal is its approver's email."""
    email = rec.get("approver_email")
    return bool(signer and email and signer.strip().lower() == email.strip().lower())


def verify_signature(rec: dict, allowed: pathlib.Path) -> str | None:
    """None if the record's signature verifies, else why not."""
    if not shutil.which("ssh-keygen"):
        return "ssh-keygen is not installed, so the signature cannot be checked"
    if not allowed.is_file():
        return f"no allowed-signers file at {ALLOWED_SIGNERS}"
    principal = rec.get("signer")
    if not principal:
        return "signed record names no signer"
    with tempfile.TemporaryDirectory() as d:
        sig = os.path.join(d, "record.sig")
        pathlib.Path(sig).write_text(rec["signature"])
        proc = subprocess.run(["ssh-keygen", "-Y", "verify", "-f", str(allowed), "-I", principal,
                               "-n", NAMESPACE, "-s", sig], input=payload(rec), capture_output=True)
    if proc.returncode != 0:
        return f"signature by {principal} does not verify against {ALLOWED_SIGNERS}"
    return None


def evidence_records(data: dict) -> list[tuple[str, dict]]:
    out = []
    for rec in data.get("approvals", []):
        out.append((f"{rec.get('review')} approval by {rec.get('approver')} on {rec.get('date')}", rec))
    for rec in data.get("signoffs", []):
        out.append((f"{rec.get('entry')} sign-off by {rec.get('approver')} on {rec.get('date')}", rec))
    for rec in data.get("code_reviews", []):
        out.append((f"R7 code review by {rec.get('approver')} on {rec.get('date')}", rec))
    for rec in data.get("decisions", []):
        out.append((f"{rec.get('change_request')} decision by {rec.get('approver')} on {rec.get('date')}", rec))
    return out


# ---------------------------------------------------------------- approve (from a person's shell)

def check_files(crate: pathlib.Path, review: str, files: list[str]) -> tuple[dict[str, str], str | None]:
    for f in files:
        if pathlib.PurePosixPath(f).is_absolute() or f.split("/")[0] == "..":
            return {}, f"{f} is not inside the crate; give a path relative to {crate}."
    for f in files:
        owner = owner_review(crate, f)
        if owner and owner != review:
            return {}, f"{f} is approved at review {owner}, not {review}."
    hashes = {}
    for f in files:
        p = crate / f
        try:
            p.resolve().relative_to(crate.resolve())
        except ValueError:
            return {}, f"{f} resolves outside the crate (through a symlink)."
        if not p.is_file():
            return {}, f"{p} does not exist."
        hashes[f] = sha256(p)
    return hashes, None


INDEPENDENCE = ("the approver and the author (the person who directed the agent) look like the same person; "
                "the approver must be someone else.")


def independence_text(why: str) -> str:
    return f"{INDEPENDENCE[:-1]} because {why}."


def people_problem(approver: tuple[str, str | None], author: tuple[str, str | None],
                   independent: str | None = "independence is required") -> str | None:
    """Why these two cannot be approver and author of a real approval, or None.
    `independent` is why the approver must differ from the author (see
    independence_required), or None when self-approval is allowed."""
    if not approver[1]:
        return ("no approver email: set git config user.email, or give the approver as \"Name <email>\". "
                "People are identified by email, not by name alone.")
    if not author[1]:
        return ("give the author (the person who directed the agent) with their email, as \"Name <email>\". "
                "People are identified by email, not by name alone.")
    if independent and same_person(approver, author):
        return independence_text(independent)
    return None


def self_approval(approver: tuple[str, str | None], author: tuple[str, str | None]) -> dict:
    """The marker for a record whose approver is its author (allowed only
    where independence is not required)."""
    return {"self_approved": True} if same_person(approver, author) else {}


def record_marker(who: dict, author: tuple[str, str | None]) -> dict:
    """How a record says who decided: the agent itself, or a person who is its author."""
    return {"autonomous": True} if who.get("agent") else self_approval(who["person"], author)


def person_fields(role: str, who: tuple[str, str | None]) -> dict:
    out = {role: who[0] or who[1] or ""}
    if who[1]:
        out[f"{role}_email"] = who[1]
    return out


def new_record(review: str, approver: tuple, author: tuple, hashes: dict[str, str], **extra) -> dict:
    rec = {"review": review, **person_fields("approver", approver), **person_fields("author", author),
           "date": datetime.date.today().isoformat(), "files": hashes}
    rec.update({k: v for k, v in extra.items() if v is not None})
    return rec


def run_lock(crate_arg: str) -> int:
    sys.path.insert(0, str(HERE))
    from pdd_gates import find_cli, repo_root
    cli = find_cli(repo_root())
    if cli is None:
        print("open-pdd CLI not found; run `open-pdd --config <crate> lock` yourself.", file=sys.stderr)
        return 1
    return subprocess.run(cli + ["--config", crate_arg, "lock"]).returncode


def review_scope(crate: pathlib.Path, review: str) -> list[str]:
    return code_review_files(crate) if review == CODE_REVIEW else default_files(crate)[review]


def record_list(review: str) -> str:
    """Where approvals.json keeps a review. R7 is apart: its files are not locked."""
    return "code_reviews" if review == CODE_REVIEW else "approvals"


def cmd_approve(args) -> int:
    agent_vars = [v for v in AGENT_ENV if os.environ.get(v)]
    if agent_vars and not args.simulated:
        print(f"Refusing: this looks like a coding-agent session ({', '.join(agent_vars)} set). "
              "Approvals are recorded by people, from their own shell, or with /pdd-approve typed in the "
              "agent's TUI.", file=sys.stderr)
        return 2
    crate = pathlib.Path(args.crate)
    if not crate.is_dir():
        print(f"Refusing: {crate} is not a directory.", file=sys.stderr)
        return 2
    approver, author = parse_person(args.approver), parse_person(args.author)
    if not args.simulated:
        approver = (approver[0], approver[1] or git_config(crate, "user.email").lower() or None)
        try:
            indep = independence_required(crate)
        except ConfigError as exc:
            print(f"Refusing: {exc}", file=sys.stderr)
            return 2
        problem = people_problem(approver, author, indep)
        if problem:
            print(f"Refusing: {problem}", file=sys.stderr)
            return 2
    elif same_person(approver, author):
        print(f"Refusing: {INDEPENDENCE}", file=sys.stderr)
        return 2
    if args.review == "R1":
        problem = open_questions_problem(crate)
        if problem:
            print(f"Refusing: {problem}", file=sys.stderr)
            return 2
    files = list(dict.fromkeys(norm(f) for f in (args.file or review_scope(crate, args.review))))
    if args.review == CODE_REVIEW and (args.file or not files):
        print("Refusing: R7 covers every source and test file no prover checks"
              + ("; leave out --file." if args.file else ", and there are none."), file=sys.stderr)
        return 2
    hashes, problem = check_files(crate, args.review, files)
    if problem:
        print(f"Refusing: {problem}", file=sys.stderr)
        return 2
    record = new_record(args.review, approver, author, hashes, via="shell",
                        **(self_approval(approver, author) if not args.simulated else {}))
    if args.simulated:
        record["simulated"] = True
        record["note"] = "Stand-in approval for a demo or workflow test. Not a review and not evidence."
    need = signatures_required(crate)
    key = signing_key(crate, args.sign, bool(need)) if not args.simulated else None
    if need and not key and not args.simulated:
        print(f"Refusing: approvals for this crate must be signed ({need}); pass --sign KEY.", file=sys.stderr)
        return 2
    if key:
        if not signer_matches(args.signer or approver[1], record):
            print("Refusing: the signer must be the approver: sign with your own key, as the approver named.",
                  file=sys.stderr)
            return 2
        try:
            sign(record, key, args.signer or approver[1])
        except (RuntimeError, subprocess.TimeoutExpired) as exc:
            print(f"Refusing: {exc}", file=sys.stderr)
            return 2
        why = verify_signature(record, project_root(crate) / ALLOWED_SIGNERS)
        if why:
            print(f"Refusing: the signature would not pass the approvals check ({why}).", file=sys.stderr)
            return 2
    def unchanged() -> None:
        for f, h in record["files"].items():
            if sha256(crate / f) != h:
                raise Refuse(f"{f} changed while the approval was being recorded; nothing recorded.")

    try:
        with ledger(crate, check=unchanged) as data:
            data.setdefault(record_list(args.review), []).append(record)
    except Refuse as exc:
        print(f"Refusing: {exc}", file=sys.stderr)
        return 2
    kind = "SIMULATED approval" if args.simulated else ("signed approval" if key else "approval")
    print(f"Recorded {args.review} {kind} by {record['approver']}; "
          f"{'reviewed' if args.review == CODE_REVIEW else 'locked'}: {', '.join(files)}")
    if args.lock:
        return run_lock(args.crate)
    if args.review == "R3":
        print(f"Next, as approver: open-pdd --config {args.crate} lock  (or re-run with --lock)")
    return 0


# ---------------------------------------------------------------- tui (/pdd-approve, typed by a person)

class Refuse(Exception):
    pass


# An explicit marker: `Answered:` (or **Answered:**, Resolved:, Withdrawn:), not the word alone.
ANSWERED = re.compile(r"\b(answered|resolved|withdrawn)(\*\*)?\s*:\s*(\*\*)?\s*[^\s*]", re.I)


def open_questions(crate: pathlib.Path, text: str | None = None) -> list[str]:
    """Unanswered items in intent.md's "Open questions" section.

    A question counts as answered once its item says `Answered:` (or
    `Resolved:` or `Withdrawn:`) with the answer, which is also folded into
    the requirements. "None." means there are none.
    """
    if text is None:
        p = crate / "intent.md"
        if not p.exists():
            return []
        text = p.read_text()
    text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
    lines = text.splitlines()
    start = next((i for i, l in enumerate(lines) if re.match(r"#+\s.*open questions", l.strip(), re.I)), None)
    if start is None:
        return []
    level = len(lines[start].strip()) - len(lines[start].strip().lstrip("#"))
    items, cur = [], None
    for l in lines[start + 1:]:
        m = re.match(r"(#+)\s", l.strip())
        if m and len(m.group(1)) <= level:
            break
        if re.match(r"\s{0,3}(\d+[.)]|[-*+])\s+\S", l):
            cur = [l.strip()]
            items.append(cur)
        elif cur is not None and l.strip():
            cur.append(l.strip())
        elif not l.strip():
            cur = None
    out = []
    for it in items:
        body = " ".join(it)
        if not ANSWERED.search(body):
            out.append(body)
    return out


def open_questions_problem(crate: pathlib.Path, text: str | None = None) -> str | None:
    qs = open_questions(crate, text)
    if not qs:
        return None
    first = qs[0] if len(qs[0]) <= 120 else qs[0][:117] + "..."
    return (f"intent.md still has {len(qs)} open question(s) in its Open questions section (first: {first}). "
            "Answer each one, fold the answer into the requirements and mark the item `Answered:`, or remove "
            "it, before R1.")


PANEL_VIA = ("panel:claude-code", "panel:opencode")


def via_label() -> str:
    # The TUI panels (docs/agents.md section 3.4) run this tool as a child
    # process without the agent's environment, so they name themselves. Like
    # every `via`, this is self-declared, not proof of who pressed.
    if os.environ.get("PDD_APPROVE_VIA") in PANEL_VIA:
        return os.environ["PDD_APPROVE_VIA"]
    if os.environ.get("CLAUDECODE"):
        return "tui:claude-code"
    if os.environ.get("OPENCODE") or os.environ.get("OPENCODE_BIN_PATH"):
        return "tui:opencode"
    if os.environ.get("AI_AGENT"):
        return f"tui:{os.environ['AI_AGENT']}"
    return "shell"


def show(person: tuple[str, str | None]) -> str:
    name, email = person
    return f"{name} <{email}>" if name and email else (name or email or "")


def code_of(*parts) -> str:
    h = hashlib.sha256()
    for p in parts:
        h.update(p if isinstance(p, bytes) else str(p).encode())
        h.update(b"\0")
    return h.hexdigest()[:10]


def section(text: str, heading_id: str) -> tuple[int, int] | None:
    """Line range [start, end) of the `### <id>` section of a markdown file."""
    lines = text.splitlines()
    start = next((i for i, l in enumerate(lines) if re.match(rf"#+\s+{re.escape(heading_id)}\b", l.strip())), None)
    if start is None:
        return None
    level = len(lines[start].strip()) - len(lines[start].strip().lstrip("#"))
    end = len(lines)
    for i in range(start + 1, len(lines)):
        m = re.match(r"(#+)\s", lines[i].strip())
        if m and len(m.group(1)) <= level:
            end = i
            break
    return start, end


def cr_status(text: str) -> str:
    m = re.search(r"^[-*]\s*\*\*Status:\*\*\s*(.*)$", text, re.M)
    return m.group(1).strip() if m else ""


def fill_decision(text: str, decision: str, approver: str, date: str, notes: str) -> str:
    """Set the CR's status and fill its decision table (first empty row, else a new row)."""
    text = re.sub(r"^([-*]\s*\*\*Status:\*\*).*$", lambda m: f"{m.group(1)} {decision.lower()}", text,
                  count=1, flags=re.M)
    row = f"| {decision} | {approver} | {date} | {notes} |"
    lines = text.splitlines()
    head = next((i for i, l in enumerate(lines) if re.match(r"#+\s.*\bdecision", l.strip(), re.I)), None)
    if head is None:
        return (text.rstrip("\n") + "\n\n## Decision (people only)\n\n| Decision | By | Date | Notes |\n"
                f"|---|---|---|---|\n{row}\n")
    end = next((i for i in range(head + 1, len(lines)) if re.match(r"#+\s", lines[i].strip())), len(lines))
    rows = [i for i in range(head + 1, end) if lines[i].strip().startswith("|")]
    empty = next((i for i in rows if re.fullmatch(r"\|(\s*\|)+", lines[i].strip())), None)
    if empty is not None:
        lines[empty] = row
    elif rows:
        lines.insert(rows[-1] + 1, row)
    else:
        lines[end:end] = ["", "| Decision | By | Date | Notes |", "|---|---|---|---|", row, ""]
    return "\n".join(lines) + "\n"


def confirmation_code(crate: pathlib.Path, basis: list, who: dict, opts: dict) -> str:
    """Covers what was shown and everything that will be recorded with it."""
    key = who["key"]
    return code_of(str(crate.resolve()), *basis, who["approver"], opts.get("note", ""), key or "",
                   who["signer"] if key else "")


def remember_author(crate: pathlib.Path, author: str) -> None:
    """Keep the author for this clone's next approval. It is shown again before
    anything is recorded, and the confirmation code covers it."""
    with contextlib.suppress(OSError):
        subprocess.run(["git", "config", "--local", "pdd.author", author], cwd=crate, capture_output=True)


def unified(path: str, old: str, new: str) -> str:
    return "".join(difflib.unified_diff(old.splitlines(keepends=True), new.splitlines(keepends=True),
                                        f"a/{path}", f"b/{path}"))


def proposal_diff(crate: pathlib.Path, prop: dict) -> str:
    out = []
    for f, entry in sorted(prop.get("files", {}).items()):
        p = crate / f
        old = p.read_text() if p.exists() else ""
        d = unified(f, old, entry["content"])
        out.append(d if d.endswith("\n") or not d else d + "\n")
    return "".join(out)


def load_proposal(crate: pathlib.Path, cr: str) -> tuple[dict | None, bytes]:
    p = crate / "change-requests" / f"{cr}.proposal.json"
    if not p.exists():
        return None, b""
    raw = p.read_bytes()
    try:
        prop = json.loads(raw)
    except ValueError as exc:
        raise Refuse(f"{p.name} is not valid JSON ({exc}).")
    if not isinstance(prop, dict) or not isinstance(prop.get("files"), dict):
        raise Refuse(f"{p.name} is not a proposal record.")
    for f, e in prop["files"].items():
        nf = norm(f)
        if pathlib.PurePosixPath(nf).is_absolute() or nf.split("/")[0] == ".." or nf != f:
            raise Refuse(f"{p.name} names {f}, which is not a plain path inside the crate.")
        if not isinstance(e, dict) or not isinstance(e.get("content"), str) or "base_sha256" not in e:
            raise Refuse(f"{p.name}: the entry for {f} is malformed.")
        target = (crate / f)
        try:
            target.resolve().relative_to(crate.resolve())
        except ValueError:
            raise Refuse(f"{p.name}: {f} resolves outside the crate.")
        if f in (LOCK_NAME, "pdd.lock") or f.endswith("/" + LOCK_NAME):
            raise Refuse(f"{p.name} proposes a change to {f}; review records and the lock file are only "
                         "written by the approval tools.")
    return prop, raw


def signoffs_added(old: str, new: str) -> set[str]:
    sys.path.insert(0, str(HERE.parent / "hooks"))
    from pdd_guard import signoff_lines
    return signoff_lines(new) - signoff_lines(old)


SIGNOFF_LINE = re.compile(r"^\s*[-*]\s*\*\*Sign-?off:?\*\*", re.I)


def entry_body(text: str, entry: str) -> tuple[str, str] | None:
    """(the entry's text without its sign-off line, the sign-off value) or None."""
    rng = section(text, entry)
    if rng is None:
        return None
    lines = text.splitlines()[rng[0]:rng[1]]
    signoff = next((l for l in lines if SIGNOFF_LINE.match(l)), "")
    value = re.sub(r"^\s*[-*]\s*\*\*Sign-?off:?\*\*:?", "", signoff, flags=re.I).strip()
    body = "\n".join(l for l in lines if not SIGNOFF_LINE.match(l)).strip()
    return body, value


def entry_hash(body: str) -> str:
    return hashlib.sha256(re.sub(r"\s+", " ", body).strip().encode()).hexdigest()


def unsigned_changed_entries(old: str, new: str) -> list[str]:
    """Register entries that are new or changed in `new` and are not signed off there."""
    out = []
    for entry in sorted(set(re.findall(r"^\s*#+\s*(TCB-\d+)\b", new, re.M))):
        a, b = entry_body(old, entry), entry_body(new, entry)
        if b is None or b[1].replace("_pending_", "").strip():
            continue
        if a is None or entry_hash(a[0]) != entry_hash(b[0]) or a[1].replace("_pending_", "").strip():
            out.append(entry)
    return out


def fill_signoff(text: str, entry: str, value: str) -> str:
    """`text` with `entry`'s sign-off line set to `value`."""
    start, end = section(text, entry)
    lines = text.splitlines()
    idx = next(i for i in range(start, end) if SIGNOFF_LINE.match(lines[i]))
    indent = lines[idx][:len(lines[idx]) - len(lines[idx].lstrip())]
    lines[idx] = f"{indent}- **Sign-off:** {value}"
    return "\n".join(lines) + ("\n" if text.endswith("\n") else "")


def signed_entries_changed(old: str, new: str) -> list[str]:
    """Register entries that carry a filled-in sign-off which was not given for
    them as they now stand: the entry's text changed, or it was renamed or
    added with a sign-off copied from elsewhere."""
    out = []
    for entry in sorted(set(re.findall(r"^\s*#+\s*(TCB-\d+)\b", new, re.M))):
        a, b = entry_body(old, entry), entry_body(new, entry)
        # A filled-in sign-off belongs to the entry it was given for: it stays
        # only on that entry, under the same heading, with the same text.
        if b and b[1].replace("_pending_", "").strip() and (
                a is None or entry_hash(a[0]) != entry_hash(b[0]) or a[1] != b[1]):
            out.append(entry)
    return out


def lock_drift(crate: pathlib.Path, exclude: set[str]) -> list[str]:
    """Files in pdd.lock, other than `exclude`, whose content no longer
    matches their locked hash. Re-locking would approve them silently."""
    p = crate / "pdd.lock"
    out = []
    if not p.exists():
        return out
    for line in p.read_text().splitlines():
        parts = line.split(None, 1)
        if len(parts) != 2 or line.lstrip().startswith("#"):
            continue
        f = norm(parts[1].strip())
        if f in exclude:
            continue
        t = crate / f
        if (sha256(t) if t.is_file() else None) != parts[0]:
            out.append(f)
    return out


def drift_problem(crate: pathlib.Path, exclude: set[str]) -> str | None:
    drift = lock_drift(crate, exclude)
    if not drift:
        return None
    return (f"{', '.join(drift)} no longer match pdd.lock and are not part of this decision; re-locking would "
            "approve them without review. Settle those first (a change request, or restore them).")


def review_files(crate: pathlib.Path, latest: dict[str, dict], review: str) -> list[str]:
    """The files a review covers: its own, and any other file that only an agent
    approved under it (a change to a file that just pdd.lock lists)."""
    own = default_files(crate)[review]
    return own + sorted(f for f, r in latest.items() if r["review"] == review and r["autonomous"] and f not in own)


def tui_code_review(crate: pathlib.Path, opts: dict, who: dict):
    """R7: a person has read the files no prover checks. Recorded against their hashes; nothing is locked."""
    st = code_review_state(crate)
    if not st["files"]:
        raise Refuse("there is no source or test file for R7: a prover checks them all, or none exists yet.")
    author = parse_person(opts.get("author", ""))
    problem = None if who.get("agent") else people_problem(who["person"], author, independence_required(crate))
    if problem:
        raise Refuse(problem)
    hashes, problem = check_files(crate, CODE_REVIEW, st["files"])
    if problem:
        raise Refuse(problem)
    rec0 = st["record"]
    takes_over = rec0 and (rec0.get("simulated") or rec0.get("autonomous") and not who.get("agent"))
    if st["state"] == "current" and not takes_over and not opts.get("again"):
        raise Refuse("R7 is already recorded for these files as they are. To record a repeat review, add the word again.")
    lines = [f"Code review (R7) of {crate}: you have read these files line by line. No prover checks them.", ""]
    for f, h in hashes.items():
        n = len((crate / f).read_text(encoding="utf-8", errors="replace").splitlines())
        state = ("" if rec0 is None else "  (changed or new since the last R7)" if f in st["changed"]
                 else "  (unchanged since the last R7)")
        lines.append(f"  {f}  {n} lines  sha256 {h}{state}")
    gone = [f for f in st["changed"] if f not in hashes]
    if gone:
        lines.append(f"  no longer there or no longer covered: {', '.join(gone)}")
    lines += ["", f"Reviewer: {who['approver']}    Author: {show(author)}",
              "These files are not locked. If one changes, or one is added, the review is out of date."]

    def unchanged() -> None:
        if {f: sha256(crate / f) for f in code_review_files(crate)} != hashes:
            raise Refuse("the files under review changed after the code was confirmed; nothing recorded.")

    def apply(code: str) -> list[str]:
        unchanged()
        rec = new_record(CODE_REVIEW, who["person"], author, hashes, via=who["via"], code=code,
                         note=opts.get("note"), **record_marker(who, author))
        sign_or_refuse(crate, rec, who)
        with ledger(crate, check=unchanged) as d:
            d.setdefault("code_reviews", []).append(rec)
        return [f"Recorded code review R7 by {who['approver']}{' (signed)' if 'signature' in rec else ''} of "
                f"{len(hashes)} file(s)."]
    return lines, [CODE_REVIEW, json.dumps(hashes, sort_keys=True), show(author)], apply


def tui_all(crate: pathlib.Path, opts: dict, who: dict):
    """R1, R2 and R3 in one act, for the first approval of a small crate under the generic profile."""
    need = independence_required(crate) or signatures_required(crate)
    if need:
        raise Refuse(f"ALL is for the generic profile; here each review is separate ({need}).")
    data = load(crate)
    # `open-pdd lock` on its own records hashes but no review. ALL may add the
    # review while every locked file is still as it was locked.
    drift = drift_problem(crate, set())
    if drift:
        raise Refuse(drift)
    if data["approvals"]:
        raise Refuse("ALL is only for the first approval. Files are already approved here: change them "
                     "through a change request, or approve one review at a time.")
    missing = [f for fs in default_files(crate).values() for f in fs if not (crate / f).is_file()]
    if missing:
        raise Refuse(f"{', '.join(missing)} missing; ALL approves the requirements, spec and register together.")
    parts = [tui_review(crate, r, opts, who) for r in DEFAULT_FILES]
    lines = [f"Reviews R1, R2 and R3 of {crate} in one act: the requirements (R1), the formal spec and its contracts (R2), "
             "and what is trusted without proof (R3).", ""]
    for p in parts:
        lines += [*p[0][:-3], ""]
    lines += [parts[0][0][-2], "Then: lock the files with open-pdd lock"]
    return lines, [x for p in parts for x in p[1]], lambda code: [x for p in parts for x in p[2](code)]


def tui_review(crate: pathlib.Path, review: str, opts: dict, who: dict):
    data = load(crate)
    latest = locked_files(data)
    files = [f for f in review_files(crate, latest, review) if (crate / f).exists()]
    if not files:
        raise Refuse(f"none of the {review} files ({', '.join(default_files(crate)[review])}) exist yet.")
    author = parse_person(opts.get("author", ""))
    problem = None if who.get("agent") else people_problem(who["person"], author, independence_required(crate))
    if problem:
        raise Refuse(problem)
    if review == "R1":
        problem = open_questions_problem(crate)
        if problem:
            raise Refuse(problem)
    hashes, problem = check_files(crate, review, files)
    if problem:
        raise Refuse(problem)
    lines = [f"{title(review).capitalize().replace('(r', '(R')} of {crate}: approve these files as they are now.", ""]
    changed = []
    for f, h in hashes.items():
        prev = latest.get(f)
        if prev is None:
            state = "not approved before"
        elif prev["sha256"] != h:
            state = f"CHANGED since its {prev['review']} approval on {prev['date']}"
        elif prev["simulated"]:
            state = f"approved only by a SIMULATED record on {prev['date']}, which is not evidence"
        elif prev["autonomous"] and not who.get("agent"):
            state = f"approved only by an agent on {prev['date']}; no person has reviewed it"
        else:
            state = f"unchanged since its {prev['review']} approval on {prev['date']}"
        if prev is None or prev["sha256"] != h or prev["simulated"] or (
                prev["autonomous"] and not who.get("agent")):
            changed.append(f)
        lines.append(f"  {f}  sha256 {h}  ({state})")
    if not changed and not opts.get("again"):
        raise Refuse(f"every {review} file is already approved as it is. To record a repeat review of the same "
                     f"files (for example {review} again after an accepted change elsewhere), add the word again.")
    if not changed:
        lines.append(f"  (a repeat {review} review of unchanged files)")
    relock = review == "R3" or (crate / "pdd.lock").exists()
    if relock:
        problem = drift_problem(crate, set(hashes))
        if problem:
            raise Refuse(problem)
    lines += ["", f"Approver: {who['approver']}    Author: {show(author)}",
              f"Then: {'re-lock with open-pdd lock' if relock else 'no lock yet (open-pdd lock follows R3)'}"]
    basis = [review, json.dumps(hashes, sort_keys=True), show(author), relock]

    def unchanged() -> None:
        for f, h in hashes.items():
            if sha256(crate / f) != h:
                raise Refuse(f"{f} changed after the code was confirmed; nothing recorded.")

    def apply(code: str) -> list[str]:
        unchanged()
        rec = new_record(review, who["person"], author, hashes, via=who["via"], code=code,
                         note=opts.get("note"), repeat=True if not changed else None,
                         **record_marker(who, author))
        sign_or_refuse(crate, rec, who)
        with ledger(crate, check=unchanged) as d:
            d["approvals"].append(rec)
        out = [f"Recorded {review} approval by {who['approver']}{' (signed)' if 'signature' in rec else ''}; "
               f"locked: {', '.join(hashes)}"]
        if relock:
            out.append(lock_line(crate))
        return out
    return lines, basis, apply


def latest_author(data: dict, review: str) -> tuple[str, str | None]:
    rec = next((r for r in reversed(data.get("approvals", [])) if r.get("review") == review
                and not r.get("simulated")), None)
    return (str(rec.get("author", "")), rec.get("author_email")) if rec else ("", None)


def tui_signoff(crate: pathlib.Path, entry: str, opts: dict, who: dict):
    reg = crate / "trusted.md"
    if not reg.is_file():
        raise Refuse("the crate has no trusted.md.")
    data = load(crate)
    latest = locked_files(data)
    text = reg.read_text()
    locked = "trusted.md" in latest or "trusted.md" in cli_locked(crate)
    author = None
    if locked:
        # Signing an entry of a locked register is the one change to it that
        # needs no change request: only the entry's sign-off line changes, and
        # the same act records a new R3 approval of the register and re-locks.
        if "trusted.md" in latest and latest["trusted.md"]["sha256"] != sha256(reg):
            raise Refuse("trusted.md has changed since its R3 approval; settle that first (change request).")
        if lock_drift(crate, set()) and "trusted.md" in lock_drift(crate, set()):
            raise Refuse("trusted.md does not match pdd.lock; settle that first (change request).")
        author = parse_person(opts["author"]) if opts.get("author") else latest_author(data, "R3")
        problem = None if who.get("agent") else people_problem(who["person"], author, independence_required(crate))
        if problem:
            raise Refuse(problem + " (signing a locked register also records a new R3 approval; give the "
                         "register's author with author=\"Name <email>\" if it is not recorded)")
        problem = drift_problem(crate, {"trusted.md"})
        if problem:
            raise Refuse(problem)
    rng = section(text, entry)
    if rng is None:
        raise Refuse(f"trusted.md has no entry headed {entry}.")
    lines_all = text.splitlines()
    start, end = rng
    idx = next((i for i in range(start, end) if SIGNOFF_LINE.match(lines_all[i])), None)
    if idx is None:
        raise Refuse(f"{entry} has no `- **Sign-off:**` line.")
    current = entry_body(text, entry)[1]
    by_agent = next((r.get("autonomous") for r in reversed(data.get("signoffs", []))
                     if r.get("entry") == entry), False)
    # A person may take over an entry that only an agent signed off.
    if current.replace("_pending_", "").strip() and not (by_agent and not who.get("agent")):
        raise Refuse(f"{entry} is already signed off ({current}).")
    body = "\n".join(lines_all[start:end])
    out = [f"Sign off trusted-register entry {entry} in {crate}/trusted.md:", "", body, "",
           f"Signed off by: {who['approver']}"]
    if locked:
        out.append(f"trusted.md is locked, so this also records a new R3 approval of trusted.md (only this "
                   f"sign-off line changes; author {show(author)}) and re-locks if the crate has a pdd.lock.")
    basis = [entry, hashlib.sha256(text.encode()).hexdigest(), locked, show(author) if author else ""]

    def unchanged() -> None:
        if reg.read_text() != text:
            raise Refuse("trusted.md changed after the code was confirmed; nothing recorded.")

    def apply(code: str) -> list[str]:
        unchanged()
        today = datetime.date.today().isoformat()
        new_text = fill_signoff(text, entry, f"{who['person'][0] or who['approver']}, {today} ({who['via']}, code {code})")
        rec = {"entry": entry, "file": "trusted.md", **person_fields("approver", who["person"]), "date": today,
               "entry_sha256": entry_hash(entry_body(text, entry)[0]), "via": who["via"], "code": code}
        if who.get("agent"):
            rec["autonomous"] = True
        if opts.get("note"):
            rec["note"] = opts["note"]
        sign_or_refuse(crate, rec, who)
        r3 = None
        if locked:
            r3 = new_record("R3", who["person"], author,
                            {"trusted.md": hashlib.sha256(new_text.encode()).hexdigest()},
                            via=who["via"], code=code, signoff=entry, **record_marker(who, author))
            sign_or_refuse(crate, r3, who)
        with ledger(crate, {"trusted.md": new_text}, unchanged) as d:
            d.setdefault("signoffs", []).append(rec)
            if r3:
                d["approvals"].append(r3)
        res = [f"Signed off {entry} as {who['approver']}{' (signed)' if 'signature' in rec else ''}."]
        if r3:
            res.append("Recorded a new R3 approval of trusted.md.")
            if (crate / "pdd.lock").exists():
                res.append(lock_line(crate))
        return res
    return out, basis, apply


def tui_change_request(crate: pathlib.Path, cr: str, decision: str, opts: dict, who: dict):
    md = crate / "change-requests" / f"{cr}.md"
    if not md.is_file():
        raise Refuse(f"there is no change request {md}.")
    text = md.read_text()
    status = cr_status(text)
    if not status.lower().startswith("open"):
        raise Refuse(f"{cr} is not open (Status: {status or 'missing'}); only a change request with "
                     "`- **Status:** open` can be decided.")
    if decision not in ("accept", "reject"):
        raise Refuse(f"say whether to accept or reject {cr}: /pdd-approve {crate} {cr} accept|reject")
    prop, raw = load_proposal(crate, cr)
    recorded = parse_person((prop or {}).get("author") or "")
    given = parse_person(opts["author"]) if opts.get("author") else None
    if given and (recorded[0] or recorded[1]) and given != recorded:
        raise Refuse(f"the proposal records its author as {show(recorded)}; the author cannot be replaced here. "
                     "If it is wrong, the agent proposes again with the right author.")
    author = recorded if (recorded[0] or recorded[1]) else (given or ("", None))
    proposed_cfg = ((prop or {}).get("files", {}).get("open-pdd.toml") or {}).get("content") \
        if isinstance((prop or {}).get("files"), dict) else None
    indep = independence_required(crate, proposed_cfg if isinstance(proposed_cfg, str) else None)
    if who.get("agent"):
        why = human_mode_reason(crate, proposed_cfg if isinstance(proposed_cfg, str) else None)
        if why:
            raise Refuse(f"a person decides {cr}: {why}.")
        if decision == "accept" and any(pathlib.PurePosixPath(f).name.lower() == "pdd-agent.json"
                                        for f in (prop or {}).get("files", {})):
            raise Refuse(f"a person decides {cr}: it changes pdd-agent.json, which sets who decides.")
    elif decision == "accept" and prop:
        problem = people_problem(who["person"], author, indep)
        if problem:
            raise Refuse(problem)
    elif indep and (author[0] or author[1]) and same_person(who["person"], author):
        raise Refuse(independence_text(indep))
    title = next((l for l in text.splitlines() if l.startswith("# ")), f"# {cr}")[2:]
    out = [f"Change request {cr}: {title}", f"Status: {status}    Decision: {decision.upper()}",
           f"Decided by: {who['approver']}" + (f"    Author: {show(author)}" if author[0] or author[1] else ""), ""]
    stale, base_hashes, by_review, relock_only, unsigned, cannot = [], {}, {}, [], [], None
    latest = locked_files(load(crate))
    cli = cli_locked(crate)
    has_lock = (crate / "pdd.lock").exists()
    if prop:
        for f, e in sorted(prop["files"].items()):
            p = crate / f
            cur = sha256(p) if p.is_file() else None
            base_hashes[f] = cur
            if cur != e["base_sha256"]:
                stale.append(f)
            review = latest[f]["review"] if f in latest else owner_review(crate, f)
            if review:
                by_review.setdefault(review, []).append(f)
            elif f in cli and who.get("agent"):
                # No review owns it, so record it under R3, the review that locks:
                # back in human mode a person then has to look at it.
                by_review.setdefault("R3", []).append(f)
            elif f in cli:
                relock_only.append(f)
        diff = proposal_diff(crate, prop)
        saved = crate / "change-requests" / f"{cr}.diff"
        out.append(f"Proposed change ({len(prop['files'])} file(s)), from {cr}.proposal.json:")
        out.append("")
        out.append(diff.rstrip("\n") or "(no differences)")
        out.append("")
        if saved.exists() and saved.read_text() != diff:
            out.append(f"WARNING: {saved.name} does not match the proposal; review the diff above, not that file.")
        if stale:
            out.append(f"STALE: {', '.join(stale)} changed since the proposal was drafted; it cannot be applied. "
                       "Ask the agent to propose again.")
        if decision == "accept":
            if stale:
                raise Refuse(f"{', '.join(stale)} changed since the proposal was drafted, so it cannot be applied. "
                             "Ask the agent to propose the change again against the current files.")
            problem = proposal_problem(crate, prop)
            if problem:
                raise Refuse(problem)
            if "open-pdd.toml" in prop["files"] and not who["key"]:
                need = signatures_required(crate, prop["files"]["open-pdd.toml"]["content"])
                if need:
                    raise Refuse(f"this change needs signed approvals ({need}): give sign=<path to your SSH key>.")
            if "open-pdd.toml" in prop["files"]:
                problem = signed_switch_problem(crate, prop["files"]["open-pdd.toml"]["content"])
                if problem:
                    raise Refuse(problem)
            if has_lock:
                problem = drift_problem(crate, set(prop["files"]))
                if problem:
                    raise Refuse(problem)
            if "trusted.md" in prop["files"]:
                reg = crate / "trusted.md"
                unsigned = unsigned_changed_entries(reg.read_text() if reg.is_file() else "",
                                                    prop["files"]["trusted.md"]["content"])
            given_signoff = sorted({e.strip().upper() for e in opts.get("signoff", "").split(",") if e.strip()})
            unsigned = needs = unsigned if "trusted.md" in by_review.get("R3", []) else []
            if set(given_signoff) - set(needs):
                raise Refuse("signoff= is only for entries that this proposal adds or changes in trusted.md without "
                             f"a sign-off{' (' + ', '.join(needs) + ')' if needs else ''}.")
            if needs:
                # The boundary step signs an entry off before R3 approves the register,
                # so a changed entry is signed off in this same act, before its R3.
                if given_signoff != unsigned:
                    cannot = (f"the proposal leaves {', '.join(unsigned)} new or changed without a sign-off, and "
                              "trusted.md cannot be approved at R3 before that. Read the entries above; to sign "
                              f"them off as you accept, add signoff={','.join(unsigned)}. Otherwise reject.")
                    out.append(f"CANNOT ACCEPT AS IT STANDS: {cannot}")
                else:
                    out.append(f"On accept: sign off {', '.join(unsigned)} as {who['approver']} first.")
            for review, fs in sorted(by_review.items()):
                out.append(f"On accept: record a new {review} approval for {', '.join(fs)}.")
            if relock_only:
                out.append(f"On accept: re-lock {', '.join(relock_only)} (pdd.lock).")
            if has_lock:
                out.append("On accept: re-lock with open-pdd lock.")
            if "intent.md" in prop["files"]:
                out.append("After accept: every spec clause tracing to a changed requirement needs R2 again "
                           f"(/pdd-approve {crate} R2 ... again if spec.rs and open-pdd.toml do not change).")
    else:
        out.append(f"No proposal ({cr}.proposal.json) is attached: this records the decision only. If the change "
                   "is not drafted yet, ask the agent to propose it before accepting.")
    basis = [cr, decision, raw, json.dumps(base_hashes, sort_keys=True), show(author),
             hashlib.sha256(text.encode()).hexdigest(), has_lock, ",".join(unsigned), opts.get("signoff", "")]

    def unchanged() -> None:
        if md.read_text() != text or load_proposal(crate, cr)[1] != raw:
            raise Refuse(f"{cr} or its proposal changed after the code was confirmed; nothing recorded.")
        if decision == "accept" and prop and "open-pdd.toml" in prop["files"]:
            # The ledger runs this check again under the lock, so an unsigned
            # approval recorded while acceptance waited for signing is caught
            # here too, not only at preview time.
            problem = signed_switch_problem(crate, prop["files"]["open-pdd.toml"]["content"])
            if problem:
                raise Refuse(problem)
        for f, h in base_hashes.items():
            p = crate / f
            if (sha256(p) if p.is_file() else None) != h:
                raise Refuse(f"{f} changed after the code was confirmed; nothing recorded.")

    def apply(code: str) -> list[str]:
        unchanged()
        today = datetime.date.today().isoformat()
        decided = "Accepted" if decision == "accept" else "Rejected"
        rec = {"change_request": cr, "decision": decided.lower(), **person_fields("approver", who["person"]),
               "date": today, "via": who["via"], "code": code}
        if author[0] or author[1]:
            rec.update(person_fields("author", author))
            rec.update(self_approval(who["person"], author))
        if who.get("agent"):
            rec["autonomous"] = True
            rec.pop("self_approved", None)
        if raw:
            rec["proposal_sha256"] = hashlib.sha256(raw).hexdigest()
        if opts.get("note"):
            rec["note"] = opts["note"]
        if cannot:
            raise Refuse(cannot)
        sign_or_refuse(crate, rec, who)
        approvals, signoffs = [], []
        writes = {}
        if decision == "accept" and prop:
            writes = {f: e["content"] for f, e in prop["files"].items()}
            if unsigned:
                reg = writes["trusted.md"]
                for entry in unsigned:
                    so = {"entry": entry, "file": "trusted.md", **person_fields("approver", who["person"]),
                          "date": today, "entry_sha256": entry_hash(entry_body(reg, entry)[0]),
                          "via": who["via"], "code": code, "change_request": cr}
                    if who.get("agent"):
                        so["autonomous"] = True
                    sign_or_refuse(crate, so, who)
                    signoffs.append(so)
                    reg = fill_signoff(reg, entry, f"{who['person'][0] or who['approver']}, {today} "
                                                   f"({who['via']}, code {code})")
                writes["trusted.md"] = reg
            for review, fs in sorted(by_review.items()):
                hashes = {f: hashlib.sha256(writes[f].encode()).hexdigest() for f in fs}
                a = new_record(review, who["person"], author, hashes, via=who["via"], code=code,
                               change_request=cr, note=opts.get("note"), **record_marker(who, author))
                sign_or_refuse(crate, a, who)
                approvals.append(a)
        notes = (f"{who['via']}, code {code}" + (f"; {opts['note']}" if opts.get("note") else "")).replace("|", "/")
        writes_md = fill_decision(text, decided, who["person"][0] or who["approver"], today, notes)
        with ledger(crate, {**writes, f"change-requests/{cr}.md": writes_md}, unchanged) as d:
            d.setdefault("decisions", []).append(rec)
            if signoffs:
                d.setdefault("signoffs", []).extend(signoffs)
            d["approvals"].extend(approvals)
        res = [f"{cr} {decided.lower()} by {who['approver']}{' (signed)' if 'signature' in rec else ''}."]
        res += [f"Signed off {so['entry']} as {who['approver']}." for so in signoffs]
        if approvals:
            res += [f"Applied the proposal; recorded {a['review']} approval for {', '.join(a['files'])}."
                    for a in approvals]
        if decision == "accept" and prop and has_lock:
            res.append(lock_line(crate))
        return res
    return out, basis, apply


def proposal_problem(crate: pathlib.Path, prop: dict) -> str | None:
    """Why a proposal cannot be applied as it stands, or None."""
    files = sorted(prop["files"])
    for f in files:
        if f.split("/")[0] == "change-requests":
            return f"the proposal changes {f}; change-request records are not proposed, only decided."
        for g in files:
            if g != f and g.startswith(f + "/"):
                return f"the proposal writes both {f} and {g} inside it; one path cannot be a file and a directory."
        parent = (crate / f).parent
        while parent != crate and parent != parent.parent:
            if parent.exists() and not parent.is_dir():
                return f"the proposal writes {f}, but {parent.relative_to(crate)} is a file."
            if parent.is_symlink():
                return f"the proposal writes {f} through the link {parent.relative_to(crate)}."
            parent = parent.parent
        if (crate / f).is_symlink():
            return f"{f} is a symbolic link; proposals replace regular files only."
    for f, e in prop["files"].items():
        p = crate / f
        old = p.read_text() if p.is_file() else ""
        added = signoffs_added(old, e["content"])
        if added:
            return f"the proposal fills in a sign-off or decision in {f}; only people do that: {sorted(added)[0]}"
        ids = re.findall(r"^\s*#+\s*(TCB-\d+)\b", e["content"], re.M) if f == "trusted.md" else []
        dup = sorted({i for i in ids if ids.count(i) > 1})
        if dup:
            return (f"the proposed {f} has more than one entry headed {', '.join(dup)}; each register entry "
                    "needs its own identifier.")
        changed = signed_entries_changed(old, e["content"])
        if changed:
            return (f"the proposal changes {', '.join(changed)} in {f} but keeps its sign-off; a changed entry needs "
                    "a fresh sign-off, so the proposal must reset it to _pending_.")
        if f == "intent.md":
            problem = open_questions_problem(crate, e["content"])
            if problem:
                return "the proposed " + problem
    return None


def signed_switch_problem(crate: pathlib.Path, proposed_config: str) -> str | None:
    """Why a proposal switching to a signed profile cannot be accepted, or None.

    Switching with unsigned approval history in force would leave every old
    record failing the approvals check, with no way to clear it by
    re-approving (records only append). Refuse the switch before applying
    it and name the migration: start a fresh approvals.json, re-record
    signed approvals and sign-offs there, then propose the switch again.
    Checked at accept time, not at propose time: a proposal may be drafted
    freely, and this is the point where applying it is refused. Crates that
    start with a signed profile are unaffected.
    """
    proposed = profile_of(proposed_config)
    if proposed not in SIGNED_PROFILES:
        return None
    current_cfg = crate / "open-pdd.toml"
    current = profile_of(current_cfg.read_text()) if current_cfg.exists() else None
    if current in SIGNED_PROFILES:
        return None
    records = evidence_records(load(crate))
    unsigned = [label for label, rec in records if "signature" not in rec and not rec.get("simulated")]
    selfs = [label for label, rec in records if rec.get("self_approved")]
    if not unsigned and selfs:
        return (f"the proposal switches the profile to \"{proposed}\", which requires independent "
                f"approvals, but {len(selfs)} existing approval record(s) are self-approved (first: {selfs[0]}); "
                "after the switch the approvals check would reject them all, and re-approving cannot clear them "
                "because records only append. Migration: keep the old approvals.json in git history, start a "
                "fresh approvals.json, have someone other than the author re-record the approvals and register "
                "sign-offs in it, and propose the profile switch again.")
    if not unsigned:
        return None
    return (f"the proposal switches the profile to \"{proposed}\", which requires "
            f"signed approvals, but {len(unsigned)} existing approval record(s) are "
            f"unsigned (first: {unsigned[0]}); after the switch the approvals check "
            "would reject them all, and re-approving cannot clear them because records "
            "only append. Migration: keep the old approvals.json in git history, start "
            "a fresh approvals.json, re-record the signed approvals and register "
            "sign-offs in it, and propose the profile switch again.")


def apply_files(crate: pathlib.Path, writes: dict[str, str]) -> None:
    """Write every file or none: on any failure, put back what was there."""
    backups: dict[pathlib.Path, str | None] = {}
    try:
        for f, content in writes.items():
            p = crate / f
            backups[p] = p.read_text() if p.is_file() else None
            p.parent.mkdir(parents=True, exist_ok=True)
            write_safely(p, content)
    except BaseException as exc:
        stuck = []
        for p, old in backups.items():
            try:
                if old is None:
                    if p.is_file():
                        p.unlink()
                elif not p.is_file() or p.read_text() != old:
                    write_safely(p, old)
            except OSError:
                stuck.append(str(p))
        if stuck:
            # Say plainly which files could not be put back, so the person can
            # restore them (for example with git) before anything relies on them.
            raise OSError(f"writing failed ({exc}) and these files could not be put back: {', '.join(stuck)}. "
                          "Restore them (for example with git checkout) before going on; nothing was "
                          "recorded in approvals.json.") from exc
        raise


def lock_line(crate: pathlib.Path) -> str:
    rc = run_lock(str(crate))
    return ("Re-locked with open-pdd lock." if rc == 0 else
            f"open-pdd lock FAILED (exit {rc}); the approval is recorded but pdd.lock is not current. "
            "Run `open-pdd --config <crate> lock` from your own shell.")


def sign_or_refuse(crate: pathlib.Path, rec: dict, who: dict) -> None:
    if who["key"]:
        if not signer_matches(who["signer"], rec):
            raise Refuse(f"the signer ({who['signer']}) must be the approver ({rec.get('approver_email') or '?'}): "
                         "a record is signed by the person it names as approver.")
        try:
            sign(rec, who["key"], who["signer"])
        except (RuntimeError, subprocess.TimeoutExpired) as exc:
            raise Refuse(str(exc))
        why = verify_signature(rec, project_root(crate) / ALLOWED_SIGNERS)
        if why:
            raise Refuse(f"the signature would not pass the approvals check ({why}); nothing recorded.")


def who_is(crate: pathlib.Path, opts: dict) -> tuple[dict, str | None]:
    """The approver, with the key they sign with, and why a signature is needed (or None)."""
    person = parse_person(opts["approver"]) if opts.get("approver") else (git_config(crate, "user.name"), None)
    person = (person[0], person[1] or git_config(crate, "user.email").lower() or None)
    if not (person[0] or person[1]):
        raise Refuse("no approver: set git config user.name and user.email, or give approver=\"Name <email>\".")
    need = signatures_required(crate)
    key = signing_key(crate, opts.get("sign"), bool(need))
    if need and not key:
        raise Refuse(f"approvals for this crate must be signed ({need}): give sign=<path to your SSH key> "
                     "or set PDD_SIGNING_KEY.")
    who = {"approver": show(person), "person": person, "via": via_label(), "key": key,
           "signer": opts.get("signer") or person[1] or person[0]}
    if key and not signer_matches(who["signer"], {"approver_email": person[1]}):
        raise Refuse(f"the signer ({who['signer']}) must be the approver ({person[1] or 'no email'}): a record "
                     "is signed by the person it names as approver.")
    return who, need


TUI_KEYS = ("code", "author", "approver", "note", "sign", "signer", "signoff")


def cmd_tui(argv: list[str]) -> int:
    def done(lines: list[str], result: str) -> int:
        print("\n".join(lines))
        print(f"\nRESULT: {result}")
        return 0

    pos, opts = [], {}
    for a in argv:
        k, eq, v = a.partition("=")
        if eq and k in TUI_KEYS:
            opts[k] = v
        elif eq:
            return done([f"Unknown key {k}=. Keys: {', '.join(TUI_KEYS)}."], "NOTHING RECORDED")
        else:
            pos.append(a)
    if len(pos) < 2:
        return done(["Usage: /pdd-approve <crate> R1|R2|R3|R7 [again]|ALL|TCB-nn|CR-nnn accept|reject "
                     "author=\"Name <email>\" [signoff=TCB-nn] [code=...] [note=\"...\"] [sign=<ssh key>]"], "NOTHING RECORDED")
    crate, target = pathlib.Path(pos[0]), pos[1].upper()
    extra = [p.lower() for p in pos[2:]]
    try:
        if not crate.is_dir():
            raise Refuse(f"{crate} is not a directory: name the crate directory.")
        who, need = who_is(crate, opts)
        key = who["key"]
        remembered = False
        if target in ("ALL", *DEFAULT_FILES, CODE_REVIEW):
            if opts.get("author"):
                given = opts["author"]
            else:
                given, remembered = git_config(crate, "pdd.author"), True
                opts["author"] = given
        if target == "ALL":
            if extra:
                raise Refuse(f"unexpected words after ALL: {' '.join(pos[2:])}")
            lines, basis, apply = tui_all(crate, opts, who)
        elif target in (*DEFAULT_FILES, CODE_REVIEW):
            if extra not in ([], ["again"]):
                raise Refuse(f"unexpected words after {target}: {' '.join(pos[2:])}")
            opts["again"] = extra == ["again"]
            lines, basis, apply = (tui_code_review(crate, opts, who) if target == CODE_REVIEW
                                   else tui_review(crate, target, opts, who))
        elif re.fullmatch(r"TCB-\d+", target):
            if extra:
                raise Refuse(f"unexpected words after {target}: {' '.join(pos[2:])}")
            lines, basis, apply = tui_signoff(crate, target, opts, who)
        elif re.fullmatch(r"CR-\d+", target):
            if len(extra) > 1:
                raise Refuse(f"unexpected words after {target}: {' '.join(pos[2:])}")
            lines, basis, apply = tui_change_request(crate, target, extra[0] if extra else "", opts, who)
        else:
            raise Refuse(f"unknown target {pos[1]}: use R1, R2, R3, R7, ALL, TCB-nn or CR-nnn.")
        if opts.get("note"):
            lines.append(f"Note to record: {opts['note']}")
        if key:
            lines.append(f"Signing key: {key}    Signer: {who['signer']}" + (f"  (required: {need})" if need else ""))
        if remembered and given:
            lines.append("(The author is the one you gave last time; give author= to change it.)")
        code = confirmation_code(crate, basis, who, opts)
        if "code" not in opts:
            return done(lines + ["", "Nothing is recorded yet. Read the above (expand the command output; do not "
                                 "rely on the agent's summary). To record it, run the same command again with "
                                 f"code={code}"], "NOTHING RECORDED (preview)")
        if opts["code"] != code:
            raise Refuse(f"code {opts['code']} does not match what is there now ({code}); something changed since "
                         "the preview. Read the preview again before recording.")
        recorded = apply(code)
        if target in ("ALL", *DEFAULT_FILES, CODE_REVIEW) and not remembered:
            remember_author(crate, given)
        return done(lines + [""] + recorded, "RECORDED")
    except Refuse as exc:
        return done([f"Refused: {exc}"], "NOTHING RECORDED")
    except (ConfigError, OSError, ValueError) as exc:
        return done([f"Refused: {exc}"], "NOTHING RECORDED")


# ---------------------------------------------------------------- verify and status

def waiting_reviews(crate: pathlib.Path, data: dict | None = None) -> list[str]:
    """What waits for a first review in a crate where nobody has approved
    anything (a new starter project, say). No stage was skipped there, so
    `status` calls it waiting, not a problem. `verify` still fails on it."""
    data = load(crate) if data is None else data
    if any(data.get(k) for k in ("approvals", "signoffs", "decisions", "code_reviews")):
        return []
    return [f"{r}: {', '.join(fs)}" for r, fs in default_files(crate).items()
            if any(stage_reached(crate, x) for x in REQUIRED_BY[r])]


def check(crate: pathlib.Path, allow_simulated: bool = False,
          require_code_review: bool = False, split_waiting: bool = False) -> tuple[list[str], list[str]]:
    """(what the records say, what is wrong with them). With `split_waiting`
    the second list leaves out what waiting_reviews() reports, for a caller
    that shows that separately."""
    data = load(crate)
    lines, errors = [], []
    defaults = default_files(crate)
    r7 = code_review_state(crate, data)
    r7rec = r7["record"] or {}
    # Only simulated records still in force count: a real approval of the same
    # files supersedes a simulated one.
    sims = sorted({r["review"] for r in locked_files(data).values() if r["simulated"]})
    if r7rec.get("simulated"):
        sims.append(CODE_REVIEW)
    if sims and not allow_simulated:
        errors.append(f"simulated approvals ({', '.join(sims)}) are not evidence; a person must review and "
                      "approve (or pass --allow-simulated for a demo)")
    indep = independence_required(crate)
    human = human_mode_reason(crate)
    agent_made = sorted(f"{r['review']} {f}" for f, r in locked_files(data).items() if r["autonomous"])
    last_signoff = {r.get("entry"): r for r in data.get("signoffs", [])}
    agent_made += sorted(f"{e} sign-off" for e, r in last_signoff.items() if r.get("autonomous"))
    if r7rec.get("autonomous"):
        agent_made.append("R7 code review")
    if agent_made and human:
        errors.append(f"approved only by an agent, so a person must review them ({human}): {', '.join(agent_made)}")
    elif agent_made:
        lines.append(f"AGENT-APPROVED (autonomous mode; no person has reviewed these): {', '.join(agent_made)}")
    selfs = []
    for label, rec in evidence_records(data):
        if rec.get("autonomous"):
            if rec.get("approver_email") or "signature" in rec:
                errors.append(f"{label}: marked autonomous but carries a person's email or signature")
            continue
        appr, auth = record_people(rec)
        if not ((auth[0] or auth[1]) and same_person(appr, auth)):
            continue
        if indep:
            errors.append(f"{label}: approver and author look like the same person "
                          f"({appr[0] or appr[1]} / {auth[0] or auth[1]}), but independent approvals are "
                          f"required ({indep})")
        elif not rec.get("self_approved"):
            errors.append(f"{label}: approver and author look like the same person "
                          f"({appr[0] or appr[1]} / {auth[0] or auth[1]}), but the record is not marked "
                          "self_approved")
        else:
            selfs.append(label)
    if selfs:
        lines.append(f"SELF-APPROVED (approver is the author; allowed because no profile requires "
                     f"independence): {'; '.join(selfs)}")
    need = signatures_required(crate)
    allowed = project_root(crate) / ALLOWED_SIGNERS
    for label, rec in evidence_records(data):
        if "signature" in rec:
            why = verify_signature(rec, allowed)
            if not why and not signer_matches(rec.get("signer"), rec):
                why = (f"signed by {rec.get('signer')}, but the record names {rec.get('approver_email') or 'no email'} "
                       "as approver")
            if why:
                errors.append(f"{label}: {why}")
        elif need and not rec.get("simulated"):
            errors.append(f"{label}: not signed, but signed approvals are required ({need})")
    reg = crate / "trusted.md"
    reg_text = reg.read_text() if reg.is_file() else ""
    latest_signoff = {r.get("entry"): r for r in data.get("signoffs", [])}
    for entry, rec in sorted(latest_signoff.items()):
        cur = entry_body(reg_text, entry) if entry else None
        if cur and cur[1].replace("_pending_", "").strip() and rec.get("entry_sha256") != entry_hash(cur[0]):
            errors.append(f"{entry}: its text changed after it was signed off by {rec.get('approver')} on "
                          f"{rec.get('date')}; reset the sign-off to _pending_ and sign it off again")
    for f, rec in sorted(locked_files(data).items()):
        p = crate / f
        if not p.is_file():
            state = "MISSING"
            errors.append(f"{f}: approved at {rec['review']} but missing")
        elif sha256(p) != rec["sha256"]:
            state = "CHANGED since approval"
            errors.append(f"{f}: changed since its {rec['review']} approval; needs a change request "
                          "and re-review")
        else:
            state = "unchanged"
        sim = ("  SIMULATED (not a review)" if rec["simulated"] else
               "  AGENT (not a person's review)" if rec["autonomous"] else "")
        via = f"  via {rec['via']}" if rec["via"] != "shell" else ""
        lines.append(f"{rec['review']}  {f}  approved by {rec['approver']} on {rec['date']}{via}{sim}  "
                     f"sha256 {rec['sha256'][:12]}  {state}")
    if r7rec:
        sim = ("  SIMULATED (not a review)" if r7rec.get("simulated") else
               "  AGENT (not a person's review)" if r7rec.get("autonomous") else "")
        lines.append(f"R7  {len(r7['files'])} unproved source and test file(s)  reviewed by {r7rec.get('approver')} "
                     f"on {r7rec.get('date')}{sim}  {r7['state']}")
    elif r7["files"] and stage_reached(crate, "src/verified.rs"):
        lines.append(f"R7  {len(r7['files'])} unproved source and test file(s)  not reviewed: {', '.join(r7['files'])}")
    if r7["state"] == "out of date":
        errors.append(f"R7 code review by {r7rec.get('approver')} on {r7rec.get('date')} is out of date: "
                      f"{', '.join(r7['changed'])} changed, added or removed since; review again")
    elif r7["state"] == "not recorded" and require_code_review:
        errors.append(f"no R7 code review recorded for {', '.join(r7['files'])}")
    for review, files in defaults.items():
        for f in files:
            if f not in locked_files(data):
                lines.append(f"{review}  {f}  not approved")
    for rec in data.get("signoffs", []):
        lines.append(f"{rec.get('entry')}  signed off by {rec.get('approver')} on {rec.get('date')}  via {rec.get('via')}")
    for rec in data.get("decisions", []):
        lines.append(f"{rec.get('change_request')}  {rec.get('decision')} by {rec.get('approver')} on "
                     f"{rec.get('date')}  via {rec.get('via')}")
    crs = crate / "change-requests"
    for p in sorted(crs.glob("CR-*.md")) if crs.is_dir() else []:
        st = cr_status(p.read_text())
        if st.lower().startswith("open"):
            has = (crs / f"{p.stem}.proposal.json").exists()
            lines.append(f"{p.stem}  open{' with a proposal' if has else ''}: decide with "
                         f"/pdd-approve {crate} {p.stem} accept|reject")
    latest = locked_files(data)
    waiting = waiting_reviews(crate, data)
    if waiting and not split_waiting:
        errors += [f"no {w.split(':')[0]} approval recorded: a person has yet to review{w.split(':', 1)[1]}"
                   for w in waiting]
        errors.append("nothing is approved here yet; a person approves with /pdd-approve (docs/agents.md section 3.1)")
    for review, needed_by in () if waiting else REQUIRED_BY.items():
        reached = [x for x in needed_by if stage_reached(crate, x)]
        if reached:
            for f in defaults[review]:
                if f not in latest:
                    errors.append(f"{f}: no {review} approval recorded, but the crate has moved past "
                                  f"{review} (a later stage's files exist)")
                elif latest[f]["review"] != review:
                    errors.append(f"{f}: its latest approval is recorded as {latest[f]['review']}, but this "
                                  f"file is approved at {review}")
    return lines, errors


def stage_reached(crate: pathlib.Path, artefact: str) -> bool:
    """Whether a later stage's artefact exists. `open-pdd init` writes a stub
    trusted.md at stage 1, so the register counts only once it has an entry."""
    if artefact in ("src/spec.rs", "src/verified.rs"):
        # The configured files stand for these default names.
        src = crate_config(crate).get("sources", {})
        names = (src.get("spec") if artefact == "src/spec.rs" else src.get("core")) or [artefact]
        return any((crate / f).is_file() for f in names)
    p = crate / artefact
    if not p.is_file():
        return False
    if artefact == "trusted.md":
        return bool(re.search(r"^#+\s*TCB-\d+", p.read_text(), re.M))
    return True


def cmd_status(args) -> int:
    crate = pathlib.Path(args.crate)
    lines, errors = check(crate, allow_simulated=True, split_waiting=True)
    print(f"Mode: {'human' if human_mode_reason(crate) else 'autonomous'}")
    print("\n".join(lines))
    for w in waiting_reviews(crate):
        print(f"WAITING for the {title(w[:2])}{w[2:]}")
    for e in errors:
        print(f"PROBLEM: {e}")
    return 0


def cmd_verify(args) -> int:
    lines, errors = check(pathlib.Path(args.crate), args.allow_simulated, args.require_code_review)
    if errors:
        print("Approvals check FAILED:")
        for e in errors:
            print(f"  - {e}")
        return 1
    n = len(locked_files(load(pathlib.Path(args.crate))))
    print(f"Approvals check passed: {n} locked files unchanged since approval.")
    for line in lines:
        if line.startswith(("SELF-APPROVED", "AGENT-APPROVED", "R7  ")):
            print(f"  note: {line}")
    return 0


def main() -> int:
    if len(sys.argv) > 1 and sys.argv[1] == "tui":
        return cmd_tui(sys.argv[2:])
    try:
        return main_cli()
    except ConfigError as exc:
        print(f"Configuration error: {exc}", file=sys.stderr)
        return 2


def main_cli() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("approve")
    a.add_argument("crate")
    a.add_argument("--review", required=True, choices=[*DEFAULT_FILES, CODE_REVIEW])
    a.add_argument("--approver", required=True)
    a.add_argument("--author", required=True)
    a.add_argument("--file", action="append")
    a.add_argument("--simulated", action="store_true")
    a.add_argument("--sign", help="SSH key to sign the record with (ssh-keygen -Y sign)")
    a.add_argument("--signer", help="principal in pdd/approvers (default: git config user.email)")
    a.add_argument("--lock", action="store_true", help="then write the CLI lock file (open-pdd lock)")
    sub.add_parser("tui", help="record from a coding agent's TUI (/pdd-approve); see above")
    s = sub.add_parser("status")
    s.add_argument("crate")
    v = sub.add_parser("verify")
    v.add_argument("crate")
    v.add_argument("--allow-simulated", action="store_true")
    v.add_argument("--require-code-review", action="store_true",
                   help="fail when R7 is not recorded (for a release)")
    args = ap.parse_args()
    return {"approve": cmd_approve, "status": cmd_status, "verify": cmd_verify}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
