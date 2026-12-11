//! The CBMC backend: bounded model checking as the second C checker.
//!
//! Verdict mapping (recorded CBMC 6.6.0 output, fixtures in
//! tests/fixtures/c-output/): "VERIFICATION SUCCESSFUL" /
//! "VERIFICATION FAILED" plus the exit code (0 / 10).

use super::{Backend, ContractClauses, ContractContext, MutantOutcome, VerifyParse};
use crate::config::Loaded;
use crate::gates::tools::run_command;
use crate::rust::FnHeader;
use std::path::Path;

pub struct Cbmc;

impl Backend for Cbmc {
    fn name(&self) -> &'static str {
        "cbmc"
    }
    fn display_name(&self) -> &'static str {
        "CBMC"
    }

    fn escape_patterns(&self) -> &'static [&'static str] {
        super::c::escape_patterns()
    }
    fn role_escape_patterns(&self, role: crate::project::Role) -> &'static [&'static str] {
        super::c::role_escape_patterns(role)
    }
    fn escape_view(&self, line: &str, _next: &str) -> String {
        // C: match the line as written (string masking is Rust-specific).
        line.to_string()
    }
    fn escape_source(&self, code: &str) -> String {
        // C: match the source as written (string masking is Rust-specific).
        code.to_string()
    }
    fn preprocessor_lines(&self, text: &str) -> Option<Vec<(usize, usize, String, String)>> {
        Some(crate::c::preprocessor_lines(text))
    }
    fn verified_source(&self, _code: &str) -> bool {
        super::c::verified_source()
    }
    fn unverified_source_message(&self) -> String {
        super::c::unverified_source_message()
    }
    fn fn_headers(&self, code: &str) -> Vec<FnHeader> {
        super::c::fn_headers(code)
    }
    fn is_spec_fn(&self, h: &FnHeader) -> bool {
        super::c::is_spec_fn(h)
    }
    fn spec_fn_syntax(&self, h: &FnHeader) -> bool {
        super::c::is_spec_fn(h)
    }
    fn is_contract_target(&self, h: &FnHeader) -> bool {
        super::c::is_contract_target(h)
    }
    fn source_extensions(&self) -> &'static [&'static str] {
        &["c", "h"]
    }
    fn strip_for_analysis(&self, text: &str) -> String {
        crate::c::strip_ordinary_comments(text)
    }
    fn clause_must_be_spec_call(&self) -> bool {
        false
    }
    fn checks_imports(&self) -> bool {
        false
    }
    fn checks_contract_clauses(&self) -> bool {
        // CBMC checks the harness's assertions and runtime errors, not
        // ACSL requires/ensures.
        false
    }
    fn contract_clauses(&self, h: &FnHeader, _ctx: ContractContext) -> ContractClauses {
        let mut c = super::c::contract_clauses(h);
        if !c.requires.is_empty() || !c.ensures.is_empty() {
            c.errors.push(format!(
                "{}: has ACSL requires/ensures, but CBMC does not check ACSL contracts; use prover = \"frama-c\" for contract-bearing code",
                h.name
            ));
        }
        c
    }
    fn proved_meaning(&self) -> String {
        "CBMC checks the harness assertions and runtime errors within its unwinding bounds".into()
    }
    fn locates_functions(&self) -> bool {
        false
    }
    fn failing_functions(&self, _output: &str, _text: &str, _file_suffix: &str) -> Vec<String> {
        Vec::new()
    }
    fn default_verify_command(&self, _l: &Loaded, files: &[String]) -> Vec<String> {
        let mut cmd = vec![
            "cbmc".into(),
            "--bounds-check".into(),
            "--pointer-check".into(),
        ];
        cmd.extend(files.iter().cloned());
        cmd
    }

    fn parse_verify(&self, output: &str) -> VerifyParse {
        let failed = output.contains("VERIFICATION FAILED");
        let successful = output.contains("VERIFICATION SUCCESSFUL");
        let (results, summary) = if successful && !failed {
            (vec![(1, 0)], "verification successful".to_string())
        } else if failed {
            (vec![(0, 1)], "verification failed".to_string())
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
        "no 'VERIFICATION SUCCESSFUL' or 'VERIFICATION FAILED' line in the CBMC output".into()
    }

    fn mutant_outcome(&self, ok: bool, output: &str) -> MutantOutcome {
        if output.contains("VERIFICATION FAILED") {
            MutantOutcome::VerificationError
        } else if ok && output.contains("VERIFICATION SUCCESSFUL") {
            MutantOutcome::Survived
        } else {
            MutantOutcome::Invalid
        }
    }

    fn tool_version(&self, cwd: &Path) -> Option<String> {
        let r = run_command(&["cbmc".into(), "--version".into()], cwd).ok()?;
        r.output.lines().next().map(|l| l.trim().to_string())
    }

    fn install_hint(&self) -> String {
        "Install the CBMC release pinned in toolchain/c-tools.env and put cbmc on PATH.".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from real CBMC 6.6.0 runs; see tests/fixtures/c-output/.
    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/c-output/{name}.txt",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn parses_recorded_successful_run() {
        let out = fixture("cbmc-success");
        let p = Cbmc.parse_verify(&out);
        assert_eq!(p.errors, 0, "{}", p.summary);
        assert_eq!(p.results, vec![(1, 0)]);
        assert_eq!(Cbmc.mutant_outcome(true, &out), MutantOutcome::Survived);
    }

    #[test]
    fn parses_recorded_failed_run() {
        let out = fixture("cbmc-failure");
        let p = Cbmc.parse_verify(&out);
        assert_eq!(p.errors, 1, "{}", p.summary);
        assert_eq!(
            Cbmc.mutant_outcome(false, &out),
            MutantOutcome::VerificationError
        );
    }

    #[test]
    fn a_build_error_is_invalid_not_survived() {
        let out = "cbmc: some file.c: error: expected ';'";
        assert_eq!(Cbmc.mutant_outcome(false, out), MutantOutcome::Invalid);
        assert!(Cbmc.parse_verify(out).results.is_empty());
    }
}
