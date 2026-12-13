//! `mutate-tested` gate: mutation testing of code whose requirements are
//! labelled **tested**. The `mutate` gate shows the specification notices
//! planted bugs; this gate shows the tests do, for code the prover does not
//! cover. See docs/cli.md.
//!
//! Two tools:
//! - `cargo-mutants` (Rust): runs cargo-mutants and reads its
//!   `mutants.out/outcomes.json` counts.
//! - `planted` (any language): the implementation mutants in the mutants
//!   file whose requirement is labelled tested, each applied to a copy of the
//!   workspace and run against the `[test] command`. Caught means the tests
//!   fail.

use crate::config::MutateTested;
use crate::gates::tools::{
    clean_up, copy_tree, load_mutants, remove_copy, run_command, same_file, save, try_save,
};
use crate::project::{rel_path, Project};
use crate::report::{Findings, GateResult};
use serde_json::{json, Value};
use std::path::Path;

/// Mutant counts, as the receipt reports them.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Counts {
    pub caught: u64,
    pub missed: u64,
    pub timeout: u64,
    /// Planted mutants whose test run failed without reporting a failed
    /// test and without a build error: the mutant crashed the test run.
    /// Counted as caught (the tests exercised the mutant and it broke
    /// the run), but reported separately from ordinary catches.
    pub crashed: u64,
    pub unviable: u64,
}

impl Counts {
    pub fn viable(&self) -> u64 {
        self.caught + self.missed + self.timeout + self.crashed
    }

    /// Share caught. By default a timeout counts as caught: the tests
    /// stopped the mutant, if slowly. With `timeouts_caught` false a
    /// timeout stays viable but does not count. Crashes count as caught.
    /// Timeouts and crashes are listed separately in the gate result.
    pub fn ratio(&self, timeouts_caught: bool) -> f64 {
        if self.viable() == 0 {
            0.0
        } else {
            let timeouts = if timeouts_caught { self.timeout } else { 0 };
            (self.caught + self.crashed + timeouts) as f64 / self.viable() as f64
        }
    }
}

/// Whether failed output looks like a build failure rather than a test
/// run that broke: compiler and linker diagnostics carry `error` lines
/// (`error:`, `error[E…]:`, `error C…`, undefined references). A crash
/// (a segfault in a C test binary, a signal death) prints none of these,
/// though a test harness may print `error: test failed` after a crash,
/// which stays unviable here - the safe direction.
pub fn build_error(output: &str) -> bool {
    let text = output.to_lowercase();
    text.contains("error:")
        || text.contains("error[")
        || text.contains("error c")
        || text.contains("syntax error")
        || text.contains("undefined reference")
        || text.contains("cannot find ")
        || text.contains("undeclared")
}

/// The counts and missed-mutant names in a cargo-mutants `outcomes.json`.
pub fn parse_cargo_mutants(text: &str) -> Result<(Counts, Vec<String>), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let outcomes = v["outcomes"]
        .as_array()
        .ok_or("no outcomes array: not a cargo-mutants outcomes.json")?;
    let baseline_ok = outcomes.iter().any(|o| {
        o["scenario"].as_str() == Some("Baseline") && o["summary"].as_str() == Some("Success")
    });
    if !baseline_ok {
        return Err("the unmutated baseline did not pass its tests".into());
    }
    // cargo-mutants rewrites outcomes.json after each mutant and sets
    // end_time only when the run finishes: a report without it is partial.
    if v["end_time"].is_null() {
        return Err(
            "the run did not finish (no end_time): a partial report is not evidence".into(),
        );
    }
    let mut c = Counts::default();
    let mut missed = Vec::new();
    for o in outcomes {
        let Some(m) = o["scenario"].get("Mutant") else {
            continue;
        };
        match o["summary"].as_str().unwrap_or("") {
            "CaughtMutant" => c.caught += 1,
            "MissedMutant" => {
                c.missed += 1;
                missed.push(m["name"].as_str().unwrap_or("?").to_string());
            }
            "Timeout" => c.timeout += 1,
            "Unviable" => c.unviable += 1,
            other => return Err(format!("unknown outcome {other:?}")),
        }
    }
    Ok((c, missed))
}

