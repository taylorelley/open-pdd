//! The Kani backend: Rust bounded model checking with Kani.
//!
//! Kani verifies plain Rust: every source file under `[sources] src` is
//! verified (there is no `verus!` macro boundary), contracts are checked by
//! proof harnesses rather than by `requires`/`ensures` header clauses, and
//! the verdict comes from Kani's `VERIFICATION SUCCESSFUL` /
//! `VERIFICATION FAILED` output.

use super::{Backend, ContractClauses, ContractContext, MutantOutcome, VerifyParse};
use crate::gates::tools::run_command;
use crate::rust::{self, FnHeader};
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

/// Kani and Rust constructs that add unchecked assumptions or weaken the
/// proof obligation.
pub const ESCAPE_HATCHES: &[&str] = &[
    r"kani\s*::\s*assume",
    r"kani\s*::\s*unwind",
    r"kani\s*::\s*sky",
    r"kani\s*::\s*stub",
    r"\bunreachable_unchecked\b",
    r"\bunsafe\b",
];

/// A proof harness for a core function: any function carrying the doc line
/// `Harness: <name>` and a `#[kani::proof]` attribute. The bound clauses of
/// `<name>` must appear as `assert!` arguments inside it.
fn harness_re(name: &str) -> Regex {
    Regex::new(&format!(r"Harness:\s*{name}\b")).unwrap()
}

fn assert_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"assert!\s*\(").unwrap())
}

/// The argument text of each `assert!(...)` in `code`. Attributes and
/// string literals are masked first (offsets are preserved) so brackets
/// and text inside them cannot confuse the paren matching.
fn assert_args(code: &str) -> Vec<String> {
    let masked = rust::mask_attrs_and_literals(code);
    let b = masked.as_bytes();
    let mut out = Vec::new();
    for m in assert_re().captures_iter(&masked) {
        // The match ends at the '(' that opens the argument list.
        let open = m.get(0).unwrap().end() - 1;
        debug_assert_eq!(b[open], b'(');
        let Some(close) = matching_paren(b, open) else {
            continue;
        };
        // Masking preserves offsets, so these slice the original text.
        out.push(code[open + 1..close].trim().to_string());
    }
    out
}

