#!/usr/bin/env python3
"""open-pdd guard: refuse agent edits to locked files and sign-offs, early.

Called by agent hooks before a tool runs. Agent-neutral: each adapter turns
its agent's tool call into this script's input.

  pdd_guard.py --claude     reads a Claude Code PreToolUse event on stdin
  pdd_guard.py              reads {"tool": ..., "args": {...}, "cwd": ...}
                            (tool is edit, write, patch, multiedit, bash or skill;
                            args use filePath/oldString/newString/replaceAll/
                            content/edits/command/workdir/patchText;
                            cwd is the agent's project directory; an optional
                            "root" names the project root, else it is found
                            from cwd)

Exit 0 allows the call. Exit 2 refuses it, with the reason on stderr for the
agent to read.

What it refuses:
  * writing a file listed in any crate's approvals.json (locked at R1/R2/R3)
    or in its pdd.lock (the open-pdd CLI's lock file, see docs/cli.md);
  * writing a file matching a `protected` pattern in pdd-agent.json
    (defaults below), which always includes approvals.json and the config;
  * changing a filled-in sign-off or decision line in a sign-off file, or
    filling one in (agents may add new `_pending_` lines);
  * shell commands that run `pdd_approve.py approve` (simulated approvals
    excepted: they are never evidence) or `pdd_approve.py tui` (the entry
    the human-only /pdd-approve command runs), import pdd_approve, or run
    `open-pdd lock`; that skip git hooks, force
    push, write to a locked, protected or sign-off path with a common write
    command or a `>` redirection, or delete, move or restore a directory that
    holds locked files. Each simple command (between `|`, `;`, `&&` and so on)
    is judged on its own, so reading a locked file (`cat`, `git log`, `grep`)
    is allowed even when another part of the line redirects output; a
    `cd DIR` earlier in the line is followed;
  * the model invoking a human-only command (/pdd-approve) as a tool.

This is an early warning, not the enforcement. The CI gates (approvals,
binding, evidence) are what stop an unapproved change; a determined agent can
get around a text check of shell commands. If this script itself fails, it
refuses the call (fail closed).
"""

import json
import os
import pathlib
import re
import shlex
import subprocess
import sys

DEFAULT_CONFIG = {
    "protected": [
        "**/approvals.json",
        "**/pdd.lock",
        "pdd-agent.json",
        "pdd/approvers",
        "AGENTS.md",
        "CLAUDE.md",
        "toolchain/**",
        "scripts/**",
        ".github/**",
        "pdd/agent/**",
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".claude/skills/pdd-*/**",
        ".claude/agents/pdd-*",
        "opencode.json",
        "opencode.jsonc",
        ".opencode/plugins/**",
        ".opencode/commands/pdd-*",
        ".opencode/agents/pdd-*",
    ],
    "signoff_files": ["**/intent.md", "**/trusted.md", "**/change-requests/*.md"],
}
ALWAYS_PROTECTED = ["**/approvals.json", "**/pdd.lock", "pdd-agent.json", "pdd/approvers",
                    # The TUI plugin list: older pdd-agent.json files predate it.
                    ".opencode/tui.json"]
# Ways to record through pdd_approve.py other than `approve` (checked above):
# the TUI entry that /pdd-approve runs, and importing it. Only a person
# records (by typing /pdd-approve). A text check: see the module docstring.
RECORDING = re.compile(r"pdd_approve(\.py)?['\"]?\s+tui\b|\b(import|from)\s+pdd_approve\b|"
                       r"__import__\(\s*['\"]pdd_approve|run_(path|module)\([^)]*pdd_approve|"
                       # The guided review, by either name, and the author it remembers.
                       r"(^|[;&|(]\s*|python[\d.]*\s+(-\w+\s+)*)['\"]?[^\s;&|]*pdd_review\.py\b|"
                       r"\b(import|from)\s+pdd_review\b|run_(path|module)\([^)]*pdd_review|"
                       # Only where it would run: a message may mention it, and
                       # the tool itself refuses agents and non-terminals.
                       r"(?m:^|[;&|]|-\w*c\s*['\"]|\b(?:env|exec|sudo|script|time|nohup|xargs|cargo\s+run)\b[^\n;&|]*\s)"
                       r"\s*(\w+=\S*\s+)*(['\"]?[^\s'\"`]*/)?open-pdd['\"]?(\s+--)?(\s+(-c|--config)[\s=]\S+)*\s+review\b|"
                       r"\bgit\b[^|;&]*\bconfig\b[^|;&]*\bpdd\.author\b")
