//! Gates that run external tools: `verify` (Verus), `test` (cargo test) and
//! `mutate` (planted bugs must be rejected by Verus).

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

fn verus_results(output: &str) -> Vec<(u64, u64)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"verification results::\s*(\d+) verified,\s*(\d+) errors?").unwrap()
    })
    .captures_iter(output)
    .map(|c| (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0)))
    .collect()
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

/// Best-effort tool identification for the receipt.
fn verus_version(cwd: &Path) -> Option<String> {
    let r = run_command(&["verus".into(), "--version".into()], cwd).ok()?;
    let lines: Vec<String> = r
        .output
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("Version:") || l.starts_with("Toolchain:"))
        .map(String::from)
        .collect();
    (!lines.is_empty()).then(|| lines.join(", "))
}

pub fn verify(l: &Loaded) -> GateResult {
    let mut f = Findings::default();
    let cmd = l.verify_command();
    let ws = l.workspace();
    let run = match run_command(&cmd, &ws) {
        Ok(r) => r,
        Err(e) => {
            f.error(
                "",
                format!(
                    "{e}. Install the pinned Verus with scripts/setup-verus.sh and put it on PATH."
                ),
            );
            return f.into_result("verify", "Verus did not run", json!(null));
        }
    };
    save(l, "verify-output.txt", &run.output);
    let results = verus_results(&run.output);
    let errors: u64 = results.iter().map(|r| r.1).sum();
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
    if results.is_empty() {
        f.error("", "no 'verification results::' line in the Verus output");
    } else if errors > 0 {
        f.error("", format!("Verus reported {errors} errors"));
    }
    let summary = match results.last() {
        Some((v, e)) => format!("{v} verified, {e} errors ({})", l.cfg.project.package),
        None => "no verification result".into(),
    };
    let data = json!({
        "command": cmd,
        "results": results.iter().map(|(v, e)| json!({"verified": v, "errors": e})).collect::<Vec<_>>(),
        "verus_version": verus_version(&ws),
    });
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
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Mutant {
    pub id: String,
    pub req: String,
    pub what: String,
    pub from: String,
    pub to: String,
    /// The file this mutant changes, if not the mutants file's `file`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Spec mutant: the proof functions (safety lemmas) that must each
    /// report a verification error for the mutant to count as caught.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expect_fail_in: Vec<String>,
}

impl Mutant {
    pub fn target<'a>(&'a self, spec: &'a MutantsFile) -> &'a str {
        self.file.as_deref().unwrap_or(&spec.file)
    }
}

#[derive(Serialize)]
struct MutantResult {
    id: String,
    req: String,
    what: String,
    status: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    expect_fail_in: Vec<String>,
    /// For a spec mutant: the functions of the mutated file that Verus
    /// reported an error in.
    #[serde(skip_serializing_if = "Option::is_none")]
    errors_in: Option<Vec<String>>,
}

pub fn load_mutants(l: &Loaded) -> Result<MutantsFile, String> {
    let path = l.resolve(&l.cfg.mutate.file);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("invalid {}: {e}", path.display()))
}

