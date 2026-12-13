//! `coverage` gate: structural coverage of the code under test, measured by
//! LLVM source-based coverage (`cargo llvm-cov` for Rust, `clang` with
//! `llvm-cov export` for C), against thresholds from the configuration and
//! floors from the standards profile level. See docs/cli.md.
//!
//! The gate reads the LLVM coverage JSON export, whose `summary` per file has
//! `lines`, `regions`, `branches` and (LLVM 18 and later) `mcdc` counts. It
//! interprets only those counts: which files are in scope, which are excluded
//! (each exclusion names the trusted-register entry that explains it), and
//! whether each measured figure meets its threshold.

use crate::config::Coverage;
use crate::project::{rel_path, Project};
use crate::report::{Findings, GateResult};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Coverage counts for one metric.
#[derive(Debug, Default, Clone, Copy, Serialize, PartialEq)]
pub struct Count {
    pub count: u64,
    pub covered: u64,
}

impl Count {
    fn add(&mut self, o: Count) {
        self.count += o.count;
        self.covered += o.covered;
    }

    pub fn percent(&self) -> f64 {
        if self.count == 0 {
            100.0
        } else {
            self.covered as f64 * 100.0 / self.count as f64
        }
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Totals {
    pub lines: Count,
    pub regions: Count,
    pub branches: Count,
    pub mcdc: Count,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileRow {
    pub file: String,
    pub lines: Count,
    pub regions: Count,
    pub branches: Count,
    pub mcdc: Count,
}

fn count(v: &Value) -> Count {
    Count {
        count: v["count"].as_u64().unwrap_or(0),
        covered: v["covered"].as_u64().unwrap_or(0),
    }
}

/// A metric every LLVM export carries: missing or malformed is an error,
/// never a silent zero.
fn required(file: &str, s: &Value, metric: &str) -> Result<Count, String> {
    let v = &s[metric];
    match (v["count"].as_u64(), v["covered"].as_u64()) {
        (Some(count), Some(covered)) if covered <= count => Ok(Count { count, covered }),
        _ => Err(format!(
            "{file}: summary.{metric} is missing or invalid (needs count and covered, covered <= count)"
        )),
    }
}

/// The export file name in the results directory.
pub const REPORT_FILE: &str = "coverage-llvm.json";

/// The files in an LLVM coverage JSON export, with paths as written there.
pub fn parse_export(text: &str) -> Result<Vec<FileRow>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if v["type"].as_str() != Some("llvm.coverage.json.export") {
        return Err("not an LLVM coverage export (type is not llvm.coverage.json.export)".into());
    }
    let data = v["data"].as_array().ok_or("export has no data array")?;
    let mut rows = Vec::new();
    for d in data {
        for f in d["files"].as_array().into_iter().flatten() {
            let s = &f["summary"];
            let file = f["filename"].as_str().unwrap_or("").to_string();
            rows.push(FileRow {
                lines: required(&file, s, "lines")?,
                regions: required(&file, s, "regions")?,
                // Absent in older exports or uninstrumented builds: zero,
                // which the gate treats as not measured where required.
                branches: count(&s["branches"]),
                mcdc: count(&s["mcdc"]),
                file,
            });
        }
    }
    Ok(rows)
}

/// A threshold for one metric and where it came from.
#[derive(Debug, Clone, Serialize)]
pub struct Threshold {
    pub metric: &'static str,
    pub min: f64,
    pub source: String,
}

/// The thresholds in force: each metric's configured value, raised to the
/// profile level's floor. A level criterion with no floor of its own means
/// 100% of that metric (every gap is either covered or excluded with a
/// register entry), our reading of what the standards ask for [verify].
pub fn thresholds(p: &Project, c: Option<&Coverage>) -> (Vec<Threshold>, Option<String>) {
    let cfg = &p.loaded.cfg;
    let level = cfg.level();
    let criterion = level.map(|l| l.coverage.as_str()).unwrap_or("none");
    let rank = crate::profile::CRITERIA
        .iter()
        .position(|x| *x == criterion)
        .unwrap_or(0);
    let prof_id = cfg.profile().id();
    let lvl_id = level.map(|l| l.id.as_str()).unwrap_or("");
    let mut out = Vec::new();
    let mut put = |metric: &'static str, conf: Option<f64>, floor: Option<f64>, needed: bool| {
        let floor = floor.or(needed.then_some(100.0));
        let (min, source) = match (conf, floor) {
            (Some(a), Some(b)) if b > a => (b, format!("profile {prof_id} at {lvl_id}")),
            (Some(a), _) => (a, "open-pdd.toml".to_string()),
            (None, Some(b)) => (b, format!("profile {prof_id} at {lvl_id}")),
            (None, None) => return,
        };
        out.push(Threshold {
            metric,
            min,
            source,
        });
    };
    put(
        "line",
        c.and_then(|c| c.min_line),
        level.and_then(|l| l.min_line),
        rank >= 1,
    );
    // Statement coverage is measured on regions, not lines: a line counts as
    // covered when any region on it ran, which overstates statement coverage
    // (an untaken branch on a covered line still passes). A `statement`
    // criterion therefore requires regions as well as lines.
    put(
        "region",
        c.and_then(|c| c.min_region),
        level.and_then(|l| l.min_region),
        rank >= 1,
    );
    put(
        "branch",
        c.and_then(|c| c.min_branch),
        level.and_then(|l| l.min_branch),
        rank >= 2,
    );
    put(
        "mcdc",
        c.and_then(|c| c.min_mcdc),
        level.and_then(|l| l.min_mcdc),
        rank >= 3,
    );
    let required = (rank > 0).then(|| criterion.to_string());
    (out, required)
}

/// Implementation files with extension `ext` at or under `base` (itself a
/// file or a directory), recursively. Symlinked directories are not followed.
fn collect_files(base: &Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
    let Ok(md) = std::fs::metadata(base) else {
        return;
    };
    let has_ext = base.extension().is_some_and(|e| e == ext);
    if md.is_file() {
        if has_ext {
            out.push(base.to_path_buf());
        }
        return;
    }
    if !md.is_dir() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(base) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() => collect_files(&p, ext, out),
            Ok(t) if t.is_file() => {
                if p.extension().is_some_and(|e| e == ext) {
                    out.push(p);
                }
            }
            // A link to a file still counts as the file.
            _ if p.is_file() && p.extension().is_some_and(|e| e == ext) => out.push(p),
            _ => {}
        }
    }
}