# The human-only TUI command. Its shell block is run by the TUI itself when a
# person types it; the model must not invoke it (Claude Code's Skill tool).
HUMAN_ONLY_COMMANDS = ("pdd-approve",)
TABLE_RULE = re.compile(r"\|[\s:|-]*\|?")
SIGNOFF_HEADING = re.compile(r"^#+\s.*\b(sign-?off|decision|approval)", re.I)
WRITE_CMD = re.compile(
    r"(^|[\s;&|('\"`])(>>?|tee|sed\s+(-[a-zA-Z]*i|--in-place)|perl\s+-[a-zA-Z]*i|mv|cp|rm|truncate|dd|install|ln|chmod|"
    r"git\s+(checkout|restore|mv|rm|apply|stash|reset)|patch)(?=[\s>]|$)")
# Commands that can delete, move or overwrite everything under a directory.
TREE_CMD = re.compile(r"(^|[\s;&|('\"`])(rm|mv|cp|rsync|git\s+(checkout|restore|reset|stash|clean|rm|mv))(?=\s|$)")
LOCK_HINT = ("If the change is needed, raise a change request (/pdd-change-request). A person decides it, or in "
             "autonomous mode you do, with pdd_auto.py; see the rules in AGENTS.md.")


def deny(msg: str) -> None:
    print(f"open-pdd guard: {msg}\n{LOCK_HINT}", file=sys.stderr)
    sys.exit(2)


def glob_re(pattern: str) -> re.Pattern:
    out, i = "", 0
    while i < len(pattern):
        if pattern.startswith("**/", i):
            out += "(?:.*/)?"
            i += 3
        elif pattern.startswith("**", i):
            out += ".*"
            i += 2
        elif pattern[i] == "*":
            out += "[^/]*"
            i += 1
        elif pattern[i] == "?":
            out += "[^/]"
            i += 1
        else:
            out += re.escape(pattern[i])
            i += 1
    return re.compile(out + r"\Z")


def matches(rel: str, patterns: list[str]) -> str | None:
    for p in patterns:
        if glob_re(p).match(rel):
            return p
    return None


def find_root(cwd: pathlib.Path) -> pathlib.Path:
    env = os.environ.get("CLAUDE_PROJECT_DIR")
    if env:
        return pathlib.Path(env).resolve()
    try:
        out = subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=cwd, capture_output=True,
                             text=True, check=True)
        return pathlib.Path(out.stdout.strip()).resolve()
    except (subprocess.CalledProcessError, FileNotFoundError, NotADirectoryError):
        return cwd.resolve()


def load_config(root: pathlib.Path) -> dict:
    cfg = dict(DEFAULT_CONFIG)
    p = root / "pdd-agent.json"
    if p.exists():
        cfg.update(json.loads(p.read_text()))
    cfg["protected"] = list(dict.fromkeys(ALWAYS_PROTECTED + list(cfg["protected"])))
    return cfg


def locked_paths(root: pathlib.Path) -> dict[str, str]:
    """Repository-relative path -> review that locked it."""
    out = {}
    found = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in ("target", ".git", "node_modules", ".verus")]
        if "approvals.json" in filenames:
            found.append(pathlib.Path(dirpath) / "approvals.json")
        if "pdd.lock" in filenames:
            crate = pathlib.Path(dirpath)
            for line in (crate / "pdd.lock").read_text().splitlines():
                parts = line.split(None, 1)
                if len(parts) == 2 and not line.lstrip().startswith("#"):
                    p = pathlib.Path(os.path.normpath(crate / parts[1].strip()))
                    try:
                        out[p.relative_to(root).as_posix()] = "pdd.lock"
                    except ValueError:
                        pass
    for lock in found:
        try:
            data = json.loads(lock.read_text())
            if not isinstance(data, dict) or not isinstance(data.get("approvals", []), list):
                raise ValueError("not an approvals record")
        except (OSError, ValueError) as exc:
            # Fail closed: an unreadable record must not drop its locks.
            raise RuntimeError(f"cannot read the approval record {lock.relative_to(root).as_posix()} "
                               f"({exc}); a person must repair it") from exc
        crate = lock.parent.relative_to(root)
        for rec in data.get("approvals", []):
            for f in rec.get("files", {}):
                out[(crate / f).as_posix()] = rec.get("review", "?")
    return out


