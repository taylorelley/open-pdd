//! `design` gate: the design of a protocol between components, written in
//! Quint. It is proved for every size with Veil (Lean), searched in full for
//! a small instance with TLC, or simulated to show what can happen.
//!
//! A pass is about the model, never about the code. open-pdd builds each
//! command itself, so a configuration cannot pass a flag that weakens a
//! check, such as `--trust-smt`.

use crate::config::{DesignCheck, DesignTraces, Loaded};
use crate::gates::tools::{run_command, save, Run};
use crate::project::Project;
use crate::receipt::DesignRow;
use crate::report::{Findings, GateResult};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The comment (`///` lines) above each definition in a Quint file.
fn definitions(text: &str) -> BTreeMap<String, String> {
    let def = Regex::new(r"^\s*(?:pure\s+)?(?:val|def|temporal)\s+([A-Za-z_]\w*)").unwrap();
    let mut out = BTreeMap::new();
    let mut doc = String::new();
    let mut in_comment = false;
    for line in text.lines() {
        let t = line.trim_start();
        // A definition inside a block comment is not one.
        if in_comment || t.starts_with("/*") {
            in_comment = !t.contains("*/");
            continue;
        }
        if let Some(d) = t.strip_prefix("///") {
            doc.push_str(d);
            doc.push('\n');
            continue;
        }
        if let Some(c) = def.captures(line) {
            out.entry(c[1].to_string()).or_insert(doc.clone());
        }
        doc.clear();
    }
    out
}

fn read(l: &Loaded, rel: &str) -> Result<String, String> {
    std::fs::read_to_string(l.resolve(rel)).map_err(|e| format!("cannot read {rel}: {e}"))
}

/// The requirements that the comment of a property in `file` cites.
fn cited(p: &Project, file: &str, property: &str) -> BTreeSet<String> {
    read(&p.loaded, file)
        .ok()
        .and_then(|t| definitions(&t).remove(property))
        .map(|doc| p.citations(&doc))
        .unwrap_or_default()
}

/// The part of the `trace` gate about the design: text only, no Quint.
/// Returns the requirements that the design is checked for.
pub fn trace(p: &Project, f: &mut Findings) -> BTreeSet<String> {
    let l = &p.loaded;
    let config = l.config_rel();
    let mut designed = BTreeSet::new();
    let Some(d) = &l.cfg.design else {
        if p.design_needed {
            f.error(
                l.cfg.requirements.file.as_str(),
                format!("says that a protocol design is needed, but {config} has no [[design.check]] (/pdd-design drafts one)"),
            );
        }
        return designed;
    };
    let reqs = p.req_ids();
    for file in d.files() {
        if let Err(e) = read(l, file) {
            f.error(config.as_str(), format!("[design]: {e}"));
        }
        let locked = |x: &String| x.trim_start_matches("./") == file.trim_start_matches("./");
        if !l.cfg.lock.files.iter().any(locked) {
            f.warn(
                config.as_str(),
                format!("{file} is not in [lock] files: the design could change without review"),
            );
        }
    }
    for c in &d.checks {
        let Ok(text) = read(l, &c.file) else { continue };
        let defs = definitions(&text);
        for prop in c.properties() {
            let Some(doc) = defs.get(prop) else {
                f.error(
                    c.file.as_str(),
                    format!("does not define {prop}, which [[design.check]] names"),
                );
                continue;
            };
            if !c.claims() {
                continue;
            }
            let ids = p.citations(doc);
            if ids.is_empty() {
                f.error(
                    c.file.as_str(),
                    format!(
                        "{prop} names no requirement: cite it as [ID] in the `///` comment above"
                    ),
                );
            }
            for id in ids {
                if reqs.contains(&id) {
                    designed.insert(id);
                } else {
                    f.error(
                        c.file.as_str(),
                        format!(
                            "{prop} cites [{id}], which {} does not define",
                            l.cfg.requirements.file
                        ),
                    );
                }
            }
        }
    }
    if d.checks.iter().any(DesignCheck::claims)
        && d.checks.iter().all(|c| c.observations.is_empty())
    {
        f.warn(
            config.as_str(),
            "no design check has observations: a design that can do nothing satisfies every invariant, so show that the situations you care about can happen",
        );
    }
    designed
}