/// Names of the functions in `text` (the mutated file) that contain the
/// location of an error Verus reported. Only `-->` locations of diagnostics
/// whose severity is `error` count; warnings and notes are ignored. `file` is
/// the mutated file's path relative to the crate, and `crate_rel` the crate's
/// path relative to the workspace root. A location matches if its path ends
/// with `crate_rel/file`, or is `file` itself (a path relative to the crate).
pub fn failing_functions(output: &str, text: &str, crate_rel: &Path, file: &str) -> Vec<String> {
    static LOC: OnceLock<Regex> = OnceLock::new();
    let loc = LOC.get_or_init(|| Regex::new(r"^\s*-->\s+(.+?):(\d+):\d+\s*$").unwrap());
    let headers = crate::rust::fn_headers(&crate::rust::strip_comments(text));
    let want = lexical(&crate_rel.join(file));
    let bare = lexical(Path::new(file));
    let mut in_error = false;
    let mut names: Vec<String> = Vec::new();
    for line in output.lines() {
        if line.starts_with("error") {
            in_error = true;
        } else if line.starts_with("warning") || line.starts_with("note") {
            in_error = false;
        }
        if !in_error {
            continue;
        }
        let Some(c) = loc.captures(line) else {
            continue;
        };
        let at = lexical(Path::new(&c[1]));
        if !at.ends_with(&want) && at != bare {
            continue;
        }
        let n: usize = c[2].parse().unwrap_or(0);
        if let Some(h) = headers
            .iter()
            .filter(|h| h.line <= n)
            .max_by_key(|h| h.line)
        {
            if !names.contains(&h.name) {
                names.push(h.name.clone());
            }
        }
    }
    names.sort();
    names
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
    let is_spec = |file: &str| l.cfg.sources.spec.iter().any(|s| same_file(s, file));
    let reqs = p.req_ids();
    // Each distinct target file, in first-use order, with its text.
    let mut targets: Vec<(String, String)> = Vec::new();
    for m in &spec.mutants {
        let file = m.target(&spec);
        if !targets.iter().any(|(t, _)| same_file(t, file)) {
            match std::fs::read_to_string(l.resolve(file)) {
                Ok(text) => targets.push((file.to_string(), text)),
                Err(e) => {
                    f.error(mfile, format!("cannot read {file}: {e}"));
                    return f.into_result("mutate", "no mutants run", json!(null));
                }
            }
        }
    }
    let text_of = |file: &str| -> usize {
        targets
            .iter()
            .position(|(t, _)| same_file(t, file))
            .expect("every target was read above")
    };
    for m in &spec.mutants {
        if !reqs.contains(&m.req) {
            f.error(
                mfile,
                format!("{} names {}, which is not a requirement", m.id, m.req),
            );
        }
        let file = m.target(&spec);
        let original = &targets[text_of(file)].1;
        if is_spec(file) && m.expect_fail_in.is_empty() {
            f.error(
                mfile,
                format!(
                    "{}: mutates {file}, a spec file; mutate the implementation, never the spec, unless the mutant is a spec mutant that names in expect_fail_in the lemmas that must reject it",
                    m.id
                ),
            );
        }
        if !m.expect_fail_in.is_empty() {
            let headers = crate::rust::fn_headers(&crate::rust::strip_comments(original));
            for name in &m.expect_fail_in {
                if !headers
                    .iter()
                    .any(|h| &h.name == name && h.kind == crate::rust::FnKind::Proof)
                {
                    f.error(
                        mfile,
                        format!(
                            "{}: expect_fail_in names '{name}', which is not a proof fn in {file}",
                            m.id
                        ),
                    );
                }
            }
        }
        let n = original.matches(&m.from).count();
        if n != 1 {
            f.error(
                mfile,
                format!(
                    "{}: 'from' text occurs {n} times in {file}; it must occur exactly once",
                    m.id
                ),
            );
        }
    }
    for r in p
        .requirements
        .iter()
        .filter(|r| r.evidence.as_deref() == Some("proved"))
    {
        if !spec.mutants.iter().any(|m| m.req == r.id) {
            f.warn(
                mfile,
                format!(
                    "{} is proved but has no mutant, so nothing shows its spec would notice a bug",
                    r.id
                ),
            );
        }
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
    // Each target must be a regular file (not a symlink) whose full resolved
    // path is inside the copy, so writes can never reach the real tree.
    let mut paths: Vec<PathBuf> = Vec::new();
    for (file, _) in &targets {
        let target: PathBuf = work.join(&crate_rel).join(file);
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
                format!("{file} does not resolve inside the workspace copy"),
            );
            return f.into_result("mutate", "not run", json!(null));
        }
        paths.push(target);
    }
    let cmd = l.mutate_command();

    let mut results = Vec::new();
    let mut outcome = || -> Result<(), String> {
        let base = run_command(&cmd, &work)?;
        if !base.ok {
            save(l, "mutate-baseline-output.txt", &base.output);
            return Err(format!(
                "the unmutated code does not verify; see {}/mutate-baseline-output.txt",
                l.cfg.results.dir
            ));
        }
        for m in &spec.mutants {
            let file = m.target(&spec);
            let i = text_of(file);
            let (target, original) = (&paths[i], &targets[i].1);
            let mutated = original.replacen(&m.from, &m.to, 1);
            std::fs::write(target, &mutated).map_err(|e| e.to_string())?;
            let r = run_command(&cmd, &work)?;
            std::fs::write(target, original).map_err(|e| e.to_string())?;
            // Caught only if Verus ran and reported a verification error, not
            // if the mutant merely broke the build. A spec mutant is caught
            // only if every lemma it names reported an error.
            let mut errors_in = None;
            let status = if r.ok {
                "survived"
            } else if verus_results(&r.output).iter().any(|(_, e)| *e > 0) {
                if m.expect_fail_in.is_empty() {
                    "caught"
                } else {
                    let failed =
                        failing_functions(&r.output, &mutated, Path::new(&crate_rel), file);
                    let all = m.expect_fail_in.iter().all(|n| failed.contains(n));
                    errors_in = Some(failed);
                    if all {
                        "caught"
                    } else {
                        save(l, &format!("mutate-{}-output.txt", m.id), &r.output);
                        "survived"
                    }
                }
            } else {
                save(l, &format!("mutate-{}-output.txt", m.id), &r.output);
                "invalid"
            };
            results.push(MutantResult {
                id: m.id.clone(),
                req: m.req.clone(),
                what: m.what.clone(),
                status,
                expect_fail_in: m.expect_fail_in.clone(),
                errors_in,
            });
        }
        Ok(())
    };
    let res = outcome();
    clean_up(&work, &mut f);
    if let Err(e) = res {
        f.error("", e);
    }
    for r in &results {
        match (r.status, &r.errors_in) {
            ("survived", Some(errs)) => {
                let missing: Vec<&str> = r
                    .expect_fail_in
                    .iter()
                    .filter(|n| !errs.contains(n))
                    .map(String::as_str)
                    .collect();
                f.error(
                    mfile,
                    format!(
                        "{} [{}] {}: SURVIVED, Verus reported no error in {} (errors only in: {}), so that safety property would not notice this wrong spec",
                        r.id,
                        r.req,
                        r.what,
                        missing.join(", "),
                        if errs.is_empty() { "none of its functions".to_string() } else { errs.join(", ") }
                    ),
                )
            }
            ("survived", None) => f.error(
                mfile,
                format!(
                    "{} [{}] {}: SURVIVED, the spec is too weak to notice this bug",
                    r.id, r.req, r.what
                ),
            ),
            ("invalid", _) => f.error(
                mfile,
                format!(
                    "{} [{}] {}: did not reach verification (fix the mutant, not the spec)",
                    r.id, r.req, r.what
                ),
            ),
            _ => {}
        }
    }
    let caught = results.iter().filter(|r| r.status == "caught").count();
    let spec_mutants = spec
        .mutants
        .iter()
        .filter(|m| !m.expect_fail_in.is_empty())
        .count();
    let data = json!({"command": cmd, "mutants": results, "spec_mutants": spec_mutants});
    if let Err(e) = try_save(
        l,
        "mutate-mutants.json",
        &serde_json::to_string_pretty(&data["mutants"]).unwrap_or_default(),
    ) {
        f.error("", e);
    }
    let of_which = if spec_mutants > 0 {
        format!(" ({spec_mutants} spec mutants checked against named lemmas)")
    } else {
        String::new()
    };
    f.into_result(
        "mutate",
        format!(
            "{caught} of {} mutants caught by the specification{of_which}",
            spec.mutants.len()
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