def lock_reason(source: str) -> str:
    return "it is listed in pdd.lock" if source == "pdd.lock" else f"it was approved at review {source}"


def rel_path(path: str, cwd: pathlib.Path, root: pathlib.Path) -> str | None:
    p = pathlib.Path(path)
    if not p.is_absolute():
        p = cwd / p
    p = pathlib.Path(os.path.normpath(p))
    try:
        return p.relative_to(root).as_posix()
    except ValueError:
        return None  # outside the project: not ours to guard


PLACEHOLDER = re.compile(r"_?pending_?|<[^>]*>|-+|\u2014|", re.I)
SIGNOFF_COLUMN = re.compile(r"name|date|sign|approv|decision|decided|\bby\b|outcome|signature", re.I)


def is_placeholder(cell: str) -> bool:
    return bool(PLACEHOLDER.fullmatch(cell.strip()))


def signoff_lines(text: str) -> set[str]:
    """Sign-off and decision lines with at least one sign-off field filled in.

    A table row counts once any of its sign-off columns (Name, Date, Approved
    by, Decision and so on, found from the table's header row) holds something
    other than a placeholder (`_pending_`, blank, `<...>`), even if another
    field is still pending: filling in only the Date is a sign-off change. A
    row whose sign-off fields are all placeholders is left out, so agents may
    add new pending rows. Bullets (`- **Sign-off:** ...`) count once anything
    other than `_pending_` follows the label.
    """
    filled, in_section, columns = set(), False, None
    lines = text.splitlines()
    for n, line in enumerate(lines):
        s = line.strip()
        if s.startswith("#"):
            in_section, columns = bool(SIGNOFF_HEADING.match(s)), None
            continue
        if not s.startswith("|"):
            columns = None  # a table ends at its first non-row line
        bullet = re.match(r"[-*]\s*\*\*(sign-?off|approved by|decision)\b[^*]*\*\*:?(.*)", s, re.I)
        is_row = in_section and s.startswith("|") and not TABLE_RULE.fullmatch(s)
        cells = [c.strip() for c in s.strip("|").split("|")] if is_row else []
        if is_row and n + 1 < len(lines) and TABLE_RULE.fullmatch(lines[n + 1].strip()):
            # A table's header row (the next line is its |---| rule): note which
            # columns hold sign-off fields. With none recognised, every column
            # after the first (the item it signs off) counts.
            columns = [i for i, c in enumerate(cells) if SIGNOFF_COLUMN.search(c)] or list(range(1, len(cells)))
            continue
        if bullet:
            rest = bullet.group(2).replace("_pending_", "").strip(" :*")
            if rest:
                filled.add(re.sub(r"\s+", " ", s))
            continue
        if not is_row:
            continue
        fields = columns if columns is not None else list(range(len(cells)))
        if all(is_placeholder(cells[i]) for i in fields if i < len(cells)):
            continue
        filled.add(re.sub(r"\s+", " ", s))
    return filled


def new_content(tool: str, args: dict, current: str) -> str | None:
    if tool == "write":
        return args.get("content", "")
    if tool == "edit":
        old, new = args.get("oldString", ""), args.get("newString", "")
        if args.get("replaceAll"):
            return current.replace(old, new)
        return current.replace(old, new, 1)
    if tool == "multiedit":
        text = current
        for e in args.get("edits", []):
            old, new = e.get("old_string", e.get("oldString", "")), e.get("new_string", e.get("newString", ""))
            text = text.replace(old, new) if e.get("replace_all", e.get("replaceAll")) else text.replace(old, new, 1)
        return text
    return None