/// Whether a Rust file has no items outside `#[cfg(...)]`-gated ones, so
/// in a build without those cfgs it contributes no lines to measure (a
/// `cfg(kani)` harness file, for example). Comments do not count.
fn compiled_out(text: &str) -> bool {
    let mut rest = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line.trim_start().starts_with("#[cfg(") {
            // Skip the gated item: through its `;`, or its balanced block.
            let mut depth: i32 = 0;
            let mut seen_brace = false;
            let mut done = false;
            for l in std::iter::once(line).chain(lines.by_ref()) {
                for ch in l.chars() {
                    match ch {
                        '{' => {
                            depth += 1;
                            seen_brace = true;
                        }
                        '}' => depth -= 1,
                        ';' if !seen_brace => done = true,
                        _ => {}
                    }
                }
                if done || (seen_brace && depth == 0) {
                    break;
                }
            }
            continue;
        }
        rest.push_str(line);
        rest.push('\n');
    }
    let cleaned: Vec<&str> = rest
        .lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect();
    cleaned.join("\n").trim().is_empty()
}

/// Names of modules declared under a `#[cfg(...)]` attribute (on the
/// declaration line or within three lines above it): those modules are
/// compiled out unless the cfg holds in this build.
fn cfg_declared_modules(text: &str, into: &mut std::collections::BTreeSet<String>) {
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let mut words = line.split_whitespace();
        while let Some(w) = words.next() {
            if w == "mod" {
                if let Some(name) = words.next() {
                    let name = name.trim_end_matches([';', '{', '(', '}']);
                    let above = &lines[i.saturating_sub(3)..i];
                    if line.contains("#[cfg(")
                        || above.iter().any(|l| l.trim_start().starts_with("#[cfg("))
                    {
                        into.insert(name.to_string());
                    }
                }
            }
        }
    }
}

