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
}

pub fn run_command(cmd: &[String], cwd: &Path) -> Result<Run, String> {
    let (prog, args) = cmd.split_first().ok_or("empty command")?;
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
    })
}

fn strip_ansi(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").unwrap())
        .replace_all(s, "")
        .into_owned()
}

fn save(l: &Loaded, name: &str, text: &str) {
    let _ = try_save(l, name, text);
}

fn try_save(l: &Loaded, name: &str, text: &str) -> Result<(), String> {
    let dir = l.results_dir();
    let path = dir.join(name);
    std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&path, text))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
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
    let run = match run_command(&cmd, &ws) {
        Ok(r) => r,
        Err(e) => {
            f.error("", format!("{e}. {}", backend.install_hint()));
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
        for line in run
            .output
            .lines()
            .filter(|l| l.starts_with("error"))
            .take(20)
        {
            f.error("", line.to_string());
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
    let version = backend.tool_version(&ws);
    let mut data = json!({
        "command": cmd,
        "results": parse.results.iter().map(|(v, e)| json!({"verified": v, "errors": e})).collect::<Vec<_>>(),
        "prover": backend.name(),
        "prover_version": version,
    });
    if backend.name() == "verus" {
        // Kept for the receipt's historical field name (docs/cli.md: the
        // data fields may grow, existing readers stay valid).
        data["verus_version"] = json!(version);
    }
    f.into_result("verify", summary, data)
}

pub fn test(l: &Loaded) -> GateResult {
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
    f.into_result(
        "test",
        format!("{passed} passed, {failed} failed"),
        json!({"command": cmd, "passed": passed, "failed": failed}),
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
    let same_file = |a: &str, b: &str| {
        let (pa, pb) = (l.resolve(a), l.resolve(b));
        match (pa.canonicalize(), pb.canonicalize()) {
            (Ok(x), Ok(y)) => x == y,
            _ => lexical(&pa) == lexical(&pb),
        }
    };
    if l.cfg.sources.spec.iter().any(|s| same_file(s, &spec.file)) {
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
        if !l.cfg.sources.spec.iter().any(|s| same_file(s, &m.file)) {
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

    let mut results = Vec::new();
    let mut outcome = || -> Result<(), String> {
        let base = run_command(&cmd, &work)?;
        if !p.backend.baseline_run_ok(&base) {
            save(l, "mutate-baseline-output.txt", &base.output);
            return Err(format!(
                "the unmutated code does not verify; see {}/mutate-baseline-output.txt",
                l.cfg.results.dir
            ));
        }
        for m in &spec.mutants {
            std::fs::write(&target, original.replacen(&m.from, &m.to, 1))
                .map_err(|e| e.to_string())?;
            let r = run_command(&cmd, &work)?;
            // Caught only if the prover ran and reported a verification
            // error, not if the mutant merely broke the build.
            let status = match p.backend.mutant_outcome(r.ok, &r.output) {
                MutantOutcome::Survived => "survived",
                MutantOutcome::VerificationError => "caught",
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
                failed_in: None,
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
            _ => {}
        }
    }
    let caught = results.iter().filter(|r| r.status == "caught").count();
    let data = json!({"command": cmd, "mutants": results});
    if let Err(e) = try_save(
        l,
        "mutate-mutants.json",
        &serde_json::to_string_pretty(&data["mutants"]).unwrap_or_default(),
    ) {
        f.error("", e);
    }
    f.into_result(
        "mutate",
        format!(
            "{caught} of {} mutants caught by the specification",
            spec.mutants.len() + spec.spec_mutants.len()
        ),
        data,
    )
}

const SKIP: &[&str] = &["target", ".verus", ".git"];

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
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
fn remove_copy(work: &Path) -> Result<(), String> {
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
fn clean_up(work: &Path, f: &mut Findings) {
    if let Err(e) = remove_copy(work) {
        f.warn("", format!("{e}; remove it by hand"));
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