/// One row per property for the receipt.
pub fn rows(p: &Project) -> Vec<DesignRow> {
    let mut out = Vec::new();
    for c in p.loaded.cfg.design.iter().flat_map(|d| &d.checks) {
        for prop in c.properties() {
            out.push(DesignRow {
                reqs: if c.claims() {
                    cited(p, &c.file, prop).into_iter().collect()
                } else {
                    Vec::new()
                },
                property: prop.clone(),
                main: c.main.clone(),
                file: c.file.clone(),
                method: match c.method.as_str() {
                    "veil" => "Veil",
                    "tlc" => "TLC",
                    _ => "simulator",
                }
                .into(),
                checks: match (c.method.as_str(), c.expect.as_str()) {
                    ("veil", _) => "a proof for every size the module allows, checked by Lean",
                    ("tlc", "holds") => "every state of this finite instance, and no larger one",
                    (_, "violated") => "must be found false: shows that the check can fail",
                    _ => "must be reached in a random run: shows that the design can get there",
                }
                .into(),
            });
        }
    }
    out
}

/// The names of what the design files `assume`.
pub fn assumptions(p: &Project) -> Vec<String> {
    let re = Regex::new(r"(?m)^\s*assume\s+([A-Za-z_]\w*)").unwrap();
    let mut out = Vec::new();
    for file in p.loaded.cfg.design.iter().flat_map(|d| d.files()) {
        if !file.ends_with(".qnt") {
            continue;
        }
        for c in re.captures_iter(&read(&p.loaded, file).unwrap_or_default()) {
            out.push(format!("`{}` (`{file}`)", &c[1]));
        }
    }
    out
}

/// An absolute path, because Quint runs in the results directory, where the
/// files it leaves behind are out of the way.
fn absolute(l: &Loaded, rel: &str) -> Result<String, String> {
    l.resolve(rel)
        .canonicalize()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| format!("cannot read {rel}: {e}"))
}

/// A port nobody listens on. Quint starts a server for TLC on a fixed port
/// and uses one that is already there: two runs at once would clash, and a
/// server that is not ours would decide the result.
fn free_port() -> Result<u16, String> {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|s| s.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("no free port for TLC: {e}"))
}

fn command(l: &Loaded, c: &DesignCheck) -> Result<Vec<String>, String> {
    let sub = if c.method == "simulate" {
        "run"
    } else {
        "verify"
    };
    let mut a = vec!["quint".into(), sub.into(), absolute(l, &c.file)?];
    a.push(format!("--main={}", c.main));
    match c.method.as_str() {
        "simulate" => a.push(format!("--seed={}", c.seed)),
        m => a.push(format!("--backend={m}")),
    }
    if let Some(proofs) = &c.proofs {
        a.extend(["--proofs".into(), absolute(l, proofs)?]);
    }
    if c.invariants.is_empty() {
        a.push("--no-invariant".into());
    } else if c.method == "simulate" {
        a.push(format!("--invariant={}", c.invariants[0]));
    } else {
        a.push("--invariants".into());
        a.extend(c.invariants.iter().cloned());
    }
    Ok(a)
}

/// `cmd` with what must be fresh for each run.
fn start(cmd: &[String], dir: &Path) -> Result<Run, String> {
    let mut cmd = cmd.to_vec();
    if cmd.iter().any(|a| a == "--backend=tlc") {
        cmd.push(format!("--server-endpoint=localhost:{}", free_port()?));
    }
    run_command(&cmd, dir)
}

/// Commands for a check: Quint takes one temporal property or observation
/// at a time here, so that each has its own verdict.
fn commands(l: &Loaded, c: &DesignCheck) -> Result<Vec<(Vec<String>, Vec<String>)>, String> {
    let base = command(l, c)?;
    let each = |flag: &str, names: &[String]| {
        names
            .iter()
            .map(|n| {
                let mut a = base.clone();
                a.push(format!("--{flag}={n}"));
                (a, vec![n.clone()])
            })
            .collect()
    };
    Ok(if !c.temporal.is_empty() {
        each("temporal", &c.temporal)
    } else if !c.observations.is_empty() {
        each("observation", &c.observations)
    } else {
        vec![(base, c.invariants.clone())]
    })
}