/// The minimum share in force: the configured one, raised to the profile
/// level's floor.
pub fn min_caught(p: &Project, t: &MutateTested) -> (f64, String) {
    let floor = p.loaded.cfg.level().and_then(|l| l.min_mutants_caught);
    match floor {
        Some(fl) if fl > t.min_caught => (
            fl,
            format!(
                "profile {} at {}",
                p.loaded.cfg.profile().id(),
                p.loaded
                    .cfg
                    .project
                    .assurance_level
                    .as_deref()
                    .unwrap_or("")
            ),
        ),
        _ => (t.min_caught, "open-pdd.toml".into()),
    }
}

pub fn run(p: &Project) -> GateResult {
    let l = &p.loaded;
    let mut f = Findings::default();
    let Some(t) = &l.cfg.mutate.tested else {
        let tested = p
            .requirements
            .iter()
            .filter(|r| r.evidence.as_deref() == Some("tested"))
            .count();
        if tested > 0 {
            f.warn(
                l.config_rel(),
                format!("{tested} requirement(s) are labelled tested but no [mutate.tested] is configured, so nothing shows the tests would notice a bug"),
            );
        }
        return f.into_result("mutate-tested", "not configured", json!(null));
    };
    let (min, source) = min_caught(p, t);
    let outcome = match t.tool.as_str() {
        "cargo-mutants" => cargo_mutants(p, t, &mut f),
        _ => planted(p, &mut f),
    };
    let Some((counts, missed, cmd)) = outcome else {
        return f.into_result("mutate-tested", "not run", json!(null));
    };
    let ratio = counts.ratio(t.timeouts_caught);
    if counts.viable() == 0 {
        f.error(
            "",
            "no viable mutants: nothing shows the tests would notice a bug",
        );
    } else if ratio + 1e-9 < min {
        f.error(
            "",
            format!(
                "tests caught {:.1}% of mutants, below {:.1}% ({source})",
                ratio * 100.0,
                min * 100.0
            ),
        );
    }
    for m in &missed {
        f.warn("", format!("survived: {m}"));
    }
    let caught_total =
        counts.caught + counts.crashed + if t.timeouts_caught { counts.timeout } else { 0 };
    let mut extra = String::new();
    if counts.timeout > 0 {
        extra.push_str(&if t.timeouts_caught {
            format!(", {} by timeout", counts.timeout)
        } else {
            format!(", {} timed out (not counted as caught)", counts.timeout)
        });
    }
    if counts.crashed > 0 {
        extra.push_str(&format!(", {} crashed the test run", counts.crashed));
    }
    let summary = format!(
        "{} of {} mutants caught by the tests ({:.1}%), {} survived{}",
        caught_total,
        counts.viable(),
        ratio * 100.0,
        counts.missed,
        extra
    );
    f.into_result(
        "mutate-tested",
        summary,
        json!({
            "tool": t.tool,
            "command": cmd,
            "caught": counts.caught,
            "missed": counts.missed,
            "timeout": counts.timeout,
            "timeouts_caught": t.timeouts_caught,
            "crashed": counts.crashed,
            "unviable": counts.unviable,
            "min_caught": min,
            "min_source": source,
            "survived": missed,
        }),
    )
}

type Outcome = Option<(Counts, Vec<String>, Vec<String>)>;

