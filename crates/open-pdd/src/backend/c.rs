//! Shared behaviour for the C backends (Frama-C/WP and CBMC).
//!
//! Both verify C source with ACSL contracts; they differ in how they run
//! and report (frama_c.rs, cbmc.rs). Everything below is common:
//!
//! - Every C source file under `[sources] src` is verified (there is no
//!   macro boundary like `verus!`).
//! - Escape hatches: inline assembly (code outside the model), ACSL
//!   `axiom` and `admit` (unproved assumptions), CBMC's `__CPROVER_*` built-ins (such as `__CPROVER_assume`)
//!   and any `__FRAMAC__`/`__CPROVER` conditional (the prover and the
//!   compiler would see different code). Outside the locked spec files,
//!   every preprocessor directive except a plain local `#include` is an
//!   escape hatch too: contracts are compared as text, so a `#define` in
//!   core code could rewrite a bound clause (for example
//!   `#define rb_invariant(r) 1`) without changing its text.
//! - Spec definitions are ACSL `predicate`/`logic` functions in the locked
//!   spec files; contract targets are non-static function definitions.
//! - Contract clauses come from the ACSL contract block above each
//!   definition and are compared as normalised text (they are ACSL
//!   expressions, not calls to locked spec functions).

use super::ContractClauses;
use crate::rust::{FnHeader, FnKind};

/// C escape hatches: constructs that put code outside the verification
/// model. Deliberately conservative; extend through a reviewed change.
pub const ESCAPE_PATTERNS: &[&str] = &[
    r"\b__asm__\b",
    r"\basm\b",
    r"\b__asm\b",
    // ACSL assumptions the prover never checks.
    r"\baxiom\b",
    r"\badmit\b",
    // CBMC assumptions and prover-only code paths.
    r"\b__CPROVER\w*",
    r"\b__FRAMAC__\b",
];

/// Preprocessor directives, escape hatches in every file that is not a
/// locked spec file. A plain `#include "name.h"` or `#include <name.h>`
/// is allowed; an include that reaches outside the source directory is
/// not.
pub const NON_SPEC_PATTERNS: &[&str] = &[
    r"^\s*#\s*(define|undef|if|ifdef|ifndef|elif|else|endif|pragma|line)\b",
    r#"^\s*#\s*include\s*["<][^">]*(\.\.|/)"#,
    r"^\s*#\s*include\s*[^\s\x22<]",
];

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
            errors: Vec::new(),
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

pub fn role_escape_patterns(role: crate::project::Role) -> &'static [&'static str] {
    match role {
        crate::project::Role::Spec => &[],
        _ => NON_SPEC_PATTERNS,
    }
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
