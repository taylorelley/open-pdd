//! Shared behaviour for the C backends (Frama-C/WP and CBMC).
//!
//! Both verify C source with ACSL contracts; they differ in how they run
//! and report (frama_c.rs, cbmc.rs). Everything below is common:
//!
//! - Every C source file under `[sources] src` is verified (there is no
//!   macro boundary like `verus!`).
//! - Escape hatches are conservative: inline assembly, which puts code
//!   outside the model. There is no ACSL `admit` in Frama-C 33.
//! - Spec definitions are ACSL `predicate`/`logic` functions in the locked
//!   spec files; contract targets are non-static function definitions.
//! - Contract clauses come from the ACSL contract block above each
//!   definition and are compared as normalised text (they are ACSL
//!   expressions, not calls to locked spec functions).

use super::ContractClauses;
use crate::rust::{FnHeader, FnKind};

/// C escape hatches: constructs that put code outside the verification
/// model. Deliberately conservative; extend through a reviewed change.
pub const ESCAPE_PATTERNS: &[&str] = &[r"\b__asm__\b", r"\basm\b", r"\b__asm\b"];

/// The parts of [`Backend`](super::Backend) that both C backends share.
pub struct CCommon;

impl CCommon {
    pub fn fn_headers(code: &str) -> Vec<FnHeader> {
        crate::c::c_definitions(code)
            .into_iter()
            .map(|f| f.header)
            .collect()
    }

    pub fn contract_clauses_common(h: &FnHeader) -> ContractClauses {
        let mut warnings = Vec::new();
        for c in h.clauses("allocates") {
            warnings.push(format!(
                "{}: 'allocates' clause '{c}' is not part of the bound contract",
                h.name
            ));
        }
        ContractClauses {
            requires: h.clauses("requires"),
            ensures: h.clauses("ensures"),
            warnings,
        }
    }

    pub fn parse_stats(output: &str) -> (u64, u64, u64) {
        // (proved, failed, unknown) from the WP statistics block; each
        // line looks like "  Qed:            22 (...)".
        let mut proved = 0;
        let mut failed = 0;
        let mut unknown = 0;
        for line in output.lines() {
            let Some((kw, rest)) = line.trim().split_once(':') else {
                continue;
            };
            let Some(count) = rest
                .trim()
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };
            match kw.trim() {
                "Qed" => proved += count,
                "Failed" => failed += count,
                "Timeout" | "Unknown" => unknown += count,
                _ => {}
            }
        }
        (proved, failed, unknown)
    }
}

/// The shared Backend methods, as free functions the two C backends
/// delegate to (a macro would not cross module boundaries cleanly).

pub fn escape_patterns() -> &'static [&'static str] {
    ESCAPE_PATTERNS
}

pub fn verified_source() -> bool {
    // Every C source under src is verified.
    true
}

pub fn unverified_source_message() -> String {
    // Unreachable for C backends (every source is verified).
    "listed as a spec or core file but this backend does not verify it".into()
}

pub fn fn_headers(code: &str) -> Vec<FnHeader> {
    CCommon::fn_headers(code)
}

pub fn is_spec_fn(h: &FnHeader) -> bool {
    h.kind == FnKind::Spec
}

pub fn is_contract_target(h: &FnHeader) -> bool {
    h.kind == FnKind::Exec && h.public
}

pub fn contract_clauses(h: &FnHeader) -> ContractClauses {
    CCommon::contract_clauses_common(h)
}
