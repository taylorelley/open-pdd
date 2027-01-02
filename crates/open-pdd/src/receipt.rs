//! `open-pdd receipt`: what the reviewer reads instead of the code.

use crate::gates::{spec_lock, tools};
use crate::links::{self, Link, LinkKind};
use crate::project::{Project, Role};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Receipt {
    pub title: String,
    /// The standards profile in force, and whether the configuration
    /// chose it (false: the default applied).
    pub profile: String,
    pub profile_chosen: bool,
    pub assurance_level: Option<String>,
    /// The profile data's version and verification status.
    pub profile_version: u32,
    pub profile_status: String,
    pub requirements: Vec<ReqRow>,
    pub register: Vec<RegRow>,
    /// External evidence cited per requirement (`[[evidence]]`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidenceRow>,
    /// What the `design` gate checks of the protocol design (`[design]`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub design: Vec<DesignRow>,
    /// Files left out of coverage, each with the register entry that says why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub coverage_exclusions: Vec<ExclusionRow>,
    /// The profile's objectives and how each is met at the configured level.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub objectives: Vec<ObjectiveRow>,
    /// Reviews and sign-offs in force that an agent recorded for itself in
    /// autonomous mode (agents/tools/pdd_auto.py): no person has made them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agent_approved: Vec<String>,
    /// Why the approval records could not be read, so who approved is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approvals_problem: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunInfo>,
    /// Review R7 of the code no prover checks.
    pub code_review: CodeReview,
}

/// What review R7 covers and whether its record still holds. The record is
/// written by `pdd_approve.py` in approvals.json under `code_reviews`.
#[derive(Serialize)]
pub struct CodeReview {
    /// Source and test files that rest on a person reading them.
    pub files: Vec<String>,
    /// `current`, `out of date` or `not recorded`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// An agent recorded it in autonomous mode: no person read the code.
    pub by_agent: bool,
    /// Files added, changed or removed since the record.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
}

#[derive(Serialize)]
pub struct EvidenceRow {
    pub req: String,
    pub kind: String,
    pub id: String,
    pub path: String,
    pub sha256: String,
    pub producer: String,
}

#[derive(Serialize)]
pub struct DesignRow {
    pub reqs: Vec<String>,
    pub property: String,
    pub main: String,
    pub file: String,
    pub method: String,
    pub checks: String,
}

#[derive(Serialize)]
pub struct ExclusionRow {
    pub path: String,
    pub entry: String,
}

