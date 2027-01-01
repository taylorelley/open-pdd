//! What stands behind each claim of proof.
//!
//! A requirement is proved only through something the prover checks: a bound
//! contract, a spec function such a contract calls, a lemma with an
//! `ensures`, or the prover's built-in checks. A comment that names the
//! requirement anywhere else links it to nothing.

use crate::project::{Project, Role, SourceFile};
use crate::rust::{self, FnHeader, FnKind};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinkKind {
    /// A `[[contract]]` names the requirement.
    Contract,
    /// A spec function called by a bound contract cites it.
    Clause,
    /// A proof function with an `ensures` cites it.
    Lemma,
    /// A worked example or satisfiability lemma (`example_..`, `sat_..`): it
    /// shows one case, so it never stands for a whole requirement.
    Example,
    /// A Kani proof harness cites it.
    Harness,
    /// The prover's own checks (overflow, bounds, termination).
    BuiltIn,
}

#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub kind: LinkKind,
    /// The function, or the file for built-in checks.
    pub name: String,
    pub location: String,
    pub requires: Vec<String>,
    /// What is claimed, as written.
    pub ensures: Vec<String>,
    /// Whether the statement is in a locked file or the configuration.
    pub locked: bool,
}

/// A test function that can serve as evidence, and what it cites.
#[derive(Debug, Clone)]
pub struct TestFn {
    pub name: String,
    pub location: String,
    pub cites: BTreeSet<String>,
    /// Why it is not evidence, if it is not.
    pub problem: Option<&'static str>,
}

/// The text of an item, comments included.
fn item<'a>(s: &'a SourceFile, h: &FnHeader) -> &'a str {
    s.text.get(h.start..h.end).unwrap_or("")
}