fn under(rel: &str, scope: &str) -> bool {
    let scope = scope.trim_start_matches("./").trim_end_matches('/');
    scope.is_empty() || scope == "." || rel == scope || rel.starts_with(&format!("{scope}/"))
}

pub fn run(p: &Project) -> GateResult {
    let l = &p.loaded;
    let cfg = &l.cfg;
    let mut f = Findings::default();
    let (ths, required) = thresholds(p, cfg.coverage.as_ref());
    let Some(c) = &cfg.coverage else {
        if let Some(crit) = &required {
            f.error(
                l.config_rel(),
                format!(
                    "profile {} at {} requires {crit} coverage; add a [coverage] section (docs/cli.md)",
                    cfg.profile().id(),
                    cfg.project.assurance_level.as_deref().unwrap_or("")
                ),
            );
            return f.into_result("coverage", "not configured", json!(null));
        }
        f.warn(
            l.config_rel(),
            "no [coverage] section; coverage not measured",
        );
        return f.into_result("coverage", "not configured", json!(null));
    };

    // Exclusions must each name a register entry.
    let reg = p.register_ids();
    for e in &c.exclude {
        if !reg.contains(&e.entry) {
            f.error(
                l.config_rel(),
                format!(
                    "coverage exclusion {} names {}, which {} does not define; every exclusion needs a register entry giving the reason",
                    e.path, e.entry, cfg.register.file
                ),
            );
        }
    }

    // The export always goes to a fixed file in the results directory, which
    // belongs to open-pdd, so clearing a stale report can never remove a
    // project input.
    let rep = format!("{}/{REPORT_FILE}", cfg.results.dir);
    let results = l.results_dir();
    if let Err(e) = std::fs::create_dir_all(&results) {
        f.error("", format!("cannot create {}: {e}", cfg.results.dir));
        return f.into_result("coverage", "not run", json!(null));
    }
    let report = results.join(REPORT_FILE);
    if let Err(e) = std::fs::remove_file(&report) {
        if e.kind() != std::io::ErrorKind::NotFound {
            f.error("", format!("cannot remove the old report {rep}: {e}"));
            return f.into_result("coverage", "not run", json!(null));
        }
    }
    let report_abs = results
        .canonicalize()
        .map(|d| d.join(REPORT_FILE))
        .unwrap_or(report.clone());
    let cmd = if c.command.is_empty() {
        if cfg.backend.language != "rust" {
            f.error(
                l.config_rel(),
                "[coverage] command is required for C crates (for example a script that builds with clang -fprofile-instr-generate -fcoverage-mapping and runs llvm-cov export)",
            );
            return f.into_result("coverage", "not run", json!(null));
        }
        let mut v: Vec<String> = [
            "cargo",
            "llvm-cov",
            "-p",
            &cfg.project.package,
            "--no-default-ignore-filename-regex",
            "--json",
            "--summary-only",
            "--output-path",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        v.push(report_abs.display().to_string());
        if c.branch {
            v.push("--branch".into());
        }
        v
    } else {
        c.command.clone()
    };
    let ws = l.workspace();
    let run = match std::process::Command::new(&cmd[0])
        .args(&cmd[1..])
        .current_dir(&ws)
        .env("OPEN_PDD_COVERAGE_REPORT", &report_abs)
        .output()
    {
        Ok(o) => crate::gates::tools::Run {
            ok: o.status.success(),
            output: format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
            code: o.status.code(),
        },
        Err(e) => {
            f.error(
                "",
                format!(
                    "could not run `{}`: {e}. For Rust install cargo-llvm-cov (cargo install cargo-llvm-cov; rustup component add llvm-tools-preview)",
                    cmd.join(" ")
                ),
            );
            return f.into_result("coverage", "coverage tool did not run", json!(null));
        }
    };
    let _ = std::fs::create_dir_all(l.results_dir())
        .and_then(|_| std::fs::write(l.results_dir().join("coverage-output.txt"), &run.output));
    if !run.ok {
        f.error(
            "",
            format!(
                "`{}` failed; see {}/coverage-output.txt",
                cmd.join(" "),
                cfg.results.dir
            ),
        );
        return f.into_result("coverage", "coverage run failed", json!({"command": cmd}));
    }
    // Check before reading: reading a link to a pipe would block instead of
    // reporting the bad report.
    let is_file = std::fs::symlink_metadata(&report).is_ok_and(|m| m.file_type().is_file());
    let text = match if is_file {
        std::fs::read_to_string(&report).map_err(|e| e.to_string())
    } else {
        Err("not a regular file".into())
    } {
        Ok(t) => t,
        Err(e) => {
            f.error(
                "",
                format!("the coverage command wrote no report at {rep} ($OPEN_PDD_COVERAGE_REPORT): {e}"),
            );
            return f.into_result("coverage", "no report", json!({"command": cmd}));
        }
    };
    let rows = match parse_export(&text) {
        Ok(r) => r,
        Err(e) => {
            f.error(rep.as_str(), e);
            return f.into_result("coverage", "unreadable report", json!({"command": cmd}));
        }
    };
    let mut tool = tool_of(&text);
    // Tool versions the command printed (the C runner prints clang's and
    // llvm-cov's), kept for the receipt.
    let printed: Vec<String> = run
        .output
        .lines()
        .map(str::trim)
        .filter(|l| l.to_ascii_lowercase().contains(" version ") && l.len() < 200)
        .take(5)
        .map(String::from)
        .collect();
    if !printed.is_empty() {
        tool["printed"] = json!(printed);
    }
    evaluate(p, c, &ths, required.as_deref(), &rows, &ws, cmd, tool, f)
}

fn tool_of(text: &str) -> Value {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    json!({
        "export_version": v["version"],
        "cargo_llvm_cov": v["cargo_llvm_cov"]["version"],
    })
}

/// Score the export against the thresholds. Split from [`run`] so the
/// known-answer suite can check it on recorded exports.
#[allow(clippy::too_many_arguments)]
pub fn evaluate(
    p: &Project,
    c: &Coverage,
    ths: &[Threshold],
    required: Option<&str>,
    rows: &[FileRow],
    ws: &Path,
    cmd: Vec<String>,
    tool: Value,
    mut f: Findings,
) -> GateResult {
    let l = &p.loaded;
    let cfg = &l.cfg;
    let rep = format!("{}/{REPORT_FILE}", cfg.results.dir);
    let dir = l.dir.canonicalize().unwrap_or(l.dir.clone());
    let ws = ws.canonicalize().unwrap_or(ws.to_path_buf());
    let scope: Vec<String> = if c.paths.is_empty() {
        vec![cfg.sources.src.clone()]
    } else {
        c.paths.clone()
    };
    // Spec files compared by resolved path, the same way report paths are.
    let spec: Vec<String> = cfg
        .sources
        .spec
        .iter()
        .map(|s| {
            let abs = l.resolve(s);
            let abs = abs.canonicalize().unwrap_or(abs);
            abs.strip_prefix(&dir)
                .map(|r| rel_path(Path::new(""), r))
                .unwrap_or_else(|_| s.trim_start_matches("./").to_string())
        })
        .collect();
    let mut totals = Totals::default();
    let mut measured = Vec::new();
    let mut excluded = Vec::new();
    let mut used_exclusions = std::collections::BTreeSet::new();
    for r in rows {
        let path = Path::new(&r.file);
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            ws.join(path)
        };
        let abs = abs.canonicalize().unwrap_or(abs);
        let Ok(inside) = abs.strip_prefix(&dir) else {
            continue;
        };
        let rel = rel_path(Path::new(""), inside);
        if !scope.iter().any(|s| under(&rel, s)) || spec.contains(&rel) {
            continue;
        }
        if let Some(e) = c.exclude.iter().find(|e| under(&rel, &e.path)) {
            used_exclusions.insert(e.path.clone());
            excluded.push(json!({"file": rel, "entry": e.entry}));
            continue;
        }
        totals.lines.add(r.lines);
        totals.regions.add(r.regions);
        totals.branches.add(r.branches);
        totals.mcdc.add(r.mcdc);
        measured.push(FileRow {
            file: rel,
            ..r.clone()
        });
    }
    // Files in scope that the report never mentions were not built into the
    // measured runs at all (for example a C file the coverage script does
    // not compile), so counting only reported files would overstate the
    // figures. Fail unless each such file is excluded with a register
    // entry. Rust files compiled out of this build are exempt: their
    // module declaration carries a cfg, or every item in the file does
    // (say a cfg(kani) harness file), so they have no lines to measure
    // here. An ordinary declared module is not exempt: declared or not,
    // its lines belong in the figures. Crate roots are exempt.
    {
        let ext = if cfg.backend.language == "c" {
            "c"
        } else {
            "rs"
        };
        let mut on_disk: Vec<PathBuf> = Vec::new();
        for s in &scope {
            collect_files(&dir.join(s), ext, &mut on_disk);
        }
        let mut rels: Vec<String> = Vec::new();
        for abs in &on_disk {
            let abs = abs.canonicalize().unwrap_or_else(|_| abs.clone());
            if let Ok(inside) = abs.strip_prefix(&dir) {
                let rel = rel_path(Path::new(""), inside);
                if scope.iter().any(|s| under(&rel, s)) && !spec.contains(&rel) {
                    rels.push(rel);
                }
            }
        }
        rels.sort();
        rels.dedup();
        let text_of = |rel: &str| -> String {
            for abs in &on_disk {
                let abs = abs.canonicalize().unwrap_or_else(|_| abs.clone());
                if let Ok(inside) = abs.strip_prefix(&dir) {
                    if rel_path(Path::new(""), inside) == rel {
                        return std::fs::read_to_string(&abs).unwrap_or_default();
                    }
                }
            }
            String::new()
        };
        let cfg_declared: std::collections::BTreeSet<String> = if ext == "rs" {
            let mut names = std::collections::BTreeSet::new();
            for abs in &on_disk {
                if let Ok(text) = std::fs::read_to_string(abs) {
                    cfg_declared_modules(&text, &mut names);
                }
            }
            names
        } else {
            std::collections::BTreeSet::new()
        };
        let compiled_out_files: std::collections::BTreeSet<String> = if ext == "rs" {
            rels.iter()
                .filter(|rel| compiled_out(&text_of(rel)))
                .cloned()
                .collect()
        } else {
            std::collections::BTreeSet::new()
        };
        let reported: std::collections::BTreeSet<&str> =
            measured.iter().map(|r| r.file.as_str()).collect();
        for rel in &rels {
            if let Some(e) = c.exclude.iter().find(|e| under(rel, &e.path)) {
                used_exclusions.insert(e.path.clone());
                continue;
            }
            if reported.contains(rel.as_str())
                || excluded.iter().any(|e| e["file"].as_str() == Some(rel))
            {
                continue;
            }
            if ext == "rs" {
                let base = rel.rsplit('/').next().unwrap_or(rel);
                let module = if base == "mod.rs" {
                    rel.rsplit('/').nth(1).unwrap_or("").to_string()
                } else {
                    base.trim_end_matches(".rs").to_string()
                };
                if base == "lib.rs"
                    || base == "main.rs"
                    || cfg_declared.contains(&module)
                    || compiled_out_files.contains(rel.as_str())
                {
                    continue;
                }
            }
            f.error(
                rel,
                format!(
                    "{rel} is in scope but not in the coverage report and not excluded; \
                     build it into the measured runs or exclude it with a register entry \
                     ([coverage] exclude)"
                ),
            );
        }
    }
    for e in &c.exclude {
        if !used_exclusions.contains(&e.path) {
            f.warn(
                l.config_rel(),
                format!("coverage exclusion {} matches no measured file", e.path),
            );
        }
    }
    if measured.is_empty() {
        f.error(
            rep.as_str(),
            format!(
                "no file under {} is in the report; check the command and [coverage] paths",
                scope.join(", ")
            ),
        );
    }
    // A metric with no counts at all, in code that has lines, was not
    // measured (for example branch coverage on stable Rust).
    let has_code = totals.lines.count > 0;
    if !measured.is_empty() && !has_code {
        f.error(
            rep.as_str(),
            "the files in scope have no line counts: nothing was measured",
        );
    }
    let mut checks = Vec::new();
    for t in ths {
        let n = match t.metric {
            "line" => totals.lines,
            "region" => totals.regions,
            "branch" => totals.branches,
            _ => totals.mcdc,
        };
        let pct = n.percent();
        if n.count == 0 && has_code {
            match t.metric {
                "branch" => {
                    f.error(
                        rep.as_str(),
                        format!(
                            "branch coverage is required ({}) but the report has no branches; for Rust use a nightly toolchain with `cargo llvm-cov --branch` ([coverage] branch = true)",
                            t.source
                        ),
                    );
                    checks.push(json!({"metric": t.metric, "min": t.min, "source": t.source, "measured": null}));
                    continue;
                }
                "mcdc" => {
                    // LLVM counts MC/DC only for decisions with two or more
                    // conditions; none can mean none exist, or that the build
                    // was not instrumented for it. The gate cannot tell, so
                    // it fails unless a register entry records that a person
                    // checked there are no such decisions.
                    match c.mcdc_none_entry.as_deref() {
                        Some(e) if p.register_ids().contains(e) => f.warn(
                            rep.as_str(),
                            format!("the report has no MC/DC conditions; accepted on register entry {e}, which says no decision has two or more conditions"),
                        ),
                        Some(e) => {
                            f.error(
                                l.config_rel(),
                                format!("coverage.mcdc_none_entry names {e}, which {} does not define", cfg.register.file),
                            );
                            checks.push(json!({"metric": t.metric, "min": t.min, "source": t.source, "measured": null}));
                            continue;
                        }
                        None => {
                            f.error(
                                rep.as_str(),
                                format!(
                                    "MC/DC coverage is required ({}) but the report has no MC/DC conditions: either the build was not instrumented (clang -fcoverage-mcdc) or no decision has two or more conditions. The gate cannot tell which; if a person has checked the second, record it in a register entry and name it in [coverage] mcdc_none_entry",
                                    t.source
                                ),
                            );
                            checks.push(json!({"metric": t.metric, "min": t.min, "source": t.source, "measured": null}));
                            continue;
                        }
                    }
                }
                _ => {}
            }
        }
        let ok = pct + 1e-9 >= t.min;
        if !ok {
            f.error(
                rep.as_str(),
                format!(
                    "{} coverage {:.2}% ({} of {}) is below {:.2}% ({})",
                    t.metric, pct, n.covered, n.count, t.min, t.source
                ),
            );
        }
        checks.push(json!({"metric": t.metric, "min": t.min, "source": t.source, "measured": pct, "covered": n.covered, "count": n.count, "ok": ok}));
    }
    if ths.is_empty() {
        f.warn(
            l.config_rel(),
            "no coverage thresholds set; figures are recorded but not checked",
        );
    }
    let fmt = |name: &str, n: Count| {
        if n.count == 0 {
            format!("{name} -")
        } else {
            format!("{name} {:.1}%", n.percent())
        }
    };
    let summary = format!(
        "{}, {}, {}, {} ({} files{})",
        fmt("line", totals.lines),
        fmt("region", totals.regions),
        fmt("branch", totals.branches),
        fmt("MC/DC", totals.mcdc),
        measured.len(),
        if excluded.is_empty() {
            String::new()
        } else {
            format!(", {} excluded", excluded.len())
        }
    );
    f.into_result(
        "coverage",
        summary,
        json!({
            "command": cmd,
            "tool": tool,
            "criterion": required,
            "totals": totals,
            "thresholds": checks,
            "files": measured,
            "excluded": excluded,
        }),
    )
}