fn cargo_mutants(p: &Project, t: &MutateTested, f: &mut Findings) -> Outcome {
    let l = &p.loaded;
    let ws = l.workspace();
    let (Ok(ws_abs), Ok(dir_abs)) = (ws.canonicalize(), l.dir.canonicalize()) else {
        f.error("", "cannot resolve the workspace directory");
        return None;
    };
    // cargo-mutants takes --file paths relative to the Cargo workspace
    // root, which can be above open-pdd's workspace (an example crate that
    // is a member of a larger workspace).
    let cargo_root = run_command(
        &[
            "cargo",
            "locate-project",
            "--workspace",
            "--message-format",
            "plain",
        ]
        .map(String::from),
        &ws,
    )
    .ok()
    .filter(|r| r.ok)
    .and_then(|r| {
        Path::new(r.output.lines().next()?.trim())
            .parent()
            .and_then(|d| d.canonicalize().ok())
    })
    .unwrap_or(ws_abs.clone());
    let crate_rel = rel_path(&cargo_root, &dir_abs);
    let out_dir = l.results_dir().join("cargo-mutants");
    if let Err(e) = remove_copy(&out_dir) {
        f.error("", e);
        return None;
    }
    let _ = std::fs::create_dir_all(&out_dir);
    let out_abs = out_dir.canonicalize().unwrap_or(out_dir.clone());
    let cmd = if t.command.is_empty() {
        let files = if t.files.is_empty() {
            l.cfg.sources.core.clone()
        } else {
            t.files.clone()
        };
        if files.is_empty() {
            f.error(
                l.config_rel(),
                "[mutate.tested] files is empty and [sources] core lists no files",
            );
            return None;
        }
        let mut v: Vec<String> = [
            "cargo",
            "mutants",
            "-p",
            &l.cfg.project.package,
            "--no-shuffle",
            "-o",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        v.push(out_abs.display().to_string());
        for file in files {
            v.push("--file".into());
            let rel = Path::new(&crate_rel).join(file.trim_start_matches("./"));
            v.push(rel_path(Path::new(""), &rel));
        }
        v
    } else {
        t.command.clone()
    };
    let run = match run_with_code(&cmd, &ws) {
        Ok(r) => r,
        Err(e) => {
            f.error(
                "",
                format!("{e}. Install it with `cargo install cargo-mutants`"),
            );
            return None;
        }
    };
    save(l, "mutate-tested-output.txt", &run.output);
    let outcomes = out_dir.join("mutants.out/outcomes.json");
    let text = match std::fs::read_to_string(&outcomes) {
        Ok(t) => t,
        Err(e) => {
            f.error(
                "",
                format!(
                    "`{}` wrote no {}: {e}; see {}/mutate-tested-output.txt",
                    cmd.join(" "),
                    outcomes.display(),
                    l.cfg.results.dir
                ),
            );
            return None;
        }
    };
    match parse_cargo_mutants(&text) {
        Ok((c, missed)) => {
            if let Some(total) = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["total_mutants"].as_u64())
            {
                if total != c.viable() + c.unviable {
                    f.error(
                        "",
                        format!(
                            "{}: {} mutants reported of {total} planned: the run is incomplete",
                            outcomes.display(),
                            c.viable() + c.unviable
                        ),
                    );
                    return None;
                }
            }
            // cargo-mutants exits 0 (all caught), 2 (some missed) or 3
            // (some timed out) after a complete run; anything else is a
            // failure of the command, whatever the report says.
            let expected = match run.code {
                Some(0) => c.missed == 0 && c.timeout == 0,
                Some(2) => c.missed > 0,
                Some(3) => c.timeout > 0,
                _ => false,
            };
            if !expected {
                f.error(
                    "",
                    format!(
                        "`{}` exited with {} which does not match its report ({} missed, {} timed out); see {}/mutate-tested-output.txt",
                        cmd.join(" "),
                        run.code.map(|c| c.to_string()).unwrap_or_else(|| "a signal".into()),
                        c.missed,
                        c.timeout,
                        l.cfg.results.dir
                    ),
                );
                return None;
            }
            Some((c, missed, cmd))
        }
        Err(e) => {
            f.error("", format!("{}: {e}", outcomes.display()));
            None
        }
    }
}

