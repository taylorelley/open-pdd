//! Gates that run external tools: `verify` (Verus), `test` (cargo test) and
//! `mutate` (planted bugs must be rejected by Verus).

use crate::backend::MutantOutcome;
use crate::config::Loaded;
use crate::project::{rel_path, Project};
use crate::report::{Findings, GateResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub struct Run {
    pub ok: bool,
    pub output: String,
    /// Exit code, or None when the command was killed by a signal.
    pub code: Option<i32>,
}

pub fn run_command(cmd: &[String], cwd: &Path) -> Result<Run, String> {
    let (prog, args) = cmd.split_first().ok_or("empty command")?;
    // Starting a program in a directory that is not there fails with the same
    // error as a program that is not there.
    if !cwd.is_dir() {
        return Err(format!(
            "could not run `{}`: the directory `{}` does not exist",
            cmd.join(" "),
            cwd.display()
        ));
    }
    let out = Command::new(prog)
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("could not run `{}`: {e}", cmd.join(" ")))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(Run {
        ok: out.status.success(),
        output: strip_ansi(&text),
        code: out.status.code(),
    })
}

fn strip_ansi(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").unwrap())
        .replace_all(s, "")
        .into_owned()
}

pub(crate) fn save(l: &Loaded, name: &str, text: &str) {
    let _ = try_save(l, name, text);
}

pub(crate) fn try_save(l: &Loaded, name: &str, text: &str) -> Result<(), String> {
    let dir = l.results_dir();
    let path = dir.join(name);
    std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&path, text))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Whether a run failed because the prover is not installed, rather than
/// because it rejected anything.
fn prover_missing(run: &Result<Run, String>) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    match run {
        Err(e) => e.contains("No such file or directory"),
        Ok(r) if r.ok => false,
        Ok(r) => RE
            .get_or_init(|| {
                Regex::new(r"(?m)^error: no such command: `(verus|kani)`|\b(verus|cargo-kani|frama-c|cbmc): (command )?not found$")
                    .unwrap()
            })
            .is_match(&r.output),
    }
}

pub fn verify(p: &Project) -> GateResult {
    let l = &p.loaded;
    let mut f = Findings::default();
    let backend = match crate::backend::select(&l.cfg) {
        Ok(b) => b,
        Err(e) => {
            f.error("", e);
            return f.into_result("verify", "backend not available", json!(null));
        }
    };
    let files: Vec<String> = p.sources.iter().map(|s| s.rel.clone()).collect();
    let cmd = if l.cfg.verify.command.is_empty() {
        backend.default_verify_command(l, &files)
    } else {
        l.cfg.verify.command.clone()
    };
    let ws = l.workspace();
    // Cargo does not run Verus again on a package it has already built, and
    // then prints no result. That is not a verdict: clear the package's own
    // build and ask again.
    let first = run_command(&cmd, &ws).map(|r| {
        let cached = r.ok
            && cmd.starts_with(&["cargo".into(), "verus".into()])
            && backend.parse_verify(&r.output).results.is_empty();
        let clean = ["cargo", "clean", "-p", &l.cfg.project.package].map(String::from);
        if cached && run_command(&clean, &ws).is_ok_and(|c| c.ok) {
            run_command(&cmd, &ws).unwrap_or(r)
        } else {
            r
        }
    });
    if prover_missing(&first) {
        // A command of the project's own may be what is missing: say which.
        let why = match &first {
            Ok(r) => {
                save(l, "verify-output.txt", &r.output);
                String::new()
            }
            Err(e) => format!("{e}. "),
        };
        let name = backend.display_name();
        let hint = backend.install_hint(&l.dir);
        f.error("", format!("nothing was proved. {why}{hint}"));
        return f.into_result("verify", format!("{name} is not installed"), json!(null));
    }
    let run = match first {
        Ok(r) => r,
        Err(e) => {
            let hint = if ws.is_dir() {
                backend.install_hint(&l.dir)
            } else {
                "Check `workspace` under [project] in open-pdd.toml.".into()
            };
            f.error("", format!("{e}. {hint}"));
            return f.into_result(
                "verify",
                format!("{} did not run", backend.display_name()),
                json!(null),
            );
        }
    };
    save(l, "verify-output.txt", &run.output);
    let parse = backend.parse_verify(&run.output);
    if !run.ok {
        f.error(
            "",
            format!(
                "`{}` failed; see {}/verify-output.txt",
                cmd.join(" "),
                l.cfg.results.dir
            ),
        );
        for (at, message) in prover_errors(&run.output).into_iter().take(20) {
            f.error(at, message);
        }
    }
    if parse.results.is_empty() {
        f.error("", backend.no_result_message());
    } else {
        if parse.errors > 0 {
            f.error(
                "",
                format!(
                    "{} reported {} errors",
                    backend.display_name(),
                    parse.errors
                ),
            );
        }
        // `0 verified, 0 errors` is what a crate with nothing in verus!, or
        // one the prover was told to skip, prints.
        if backend.name() == "verus" && parse.results.iter().all(|r| r.0 == 0) {
            f.error("", "Verus verified nothing: 0 items checked");
        }
        if parse.unknown > 0 {
            f.error(
                "",
                format!(
                    "{} left {} goal(s) undecided (timeout or limit): unproved is not proved",
                    backend.display_name(),
                    parse.unknown
                ),
            );
        }
    }
    let summary = if parse.results.is_empty() {
        parse.summary
    } else {
        format!("{} ({})", parse.summary, l.cfg.project.package)
    };
    let compiled = check_compiled(p, run.ok, &mut f);
    let version = backend.tool_version(&ws);
    let mut data = json!({
        "command": cmd,
        "results": parse.results.iter().map(|(v, e)| json!({"verified": v, "errors": e})).collect::<Vec<_>>(),
        "prover": backend.name(),
        "prover_version": version,
        "compiled_files": compiled,
    });
    if backend.name() == "verus" {
        // Kept for the receipt's historical field name (docs/cli.md: the
        // data fields may grow, existing readers stay valid).
        data["verus_version"] = json!(version);
    }
    f.into_result("verify", summary, data)
}

