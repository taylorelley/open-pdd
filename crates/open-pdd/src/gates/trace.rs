//! `trace` gate: every requirement has an evidence label and that evidence
//! exists; nothing cites an unknown requirement.

use crate::project::Project;
use crate::report::{Findings, GateResult};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

pub const LABELS: &[&str] = &["proved", "tested", "assumed"];

pub fn run(p: &Project) -> GateResult {
    let mut f = Findings::default();
    if p.loaded.cfg.project.profile.is_none() {
        f.warn(
            p.loaded.config_rel().as_str(),
            format!(
                "no standards profile chosen; using \"{}\". Choose one at project start: `open-pdd init --profile <name>`, or set `profile` in [project] (see `open-pdd profiles`)",
                crate::config::DEFAULT_PROFILE
            ),
        );
    }
    let cfg = &p.loaded.cfg;
    let intent = &cfg.requirements.file;
    let reqs = p.req_ids();

    if p.requirements.is_empty() {
        f.error(
            intent.as_str(),
            "defines no requirements (expected headings such as '### ABC-01')",
        );
    }
    for (id, line) in &p.duplicate_reqs {
        f.error(
            format!("{intent}:{line}"),
            format!("{id} is defined more than once"),
        );
    }
    // A duplicated register identifier is ambiguous: an exclusion, a
    // coverage entry or a sign-off naming it cannot tell which entry it
    // means. The agent tools refuse proposals carrying duplicates; the
    // gates must agree, so a register edited by hand fails here too.
    {
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for e in &p.register {
            if let Some(first) = seen.get(e.id.as_str()) {
                f.error(
                    format!("{}:{}", cfg.register.file, e.line),
                    format!(
                        "{} is defined more than once in {} (first at line {first})",
                        e.id, cfg.register.file
                    ),
                );
            } else {
                seen.insert(e.id.as_str(), e.line);
            }
        }
    }

    let verified_cites: BTreeSet<String> = p
        .verified_sources()
        .flat_map(|s| p.citations(&s.text))
        .collect();
    let other_cites: BTreeMap<String, String> = p
        .sources
        .iter()
        .filter(|s| !s.verified)
        .flat_map(|s| p.citations(&s.text).into_iter().map(|c| (c, s.rel.clone())))
        .collect();
    let mut test_cites: BTreeMap<String, String> = BTreeMap::new();
    for t in &p.tests {
        for c in p.test_citations(t) {
            test_cites.entry(c).or_insert_with(|| t.rel.clone());
        }
    }
    let test_evidence: BTreeSet<String> =
        p.tests.iter().flat_map(|t| p.test_citations(t)).collect();
    let bound: BTreeSet<&str> = cfg.contracts.iter().map(|c| c.req.as_str()).collect();
    let covered: BTreeSet<&str> = p
        .register
        .iter()
        .flat_map(|e| e.covers.iter().map(String::as_str))
        .collect();

    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &p.requirements {
        let loc = format!("{intent}:{}", r.line);
        let Some(label) = r.evidence.as_deref() else {
            f.error(
                loc,
                format!("{} has no 'Evidence: proved|tested|assumed' line", r.id),
            );
            continue;
        };
        if !LABELS.contains(&label) {
            f.error(
                loc,
                format!(
                    "{}: evidence must be proved, tested or assumed, not '{label}'",
                    r.id
                ),
            );
            continue;
        }
        *counts
            .entry(LABELS.iter().find(|l| **l == label).unwrap())
            .or_default() += 1;
        if let Some(level) = cfg.level() {
            if !level.labels.is_empty() && !level.labels.iter().any(|l| l == label) {
                f.error(
                    loc.clone(),
                    format!(
                        "{}: profile {} at {} allows only {} evidence, not {label}",
                        r.id,
                        cfg.profile().id(),
                        level.id,
                        level.labels.join(", ")
                    ),
                );
            }
        }
        match label {
            "proved" if !verified_cites.contains(&r.id) && !bound.contains(r.id.as_str()) => {
                f.error(loc, format!("{} is labelled proved but no verified file cites [{}] and no contract is bound to it", r.id, r.id))
            }
            "tested" if !test_evidence.contains(&r.id) => {
                f.error(loc, format!("{} is labelled tested but no test cites it", r.id))
            }
            "assumed" if !covered.contains(r.id.as_str()) => {
                f.error(loc, format!("{} is labelled assumed but no register entry covers it", r.id))
            }
            _ => {}
        }
    }

    for s in p.verified_sources() {
        for c in p.citations(&s.text) {
            if !reqs.contains(&c) {
                f.error(
                    s.rel.as_str(),
                    format!("cites [{c}], which {intent} does not define"),
                );
            }
        }
    }
    for (c, file) in other_cites.iter().chain(test_cites.iter()) {
        if !reqs.contains(c) {
            f.error(
                file.as_str(),
                format!("cites [{c}], which {intent} does not define"),
            );
        }
    }
    for e in &p.register {
        for c in &e.covers {
            if !reqs.contains(c) {
                f.error(
                    format!("{}:{}", cfg.register.file, e.line),
                    format!("{} covers {c}, which {intent} does not define", e.id),
                );
            }
        }
    }
    for c in &cfg.contracts {
        if !reqs.contains(&c.req) {
            f.error(
                p.loaded.config_rel(),
                format!(
                    "contract for {} names {}, which {intent} does not define",
                    c.func, c.req
                ),
            );
        }
    }

    let n = |l: &str| counts.get(l).copied().unwrap_or(0);
    let summary = format!(
        "{} requirements: {} proved, {} tested, {} assumed",
        p.requirements.len(),
        n("proved"),
        n("tested"),
        n("assumed")
    );
    f.into_result("trace", summary, json!({"requirements": p.requirements.len(), "proved": n("proved"), "tested": n("tested"), "assumed": n("assumed")}))
}