/// Index of the paren matching the one at `open`.
fn matching_paren(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (k, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// (verified, failed) from the " ** <failed> of <total> failed" line.
fn summary_counts(output: &str) -> Option<(u64, u64)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\*\*\s+(\d+) of (\d+) failed").unwrap());
    re.captures(output).map(|c| {
        let failed: u64 = c[1].parse().unwrap_or(0);
        let total: u64 = c[2].parse().unwrap_or(0);
        (total.saturating_sub(failed), failed)
    })
}

pub struct Kani;

impl Backend for Kani {
    fn name(&self) -> &'static str {
        "kani"
    }
    fn display_name(&self) -> &'static str {
        "Kani"
    }

    fn escape_patterns(&self) -> &'static [&'static str] {
        ESCAPE_HATCHES
    }
    fn verified_source(&self, _code: &str) -> bool {
        // Kani verifies plain Rust: every source under src is verified.
        true
    }
    fn unverified_source_message(&self) -> String {
        // Unreachable for Kani (every source is verified), kept for the trait.
        "listed as a spec or core file but Kani does not verify it".into()
    }

    fn is_spec_fn(&self, h: &FnHeader) -> bool {
        // In a Kani project the locked spec predicates are public plain
        // functions in the spec files.
        h.kind == crate::rust::FnKind::Exec && h.public
    }
    fn spec_fn_syntax(&self, _h: &FnHeader) -> bool {
        // Plain Rust has no spec-function syntax to flag.
        false
    }
    fn is_contract_target(&self, h: &FnHeader) -> bool {
        h.kind == crate::rust::FnKind::Exec && h.public
    }
    fn contract_clauses(&self, h: &FnHeader, ctx: ContractContext) -> ContractClauses {
        // Kani functions carry no header clauses: the bound contract is the
        // set of assert! arguments in the function's proof harness. All
        // bound clauses go in `ensures`; a non-empty `requires` binding is
        // rejected by the gate's comparison (actual requires is empty).
        let re = harness_re(&h.name);
        let mut asserts = Vec::new();
        let mut found = false;
        for s in ctx.sources.iter().chain(ctx.tests.iter()) {
            if !re.is_match(&s.text) {
                continue;
            }
            // The harness body: from the doc tag to the end of the function.
            let Some(idx) = s.text.find(harness_tag(&h.name).as_str()) else {
                continue;
            };
            found = true;
            let body = &s.text[idx..];
            // The first fn header in the body is the harness itself; cut
            // at the next one so one harness cannot collect another's
            // asserts.
            let headers = rust::fn_headers(body);
            let cut = headers
                .get(1)
                .map(|f| f.line)
                .unwrap_or(body.lines().count());
            let body = body.lines().take(cut).collect::<Vec<_>>().join("\n");
            asserts.extend(assert_args(&body));
        }
        let mut warnings = Vec::new();
        if !found {
            warnings.push(format!(
                "{}: no proof harness found; add a function whose doc line is 'Harness: {}' with #[kani::proof], asserting the bound clauses",
                h.name, h.name
            ));
        }
        ContractClauses {
            requires: Vec::new(),
            ensures: asserts,
            warnings,
        }
    }

    fn default_verify_command(&self, _l: &crate::config::Loaded, _files: &[String]) -> Vec<String> {
        vec!["cargo".into(), "kani".into()]
    }
    fn parse_verify(&self, output: &str) -> VerifyParse {
        // Kani 0.68 reports one verdict line per run:
        // "VERIFICATION:- SUCCESSFUL" or "VERIFICATION:- FAILED", plus a
        // " ** <failed> of <total> failed" summary line. (Captured from
        // real runs; the fixtures in tests/fixtures/kani-output/ are the
        // recorded outputs these parsers are tested against.)
        let failed = output.contains("VERIFICATION:- FAILED");
        let successful = output.contains("VERIFICATION:- SUCCESSFUL");
        let (results, summary) = if successful && !failed {
            let counts = summary_counts(output).unwrap_or((1, 0));
            (
                vec![counts],
                format!(
                    "verification successful ({} harnesses)",
                    counts.0 + counts.1
                ),
            )
        } else if failed {
            let counts = summary_counts(output).unwrap_or((0, 1));
            (
                vec![counts],
                format!(
                    "verification failed ({} of {} harnesses failed)",
                    counts.1,
                    counts.0 + counts.1
                ),
            )
        } else {
            (Vec::new(), "no verification result".to_string())
        };
        let errors: u64 = results.iter().map(|r| r.1).sum();
        VerifyParse {
            results,
            errors,
            unknown: 0,
            summary,
        }
    }
    fn no_result_message(&self) -> String {
        "no 'VERIFICATION:- SUCCESSFUL' or 'VERIFICATION:- FAILED' line in the Kani output".into()
    }
    fn mutant_outcome(&self, ok: bool, output: &str) -> MutantOutcome {
        if output.contains("VERIFICATION:- FAILED") {
            MutantOutcome::VerificationError
        } else if ok {
            MutantOutcome::Survived
        } else {
            MutantOutcome::Invalid
        }
    }
    fn locates_functions(&self) -> bool {
        // Kani failure output does not reliably map locations to the named
        // proof functions the way Verus does; spec mutants are not
        // supported for Kani in this version.
        false
    }
    fn failing_functions(&self, _output: &str, _text: &str, _file_suffix: &str) -> Vec<String> {
        Vec::new()
    }

    fn tool_version(&self, cwd: &Path) -> Option<String> {
        let r = run_command(&["cargo".into(), "kani".into(), "--version".into()], cwd).ok()?;
        let lines: Vec<String> = r
            .output
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("Kani Rust Verifier") || l.starts_with("CBMC"))
            .map(String::from)
            .collect();
        (!lines.is_empty()).then(|| lines.join(", "))
    }
    fn install_hint(&self) -> String {
        "Install the pinned Kani with scripts/install-tools.sh and put cargo-kani on PATH.".into()
    }
}