/// Compare the files the compiler says it read with the source inventory.
/// The module tree is checked from the text too (`crate::structure`); this
/// takes the compiler's word instead of ours. Returns how many it read.
fn check_compiled(p: &Project, ran: bool, f: &mut Findings) -> Option<usize> {
    if !ran || p.loaded.cfg.backend.language != "rust" {
        return None;
    }
    let (n, extra) = crate::structure::unlisted_compiled_files(p)?;
    for x in extra {
        f.error(
            "",
            format!("the compiler read {x}, which is not under [sources]: no gate has checked it"),
        );
    }
    Some(n)
}

/// Test names and verdicts from `cargo test` output (`test a::b ... ok`).
fn test_verdicts(output: &str) -> std::collections::BTreeMap<String, bool> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?m)^test (\S+)(?: - should panic)? \.\.\. (ok|FAILED|ignored)").unwrap()
    });
    let mut out = std::collections::BTreeMap::new();
    for c in re.captures_iter(output).filter(|c| &c[2] != "ignored") {
        let name = c[1].rsplit("::").next().unwrap_or(&c[1]).to_string();
        // Two tests of one name in different files: both must pass.
        let ok = &c[2] == "ok";
        out.entry(name).and_modify(|v| *v &= ok).or_insert(ok);
    }
    out
}