fn planted(p: &Project, f: &mut Findings) -> Outcome {
    let l = &p.loaded;
    let mfile = l.cfg.mutate.file.as_str();
    let spec = match load_mutants(l) {
        Ok(s) => s,
        Err(e) => {
            f.error(mfile, e);
            return None;
        }
    };
    let tested: std::collections::BTreeSet<&str> = p
        .requirements
        .iter()
        .filter(|r| r.evidence.as_deref() == Some("tested"))
        .map(|r| r.id.as_str())
        .collect();
    let mutants: Vec<_> = spec
        .mutants
        .iter()
        .filter(|m| tested.contains(m.req.as_str()))
        .collect();
    for r in &tested {
        if !mutants.iter().any(|m| m.req == *r) {
            f.warn(mfile, format!("{r} is labelled tested but has no mutant"));
        }
    }
    let original = match std::fs::read_to_string(l.resolve(&spec.file)) {
        Ok(t) => t,
        Err(e) => {
            f.error(mfile, format!("cannot read {}: {e}", spec.file));
            return None;
        }
    };
    for m in &mutants {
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
    if l.cfg
        .sources
        .spec
        .iter()
        .any(|s| same_file(l, s, &spec.file))
    {
        f.error(mfile, format!("mutants change {}, a spec file", spec.file));
    }
    if f.has_errors() {
        return None;
    }
    let ws = l.workspace();
    let (Ok(ws_abs), Ok(cfg_abs)) = (ws.canonicalize(), l.dir.canonicalize()) else {
        f.error("", "cannot resolve the workspace directory");
        return None;
    };
    if cfg_abs.strip_prefix(&ws_abs).is_err() {
        f.error(
            l.config_rel(),
            "the config directory is not inside the workspace",
        );
        return None;
    }
    let crate_rel = rel_path(&ws_abs, &cfg_abs);
    // Clear the per-mutant list first, so a run that stops early never
    // leaves an earlier run's entries looking current.
    if let Err(e) = try_save(l, "mutate-tested-mutants.json", "[]") {
        f.error("", e);
        return None;
    }
    let work = unique_temp("open-pdd-mutate-tested");
    if let Err(e) = remove_copy(&work) {
        f.error("", e);
        return None;
    }
    if let Err(e) = copy_tree(&ws_abs, &work) {
        clean_up(&work, f);
        f.error("", format!("cannot copy the workspace: {e}"));
        return None;
    }
    let target = work.join(&crate_rel).join(&spec.file);
    let inside = std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_file())
        && matches!((target.canonicalize(), work.canonicalize()), (Ok(t), Ok(w)) if t.starts_with(&w));
    if !inside {
        clean_up(&work, f);
        f.error(
            mfile,
            format!("{} does not resolve inside the workspace copy", spec.file),
        );
        return None;
    }
    let cmd = l.test_command();
    let mut c = Counts::default();
    let mut missed = Vec::new();
    let mut results = Vec::new();
    let res = (|| -> Result<(), String> {
        let base = run_command(&cmd, &work)?;
        if !base.ok {
            save(l, "mutate-tested-baseline-output.txt", &base.output);
            return Err(format!(
                "the unmutated code fails its tests; see {}/mutate-tested-baseline-output.txt",
                l.cfg.results.dir
            ));
        }
        for m in &mutants {
            std::fs::write(&target, original.replacen(&m.from, &m.to, 1))
                .map_err(|e| e.to_string())?;
            let r = run_command(&cmd, &work)?;
            // Caught if the tests ran and reported a failure, or if the
            // run broke without a build error (the mutant crashed the
            // test binary): the baseline built and ran, so a failure
            // with no compiler diagnostics is the tests meeting the
            // mutant. A run that fails with build diagnostics is
            // unviable: it shows nothing about the tests, so it is left
            // out of the share.
            // A signal death with build diagnostics is still a failed build:
            // diagnostics win over the termination form.
            let crashed = !build_error(&r.output);
            let status = if r.ok {
                c.missed += 1;
                missed.push(format!("{} [{}] {}", m.id, m.req, m.what));
                "survived"
            } else if failed_tests(&r.output) > 0 {
                c.caught += 1;
                save(l, &format!("mutate-tested-{}-output.txt", m.id), &r.output);
                "caught"
            } else if crashed {
                c.crashed += 1;
                save(l, &format!("mutate-tested-{}-output.txt", m.id), &r.output);
                f.warn(
                    mfile,
                    format!(
                        "{} [{}] {}: the test command failed without reporting a failed test and without a build error, so the mutant counts as caught by crashing the test run; see {}/mutate-tested-{}-output.txt",
                        m.id, m.req, m.what, l.cfg.results.dir, m.id
                    ),
                );
                "crashed"
            } else {
                c.unviable += 1;
                save(l, &format!("mutate-tested-{}-output.txt", m.id), &r.output);
                f.warn(
                    mfile,
                    format!(
                        "{} [{}] {}: the test command failed without reporting a failed test (build or harness error), so it does not count as caught; see {}/mutate-tested-{}-output.txt",
                        m.id, m.req, m.what, l.cfg.results.dir, m.id
                    ),
                );
                "unviable"
            };
            results.push(json!({"id": m.id, "req": m.req, "what": m.what, "status": status}));
            std::fs::write(&target, &original).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    clean_up(&work, f);
    if let Err(e) = res {
        f.error("", e);
        return None;
    }
    if let Err(e) = try_save(
        l,
        "mutate-tested-mutants.json",
        &serde_json::to_string_pretty(&results).unwrap_or_default(),
    ) {
        f.error("", e);
    }
    Some((c, missed, cmd))
}

/// Failed tests reported in a test run's output, from lines of the form
/// `test result: <word>. N passed; M failed` (cargo test, and the C
/// examples' runners print the same line). Zero when there is no such line.
pub fn failed_tests(output: &str) -> u64 {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"test result: \w+\. \d+ passed; (\d+) failed").unwrap())
        .captures_iter(output)
        .map(|c| c[1].parse::<u64>().unwrap_or(0))
        .sum()
}

struct CodedRun {
    code: Option<i32>,
    output: String,
}

fn run_with_code(cmd: &[String], cwd: &Path) -> Result<CodedRun, String> {
    let (prog, args) = cmd.split_first().ok_or("empty command")?;
    let out = std::process::Command::new(prog)
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("could not run `{}`: {e}", cmd.join(" ")))?;
    Ok(CodedRun {
        code: out.status.code(),
        output: format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeouts_count_caught_only_when_configured() {
        let c = Counts {
            caught: 1,
            missed: 1,
            timeout: 2,
            crashed: 0,
            unviable: 3,
        };
        assert_eq!(c.viable(), 4);
        assert_eq!(c.ratio(true), 0.75);
        assert_eq!(c.ratio(false), 0.25);
    }

    #[test]
    fn crashes_count_as_caught() {
        let c = Counts {
            caught: 0,
            missed: 0,
            timeout: 0,
            crashed: 1,
            unviable: 0,
        };
        assert_eq!(c.ratio(true), 1.0);
        assert_eq!(c.ratio(false), 1.0);
    }

    #[test]
    fn build_failures_look_like_build_failures() {
        assert!(build_error("error[E0425]: cannot find value\n"));
        assert!(build_error("rb.c:10:5: error: 'x' undeclared\n"));
        assert!(build_error("undefined reference to `f'\n"));
        assert!(!build_error("Segmentation fault (core dumped)\n"));
        assert!(!build_error(""));
    }
}

/// A temporary directory path no other run in this or another process uses.
pub(crate) fn unique_temp(prefix: &str) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "{prefix}-{}-{}-{nanos}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ))
}