/// Whether the output says what was expected, and why not. Quint must say so
/// in its own words: an exit code alone could mean anything.
fn judge(c: &DesignCheck, names: &[String], run: &Run) -> Result<(), String> {
    let has = |s: &str| run.output.lines().any(|l| l.contains(s));
    if c.expect == "violated" {
        let found = match c.method.as_str() {
            "simulate" => has("error: Invariant violated"),
            _ => has("error: found a counterexample"),
        };
        return match (run.ok, has("[violation] Found an issue") && found) {
            (false, true) => Ok(()),
            (true, _) => Err(format!("{} was not found false, but must be", names[0])),
            (false, false) => Err("Quint stopped without a verdict".into()),
        };
    }
    if has("[violation]") {
        return Err(format!("{} does not hold", names.join(" or ")));
    }
    let told = |n: &str| match c.method.as_str() {
        "veil" => run
            .output
            .lines()
            .any(|l| l.trim() == format!("✓ {n} is proved")),
        "tlc" => has("No error has been found") && has("[ok] No violation found"),
        _ => Regex::new(&format!(r"(?m)^\s*{n} was observed in [1-9]\d* trace"))
            .unwrap()
            .is_match(&run.output),
    };
    let missing: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| !told(n))
        .collect();
    if run.ok && missing.is_empty() && (c.method != "veil" || has("[ok] Every proof checks")) {
        return Ok(());
    }
    Err(match c.method.as_str() {
        "veil" if !missing.is_empty() => format!("{} is not proved", missing.join(", ")),
        "simulate" if run.ok => format!(
            "{} was not reached in any run; try another seed, or the design cannot get there",
            missing.join(", ")
        ),
        _ => "Quint stopped without a verdict".into(),
    })
}

fn work_dir(l: &Loaded) -> Result<PathBuf, String> {
    let dir = l.results_dir().join("design");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot write {}: {e}", dir.display()))?;
    Ok(dir)
}

fn version(dir: &Path) -> Result<String, String> {
    run_command(&["quint".into(), "--version".into()], dir)
        .ok()
        .filter(|r| r.ok)
        .map(|r| r.output.trim().to_string())
        .ok_or_else(|| "Quint is not installed".into())
}

pub fn run(p: &Project) -> GateResult {
    let l = &p.loaded;
    let mut f = Findings::default();
    let Some(d) = &l.cfg.design else {
        return f.not_configured("design");
    };
    let ready = work_dir(l).and_then(|dir| version(&dir).map(|v| (dir, v)));
    let (dir, quint) = match ready {
        Ok(x) => x,
        Err(e) => {
            f.error(
                "",
                format!(
                    "the design was not checked. {e}. Run `{}`",
                    crate::find::setup_command(&l.dir)
                ),
            );
            return f.into_result("design", e, json!(null));
        }
    };
    let mut log = String::new();
    let mut rows = Vec::new();
    let mut good = 0;
    for c in &d.checks {
        let runs = match commands(l, c) {
            Ok(r) => r,
            Err(e) => {
                f.error(l.config_rel(), e);
                rows.push(json!({"file": c.file, "main": c.main, "ok": false}));
                continue;
            }
        };
        for (cmd, names) in runs {
            log.push_str(&format!("$ {}\n", cmd.join(" ")));
            let verdict = start(&cmd, &dir).and_then(|r| {
                log.push_str(&r.output);
                log.push('\n');
                judge(c, &names, &r).map_err(|why| {
                    let said: Vec<&str> = r
                        .output
                        .lines()
                        .map(str::trim)
                        .filter(|l| l.starts_with("error"))
                        .take(3)
                        .collect();
                    if said.is_empty() {
                        why
                    } else {
                        format!("{why}: {}", said.join("; "))
                    }
                })
            });
            good += usize::from(verdict.is_ok());
            rows.push(json!({"file": c.file, "main": c.main, "method": c.method,
                "expect": c.expect, "properties": names, "ok": verdict.is_ok()}));
            if let Err(e) = verdict {
                f.error(
                    format!("{} ({}, {})", c.file, c.main, c.method),
                    format!("{e}. See {}/design-output.txt", l.cfg.results.dir),
                );
            }
        }
    }
    let mut summary = format!("{good} of {} design checks as expected", rows.len());
    if let Some(t) = &d.traces {
        match make_traces(l, t, &dir, &mut log) {
            Ok(new) => {
                let old = kept_traces(l);
                if new != old {
                    f.error(
                        t.dir.as_str(),
                        "the kept traces are not what the design gives now. Run `open-pdd traces`, then the tests",
                    );
                }
                summary.push_str(&format!(", {} traces", old.len()));
            }
            Err(e) => f.error(t.file.as_str(), format!("no traces: {e}")),
        }
    }
    save(l, "design-output.txt", &log);
    f.into_result(
        "design",
        summary,
        json!({"quint_version": quint, "checks": rows, "assumptions": assumptions(p)}),
    )
}