pub fn test(p: &Project) -> GateResult {
    let l = &p.loaded;
    let mut f = Findings::default();
    let cmd = l.test_command();
    let run = match run_command(&cmd, &l.workspace()) {
        Ok(r) => r,
        Err(e) => {
            f.error("", e);
            return f.into_result("test", "tests did not run", json!(null));
        }
    };
    save(l, "test-output.txt", &run.output);
    static RE: OnceLock<Regex> = OnceLock::new();
    let re =
        RE.get_or_init(|| Regex::new(r"test result: \w+\. (\d+) passed; (\d+) failed").unwrap());
    let (mut passed, mut failed) = (0u64, 0u64);
    for c in re.captures_iter(&run.output) {
        passed += c[1].parse::<u64>().unwrap_or(0);
        failed += c[2].parse::<u64>().unwrap_or(0);
    }
    if !run.ok || failed > 0 {
        f.error(
            "",
            format!(
                "`{}` failed: {failed} tests failed; see {}/test-output.txt",
                cmd.join(" "),
                l.cfg.results.dir
            ),
        );
    }
    if passed == 0 && run.ok {
        f.warn("", "no tests ran");
    }
    check_compiled(p, run.ok, &mut f);
    // Each tested requirement needs a citing test that ran and passed. Only
    // `cargo test` output names its tests; for others the count stands.
    let verdicts = test_verdicts(&run.output);
    let mut by_req = serde_json::Map::new();
    if !verdicts.is_empty() {
        let fns = crate::links::test_fns(p);
        for r in &p.requirements {
            let ran: Vec<&str> = fns
                .iter()
                .filter(|t| t.cites.contains(&r.id) && verdicts.get(&t.name) == Some(&true))
                .map(|t| t.name.as_str())
                .collect();
            if ran.is_empty() && r.evidence.as_deref() == Some("tested") {
                f.error(
                    "",
                    format!(
                        "{} is labelled tested but no test that cites it ran and passed",
                        r.id
                    ),
                );
            }
            if !ran.is_empty() {
                by_req.insert(r.id.clone(), json!(ran));
            }
        }
    }
    f.into_result(
        "test",
        format!("{passed} passed, {failed} failed"),
        json!({"command": cmd, "passed": passed, "failed": failed, "passed_by_requirement": by_req}),
    )
}

#[derive(Deserialize)]
pub struct MutantsFile {
    pub file: String,
    pub mutants: Vec<Mutant>,
    /// Planted errors in the specification itself, each of which a named
    /// proof function (a safety lemma) must reject. Optional.
    #[serde(default)]
    pub spec_mutants: Vec<SpecMutant>,
}

/// A planted error in a spec file. It counts as caught only if Verus reports
/// an error located inside every function named in `expect_fail_in`, which
/// shows the safety lemmas, not only the "code equals spec" contracts, would
/// notice a wrong specification (for example a wrong protocol).
#[derive(Deserialize, Serialize, Clone)]
pub struct SpecMutant {
    pub id: String,
    pub req: String,
    pub what: String,
    pub file: String,
    pub from: String,
    pub to: String,
    pub expect_fail_in: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Mutant {
    pub id: String,
    pub req: String,
    pub what: String,
    pub from: String,
    pub to: String,
}

/// Verus errors that come from its built-in checks, not from a contract.
fn is_built_in_error(e: &str) -> bool {
    const KINDS: &[&str] = &[
        "possible arithmetic underflow/overflow",
        "possible division by zero",
        "possible bit shift underflow/overflow",
        "decreases not satisfied",
    ];
    KINDS.iter().any(|k| e.starts_with(k))
}

#[derive(Serialize)]
struct MutantResult {
    id: String,
    req: String,
    what: String,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    expect_fail_in: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failed_in: Option<Vec<String>>,
    /// Implementation mutants only: whether Verus reported a postcondition
    /// failure inside a function bound by a `[[contract]]`. A mutant rejected
    /// only by a private invariant, assertion or helper contract is still
    /// `caught`, but this is false and the gate warns, because that rejection
    /// does not show the public specification notices the bug.
    #[serde(skip_serializing_if = "Option::is_none")]
    contract_failure: Option<bool>,
    /// Implementation mutants only: each Verus error as `message (in fn)`.
    #[serde(skip_serializing_if = "Option::is_none")]
    errors: Option<Vec<String>>,
}

/// Each Verus error in `output` with the functions of `text` (the file Verus
/// checked, `file_suffix` as in `Backend::failing_functions`) its locations fall in:
/// `(message, function)` pairs, in order, without duplicates. An error with
/// no location in that file gives `(message, "")`.
pub fn error_locations(output: &str, text: &str, file_suffix: &str) -> Vec<(String, String)> {
    static ERR: OnceLock<Regex> = OnceLock::new();
    static LOC: OnceLock<Regex> = OnceLock::new();
    let err = ERR.get_or_init(|| Regex::new(r"^\s*error(?:\[\w+\])?:\s*(.+?)\s*$").unwrap());
    let loc = LOC.get_or_init(|| Regex::new(r"-->\s+(\S+?):(\d+):\d+").unwrap());
    let headers = crate::rust::fn_headers(text);
    let want = file_suffix.trim_start_matches("./");
    let mut out: Vec<(String, String)> = Vec::new();
    let mut current: Option<(String, bool)> = None; // (message, located yet)
    let push = |pair: (String, String), out: &mut Vec<(String, String)>| {
        if !out.contains(&pair) {
            out.push(pair);
        }
    };
    for line in output.lines() {
        if let Some(c) = err.captures(line) {
            if let Some((m, false)) = current.take() {
                push((m, String::new()), &mut out);
            }
            let msg = c[1].to_string();
            current = (!msg.starts_with("aborting due to")).then_some((msg, false));
        } else if let (Some(c), Some((msg, located))) = (loc.captures(line), current.as_mut()) {
            let path = c[1].replace('\\', "/");
            if !(path == want || path.ends_with(&format!("/{want}"))) {
                continue;
            }
            let n: usize = c[2].parse().unwrap_or(0);
            if let Some(h) = headers
                .iter()
                .filter(|h| h.line <= n)
                .max_by_key(|h| h.line)
            {
                *located = true;
                push((msg.clone(), h.name.clone()), &mut out);
            }
        }
    }
    if let Some((m, false)) = current {
        push((m, String::new()), &mut out);
    }
    out
}

pub fn load_mutants(l: &Loaded) -> Result<MutantsFile, String> {
    let path = l.resolve(&l.cfg.mutate.file);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("invalid {}: {e}", path.display()))
}