/// The doc tag text that identifies a harness, e.g. "Harness: rb_write".
fn harness_tag(name: &str) -> String {
    format!("Harness: {name}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Role, SourceFile};

    /// Recorded from real `cargo kani` runs (Kani 0.68.0, nightly
    /// 2026-08-21); see tests/fixtures/kani-output/.
    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/kani-output/{name}.txt",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn source(rel: &str, text: &str) -> SourceFile {
        SourceFile {
            rel: rel.into(),
            text: text.into(),
            code: rust::strip_comments(text),
            role: Role::Other,
            verified: true,
        }
    }

    #[test]
    fn parses_recorded_successful_run() {
        let out = fixture("success");
        let p = Kani.parse_verify(&out);
        assert_eq!(p.errors, 0, "{}", p.summary);
        assert!(!p.results.is_empty());
        assert!(p.summary.starts_with("verification successful"));
        assert_eq!(Kani.mutant_outcome(true, &out), MutantOutcome::Survived);
    }

    #[test]
    fn parses_recorded_failed_run() {
        let out = fixture("failure");
        let p = Kani.parse_verify(&out);
        assert_eq!(p.errors, 1, "{}", p.summary);
        assert!(p.summary.starts_with("verification failed"));
        assert_eq!(
            Kani.mutant_outcome(false, &out),
            MutantOutcome::VerificationError
        );
    }

    #[test]
    fn output_without_a_verdict_has_no_result() {
        let out = "error[E0425]: cannot find value `x`";
        let p = Kani.parse_verify(out);
        assert!(p.results.is_empty());
        assert!(Kani.no_result_message().contains("VERIFICATION:-"));
        assert_eq!(Kani.mutant_outcome(false, out), MutantOutcome::Invalid);
    }

    #[test]
    fn description_lines_alone_are_not_a_verdict() {
        // Even a successful run prints "- Description: assertion failed..."
        // lines describing the harness's checks; only the verdict line counts.
        let out = " - Description: \"assertion failed: whatever\"\nSUMMARY:\n ** 0 of 1 failed\n";
        assert!(Kani.parse_verify(out).results.is_empty());
    }

    #[test]
    fn contract_clauses_come_from_the_harness() {
        let harness = r#"
/// Harness: add_one
#[kani::proof]
fn proof_add_one() {
    let x: u8 = any();
    assert!(add_one_post(x, add_one(x)));
    assert!(add_one_bounded(x));
}
"#;
        let s = source("tests/harness.rs", harness);
        let ctx = ContractContext {
            sources: &[],
            tests: &[s],
        };
        let h = crate::rust::fn_headers(harness)
            .into_iter()
            .find(|f| f.name == "proof_add_one")
            .unwrap();
        let mut target = h.clone();
        target.name = "add_one".into();
        let clauses = Kani.contract_clauses(&target, ctx);
        assert_eq!(clauses.requires, Vec::<String>::new());
        assert_eq!(
            clauses.ensures,
            vec!["add_one_post(x, add_one(x))", "add_one_bounded(x)"]
        );
        assert!(clauses.warnings.is_empty(), "{:?}", clauses.warnings);
    }

    #[test]
    fn missing_harness_is_a_warning() {
        let s = source("tests/harness.rs", "// nothing here\n");
        let ctx = ContractContext {
            sources: &[],
            tests: &[s],
        };
        let h = crate::rust::fn_headers("pub fn add_one(x: u8) -> u8 { x }")
            .into_iter()
            .next()
            .unwrap();
        let clauses = Kani.contract_clauses(&h, ctx);
        assert_eq!(clauses.warnings.len(), 1);
        assert!(clauses.warnings[0].contains("Harness: add_one"));
    }

    #[test]
    fn one_harness_does_not_collect_another_s_asserts() {
        let two = r#"
/// Harness: first
#[kani::proof]
fn proof_first() {
    assert!(p(x));
}

/// Harness: second
#[kani::proof]
fn proof_second() {
    assert!(q(x));
}
"#;
        let s = source("tests/harness.rs", two);
        let ctx = ContractContext {
            sources: &[],
            tests: &[s],
        };
        let h = crate::rust::fn_headers(two)
            .into_iter()
            .find(|f| f.name == "proof_first")
            .unwrap();
        let mut target = h;
        target.name = "first".into();
        let clauses = Kani.contract_clauses(&target, ctx);
        assert_eq!(clauses.ensures, vec!["p(x)"]);
    }
}