/// The traces in the repository: path relative to the config, and content.
pub fn kept_traces(l: &Loaded) -> BTreeMap<String, String> {
    let Some(t) = l.cfg.design.as_ref().and_then(|d| d.traces.as_ref()) else {
        return BTreeMap::new();
    };
    itf_files(&l.resolve(&t.dir))
        .into_iter()
        .map(|(name, path)| {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            (format!("{}/{name}", t.dir.trim_end_matches('/')), text)
        })
        .collect()
}

fn itf_files(dir: &Path) -> BTreeMap<String, PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| n.ends_with(".itf.json"))
        .collect()
}

/// Simulate the design, and tidy each trace: one line, without the date.
fn make_traces(
    l: &Loaded,
    t: &DesignTraces,
    work: &Path,
    log: &mut String,
) -> Result<BTreeMap<String, String>, String> {
    let out = work.join("traces");
    let bad = |e: std::io::Error| format!("cannot write {}: {e}", out.display());
    if out.exists() {
        std::fs::remove_dir_all(&out).map_err(bad)?;
    }
    std::fs::create_dir_all(&out).map_err(bad)?;
    let mut cmd: Vec<String> = ["quint", "run"].map(String::from).into();
    cmd.push(absolute(l, &t.file)?);
    cmd.extend([
        format!("--main={}", t.main),
        "--mbt".into(),
        "--no-invariant".into(),
        format!("--seed={}", t.seed),
        format!("--max-samples={}", t.count),
        format!("--n-traces={}", t.count),
        format!("--max-steps={}", t.max_steps),
        "--verbosity=1".into(),
        "--out-itf=traces/t{seq}.itf.json".into(),
    ]);
    log.push_str(&format!("$ {}\n", cmd.join(" ")));
    let r = run_command(&cmd, work)?;
    log.push_str(&r.output);
    let files = itf_files(&out);
    if !r.ok || files.is_empty() {
        return Err("Quint wrote none".into());
    }
    let source = Path::new(&t.file).file_name().unwrap_or_default();
    files
        .into_iter()
        .map(|(name, path)| {
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let mut v: Value =
                serde_json::from_str(&text).map_err(|e| format!("{name} is not JSON: {e}"))?;
            v["#meta"] = json!({"format": "ITF", "source": source.to_string_lossy()});
            Ok((
                format!("{}/{name}", t.dir.trim_end_matches('/')),
                format!("{v}\n"),
            ))
        })
        .collect()
}

