//! The Verus backend: everything the gates knew about Verus before the
//! [`Backend`](super::Backend) trait existed, moved here unchanged.
//! [`crate::structure`] adds the checks that read the crate as a whole.

use super::{Backend, ContractClauses, MutantOutcome, VerifyParse};
use crate::gates::tools::run_command;
use crate::rust::{self, FnHeader, FnKind};
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

/// Verus and Rust constructs that add unchecked assumptions to a proof.
pub const ESCAPE_HATCHES: &[&str] = &[
    // The words alone, not only calls: `use vstd::prelude::admit as done;`
    // renames the function and never calls it by this name.
    r"\bassume\b",
    r"\badmit\b",
    // `axiom fn` states a fact without a proof; `uninterp spec fn` has no
    // body, so nothing shows what it means.
    r"\baxiom\b",
    r"\buninterp\b",
    r"\bexternal_type_specification\b",
    r"\bexternal_trait_specification\b",
    r"\bexternal_body\b",
    r"\bexternal_fn_specification\b",
    r"\bassume_specification\b",
    r"verifier\s*::\s*external",
    r"verifier\s*\(\s*external",
    r"verifier\s*::\s*truncate",
    r"verifier\s*::\s*exec_allows_no_decreases_clause",
    r"verifier\s*::\s*spinoff_prover",
    r"\bbroadcast_forall\b",
    r"\bunsafe\b",
];

/// (verified, errors) pairs from 'verification results::' lines.
fn verus_results(output: &str) -> Vec<(u64, u64)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"verification results::\s*(\d+) verified,\s*(\d+) errors?").unwrap()
    })
    .captures_iter(output)
    .map(|c| (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0)))
    .collect()
}

pub struct Verus;

impl Backend for Verus {
    fn name(&self) -> &'static str {
        "verus"
    }
    fn display_name(&self) -> &'static str {
        "Verus"
    }

    fn escape_patterns(&self) -> &'static [&'static str] {
        ESCAPE_HATCHES
    }
    fn verified_source(&self, code: &str) -> bool {
        code.contains("verus!")
    }
    fn unverified_source_message(&self) -> String {
        "listed as a spec or core file but contains no verus! block".into()
    }

    fn is_spec_fn(&self, h: &FnHeader) -> bool {
        h.kind == FnKind::Spec
    }
    fn spec_fn_syntax(&self, h: &FnHeader) -> bool {
        h.kind == FnKind::Spec
    }
    fn is_contract_target(&self, h: &FnHeader) -> bool {
        h.kind == FnKind::Exec && (h.public || h.restricted || h.trait_impl)
    }
    fn contract_clauses(&self, h: &FnHeader, _ctx: super::ContractContext) -> ContractClauses {
        let mut ensures = h.clauses("ensures");
        ensures.extend(
            h.clauses("returns")
                .into_iter()
                .map(|c| format!("returns {c}")),
        );
        let mut warnings = Vec::new();
        if !h.clauses("recommends").is_empty() {
            warnings.push(format!(
                "{}: 'recommends' is not checked by Verus and is not part of the bound contract",
                h.name
            ));
        }
        ContractClauses {
            requires: h.clauses("requires"),
            ensures,
            warnings,
            errors: Vec::new(),
        }
    }

    fn proved_meaning(&self) -> String {
        "Verus checks the bound contract or cited spec for every input".into()
    }

    fn default_verify_command(&self, l: &crate::config::Loaded, _files: &[String]) -> Vec<String> {
        let _ = l;
        ["cargo", "verus", "verify", "-p", &self_pkg(l)]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }
    fn parse_verify(&self, output: &str) -> VerifyParse {
        let results = verus_results(output);
        let errors: u64 = results.iter().map(|r| r.1).sum();
        let summary = match results.last() {
            Some((v, e)) => format!("{v} verified, {e} errors"),
            None => "no verification result".into(),
        };
        VerifyParse {
            results,
            errors,
            unknown: 0,
            summary,
        }
    }
    fn no_result_message(&self) -> String {
        "no 'verification results::' line in the Verus output".into()
    }
    fn mutant_outcome(&self, ok: bool, output: &str) -> MutantOutcome {
        if ok {
            MutantOutcome::Survived
        } else if verus_results(output).iter().any(|(_, e)| *e > 0) {
            MutantOutcome::VerificationError
        } else {
            MutantOutcome::Invalid
        }
    }
    fn locates_functions(&self) -> bool {
        true
    }
    fn failing_functions(&self, output: &str, text: &str, file_suffix: &str) -> Vec<String> {
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| Regex::new(r"-->\s+(\S+?):(\d+):\d+").unwrap());
        let headers = rust::fn_headers(text);
        let want = file_suffix.trim_start_matches("./");
        let mut names = std::collections::BTreeSet::new();
        for c in re.captures_iter(output) {
            let path = c[1].replace('\\', "/");
            if !(path == want || path.ends_with(&format!("/{want}"))) {
                continue;
            }
            let line: usize = c[2].parse().unwrap_or(0);
            if let Some(h) = headers
                .iter()
                .filter(|h| h.line <= line)
                .max_by_key(|h| h.line)
            {
                names.insert(h.name.clone());
            }
        }
        names.into_iter().collect()
    }

    fn tool_version(&self, cwd: &Path) -> Option<String> {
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
    fn install_hint(&self) -> String {
        "Install the pinned Verus with scripts/setup-verus.sh and put it on PATH.".into()
    }
}

fn self_pkg(l: &crate::config::Loaded) -> String {
    l.cfg.project.package.clone()
}