fn one_line(v: Vec<String>) -> Vec<String> {
    v.iter()
        .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

/// Words a requirement uses when it asks for what the prover checks anyway.
const BUILT_IN_WORDS: &[&str] = &[
    "panic",
    "overflow",
    "underflow",
    "out of bounds",
    "outside the input",
    "index",
    "terminat",
    "crash",
    "divide by zero",
    "division by zero",
];

/// Every link for every requirement labelled `proved`.
pub fn proof_links(p: &Project) -> BTreeMap<String, Vec<Link>> {
    let cfg = &p.loaded.cfg;
    let conf = p.loaded.config_rel();
    let mut out: BTreeMap<String, Vec<Link>> = BTreeMap::new();
    for c in &cfg.contracts {
        out.entry(c.req.clone()).or_default().push(Link {
            kind: LinkKind::Contract,
            name: c.func.clone(),
            location: conf.clone(),
            requires: one_line(c.requires.clone()),
            ensures: one_line(c.ensures.clone()),
            locked: true,
        });
    }
    let locked = |rel: &str| {
        cfg.lock
            .files
            .iter()
            .any(|f| f.trim_start_matches("./") == rel)
    };
    if p.backend.name() == "kani" {
        for s in &p.sources {
            for h in rust::fn_headers(&s.code) {
                let text = item(s, &h);
                if !text.contains("kani::proof") {
                    continue;
                }
                for id in p.citations(text) {
                    out.entry(id).or_default().push(Link {
                        kind: LinkKind::Harness,
                        name: h.name.clone(),
                        location: format!("{}:{}", s.rel, h.line),
                        requires: vec![],
                        ensures: vec![],
                        locked: locked(&s.rel),
                    });
                }
            }
        }
        return out;
    }
    if p.backend.name() != "verus" {
        return out;
    }

    // Spec functions, and which of them the bound contracts reach.
    let specs: Vec<(&SourceFile, FnHeader)> = p
        .sources
        .iter()
        .filter(|s| s.role == Role::Spec)
        .flat_map(|s| rust::fn_headers(&s.code).into_iter().map(move |h| (s, h)))
        .filter(|(_, h)| h.kind == FnKind::Spec)
        .collect();
    let by_name: BTreeMap<&str, usize> = specs
        .iter()
        .enumerate()
        .map(|(i, (_, h))| (h.name.as_str(), i))
        .collect();
    let mut reached: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
    for c in &cfg.contracts {
        let mut queue: Vec<usize> = c
            .ensures
            .iter()
            .flat_map(|x| rust::words(x))
            .filter_map(|w| by_name.get(w).copied())
            .collect();
        let mut seen = BTreeSet::new();
        while let Some(i) = queue.pop() {
            if !seen.insert(i) {
                continue;
            }
            reached.entry(i).or_default().insert(c.func.as_str());
            let (s, h) = &specs[i];
            let code = s.code.get(h.start..h.end).unwrap_or("");
            queue.extend(rust::words(code).filter_map(|w| by_name.get(w).copied()));
        }
    }
    for (i, fns) in &reached {
        let (s, h) = &specs[*i];
        for id in p.citations(item(s, h)) {
            let fns: Vec<&str> = fns.iter().copied().collect();
            out.entry(id).or_default().push(Link {
                kind: LinkKind::Clause,
                name: h.name.clone(),
                location: format!("{}:{}", s.rel, h.line),
                requires: vec![],
                ensures: vec![format!("part of the contract of {}", fns.join(", "))],
                locked: locked(&s.rel),
            });
        }
    }
    for s in p.verified_sources() {
        for h in rust::fn_headers(&s.code) {
            let ensures = one_line(h.clauses("ensures"));
            if h.kind != FnKind::Proof || ensures.iter().all(|c| c == "true") {
                continue;
            }
            let one_case = h.name.starts_with("example_") || h.name.starts_with("sat_");
            for id in p.citations(item(s, &h)) {
                out.entry(id).or_default().push(Link {
                    kind: if one_case {
                        LinkKind::Example
                    } else {
                        LinkKind::Lemma
                    },
                    name: h.name.clone(),
                    location: format!("{}:{}", s.rel, h.line),
                    requires: one_line(h.clauses("requires")),
                    ensures: ensures.clone(),
                    locked: locked(&s.rel),
                });
            }
        }
    }
    // Built-in checks: the file-level comment of a core file may cite a
    // requirement that asks for no more than them, by its own words.
    for s in p.sources.iter().filter(|s| s.role == Role::Core) {
        let head: String = s
            .text
            .lines()
            .take_while(|l| l.trim().is_empty() || l.trim_start().starts_with("//"))
            .filter(|l| l.trim_start().starts_with("//!"))
            .collect::<Vec<_>>()
            .join("\n");
        for id in p.citations(&head) {
            let asks = p.requirements.iter().any(|r| {
                r.id == id && {
                    let b = r.body.to_lowercase();
                    BUILT_IN_WORDS.iter().any(|w| b.contains(w))
                }
            });
            if asks {
                out.entry(id).or_default().push(Link {
                    kind: LinkKind::BuiltIn,
                    name: s.rel.clone(),
                    location: s.rel.clone(),
                    requires: vec![],
                    ensures: vec![
                        "no arithmetic overflow, no out-of-bounds access, no reachable panic, every loop ends"
                            .into(),
                    ],
                    locked: false,
                });
            }
        }
    }
    out
}

/// The test functions of the configured test files (Rust only), each with
/// the requirements it cites in its comments, body or name.
pub fn test_fns(p: &Project) -> Vec<TestFn> {
    let attr = regex::Regex::new(r"#\s*\[\s*(?:\w+\s*::\s*)*test\b").unwrap();
    let ignored = regex::Regex::new(r"#\s*\[\s*ignore\b").unwrap();
    let cfg = regex::Regex::new(r"#\s*!?\s*\[\s*cfg(_attr)?\b").unwrap();
    let mut out = Vec::new();
    for s in &p.tests {
        for h in rust::fn_headers(&s.code) {
            let code = s.code.get(h.start..h.end).unwrap_or("");
            let mut cites = p.citations(item(s, &h));
            cites.extend(p.test_name_citation(&h.name));
            let head = code.split('{').next().unwrap_or("");
            let empty = code
                .split_once('{')
                .is_none_or(|(_, b)| b.trim_end_matches('}').trim().is_empty());
            let problem = if !attr.is_match(head) {
                Some("is not a #[test]")
            } else if ignored.is_match(head) {
                Some("is marked #[ignore]")
            } else if cfg.is_match(head) {
                Some("is behind a cfg")
            } else if empty {
                Some("has an empty body")
            } else {
                None
            };
            out.push(TestFn {
                name: h.name.clone(),
                location: format!("{}:{}", s.rel, h.line),
                cites,
                problem,
            });
        }
    }
    out
}