def check_write(tool: str, args: dict, path: str, cwd: pathlib.Path, root: pathlib.Path, cfg: dict) -> None:
    rel = rel_path(path, cwd, root)
    if rel is None:
        return
    locks = locked_paths(root)
    if rel in locks:
        deny(f"{rel} is locked: {lock_reason(locks[rel])}, and agents may not change it.")
    pat = matches(rel, cfg["protected"])
    if pat:
        deny(f"{rel} is protected (pattern '{pat}' in pdd-agent.json): agents may not change it.")
    if matches(rel, cfg["signoff_files"]):
        target = root / rel
        current = target.read_text() if target.exists() else ""
        proposed = new_content(tool, args, current)
        if proposed is None:
            deny(f"{rel} holds sign-offs; edit it with the edit or write tool so the change can be checked.")
        if signoff_lines(current) != signoff_lines(proposed):
            deny(f"this edit to {rel} fills in, changes or removes a sign-off or decision. "
                 "Only people record sign-offs; leave them as _pending_.")


def check_bash(command: str, cwd: pathlib.Path, root: pathlib.Path, cfg: dict) -> None:
    if re.search(r"pdd_approve\.py\b[^|;&]*\bapprove\b", command) and "--simulated" not in command:
        deny("recording an approval is for people, not agents.")
    if RECORDING.search(command):
        deny("only people record approvals, sign-offs and change-request decisions: they type /pdd-approve "
             "in the TUI. Agents may run `pdd_approve.py status` or `verify`, and propose changes to locked "
             "files with pdd_change.py.")
    if re.search(r"\bopen-pdd\b[^|;&]*\slock\b", command):
        deny("writing the lock file (open-pdd lock) is the approver's action, not an agent's.")
    if re.search(r"\b(pdd_agents\.py|open-pdd\b[^|;&]*\sagents)\b[^|;&]*\s--mode\b", command):
        deny("only a person chooses the mode (human or autonomous).")
    if re.search(r"\bgit\b[^|;&]*\s--no-verify\b", command):
        deny("skipping git hooks is not allowed.")
    if re.search(r"\bgit\s+push\b[^|;&]*\s(--force\b|--force-with-lease\b|-f\b)", command):
        deny("force-pushing is not allowed.")
    if not (WRITE_CMD.search(command) or TREE_CMD.search(command) or ">" in command
            or re.search(r"\s-delete\b", command)):
        return
    locks = locked_paths(root)
    segments = shell_segments(command)
    if segments is None:
        # Unparseable (unbalanced quotes): scan every word as a possible target.
        check_targets(command.split(), [cwd], root, cfg, locks, tree_wide=bool(TREE_CMD.search(command)))
        return
    dirs = [cwd]
    for words, redirect_targets in segments:
        if len(words) == 2 and words[0] == "cd" and not redirect_targets:
            # Later segments may run in the new directory. Keep the earlier ones
            # too: resolving against every candidate only adds refusals.
            d = pathlib.Path(words[1])
            dirs.append(pathlib.Path(os.path.normpath(d if d.is_absolute() else dirs[-1] / d)))
            continue
        text = " ".join(words)
        tree_wide = bool(TREE_CMD.search(text)) or "-delete" in words
        # A quoted '>' is a redirection inside a nested command (bash -c "...").
        writes = tree_wide or bool(WRITE_CMD.search(text)) or any(">" in w for w in words)
        check_targets(redirect_targets + (written_words(words) if writes else []), dirs, root, cfg, locks,
                      tree_wide)


# Commands that write only their destination (the last argument, or the
# directory given with -t): copying *from* a locked file is a read.
COPY_CMDS = {"cp", "rsync", "install", "ln"}
RSYNC_WRITE_OPTS = {"--remove-source-files", "--remove-sent-files", "--log-file", "--write-batch",
                    "--only-write-batch", "--backup-dir", "--partial-dir", "--temp-dir"}
WRAPPERS = {"sudo", "doas", "env", "command", "nohup", "time", "nice", "exec"}