#[derive(Serialize)]
pub struct ObjectiveRow {
    pub id: String,
    pub summary: String,
    /// Gates and work products that show it, as text.
    pub met_by: String,
    /// `met`, `open`, `n/a`, or `by gates` (committed receipt: gate results
    /// are added by the CI receipt).
    pub status: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct ReqRow {
    pub id: String,
    pub summary: String,
    /// The label from the requirements file: what kind of evidence is
    /// planned. It says nothing about whether that evidence exists.
    pub evidence: String,
    /// What the recorded gate results show for it: `not assessed` without
    /// results, else `shown`, `failed` or `not shown`.
    pub result: String,
    /// Why, in words.
    pub result_reason: String,
    /// What the prover checks for it, for a requirement labelled proved.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<Link>,
    #[serde(rename = "where")]
    pub where_: Vec<String>,
}

#[derive(Serialize)]
pub struct RegRow {
    pub id: String,
    pub what: String,
    pub covers: Vec<String>,
    pub evidence: String,
    pub signoff: Option<String>,
}

#[derive(Serialize)]
pub struct RunInfo {
    /// The commit the sources were at, and whether they had changes that
    /// are not in it. `None` outside a git checkout.
    pub commit: Option<String>,
    pub uncommitted: Vec<String>,
    /// SHA-256 over every file the gates read.
    pub inputs_sha256: String,
    pub gates: Vec<GateLine>,
    pub verus_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quint_version: Option<String>,
    /// Coverage tool versions, from the coverage gate's result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage_tool: Option<String>,
    /// Tested-code mutants the tests did not catch.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub survived_mutants: Vec<String>,
    pub locked: Vec<Locked>,
}

#[derive(Serialize)]
pub struct GateLine {
    pub gate: String,
    pub status: String,
    pub summary: String,
    #[serde(skip)]
    pub data: Value,
}

#[derive(Serialize)]
pub struct Locked {
    pub file: String,
    pub sha256: String,
}

pub const GATE_ORDER: &[&str] = crate::gates::ALL_GATES;

pub fn build(p: &Project, with_results: bool) -> Receipt {
    let cfg = &p.loaded.cfg;
    let (mutants, spec_mutants) = tools::load_mutants(&p.loaded)
        .map(|m| (m.mutants, m.spec_mutants))
        .unwrap_or_default();
    let run = with_results.then(|| run_info(p));
    let design = crate::gates::design::rows(p);
    let mut links = links::proof_links(p);
    let mut requirements = Vec::new();
    for r in &p.requirements {
        let evidence = r.evidence.clone().unwrap_or_else(|| "none".into());
        let mut w = Vec::new();
        let bound: Vec<String> = cfg
            .contracts
            .iter()
            .filter(|c| c.req == r.id)
            .map(|c| format!("`{}`", c.func))
            .collect();
        if !bound.is_empty() {
            w.push(format!("contract of {}", bound.join(", ")));
        }
        let claims = if evidence == "proved" {
            links.remove(&r.id).unwrap_or_default()
        } else {
            Vec::new()
        };
        // Names and statements are in the claims section; counts here.
        for (kind, one, many) in [
            (LinkKind::Lemma, "lemma", "lemmas"),
            (LinkKind::Example, "worked example", "worked examples"),
            (LinkKind::Harness, "harness", "harnesses"),
        ] {
            let n = claims.iter().filter(|l| l.kind == kind).count();
            if n > 0 {
                w.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        }
        for l in claims.iter().filter(|l| l.kind == LinkKind::BuiltIn) {
            w.push(format!("built-in checks on `{}`", l.name));
        }
        if bound.is_empty() && claims.iter().any(|l| l.kind == LinkKind::Clause) {
            w.push("part of a contract (below)".into());
        }
        let tests: Vec<String> = p
            .tests
            .iter()
            .filter(|t| p.test_citations(t).contains(&r.id))
            .map(|t| format!("`{}`", t.rel))
            .collect();
        if !tests.is_empty() {
            w.push(format!("tests in {}", tests.join(", ")));
        }
        let ms: Vec<&str> = mutants
            .iter()
            .filter(|m| m.req == r.id)
            .map(|m| m.id.as_str())
            .collect();
        if !ms.is_empty() {
            w.push(format!("mutants {}", ms.join(", ")));
        }
        let sms: Vec<String> = spec_mutants
            .iter()
            .filter(|m| m.req == r.id)
            .map(|m| format!("{} (rejected by {})", m.id, m.expect_fail_in.join(", ")))
            .collect();
        if !sms.is_empty() {
            w.push(format!("spec mutants {}", sms.join(", ")));
        }
        for d in design.iter().filter(|d| d.reqs.contains(&r.id)) {
            w.push(format!("design `{}` ({})", d.property, d.method));
        }
        for e in cfg.evidence.iter().filter(|e| e.req == r.id) {
            w.push(format!(
                "{} {} ({}, `{}`, SHA-256 {})",
                e.kind,
                e.id,
                e.producer,
                e.path,
                &e.sha256[..12.min(e.sha256.len())]
            ));
        }
        let tcb: Vec<&str> = p
            .register
            .iter()
            .filter(|e| e.covers.contains(&r.id))
            .map(|e| e.id.as_str())
            .collect();
        if !tcb.is_empty() {
            w.push(format!("trusted {}", tcb.join(", ")));
        }
        let designed = design.iter().any(|d| d.reqs.contains(&r.id));
        let (result, result_reason) =
            result_of(p, &r.id, &evidence, &claims, designed, run.as_ref());
        requirements.push(ReqRow {
            id: r.id.clone(),
            summary: summary(&r.body),
            evidence,
            result,
            result_reason,
            claims,
            where_: w,
        });
    }
    let register = p
        .register
        .iter()
        .map(|e| RegRow {
            id: e.id.clone(),
            what: e.what.clone(),
            covers: e.covers.clone(),
            evidence: e.evidence.clone(),
            signoff: e.signoff.clone(),
        })
        .collect();
    let evidence = cfg
        .evidence
        .iter()
        .map(|e| EvidenceRow {
            req: e.req.clone(),
            kind: e.kind.clone(),
            id: e.id.clone(),
            path: e.path.clone(),
            sha256: e.sha256.clone(),
            producer: e.producer.clone(),
        })
        .collect();
    let coverage_exclusions = cfg
        .coverage
        .iter()
        .flat_map(|c| &c.exclude)
        .map(|e| ExclusionRow {
            path: e.path.clone(),
            entry: e.entry.clone(),
        })
        .collect();
    let objectives = objectives(p, run.as_ref());
    let (agent_approved, approvals_problem) = match agent_approved(&p.loaded.dir) {
        Ok(found) => (found, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    Receipt {
        title: cfg.project.name.clone(),
        profile: cfg.profile().id().to_string(),
        profile_chosen: cfg.project.profile.is_some(),
        assurance_level: cfg.project.assurance_level.clone(),
        profile_version: cfg.profile().profile.version,
        profile_status: cfg.profile().profile.status.clone(),
        requirements,
        register,
        evidence,
        design,
        coverage_exclusions,
        objectives,
        agent_approved,
        approvals_problem,
        run,
        code_review: code_review(p),
    }
}

/// What the gate results show for one requirement.
fn result_of(
    p: &Project,
    id: &str,
    label: &str,
    claims: &[Link],
    designed: bool,
    run: Option<&RunInfo>,
) -> (String, String) {
    let Some(run) = run else {
        return (
            "not assessed".into(),
            "no gate results in this receipt".into(),
        );
    };
    // The prover's verdict counts only if the other gates show it was asked
    // the right question about the right files.
    let needed: &[&str] = match label {
        "proved" => &["spec-lock", "trace", "escape-hatch", "contract", "verify"],
        "tested" => &["spec-lock", "trace", "test"],
        "assumed" => &["spec-lock", "trace", "escape-hatch"],
        _ => return ("not shown".into(), "no evidence label".into()),
    };
    let needed: Vec<&str> = needed
        .iter()
        .copied()
        .chain(designed.then_some("design"))
        .collect();
    let status = |g: &str| {
        run.gates
            .iter()
            .find(|l| l.gate == g)
            .map_or("not run", |l| l.status.as_str())
    };
    let with = |f: &dyn Fn(&str) -> bool| -> Vec<String> {
        needed
            .iter()
            .filter(|g| f(status(g)))
            .map(|g| format!("`{g}` {}", status(g)))
            .collect()
    };
    let failed = with(&|s| s == "fail");
    if !failed.is_empty() {
        return ("failed".into(), failed.join(", "));
    }
    let missing = with(&|s| s != "pass");
    if !missing.is_empty() {
        return ("not shown".into(), missing.join(", "));
    }
    match label {
        "proved" if claims.is_empty() => (
            "not shown".into(),
            "nothing the prover checks is linked to it".into(),
        ),
        "proved"
            if claims
                .iter()
                .all(|c| matches!(c.kind, LinkKind::BuiltIn | LinkKind::Example)) =>
        {
            (
                "shown".into(),
                format!("{} built-in checks passed", p.backend.display_name()),
            )
        }
        "proved" => (
            "shown".into(),
            format!("{} passed", p.backend.display_name()),
        ),
        "tested" => {
            let data = run
                .gates
                .iter()
                .find(|l| l.gate == "test")
                .map(|l| &l.data["passed_by_requirement"]);
            let named = data.and_then(|d| d.as_object()).filter(|m| !m.is_empty());
            match named.map(|m| m.get(id).and_then(|v| v.as_array()).map_or(0, Vec::len)) {
                Some(0) => ("not shown".into(), "no test that cites it ran".into()),
                Some(n) => (
                    "shown".into(),
                    format!("{n} test{} passed", if n == 1 { "" } else { "s" }),
                ),
                None => (
                    "shown".into(),
                    "the test command passed; it does not name its tests".into(),
                ),
            }
        }
        _ => {
            let open: Vec<&str> = p
                .register
                .iter()
                .filter(|e| e.covers.iter().any(|c| c == id) && e.signoff.is_none())
                .map(|e| e.id.as_str())
                .collect();
            if open.is_empty() {
                (
                    "shown".into(),
                    if designed {
                        "the design holds; register entry signed off for the step to the code"
                    } else {
                        "register entry signed off; not verified"
                    }
                    .into(),
                )
            } else {
                (
                    "not shown".into(),
                    format!("sign-off pending: {}", open.join(", ")),
                )
            }
        }
    }
}

/// The files review R7 covers: every source file that is not part of the
/// locked spec and not proved by a deductive prover, and every test.
/// `pdd_approve.py` uses the same rule (a test keeps them in step).
pub fn code_review_files(p: &Project) -> Vec<String> {
    let verus = p.backend.name() == "verus";
    let mut out: Vec<String> = p
        .sources
        .iter()
        .filter(|s| s.role != Role::Spec && !(verus && s.verified))
        .chain(&p.tests)
        .map(|s| s.rel.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn code_review(p: &Project) -> CodeReview {
    let files = code_review_files(p);
    let mut out = CodeReview {
        files: files.clone(),
        status: "not recorded".into(),
        by: None,
        date: None,
        by_agent: false,
        changed: Vec::new(),
    };
    let Some(rec) = std::fs::read_to_string(p.loaded.resolve("approvals.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|d| d["code_reviews"].as_array()?.last().cloned())
        .filter(|r| r["simulated"] != true)
    else {
        return out;
    };
    let empty = serde_json::Map::new();
    let then = rec["files"].as_object().unwrap_or(&empty);
    for f in &files {
        let now = spec_lock::sha256_file(&p.loaded.resolve(f)).ok();
        if then.get(f).and_then(|h| h.as_str()) != now.as_deref() {
            out.changed.push(f.clone());
        }
    }
    out.changed
        .extend(then.keys().filter(|k| !files.contains(k)).cloned());
    out.status = if out.changed.is_empty() {
        "current"
    } else {
        "out of date"
    }
    .into();
    out.by = rec["approver"].as_str().map(String::from);
    out.date = rec["date"].as_str().map(String::from);
    out.by_agent = rec["autonomous"] == true;
    out
}

/// The commit checked out at `dir` and the changed files under it that are
/// not in that commit, leaving out the receipt itself.
fn git_state(p: &Project) -> (Option<String>, Vec<String>) {
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&p.loaded.dir)
            .args(args)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let commit = git(&["rev-parse", "HEAD"]).map(|s| s.trim().to_string());
    let receipt = format!("/{}", p.loaded.cfg.receipt.file.trim_start_matches("./"));
    // The whole checkout: workspace files outside the crate count too.
    let changed = git(&["status", "--porcelain"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.get(3..))
        .map(|f| f.trim_matches('"').to_string())
        .filter(|f| !format!("/{f}").ends_with(&receipt))
        .collect();
    (commit, changed)
}

/// What approvals.json says only an agent has approved: the latest record for
/// each file and each register entry decides. An unreadable file is an error.
fn agent_approved(dir: &std::path::Path) -> Result<Vec<String>, String> {
    let text = match std::fs::read_to_string(dir.join("approvals.json")) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("approvals.json cannot be read".into()),
    };
    let Ok(data) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Err("approvals.json is not valid JSON".into());
    };
    let records = |key: &str| data[key].as_array().cloned().unwrap_or_default();
    let mut latest = std::collections::BTreeMap::new();
    for rec in records("approvals") {
        let agent = rec["autonomous"] == true;
        let review = rec["review"].as_str().unwrap_or("?");
        for file in rec["files"].as_object().into_iter().flat_map(|m| m.keys()) {
            latest.insert(file.clone(), (agent, format!("{review} (`{file}`)")));
        }
    }
    for rec in records("signoffs") {
        let entry = rec["entry"].as_str().unwrap_or("?");
        let label = format!("{entry} sign-off");
        latest.insert(label.clone(), (rec["autonomous"] == true, label));
    }
    let mut out: Vec<String> = latest
        .into_values()
        .filter_map(|(agent, label)| agent.then_some(label))
        .collect();
    out.sort();
    Ok(out)
}

/// The path or paths a work product name stands for in this crate.
fn work_product_paths(p: &Project, name: &str) -> Vec<String> {
    let cfg = &p.loaded.cfg;
    match name {
        "requirements" => vec![cfg.requirements.file.clone()],
        "register" => vec![cfg.register.file.clone()],
        "spec" => cfg.sources.spec.clone(),
        "lock" => vec![cfg.lock.file.clone()],
        "receipt" => vec![cfg.receipt.file.clone()],
        "approvals" => vec!["approvals.json".into()],
        _ => vec![],
    }
}

/// Each profile objective's status at the configured level. Without run
/// results, an objective shown by gates reads "by gates": the CI receipt
/// (`--with-results`) says whether they passed.
fn objectives(p: &Project, run: Option<&RunInfo>) -> Vec<ObjectiveRow> {
    let cfg = &p.loaded.cfg;
    let prof = cfg.profile();
    let level = cfg.project.assurance_level.as_deref();
    let mut out = Vec::new();
    for o in &prof.objectives {
        let mut met_by: Vec<String> = o.gates.iter().map(|g| format!("gate `{g}`")).collect();
        let mut missing = Vec::new();
        for w in &o.work_products {
            let paths = work_product_paths(p, w);
            if paths.is_empty() {
                missing.push(format!("{w} (none configured)"));
            }
            for path in paths {
                if !p.loaded.resolve(&path).exists() {
                    missing.push(format!("`{path}`"));
                }
                met_by.push(format!("`{path}`"));
            }
        }
        let applies = o.levels.is_empty() || level.is_some_and(|l| o.levels.iter().any(|x| x == l));
        let (status, reason) = if !applies {
            (
                "n/a".to_string(),
                format!(
                    "applies at {} only; this project is at {}",
                    o.levels.join(", "),
                    level.unwrap_or("no level")
                ),
            )
        } else if met_by.is_empty() {
            (
                "open".to_string(),
                o.outside
                    .clone()
                    .unwrap_or_else(|| "outside open-pdd".into()),
            )
        } else if !missing.is_empty() {
            (
                "open".to_string(),
                format!("missing {}", missing.join(", ")),
            )
        } else if o.gates.is_empty() {
            match &o.outside {
                // Part of the objective is outside open-pdd: it stays open
                // until that part is shown, whatever open-pdd shows.
                Some(s) => (
                    "open".to_string(),
                    format!("work product present; still open: {s}"),
                ),
                None => ("met".to_string(), "work product present".into()),
            }
        } else if let Some(run) = run {
            let bad: Vec<String> = o
                .gates
                .iter()
                .filter_map(|g| match run.gates.iter().find(|l| &l.gate == g) {
                    // A gate with no result did not run: the objective stays open.
                    None => Some(format!("`{g}` not run")),
                    Some(line) => (line.status != "pass").then(|| format!("`{g}` {}", line.status)),
                })
                .collect();
            if bad.is_empty() {
                match &o.outside {
                    Some(s) => ("open".to_string(), format!("gates passed; still open: {s}")),
                    None => ("met".to_string(), "gates passed".into()),
                }
            } else {
                ("open".to_string(), bad.join(", "))
            }
        } else {
            match &o.outside {
                Some(s) => (
                    "open".to_string(),
                    format!("gate results in the CI receipt; still open: {s}"),
                ),
                None => ("by gates".to_string(), "result in the CI receipt".into()),
            }
        };
        out.push(ObjectiveRow {
            id: o.id.clone(),
            summary: o.summary.clone(),
            met_by: if met_by.is_empty() {
                "-".into()
            } else {
                met_by.join(", ")
            },
            status,
            reason,
        });
    }
    out
}

fn run_info(p: &Project) -> RunInfo {
    let dir = p.loaded.results_dir();
    let mut gates = Vec::new();
    let mut verus_version = None;
    let mut quint_version = None;
    let mut coverage_tool = None;
    let mut survived_mutants = Vec::new();
    let config_hash = spec_lock::sha256_file(&p.loaded.path).ok();
    let inputs = p.inputs_sha256();
    for g in GATE_ORDER {
        let v: Option<Value> = std::fs::read_to_string(dir.join(format!("{g}.json")))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
        let line = match v {
            Some(v) => {
                if *g == "verify" {
                    verus_version = v["data"]["verus_version"].as_str().map(String::from);
                }
                if *g == "design" {
                    quint_version = v["data"]["quint_version"].as_str().map(String::from);
                }
                if *g == "coverage" {
                    let t = &v["data"]["tool"];
                    let parts: Vec<String> = [
                        t["cargo_llvm_cov"]
                            .as_str()
                            .map(|s| format!("cargo-llvm-cov {s}")),
                        t["export_version"]
                            .as_str()
                            .map(|s| format!("LLVM coverage export {s}")),
                    ]
                    .into_iter()
                    .flatten()
                    .collect();
                    let mut parts = parts;
                    parts.extend(
                        t["printed"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|x| x.as_str().map(String::from)),
                    );
                    if !parts.is_empty() {
                        coverage_tool = Some(parts.join("; "));
                    }
                }
                if *g == "mutate-tested" {
                    survived_mutants = v["data"]["survived"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|m| m.as_str().map(String::from))
                        .collect();
                }
                let summary = v["summary"].as_str().unwrap_or("").to_string();
                let status = if v["config_sha256"].as_str() != config_hash.as_deref()
                    || v["inputs_sha256"].as_str() != Some(inputs.as_str())
                {
                    // A result from another configuration or other sources
                    // (or one that does not say) is not evidence for these.
                    "stale".to_string()
                } else if v["status"] == "skipped" {
                    "not configured".to_string()
                } else {
                    v["status"].as_str().unwrap_or("unknown").to_string()
                };
                GateLine {
                    gate: g.to_string(),
                    status,
                    summary,
                    data: v["data"].clone(),
                }
            }
            None => GateLine {
                gate: g.to_string(),
                status: "not run".into(),
                summary: String::new(),
                data: Value::Null,
            },
        };
        gates.push(line);
    }
    let locked = spec_lock::current(&p.loaded)
        .into_iter()
        .map(|(file, h)| Locked {
            file,
            sha256: h.unwrap_or_else(|e| format!("unreadable: {e}")),
        })
        .collect();
    let (commit, uncommitted) = git_state(p);
    RunInfo {
        commit,
        uncommitted,
        inputs_sha256: inputs,
        gates,
        verus_version,
        quint_version,
        coverage_tool,
        survived_mutants,
        locked,
    }
}

/// The first paragraph of a requirement, without its evidence line, shortened.
fn summary(body: &str) -> String {
    let para: Vec<&str> = body
        .lines()
        .take_while(|l| !l.trim().is_empty())
        .filter(|l| {
            !l.trim_start()
                .trim_start_matches('*')
                .starts_with("Evidence")
        })
        .collect();
    shorten(&para.join(" "), 110)
}

fn shorten(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max {
        return s;
    }
    let mut out = String::new();
    for w in s.split(' ') {
        if out.chars().count() + w.chars().count() + 1 > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    if out.matches('`').count() % 2 == 1 {
        out.push('`');
    }
    out.trim_end_matches([',', ';', ':', '.']).to_string() + " ..."
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// The exact statements behind every requirement labelled proved.
fn push_claims(o: &mut String, r: &Receipt, p: &Project) {
    if r.requirements.iter().all(|q| q.claims.is_empty()) {
        return;
    }
    o.push_str(&format!(
        "\n## What {} checks for each requirement\n\nThese statements, and nothing else, are what \"proved\" means here. Compare each with the requirement: the prover cannot tell whether they say what was wanted.\n",
        p.backend.display_name()
    ));
    for q in r.requirements.iter().filter(|q| !q.claims.is_empty()) {
        o.push_str(&format!("\n### {}\n\n{}\n\n", q.id, q.summary));
        for c in q
            .claims
            .iter()
            .filter(|c| !matches!(c.kind, LinkKind::Clause | LinkKind::Example))
        {
            let list = |v: &[String]| {
                v.iter()
                    .map(|x| format!("`{x}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let pre = if c.requires.is_empty() {
                String::new()
            } else {
                format!("given {}, ", list(&c.requires))
            };
            o.push_str(&match c.kind {
                LinkKind::Contract => format!(
                    "- Contract of `{}`: {pre}{}\n",
                    c.name,
                    if c.ensures.is_empty() {
                        "**no clause is bound**".to_string()
                    } else {
                        format!("ensures {}", list(&c.ensures))
                    }
                ),
                LinkKind::Lemma => format!(
                    "- Lemma `{}` ({}{}): {pre}ensures {}\n",
                    c.name,
                    c.location,
                    if c.locked { "" } else { ", **not locked**" },
                    list(&c.ensures)
                ),
                LinkKind::Harness => format!("- Harness `{}` ({})\n", c.name, c.location),
                _ => format!(
                    "- Built-in checks on `{}` only: {}\n",
                    c.name,
                    c.ensures.join(", ")
                ),
            });
        }
        let defs: Vec<String> = q
            .claims
            .iter()
            .filter(|c| c.kind == LinkKind::Clause)
            .map(|c| format!("`{}` ({})", c.name, c.location))
            .collect();
        if !defs.is_empty() {
            let of: std::collections::BTreeSet<String> = q
                .claims
                .iter()
                .filter(|c| c.kind == LinkKind::Clause)
                .flat_map(|c| &c.ensures)
                .filter_map(|e| e.strip_prefix("part of the contract of "))
                .flat_map(|e| e.split(", "))
                .map(|f| format!("`{f}`"))
                .collect();
            let only_part = !q.claims.iter().any(|c| c.kind == LinkKind::Contract);
            o.push_str(&format!(
                "- Defined by{}: {}\n",
                if only_part {
                    format!(
                        ", as part of the contract of {}",
                        of.into_iter().collect::<Vec<_>>().join(" and ")
                    )
                } else {
                    String::new()
                },
                defs.join(", ")
            ));
        }
        let examples = q
            .claims
            .iter()
            .filter(|c| c.kind == LinkKind::Example)
            .count();
        if examples > 0 {
            o.push_str(&format!(
                "- Worked examples, each one case: {examples} (`open-pdd receipt --json` lists them)\n"
            ));
        }
    }
}

fn push_code_review(o: &mut String, c: &CodeReview) {
    o.push_str("\n## Code review (R7)\n\nNo prover checks these files, so they rest on tests and on a person reading them: ");
    o.push_str(
        &c.files
            .iter()
            .map(|f| format!("`{f}`"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    if c.files.is_empty() {
        o.push_str("none");
    }
    o.push_str(".\n\n");
    let who = format!(
        "{} on {}{}",
        cell(c.by.as_deref().unwrap_or("?")),
        c.date.as_deref().unwrap_or("?"),
        if c.by_agent {
            " (an agent; no person has read the code)"
        } else {
            ""
        }
    );
    o.push_str(&match c.status.as_str() {
        "current" => format!("Status: reviewed by {who}, and unchanged since.\n"),
        "out of date" => format!(
            "Status: **out of date**. Reviewed by {who}; added, changed or removed since: {}.\n",
            c.changed
                .iter()
                .map(|f| format!("`{f}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        _ => "Status: **not recorded**.\n".to_string(),
    });
}

pub fn markdown(r: &Receipt, p: &Project) -> String {
    let cfg = &p.loaded.cfg;
    let mut o = String::new();
    o.push_str(&format!("# Receipt: {}\n\n", r.title));
    o.push_str(&format!(
        "Generated by `open-pdd receipt` from `{}`, `{}`, `{}` and the sources. Do not edit by hand: `open-pdd receipt --check` fails when this file is out of date.\n\n",
        cfg.requirements.file,
        cfg.register.file,
        p.loaded.config_rel()
    ));
    if !r.agent_approved.is_empty() {
        o.push_str(&format!(
            "> **Autonomous mode: no person has reviewed this.** An agent approved its own work for: {}. A proof shows that the code meets the specification, not that the specification says what was wanted.\n\n",
            cell(&r.agent_approved.join(", "))
        ));
    }
    if let Some(why) = &r.approvals_problem {
        o.push_str(&format!(
            "> **Approval status unknown:** {why}, so this receipt cannot say who approved the reviewed files.\n\n"
        ));
    }
    let prof = cfg.profile();
    o.push_str(&format!(
        "Standards profile: {} (`{}`{}).\n\n",
        prof.profile.title,
        prof.id(),
        if r.profile_chosen {
            ""
        } else {
            ", the default: no profile is set in the configuration"
        }
    ));
    if prof.id() != crate::profile::DEFAULT_PROFILE {
        o.push_str(&format!(
            "Profile data: version {}; {}.\n\n",
            r.profile_version, r.profile_status
        ));
    }
    if let Some(al) = &r.assurance_level {
        o.push_str(&format!(
            "Assurance level (from the configuration): {al}.\n\n"
        ));
    }
    if let Some(level) = cfg.level() {
        let mut rules = Vec::new();
        if level.coverage != "none" {
            rules.push(format!("structural coverage criterion {}", level.coverage));
        }
        if level.require_signoff {
            rules.push("register sign-offs required".to_string());
        }
        if !level.labels.is_empty() {
            rules.push(format!(
                "evidence labels allowed: {}",
                level.labels.join(", ")
            ));
        }
        if !level.independent_reviews.is_empty() {
            rules.push(format!(
                "independent reviews expected: {}",
                level.independent_reviews.join(", ")
            ));
        }
        if !rules.is_empty() {
            o.push_str(&format!(
                "Profile rules at {}: {}.\n\n",
                level.id,
                rules.join("; ")
            ));
        }
    }
    o.push_str(&format!("The evidence planned for each requirement is **proved** ({}), **tested** (requirement-based tests, with any trusted code listed below) or **assumed** (a trusted-boundary entry, with its own covering evidence and sign-off).\n\n", p.backend.proved_meaning()));
    match &r.run {
        None => {
            o.push_str("**This receipt is the evidence plan, not a result.** It does not say that any proof or test passed. The receipt of a run (`open-pdd receipt --with-results`) says that, for one commit.\n\n");
            o.push_str("## Requirements\n\n| Requirement | Summary | Planned evidence | Where |\n|---|---|---|---|\n");
            for q in &r.requirements {
                o.push_str(&format!(
                    "| {} | {} | {} | {} |\n",
                    q.id,
                    cell(&q.summary),
                    q.evidence,
                    cell(&q.where_.join("; "))
                ));
            }
        }
        Some(run) => {
            let n = |s: &str| r.requirements.iter().filter(|q| q.result == s).count();
            o.push_str(&format!(
                "**Result of this run:** {} of {} requirements shown, {} failed, {} not shown. Commit: {}.\n\n",
                n("shown"),
                r.requirements.len(),
                n("failed"),
                n("not shown"),
                match (&run.commit, run.uncommitted.len()) {
                    (None, _) => "unknown (not a git checkout)".to_string(),
                    (Some(c), 0) => format!("`{c}`"),
                    (Some(c), k) => format!("`{c}` **with {k} uncommitted file(s)**, so this result is not for that commit"),
                }
            ));
            o.push_str("## Requirements\n\n| Requirement | Summary | Planned evidence | Result in this run | Where |\n|---|---|---|---|---|\n");
            for q in &r.requirements {
                o.push_str(&format!(
                    "| {} | {} | {} | {} | {} |\n",
                    q.id,
                    cell(&q.summary),
                    q.evidence,
                    cell(&format!(
                        "{}: {}",
                        if q.result == "failed" {
                            "**FAILED**"
                        } else {
                            &q.result
                        },
                        q.result_reason
                    )),
                    cell(&q.where_.join("; "))
                ));
            }
        }
    }
    push_claims(&mut o, r, p);
    o.push_str("\n## Trusted items\n\n| Entry | What | Covers | Covering evidence | Sign-off |\n|---|---|---|---|---|\n");
    for e in &r.register {
        o.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            e.id,
            cell(&shorten(&e.what, 90)),
            if e.covers.is_empty() {
                "-".to_string()
            } else {
                e.covers.join(", ")
            },
            cell(&shorten(&e.evidence, 90)),
            cell(e.signoff.as_deref().unwrap_or("_pending_"))
        ));
    }
    push_code_review(&mut o, &r.code_review);
    if !r.design.is_empty() {
        o.push_str("\n## Protocol design\n\nChecked by the `design` gate with Quint. These checks are about the **design**, not the code: a register entry covers the step between them.\n\n| Requirement | Property | Module | Method | What is checked |\n|---|---|---|---|---|\n");
        for d in &r.design {
            o.push_str(&format!(
                "| {} | `{}` | `{}` in `{}` | {} | {} |\n",
                if d.reqs.is_empty() {
                    "-".into()
                } else {
                    d.reqs.join(", ")
                },
                d.property,
                d.main,
                cell(&d.file),
                d.method,
                d.checks
            ));
        }
        let assumed = crate::gates::design::assumptions(p);
        if !assumed.is_empty() {
            o.push_str(&format!(
                "\nThe design assumes, without proof: {}.\n",
                assumed.join(", ")
            ));
        }
        if let Some(t) = cfg.design.as_ref().and_then(|d| d.traces.as_ref()) {
            o.push_str(&format!(
                "\n{} random runs of `{}` are kept in `{}` for the tests to replay on the code.\n",
                t.count, t.main, t.dir
            ));
        }
    }
    if !r.evidence.is_empty() {
        o.push_str("\n## External evidence\n\nCited in the configuration and checked by the `evidence` gate: each record exists and its SHA-256 matches. open-pdd does not interpret the record; its verdicts are for the reviewer.\n\n| Requirement | Kind | Record | Producer | File | SHA-256 |\n|---|---|---|---|---|---|\n");
        for e in &r.evidence {
            o.push_str(&format!(
                "| {} | {} | {} | {} | `{}` | `{}` |\n",
                e.req,
                e.kind,
                cell(&e.id),
                cell(&e.producer),
                cell(&e.path),
                e.sha256
            ));
        }
    }
    if !r.coverage_exclusions.is_empty() {
        o.push_str("\n## Coverage exclusions\n\nLeft out of the coverage figures; the register entry gives the reason.\n\n| Path | Register entry |\n|---|---|\n");
        for e in &r.coverage_exclusions {
            o.push_str(&format!("| `{}` | {} |\n", cell(&e.path), cell(&e.entry)));
        }
    }
    if !r.objectives.is_empty() {
        o.push_str(&format!(
            "\n## Objectives ({})\n\nOur reading of the standard's objectives, from the profile data; check each against the standard's text before relying on it [verify]. Met only means the named gates passed or work products exist: a competent person still reviews the evidence.\n\n| Objective | Summary | Met by | Status | Reason |\n|---|---|---|---|---|\n",
            prof.id()
        ));
        for ob in &r.objectives {
            o.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                ob.id,
                cell(&ob.summary),
                cell(&ob.met_by),
                ob.status,
                cell(&ob.reason)
            ));
        }
    }
    match &r.run {
        None => o.push_str(
            "\n## Verification run\n\nNot part of the committed receipt. Each CI run adds gate results, tool versions and locked-file hashes with `open-pdd receipt --with-results` and keeps that receipt as a build artefact.\n",
        ),
        Some(run) => {
            o.push_str(&format!(
                "\n## Verification run\n\nSHA-256 over every file the gates read: `{}`. A result from other files shows as stale.\n",
                run.inputs_sha256
            ));
            if !run.uncommitted.is_empty() {
                o.push_str(&format!(
                    "\nNot in the commit: {}.\n",
                    run.uncommitted
                        .iter()
                        .take(20)
                        .map(|f| format!("`{f}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            o.push_str("\n| Gate | Result | Summary |\n|---|---|---|\n");
            for g in &run.gates {
                o.push_str(&format!("| `{}` | {} | {} |\n", g.gate, g.status, cell(&g.summary)));
            }
            if let Some(v) = &run.verus_version {
                o.push_str(&format!("\nVerus: {v}.\n"));
            }
            if let Some(v) = &run.quint_version {
                o.push_str(&format!("\nQuint: {v}.\n"));
            }
            if let Some(v) = &run.coverage_tool {
                o.push_str(&format!("\nCoverage: {v}.\n"));
            }
            if !run.survived_mutants.is_empty() {
                o.push_str("\n### Tested-code mutants that survived\n\n");
                for m in &run.survived_mutants {
                    o.push_str(&format!("- {}\n", cell(m)));
                }
            }
            o.push_str("\n### Locked files\n\n| SHA-256 | File |\n|---|---|\n");
            for l in &run.locked {
                o.push_str(&format!("| `{}` | `{}` |\n", l.sha256, l.file));
            }
        }
    }
    o
}
