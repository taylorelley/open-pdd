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
    }

    // Spec functions, and which of them the bound contracts reach.
    let specs = spec_defs(p);
    let by_name: BTreeMap<&str, usize> = specs
        .iter()
        .enumerate()
        .map(|(i, d)| (d.name.as_str(), i))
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
            queue.extend(rust::words(&specs[i].code).filter_map(|w| by_name.get(w).copied()));
        }
    }
    for (i, fns) in &reached {
        let d = &specs[*i];
        for id in p.citations(&d.text) {
            let fns: Vec<&str> = fns.iter().copied().collect();
            out.entry(id).or_default().push(Link {
                kind: LinkKind::Clause,
                name: d.name.clone(),
                location: format!("{}:{}", d.rel, d.line),
                requires: vec![],
                ensures: vec![format!("part of the contract of {}", fns.join(", "))],
                locked: locked(d.rel),
            });
        }
    }
    let verus = p.backend.name() == "verus";
    for s in p.verified_sources().filter(|_| verus) {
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
    let checks = built_in_checks(p);
    for s in p.sources.iter().filter(|s| s.role == Role::Core) {
        let Some(checks) = checks else { break };
        let head = file_comment(&s.text);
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
                    ensures: vec![checks.into()],
                    locked: false,
                });
            }
        }
    }
    out
}

/// A definition in a spec file: a Verus `spec fn`, a plain function for
/// Kani, or an ACSL predicate or logic function for C.
struct SpecDef<'a> {
    rel: &'a str,
    line: usize,
    name: String,
    /// With its comment, for the requirement it cites.
    text: String,
    code: String,
}

fn spec_defs(p: &Project) -> Vec<SpecDef<'_>> {
    let verus = p.backend.name() == "verus";
    let specs = p.sources.iter().filter(|s| s.role == Role::Spec);
    if p.loaded.cfg.backend.language != "c" {
        return specs
            .flat_map(|s| rust::fn_headers(&s.code).into_iter().map(move |h| (s, h)))
            .filter(|(_, h)| !verus || h.kind == FnKind::Spec)
            .map(|(s, h)| SpecDef {
                rel: &s.rel,
                line: h.line,
                text: item(s, &h).to_string(),
                code: s.code.get(h.start..h.end).unwrap_or("").to_string(),
                name: h.name,
            })
            .collect();
    }
    // The comment right before the annotation block, then the definition.
    let def = regex::Regex::new(
        r"(?s)((?:/\*(?:[^*]|\*[^/])*\*/\s*|//[^\n]*\n\s*)*)/\*@\s*(?:predicate|logic\s+[\w ]+?)\s+(\w+)\s*(?:\{[^}]*\}\s*)?(?:\([^)]*\))?\s*=([^;]*);",
    )
    .expect("valid pattern");
    specs
        .flat_map(|s| {
            def.captures_iter(&s.text).filter_map(move |c| {
                let (all, name) = (c.get(0)?, c.get(2)?);
                Some(SpecDef {
                    rel: &s.rel,
                    line: s.text[..name.start()].matches('\n').count() + 1,
                    name: name.as_str().to_string(),
                    text: all.as_str().to_string(),
                    code: c.get(3)?.as_str().to_string(),
                })
            })
        })
        .collect()
}

/// What the prover checks without being asked, or `None` when this project
/// does not have it do so.
fn built_in_checks(p: &Project) -> Option<&'static str> {
    match p.backend.name() {
        "verus" => Some("no arithmetic overflow, no out-of-bounds access, no reachable panic, every loop ends"),
        "kani" => Some("no arithmetic overflow, no out-of-bounds access and no reachable panic in what the harnesses run"),
        "frama-c" => {
            // WP proves the absence of runtime errors only when told to, on
            // the command line or in a script the command runs.
            let cmd = &p.loaded.cfg.verify.command;
            let scripts = cmd.iter().filter_map(|a| {
                std::fs::read_to_string(p.loaded.workspace().join(a)).ok()
            });
            let asked = cmd.iter().cloned().chain(scripts).any(|t| {
                t.lines()
                    .any(|l| !l.trim_start().starts_with('#') && l.contains("-wp-rte"))
            });
            asked.then_some("no runtime error (division by zero, invalid memory access, signed overflow; unsigned overflow if -warn-unsigned-overflow is set)")
        }
        _ => None,
    }
}

/// The comment that opens a file: `//!` lines, or for C the first block.
fn file_comment(text: &str) -> String {
    let t = text.trim_start();
    if t.starts_with("/*") && !t.starts_with("/*@") {
        return t.split("*/").next().unwrap_or("").to_string();
    }
    t.lines()
        .take_while(|l| l.trim().is_empty() || l.trim_start().starts_with("//"))
        .filter(|l| l.trim_start().starts_with("//!"))
        .collect::<Vec<_>>()
        .join("\n")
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