def written_words(words: list[str]) -> list[str]:
    """The words of a write segment that may name a file it writes."""
    i = 0
    while i < len(words) and (words[i] in WRAPPERS or re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*=.*", words[i])):
        i += 1
    rest = words[i:]
    if not rest or os.path.basename(rest[0]) not in COPY_CMDS:
        return words
    # A nested command, a target-directory option or anything unusual: stay strict.
    if any(w.startswith(("-t", "--target-directory")) or ">" in w or " " in w for w in rest[1:]):
        return words
    # rsync can also delete its sources, or write a file that an option names.
    if any(w.split("=", 1)[0] in RSYNC_WRITE_OPTS for w in rest[1:]):
        return words + [w.split("=", 1)[1] for w in rest[1:] if w.startswith("--") and "=" in w]
    positional = [w for w in rest[1:] if not w.startswith("-")]
    if os.path.basename(rest[0]) == "install" and any(
            w == "--directory" or re.fullmatch(r"-[A-Za-z]*d[A-Za-z]*", w) for w in rest[1:]):
        return positional  # install -d creates every directory it names
    return positional[-1:] if len(positional) >= 2 else words


SEGMENT_OPS = {"|", "||", "&&", ";", "&", "|&", ";;", "(", ")", ";&", ";;&"}
REDIRECT_OPS = {">", ">>", ">|", "&>", "&>>", ">&", "<>"}
INPUT_OPS = {"<", "<<", "<<<", "<&"}


HEREDOC = re.compile(r"(?<!<)<<(?!<)-?\s*(['\"]?)([A-Za-z_][A-Za-z0-9_]*)\1")
# Commands whose here-document is itself shell code, so its lines are checked
# as commands. Any other consumer (python3, cat, ...) reads it as data.
SHELL_CONSUMERS = {"bash", "sh", "zsh", "dash", "ksh", "fish", "eval", "source", ".", "sudo", "doas",
                   "xargs", "env", "exec", "command", "nohup", "timeout", "nice", "time"}


SHELLS = re.compile(r"\|&?\s*(?:\w+=\S*\s+|(?:sudo|doas|env|command|exec|nohup|time|nice)\s+)*(?:\S*/)?"
                    r"(?:bash|sh|zsh|dash|ksh|fish)\b")


def substitutions(text: str) -> list[str]:
    """The commands in `$(...)` and backquotes, which the shell runs even inside
    a here-document whose delimiter is not quoted."""
    out = [m.group(1) for m in re.finditer(r"(?<!\\)`([^`]*)`", text)]
    i = text.find("$(")
    while i >= 0:
        depth, j = 1, i + 2
        while j < len(text) and depth:
            depth += {"(": 1, ")": -1}.get(text[j], 0)
            j += 1
        out.append(text[i + 2:j - 1] if not depth else text[i + 2:])
        i = text.find("$(", j)
    return out


def plain_commands(command: str) -> str:
    """The command on one line, without what the shell does not run.

    Comments go; newlines become `;`. A here-document body fed to a shell
    stays, so its lines are checked as commands. A body fed to python3 or cat
    is data, and its words (a path in a docstring, an apostrophe) would
    otherwise be read as commands, so it goes, except for any command
    substitution the shell would run in it. The redirection of
    `cat > file <<EOF` is on the command line, so it is still checked. Code
    run by an interpreter is not inspected, as with `python3 script.py`.
    Quotes are followed, so a `#` or `<<EOF` inside a string is only text.
    """
    out: list[str] = []
    pending: list[tuple[str, bool, bool]] = []  # (delimiter, quoted, fed to a shell)
    quote, i, line = "", 0, 0  # line: where the current command line starts in out
    while i < len(command):
        c = command[i]
        if quote:
            if c == "\\" and quote == '"':
                out.append(command[i:i + 2])
                i += 2
                continue
            if c == quote:
                quote = ""
            out.append(" ; " if c == "\n" else c)
        elif c == "\\":
            if command[i + 1:i + 2] != "\n":  # backslash-newline joins two lines
                out.append(command[i:i + 2])
            i += 2
            continue
        elif c in "'\"":
            quote = c
            out.append(c)
        elif c == "#" and (i == 0 or command[i - 1] in " \t\n;&|()"):
            while i < len(command) and command[i] != "\n":
                i += 1
            continue
        elif c == "<" and command.startswith("<<<", i):
            out.append("<<<")
            i += 3
            continue
        elif c == "<" and (m := HEREDOC.match(command, i)):
            before = re.split(r"[;&|(]", "".join(out[line:]))[-1].split()
            end = command.find("\n", i)
            rest = command[i:end if end >= 0 else len(command)]
            shell = bool(before and os.path.basename(before[0]) in SHELL_CONSUMERS or SHELLS.search(rest))
            pending.append((m.group(2), bool(m.group(1)), shell))
            out.append(m.group(0))
            i = m.end()
            continue
        elif c == "\n":
            out.append(" ; ")
            i += 1
            for word, quoted, shell in pending:
                lines = command[i:].split("\n")
                end = next((n for n, x in enumerate(lines) if x.strip() == word), None)
                if end is None:
                    break  # no such delimiter: check what follows as commands
                body = "\n".join(lines[:end])
                if shell:
                    out.append(plain_commands(body) + " ; ")
                elif not quoted:
                    out.extend(plain_commands(x) + " ; " for x in substitutions(body))
                i += len("\n".join(lines[:end + 1])) + 1
            pending, line = [], len(out)
            continue
        else:
            out.append(c)
        i += 1
    return "".join(out)


def shell_segments(command: str) -> list[tuple[list[str], list[str]]] | None:
    """Split a shell command into simple commands: (words, redirection targets).

    A read such as `cat locked.rs 2>/dev/null | head` is then not mistaken for
    a write because a `>` appears elsewhere in the line. Newlines separate
    commands too. Returns None when the command cannot be tokenised.
    """
    lexer = shlex.shlex(plain_commands(command), posix=True, punctuation_chars=True)
    lexer.commenters = ""
    lexer.whitespace_split = True
    try:
        tokens = list(lexer)
    except ValueError:
        return None
    out, words, targets, i = [], [], [], 0
    while i < len(tokens):
        tok = tokens[i]
        if tok in SEGMENT_OPS:
            if words or targets:
                out.append((words, targets))
            words, targets = [], []
        elif tok in REDIRECT_OPS:
            if i + 1 < len(tokens):
                nxt = tokens[i + 1]
                if not (tok == ">&" and (nxt.isdigit() or nxt == "-")):
                    targets.append(nxt)
                i += 1
            if words and words[-1].isdigit():
                words.pop()  # the file descriptor of `2>`
        elif tok in INPUT_OPS:
            i += 1  # the file read or the here-document word: not written
        else:
            words.append(tok.lstrip("`").rstrip("`") if tok.startswith("`") or tok.endswith("`") else tok)
        i += 1
    if words or targets:
        out.append((words, targets))
    return out


def check_targets(tokens: list[str], dirs: list[pathlib.Path], root: pathlib.Path, cfg: dict,
                  locks: dict[str, str], tree_wide: bool) -> None:
    for tok in tokens:
        # The word itself (a quoted name may hold spaces), then the words of a
        # quoted nested command.
        for piece in dict.fromkeys([tok] + re.split(r"[<>|;&\s]+", tok)):
            if not piece or piece.startswith("-") or len(piece) > 1000:
                continue
            for cwd in dirs:
                check_target(piece, cwd, root, cfg, locks, tree_wide)


def check_target(piece: str, cwd: pathlib.Path, root: pathlib.Path, cfg: dict, locks: dict[str, str],
                 tree_wide: bool) -> None:
    rel = rel_path(piece, cwd, root)
    if rel is None:
        return
    if rel in locks:
        deny(f"this command may write {rel}, which is locked ({lock_reason(locks[rel])}).")
    pat = matches(rel, cfg["protected"])
    if pat:
        deny(f"this command may write {rel}, which is protected (pattern '{pat}').")
    if matches(rel, cfg["signoff_files"]):
        deny(f"this command may write {rel}, which holds sign-offs. Change it with the edit or "
             "write tool so the change can be checked.")
    if tree_wide and (root / rel).is_dir():
        prefix = "" if rel == "." else rel.rstrip("/") + "/"
        inside = sorted(f for f in locks if f.startswith(prefix))
        if inside:
            deny(f"this command acts on the directory {rel}, which holds locked files "
                 f"({', '.join(inside[:3])}{', ...' if len(inside) > 3 else ''}).")


def normalise_claude(event: dict) -> tuple[str, dict, str]:
    name = event.get("tool_name", "")
    ti = event.get("tool_input", {}) or {}
    cwd = event.get("cwd") or os.getcwd()
    if name == "Write":
        return "write", {"filePath": ti.get("file_path"), "content": ti.get("content", "")}, cwd
    if name == "Edit":
        return "edit", {"filePath": ti.get("file_path"), "oldString": ti.get("old_string", ""),
                        "newString": ti.get("new_string", ""), "replaceAll": ti.get("replace_all", False)}, cwd
    if name == "MultiEdit":
        return "multiedit", {"filePath": ti.get("file_path"), "edits": ti.get("edits", [])}, cwd
    if name == "NotebookEdit":
        return "patch", {"filePath": ti.get("notebook_path")}, cwd
    if name == "Bash":
        return "bash", {"command": ti.get("command", "")}, cwd
    if name in ("Skill", "SlashCommand"):
        return "skill", {"name": ti.get("skill") or ti.get("command") or ti.get("name") or ""}, cwd
    return "other", {}, cwd


def main() -> int:
    raw = sys.stdin.read()
    try:
        event = json.loads(raw) if raw.strip() else {}
        if "--claude" in sys.argv:
            tool, args, cwd = normalise_claude(event)
        else:
            tool, args, cwd = event.get("tool", ""), event.get("args", {}) or {}, event.get("cwd") or os.getcwd()
        tool = tool.lower()
        cwdp = pathlib.Path(cwd).resolve()  # a relative cwd would put every path "outside the project"
        root = pathlib.Path(event["root"]).resolve() if event.get("root") and "--claude" not in sys.argv \
            else find_root(cwdp)
        cfg = load_config(root)
        if tool in ("write", "edit", "multiedit"):
            check_write(tool, args, args.get("filePath") or "", cwdp, root, cfg)
        elif tool == "patch":
            paths = [args.get("filePath")] if args.get("filePath") else []
            paths += re.findall(r"^\*\*\* (?:Update|Add|Delete) File:\s*(.+)$", args.get("patchText", ""), re.M)
            paths += re.findall(r"^\*\*\* Move to:\s*(.+)$", args.get("patchText", ""), re.M)
            for p in paths:
                check_write("patch", args, p.strip(), cwdp, root, cfg)
        elif tool in ("skill", "command"):
            # The model invoking a command (Claude Code's Skill tool; OpenCode's
            # skill tool through the plugin). A person typing it is not a tool call.
            name = str(args.get("name", "")).strip().lstrip("/").split()[0:1]
            name = name[0].split(":")[-1] if name else ""
            if name in HUMAN_ONLY_COMMANDS:
                deny(f"/{name} is for people only: the person types it in the TUI. Tell them what is ready "
                     "for their decision instead.")
        elif tool == "bash":
            # OpenCode's bash tool can run the command in another directory
            # (`workdir`). Relative paths in the command are relative to it,
            # while locks are still looked up from the project root.
            run_dir = cwdp
            if args.get("workdir"):
                wd = pathlib.Path(args["workdir"])
                run_dir = pathlib.Path(os.path.normpath(wd if wd.is_absolute() else cwdp / wd))
                if rel_path(str(run_dir), cwdp, root) is None:
                    deny(f"this command would run in {run_dir}, outside the project; run it from inside "
                         "the project so its writes can be checked.")
            check_bash(args.get("command", ""), run_dir, root, cfg)
    except SystemExit:
        raise
    except Exception as exc:  # fail closed
        print(f"open-pdd guard: internal error ({exc!r}); refusing the call to be safe.", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
