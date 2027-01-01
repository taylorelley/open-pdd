//! `open-pdd receipt`: what the reviewer reads instead of the code.

use crate::gates::{spec_lock, tools};
use crate::project::Project;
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
    pub evidence: String,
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
    pub gates: Vec<GateLine>,
    pub verus_version: Option<String>,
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
        if evidence == "proved" {
            let files: Vec<String> = p
                .verified_sources()
                .filter(|s| p.citations(&s.text).contains(&r.id))
                .map(|s| format!("`{}`", s.rel))
                .collect();
            if !files.is_empty() {
                w.push(format!("spec cited in {}", files.join(", ")));
            }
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
        requirements.push(ReqRow {
            id: r.id.clone(),
            summary: summary(&r.body),
            evidence,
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
    let run = with_results.then(|| run_info(p));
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
        coverage_exclusions,
        objectives,
        agent_approved,
        approvals_problem,
        run,
    }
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
    let mut coverage_tool = None;
    let mut survived_mutants = Vec::new();
    let config_hash = spec_lock::sha256_file(&p.loaded.path).ok();
    for g in GATE_ORDER {
        let v: Option<Value> = std::fs::read_to_string(dir.join(format!("{g}.json")))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
        let line = match v {
            Some(v) => {
                if *g == "verify" {
                    verus_version = v["data"]["verus_version"].as_str().map(String::from);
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
                let status = if v["config_sha256"].as_str() != config_hash.as_deref() {
                    // A result from another configuration (or one that does
                    // not say) is not evidence for this one.
                    "stale".to_string()
                } else if summary == "not configured" {
                    "not configured".to_string()
                } else {
                    v["status"].as_str().unwrap_or("unknown").to_string()
                };
                GateLine {
                    gate: g.to_string(),
                    status,
                    summary,
                }
            }
            None => GateLine {
                gate: g.to_string(),
                status: "not run".into(),
                summary: String::new(),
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
    RunInfo {
        gates,
        verus_version,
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
    o.push_str(&format!("Each requirement is **proved** ({}), **tested** (requirement-based tests, with any trusted code listed below) or **assumed** (a trusted-boundary entry, with its own covering evidence and sign-off).\n\n", p.backend.proved_meaning()));
    o.push_str(
        "## Requirements\n\n| Requirement | Summary | Evidence | Where |\n|---|---|---|---|\n",
    );
    for q in &r.requirements {
        o.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            q.id,
            cell(&q.summary),
            q.evidence,
            cell(&q.where_.join("; "))
        ));
    }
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
            o.push_str("\n## Verification run\n\n| Gate | Result | Summary |\n|---|---|---|\n");
            for g in &run.gates {
                o.push_str(&format!("| `{}` | {} | {} |\n", g.gate, g.status, cell(&g.summary)));
            }
            if let Some(v) = &run.verus_version {
                o.push_str(&format!("\nVerus: {v}.\n"));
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