pub fn mutate(p: &Project) -> GateResult {
    let l = &p.loaded;
    let mut f = Findings::default();
    let mfile = l.cfg.mutate.file.as_str();
    // Clear the per-mutant list first, so a run that stops early never
    // leaves an earlier run's entries looking current.
    if let Err(e) = try_save(l, "mutate-mutants.json", "[]") {
        f.error(
            "",
            format!("{e}; the per-mutant list could be stale, so mutation did not run"),
        );
        return f.into_result("mutate", "not run", json!(null));
    }
    let spec = match load_mutants(l) {
        Ok(s) => s,
        Err(e) => {
            f.error(mfile, e);
            return f.into_result("mutate", "no mutants", json!(null));
        }
    };
    if l.cfg
        .sources
        .spec
        .iter()
        .any(|s| same_file(l, s, &spec.file))
    {
        f.error(
            mfile,
            format!(
                "mutants change {}, a spec file; mutate the implementation, never the spec",
                spec.file
            ),
        );
    }
    let reqs = p.req_ids();
    for m in &spec.mutants {
        if !reqs.contains(&m.req) {
            f.error(
                mfile,
                format!("{} names {}, which is not a requirement", m.id, m.req),
            );
        }
    }
    for r in p
        .requirements
        .iter()
        .filter(|r| r.evidence.as_deref() == Some("proved"))
    {
        if !spec.mutants.iter().any(|m| m.req == r.id)
            && !spec.spec_mutants.iter().any(|m| m.req == r.id)
        {
            f.warn(
                mfile,
                format!(
                    "{} is proved but has no mutant, so nothing shows its spec would notice a bug",
                    r.id
                ),
            );
        }
    }
    let original = match std::fs::read_to_string(l.resolve(&spec.file)) {
        Ok(t) => t,
        Err(e) => {
            f.error(mfile, format!("cannot read {}: {e}", spec.file));
            return f.into_result("mutate", "no mutants run", json!(null));
        }
    };
    for m in &spec.mutants {
        let n = original.matches(&m.from).count();
        if n != 1 {
            f.error(
                mfile,
                format!(
                    "{}: 'from' text occurs {n} times in {}; it must occur exactly once",
                    m.id, spec.file
                ),
            );
        }
    }
    // Spec mutants: each targets a spec file and names proof functions
    // defined in that file that must reject it.
    let mut spec_texts: Vec<String> = Vec::new();
    let mut ids: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for m in spec
        .mutants
        .iter()
        .map(|m| m.id.as_str())
        .chain(spec.spec_mutants.iter().map(|m| m.id.as_str()))
    {
        if !ids.insert(m) {
            f.error(mfile, format!("mutant id {m} is used more than once"));
        }
    }
    for m in &spec.spec_mutants {
        if !reqs.contains(&m.req) {
            f.error(
                mfile,
                format!("{} names {}, which is not a requirement", m.id, m.req),
            );
        }
        if !l.cfg.sources.spec.iter().any(|s| same_file(l, s, &m.file)) {
            f.error(
                mfile,
                format!(
                    "{}: spec mutant changes {}, which is not a spec file; use 'mutants' for the implementation",
                    m.id, m.file
                ),
            );
        }
        let text = std::fs::read_to_string(l.resolve(&m.file)).unwrap_or_default();
        let n = text.matches(&m.from).count();
        if n != 1 {
            f.error(
                mfile,
                format!(
                    "{}: 'from' text occurs {n} times in {}; it must occur exactly once",
                    m.id, m.file
                ),
            );
        }
        if m.expect_fail_in.is_empty() {
            f.error(
                mfile,
                format!(
                    "{}: spec mutant must name at least one proof function in expect_fail_in",
                    m.id
                ),
            );
        }
        let proofs: Vec<String> = crate::rust::fn_headers(&text)
            .into_iter()
            .filter(|h| h.kind == crate::rust::FnKind::Proof)
            .map(|h| h.name)
            .collect();
        for name in &m.expect_fail_in {
            if !proofs.contains(name) {
                f.error(
                    mfile,
                    format!(
                        "{}: expect_fail_in names '{name}', which is not a proof fn in {}",
                        m.id, m.file
                    ),
                );
            }
        }
        spec_texts.push(text);
    }
    if f.has_errors() {
        return f.into_result(
            "mutate",
            "mutants file has errors; nothing run",
            json!(null),
        );
    }

    // Work on a copy of the workspace so the real tree is never changed.
    let ws = l.workspace();
    let (ws_abs, cfg_abs) = match (ws.canonicalize(), l.dir.canonicalize()) {
        (Ok(a), Ok(b)) => (a, b),
        _ => {
            f.error("", "cannot resolve the workspace directory");
            return f.into_result("mutate", "not run", json!(null));
        }
    };
    // The mutated file must be inside the copy, never the real tree.
    if cfg_abs.strip_prefix(&ws_abs).is_err() {
        f.error(
            l.config_rel(),
            format!(
                "the config directory {} is not inside the workspace {}; mutation needs it there",
                cfg_abs.display(),
                ws_abs.display()
            ),
        );
        return f.into_result("mutate", "not run", json!(null));
    }
    let crate_rel = rel_path(&ws_abs, &cfg_abs);
    let work = std::env::temp_dir().join(format!("open-pdd-mutate-{}", std::process::id()));
    if let Err(e) = remove_copy(&work) {
        f.error("", e);
        return f.into_result("mutate", "not run", json!(null));
    }
    if let Err(e) = copy_tree(&ws_abs, &work) {
        clean_up(&work, &mut f);
        f.error("", format!("cannot copy the workspace: {e}"));
        return f.into_result("mutate", "not run", json!(null));
    }
    let target: PathBuf = work.join(&crate_rel).join(&spec.file);
    // The target must be a regular file (not a symlink) whose full resolved
    // path is inside the copy, so writes can never reach the real tree.
    let not_link = std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_file());
    let inside = not_link
        && match (target.canonicalize(), work.canonicalize()) {
            (Ok(t), Ok(w)) => t.starts_with(w),
            _ => false,
        };
    if !inside {
        clean_up(&work, &mut f);
        f.error(
            mfile,
            format!("{} does not resolve inside the workspace copy", spec.file),
        );
        return f.into_result("mutate", "not run", json!(null));
    }
    let mut spec_targets: Vec<PathBuf> = Vec::new();
    for m in &spec.spec_mutants {
        let t = work.join(&crate_rel).join(&m.file);
        let ok = std::fs::symlink_metadata(&t).is_ok_and(|md| md.file_type().is_file())
            && match (t.canonicalize(), work.canonicalize()) {
                (Ok(a), Ok(w)) => a.starts_with(w),
                _ => false,
            };
        if !ok {
            clean_up(&work, &mut f);
            f.error(
                mfile,
                format!(
                    "{}: {} does not resolve inside the workspace copy",
                    m.id, m.file
                ),
            );
            return f.into_result("mutate", "not run", json!(null));
        }
        spec_targets.push(t);
    }
    let files: Vec<String> = p.sources.iter().map(|s| s.rel.clone()).collect();
    let cmd = if !l.cfg.mutate.command.is_empty() {
        l.cfg.mutate.command.clone()
    } else if l.cfg.verify.command.is_empty() {
        p.backend.default_verify_command(l, &files)
    } else {
        l.cfg.verify.command.clone()
    };
    let core_suffix = {
        let s = format!(
            "{}/{}",
            crate_rel.trim_end_matches('/'),
            spec.file.trim_start_matches("./")
        );
        s.trim_start_matches('/').to_string()
    };
    let contract_fns: std::collections::BTreeSet<String> =
        l.cfg.contracts.iter().map(|c| c.func.clone()).collect();

    let mut results = Vec::new();
    let mut outcome = || -> Result<(), String> {
        let base = run_command(&cmd, &work);
        if prover_missing(&base) {
            return Err(format!(
                "no mutant was tried: {} is not installed (see verify)",
                p.backend.display_name()
            ));
        }
        let base = base?;
        if !p.backend.baseline_run_ok(&base) {
            save(l, "mutate-baseline-output.txt", &base.output);
            return Err(format!(
                "the unmutated code does not verify; see {}/mutate-baseline-output.txt",
                l.cfg.results.dir
            ));
        }
        for m in &spec.mutants {
            let mutated = original.replacen(&m.from, &m.to, 1);
            std::fs::write(&target, &mutated).map_err(|e| e.to_string())?;
            let r = run_command(&cmd, &work)?;
            // Caught only if the prover ran and reported a verification
            // error, not if the mutant merely broke the build. The output is
            // kept for every rejected mutant so a reviewer can see where it
            // failed. For Verus, each error is also located, and a rejection
            // with no postcondition failure in a [[contract]] function is
            // flagged (contract_failure: false).
            let (mut failed_in, mut errors, mut contract_failure) = (None, None, None);
            let status = match p.backend.mutant_outcome(r.ok, &r.output) {
                MutantOutcome::Survived => "survived",
                MutantOutcome::VerificationError => {
                    save(l, &format!("mutate-{}-output.txt", m.id), &r.output);
                    if p.backend.name() == "verus" {
                        let located = error_locations(&r.output, &mutated, &core_suffix);
                        let fns: std::collections::BTreeSet<String> = located
                            .iter()
                            .filter(|(_, f)| !f.is_empty())
                            .map(|(_, f)| f.clone())
                            .collect();
                        contract_failure = Some(located.iter().any(|(msg, f)| {
                            msg.starts_with("postcondition not satisfied")
                                && contract_fns.contains(f)
                        }));
                        failed_in = Some(fns.into_iter().collect());
                        errors = Some(
                            located
                                .iter()
                                .map(|(msg, f)| {
                                    if f.is_empty() {
                                        msg.clone()
                                    } else {
                                        format!("{msg} (in {f})")
                                    }
                                })
                                .collect(),
                        );
                    } else if p.backend.locates_functions() {
                        failed_in = Some(p.backend.failing_functions(
                            &r.output,
                            &mutated,
                            &core_suffix,
                        ));
                    }
                    "caught"
                }
                MutantOutcome::Invalid => {
                    save(l, &format!("mutate-{}-output.txt", m.id), &r.output);
                    "invalid"
                }
            };
            results.push(MutantResult {
                id: m.id.clone(),
                req: m.req.clone(),
                what: m.what.clone(),
                status,
                expect_fail_in: None,
                failed_in,
                contract_failure,
                errors,
            });
            std::fs::write(&target, &original).map_err(|e| e.to_string())?;
        }
        for ((m, text), t) in spec.spec_mutants.iter().zip(&spec_texts).zip(&spec_targets) {
            let mutated = text.replacen(&m.from, &m.to, 1);
            std::fs::write(t, &mutated).map_err(|e| e.to_string())?;
            let r = run_command(&cmd, &work)?;
            let suffix = format!(
                "{}/{}",
                crate_rel.trim_end_matches('/'),
                m.file.trim_start_matches("./")
            );
            let suffix = suffix.trim_start_matches('/').to_string();
            let failed = if p.backend.locates_functions() {
                p.backend.failing_functions(&r.output, &mutated, &suffix)
            } else {
                // Backends that do not report function locations cannot
                // attribute a rejection to the named safety lemmas; every
                // named lemma is then "not failed in", i.e. missed.
                Vec::new()
            };
            let status = match p.backend.mutant_outcome(r.ok, &r.output) {
                MutantOutcome::Survived => "survived",
                MutantOutcome::VerificationError => {
                    if m.expect_fail_in.iter().all(|n| failed.contains(n)) {
                        "caught"
                    } else {
                        save(l, &format!("mutate-{}-output.txt", m.id), &r.output);
                        "missed"
                    }
                }
                MutantOutcome::Invalid => {
                    save(l, &format!("mutate-{}-output.txt", m.id), &r.output);
                    "invalid"
                }
            };
            results.push(MutantResult {
                id: m.id.clone(),
                req: m.req.clone(),
                what: m.what.clone(),
                status,
                expect_fail_in: Some(m.expect_fail_in.clone()),
                failed_in: Some(failed),
                contract_failure: None,
                errors: None,
            });
            std::fs::write(t, text).map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    let res = outcome();
    clean_up(&work, &mut f);
    if let Err(e) = res {
        f.error("", e);
    }
    // A requirement that rests on the prover's own checks (no overflow, no
    // panic) is noticed by those checks, not by a postcondition.
    let links = crate::links::proof_links(p);
    let built_in = |r: &MutantResult| {
        r.contract_failure == Some(false)
            && links.get(&r.req).is_some_and(|ls| {
                !ls.is_empty() && ls.iter().all(|l| l.kind == crate::links::LinkKind::BuiltIn)
            })
            && r.errors.as_ref().is_some_and(|es| {
                es.iter().any(|e| is_built_in_error(e))
                    && es
                        .iter()
                        .all(|e| is_built_in_error(e) || e.contains("could not compile"))
            })
    };
    for r in &results {
        match r.status {
            "survived" => f.error(
                mfile,
                format!(
                    "{} [{}] {}: SURVIVED, the spec is too weak to notice this bug",
                    r.id, r.req, r.what
                ),
            ),
            "invalid" => f.error(
                mfile,
                format!(
                    "{} [{}] {}: did not reach verification (fix the mutant, not the spec)",
                    r.id, r.req, r.what
                ),
            ),
            "missed" => {
                let want = r.expect_fail_in.clone().unwrap_or_default();
                let got = r.failed_in.clone().unwrap_or_default();
                let missing: Vec<String> = want.into_iter().filter(|n| !got.contains(n)).collect();
                f.error(
                    mfile,
                    format!(
                        "{} [{}] {}: rejected, but not by {} (errors were in: {})",
                        r.id,
                        r.req,
                        r.what,
                        missing.join(", "),
                        if got.is_empty() {
                            "no function in that file".to_string()
                        } else {
                            got.join(", ")
                        }
                    ),
                )
            }
            "caught" if r.contract_failure == Some(false) && !built_in(r) => f.warn(
                mfile,
                format!(
                    "{} [{}] {}: rejected, but Verus reported no postcondition failure in a function \
                     with a [[contract]] (errors: {}). A private invariant, assertion or helper \
                     contract caught it, which does not show the public specification notices this \
                     bug: review {}/mutate-{}-output.txt",
                    r.id,
                    r.req,
                    r.what,
                    r.errors.clone().unwrap_or_default().join("; "),
                    l.cfg.results.dir,
                    r.id
                ),
            ),
            _ => {}
        }
    }
    let caught = results.iter().filter(|r| r.status == "caught").count();
    let total = spec.mutants.len() + spec.spec_mutants.len();
    let n = |f: &dyn Fn(&&MutantResult) -> bool| results.iter().filter(f).count();
    let by_contract = n(&|r| r.status == "caught" && r.contract_failure == Some(true));
    let by_lemma = n(&|r| r.status == "caught" && r.expect_fail_in.is_some());
    let by_built_in = n(&|r| r.status == "caught" && built_in(r));
    let inside = n(&|r| r.status == "caught" && r.contract_failure == Some(false) && !built_in(r));
    // "Rejected" is not "the specification noticed": say which it was.
    let mut parts = Vec::new();
    for (k, what) in [
        (by_contract, "by a bound contract"),
        (by_lemma, "by a named lemma"),
        (
            by_built_in,
            "by the built-in check its requirement rests on",
        ),
        (
            inside,
            "only by an internal check, which does not show the specification notices",
        ),
    ] {
        if k > 0 {
            parts.push(format!("{k} {what}"));
        }
    }
    let summary = format!(
        "{caught} of {total} mutants rejected{}",
        if parts.is_empty() {
            String::new()
        } else {
            format!(": {}", parts.join(", "))
        }
    );
    let data = json!({
        "command": cmd,
        "rejected": caught,
        "total": total,
        "by_contract": by_contract,
        "by_lemma": by_lemma,
        "by_built_in": by_built_in,
        "internal_only": inside,
        "mutants": results,
    });
    if let Err(e) = try_save(
        l,
        "mutate-mutants.json",
        &serde_json::to_string_pretty(&data["mutants"]).unwrap_or_default(),
    ) {
        f.error("", e);
    }
    f.into_result("mutate", summary, data)
}

const SKIP: &[&str] = &["target", ".verus", ".git"];

pub(crate) fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        if SKIP.iter().any(|s| name == *s) {
            continue;
        }
        let ty = e.file_type()?;
        let dest = to.join(&name);
        if ty.is_dir() {
            copy_tree(&e.path(), &dest)?;
        } else if ty.is_file() {
            std::fs::copy(e.path(), dest)?;
        } else if ty.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(e.path())?, dest)?;
        }
    }
    Ok(())
}