/// `open-pdd traces`: write the traces for the tests to replay. Returns how
/// many there are.
pub fn write_traces(l: &Loaded) -> Result<usize, String> {
    let Some(t) = l.cfg.design.as_ref().and_then(|d| d.traces.as_ref()) else {
        return Err("open-pdd.toml has no [design.traces]".into());
    };
    let work = work_dir(l)?;
    version(&work).map_err(|e| format!("{e}. Run `{}`", crate::find::setup_command(&l.dir)))?;
    let mut log = String::new();
    let new = make_traces(l, t, &work, &mut log).map_err(|e| format!("{e}\n{log}"))?;
    let dir = l.resolve(&t.dir);
    let bad = |e: std::io::Error| format!("cannot write {}: {e}", dir.display());
    std::fs::create_dir_all(&dir).map_err(bad)?;
    for (_, old) in itf_files(&dir) {
        std::fs::remove_file(old).map_err(bad)?;
    }
    for (path, text) in &new {
        std::fs::write(l.resolve(path), text).map_err(bad)?;
    }
    Ok(new.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(method: &str, kind: &str, names: &str, expect: &str) -> DesignCheck {
        let proofs = if method == "veil" {
            "proofs = \"p.lean\""
        } else {
            ""
        };
        toml::from_str(&format!(
            "file = \"d.qnt\"\nmain = \"m\"\nmethod = \"{method}\"\n{kind} = [{names}]\nexpect = \"{expect}\"\n{proofs}"
        ))
        .unwrap()
    }

    fn says(c: &DesignCheck, ok: bool, output: &str) -> Result<(), String> {
        let names: Vec<String> = c.properties().cloned().collect();
        let run = Run {
            ok,
            output: output.into(),
            code: Some(i32::from(!ok)),
        };
        judge(c, &names, &run)
    }

    // The outputs below are what Quint 0.35.1 printed.
    const TLC_OK: &str =
        "Model checking completed. No error has been found.\n[ok] No violation found (812ms).\n";
    const TLC_BAD: &str = "[violation] Found an issue (900ms).\nerror: found a counterexample\n";
    const UNKNOWN: &str = "error: [QNT404] Name 'nope' not found\n";

    #[test]
    fn tlc_verdicts() {
        let holds = check("tlc", "invariants", "\"a\"", "holds");
        assert!(says(&holds, true, TLC_OK).is_ok());
        assert!(says(&holds, false, TLC_BAD)
            .unwrap_err()
            .contains("does not hold"));
        assert!(says(&holds, false, UNKNOWN).is_err());
        // A command that says nothing proves nothing.
        assert!(says(&holds, true, "").is_err());
        let violated = check("tlc", "invariants", "\"a\"", "violated");
        assert!(says(&violated, false, TLC_BAD).is_ok());
        assert!(says(&violated, true, TLC_OK).is_err());
        // Any other failure is not the violation that was asked for.
        assert!(says(&violated, false, UNKNOWN).is_err());
    }

    #[test]
    fn veil_verdicts() {
        let c = check("veil", "invariants", "\"a\", \"b\"", "holds");
        let ok = "✓ a is proved\n✓ b is proved\n[ok] Every proof checks\n";
        assert!(says(&c, true, ok).is_ok());
        assert!(says(&c, true, "✓ a is proved\n[ok] Every proof checks\n")
            .unwrap_err()
            .contains("b is not proved"));
        let sorry = "✗ a is not proved: its proof rests on sorryAx\n✓ b is proved\nerror: a is not proved\n";
        assert!(says(&c, false, sorry).is_err());
        assert!(says(&c, true, sorry).is_err());
    }

    #[test]
    fn simulator_verdicts() {
        let c = check("simulate", "observations", "\"a\"", "holds");
        let seen =
            |n: u32| format!("a was observed in {n} trace(s) out of 10 explored (10.00%)\n[ok]");
        assert!(says(&c, true, &seen(1)).is_ok());
        assert!(says(&c, true, &seen(0))
            .unwrap_err()
            .contains("not reached"));
        assert!(says(&c, true, &seen(1).replace("a was", "ba was")).is_err());
        let c = check("simulate", "invariants", "\"a\"", "violated");
        let bad = "[violation] Found an issue (5ms)\n  ❌ a\nerror: Invariant violated\n";
        assert!(says(&c, false, bad).is_ok());
        assert!(says(&c, false, UNKNOWN).is_err());
    }

    #[test]
    fn comments_belong_to_the_definition_below_them() {
        let d = definitions(
            "/// [AB-01] One.\nval a: bool = true\nval b = 1\n/*\n/// [AB-02]\nval c = 1\n*/\n  /// [AB-03]\n  /// more\n  temporal t: bool =\n",
        );
        assert!(d["a"].contains("[AB-01]"));
        assert_eq!(d["b"], "");
        assert!(!d.contains_key("c"));
        assert!(d["t"].contains("[AB-03]") && d["t"].contains("more"));
    }
}
