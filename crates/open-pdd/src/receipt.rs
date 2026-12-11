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
    pub requirements: Vec<ReqRow>,
    pub register: Vec<RegRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunInfo>,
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

pub const GATE_ORDER: &[&str] = &[
    "spec-lock",
    "trace",
    "escape-hatch",
    "contract",
    "verify",
    "test",
    "mutate",
];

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
    Receipt {
        title: cfg.project.name.clone(),
        profile: cfg.profile().name.to_string(),
        profile_chosen: cfg.project.profile.is_some(),
        assurance_level: cfg.project.assurance_level.clone(),
        requirements,
        register,
        run,
    }
}

fn run_info(p: &Project) -> RunInfo {
    let dir = p.loaded.results_dir();
    let mut gates = Vec::new();
    let mut verus_version = None;
    for g in GATE_ORDER {
        let v: Option<Value> = std::fs::read_to_string(dir.join(format!("{g}.json")))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
        let line = match v {
            Some(v) => {
                if *g == "verify" {
                    verus_version = v["data"]["verus_version"].as_str().map(String::from);
                }
                GateLine {
                    gate: g.to_string(),
                    status: v["status"].as_str().unwrap_or("unknown").to_string(),
                    summary: v["summary"].as_str().unwrap_or("").to_string(),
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
    let prof = cfg.profile();
    o.push_str(&format!(
        "Standards profile: {} (`{}`{}).\n\n",
        prof.title,
        prof.name,
        if r.profile_chosen {
            ""
        } else {
            ", the default: no profile is set in the configuration"
        }
    ));
    if let Some(al) = &r.assurance_level {
        o.push_str(&format!(
            "Assurance level (from the configuration): {al}.\n\n"
        ));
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
            o.push_str("\n### Locked files\n\n| SHA-256 | File |\n|---|---|\n");
            for l in &run.locked {
                o.push_str(&format!("| `{}` | `{}` |\n", l.sha256, l.file));
            }
        }
    }
    o
}