/// Remove the temporary workspace copy. A copy that is already gone is fine.
pub(crate) fn remove_copy(work: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(work) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!(
            "cannot remove the workspace copy {}: {e}",
            work.display()
        )),
    }
}

/// Remove the copy after a run, warning (not failing the gate) if it stays.
pub(crate) fn clean_up(work: &Path, f: &mut Findings) {
    if let Err(e) = remove_copy(work) {
        f.warn("", format!("{e}; remove it by hand"));
    }
}

/// Whether two config-relative paths name the same file: canonical paths
/// when both exist, lexical comparison (`src/./spec.rs` equals
/// `src/spec.rs`) otherwise.
pub(crate) fn same_file(l: &Loaded, a: &str, b: &str) -> bool {
    let (pa, pb) = (l.resolve(a), l.resolve(b));
    match (pa.canonicalize(), pb.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => lexical(&pa) == lexical(&pb),
    }
}

/// A path with `.` components removed and `..` applied, without touching disk.
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// The `error` lines of a compiler's output, each with the `file:line` that
/// its `-->` line gives.
fn prover_errors(output: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = output.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if !l.starts_with("error") {
            continue;
        }
        let next = lines.get(i + 1).map_or("", |n| n.trim_start());
        let at = next.strip_prefix("--> ").unwrap_or("").trim();
        // `src/a.rs:15:9`: the column is noise here.
        let at = at.rsplit_once(':').map_or(at, |(file_line, _)| file_line);
        let message = l.strip_prefix("error: ").unwrap_or(l);
        out.push((at.to_string(), message.to_string()));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn prover_errors_carry_their_place() {
        let out = "error: postcondition not satisfied\n  --> src/verified.rs:15:9\n   |\n\
                   error[E0425]: cannot find value\n --> src/a.rs:2:1\nerror: could not compile `x`\n";
        let got = super::prover_errors(out);
        let want = [
            ("src/verified.rs:15", "postcondition not satisfied"),
            ("src/a.rs:2", "error[E0425]: cannot find value"),
            ("", "could not compile `x`"),
        ];
        let want = want.map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(got, want.to_vec());
    }
}
