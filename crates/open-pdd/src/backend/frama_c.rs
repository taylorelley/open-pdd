//! The Frama-C/WP backend: weakest-precondition proofs of ACSL contracts.
//!
//! Verdict mapping (from recorded Frama-C 33.0 output, fixtures in
//! tests/fixtures/c-output/): the WP statistics block carries proved
//! ("Qed"), failed ("Failed") and undecided ("Timeout"/"Unknown") goal
//! counts. Frama-C exits 0 even when goals fail, so the gate keys on the
//! counts, never on the exit code alone. Any undecided goal means the
//! obligation is unproved, which fails the gate.

use super::{c::CCommon, Backend, ContractClauses, ContractContext, MutantOutcome, VerifyParse};
use crate::config::Loaded;
use crate::gates::tools::run_command;
use crate::rust::FnHeader;
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

/// Solver timeout per goal (seconds). Recorded in the gate result.
pub const WP_TIMEOUT_SECS: u32 = 30;

/// (proved, total) from WP's "Proved goals:   31 / 31" line.
fn proved_goals(output: &str) -> Option<(u64, u64)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"Proved goals:\s+(\d+)\s*/\s*(\d+)").unwrap());
    re.captures(output)
        .map(|c| (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0)))
}

pub struct FramaC;

impl Backend for FramaC {
    fn name(&self) -> &'static str {
        "frama-c"
    }
    fn display_name(&self) -> &'static str {
        "Frama-C/WP"
    }

    fn escape_patterns(&self) -> &'static [&'static str] {
        super::c::escape_patterns()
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
    fn contract_clauses(&self, h: &FnHeader, _ctx: ContractContext) -> ContractClauses {
        super::c::contract_clauses(h)
    }
    fn locates_functions(&self) -> bool {
        false
    }
    fn failing_functions(&self, _output: &str, _text: &str, _file_suffix: &str) -> Vec<String> {
        Vec::new()
    }
    fn default_verify_command(&self, l: &Loaded, files: &[String]) -> Vec<String> {
        let mut cmd = vec![
            "frama-c".into(),
            "-wp".into(),
            "-wp-timeout".into(),
            WP_TIMEOUT_SECS.to_string(),
        ];
        cmd.extend(files.iter().cloned());
        let _ = l;
        cmd
    }

    fn parse_verify(&self, output: &str) -> VerifyParse {
        let (proved, failed, unknown) = CCommon::parse_stats(output);
        let has_stats = proved + failed + unknown > 0;
        let (results, summary) = if has_stats {
            (
                vec![(proved, failed)],
                format!("{proved} proved, {failed} failed, {unknown} unknown"),
            )
        } else {
            (Vec::new(), "no verification result".to_string())
        };
        VerifyParse {
            results,
            errors: failed,
            unknown,
            summary,
        }
    }

    fn no_result_message(&self) -> String {
        "no WP statistics (Qed/Failed/Timeout) in the Frama-C output".into()
    }

    fn mutant_outcome(&self, ok: bool, output: &str) -> MutantOutcome {
        // The mutation check asks whether the specification notices the
        // bug. WP's own summary answers it: if not every goal was proved,
        // the spec did not accept the mutant — a goal the solver left
        // undecided on the mutant side (which the clean baseline does not
        // leave) is a rejection, not a survival.
        if let Some((proved, total)) = proved_goals(output) {
            if proved < total {
                MutantOutcome::VerificationError
            } else if ok {
                MutantOutcome::Survived
            } else {
                MutantOutcome::Invalid
            }
        } else {
            MutantOutcome::Invalid
        }
    }

    fn baseline_run_ok(&self, run: &crate::gates::tools::Run) -> bool {
        // Frama-C exits 0 even when goals are unproved, so the baseline
        // must have proved every goal it scheduled.
        run.ok
            && proved_goals(&run.output).is_some_and(|(proved, total)| proved == total && total > 0)
    }

    fn tool_version(&self, cwd: &Path) -> Option<String> {
        let r = run_command(&["frama-c".into(), "--version".into()], cwd).ok()?;
        r.output.lines().next().map(|l| l.trim().to_string())
    }

    fn install_hint(&self) -> String {
        "Install pinned Frama-C (scripts/install-tools.sh with FVA_TOOLS_C=1, or nix develop) and put frama-c on PATH.".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from real Frama-C 33.0 runs; see tests/fixtures/c-output/.
    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/c-output/{name}.txt",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn parses_recorded_successful_run() {
        let out = fixture("wp-success");
        let p = FramaC.parse_verify(&out);
        assert_eq!(p.errors, 0, "{}", p.summary);
        assert_eq!(p.unknown, 0, "{}", p.summary);
        assert!(!p.results.is_empty());
        assert!(p.summary.contains("proved"));
    }

    #[test]
    fn timeouts_are_unknown_not_proved() {
        let out = fixture("wp-timeouts");
        let p = FramaC.parse_verify(&out);
        assert!(p.unknown > 0, "{}", p.summary);
        // Undecided goals fail the gate (unproved is not proved).
        assert!(p.results.is_empty() || p.errors + p.unknown > 0);
    }

    #[test]
    fn unproved_goals_catch_a_mutant() {
        // The recorded fixture left goals undecided ("Proved goals:
        // 5 / 8"). Under the mutation rule that is a rejection: the
        // specification did not confirm the run, whatever the solver's
        // status label. (The baseline side is stricter: baseline_run_ok
        // requires every goal proved.)
        let out = fixture("wp-timeouts");
        assert_eq!(
            FramaC.mutant_outcome(true, &out),
            MutantOutcome::VerificationError
        );
    }

    #[test]
    fn failed_goals_catch_mutants() {
        let out = "[wp] Proved goals:    2 / 3\n  Qed:             2 (1ms-2ms-3ms)\n  Failed:          1\n";
        assert_eq!(
            FramaC.mutant_outcome(false, out),
            MutantOutcome::VerificationError
        );
    }

    #[test]
    fn output_without_statistics_has_no_result() {
        let p = FramaC.parse_verify("[kernel] Frama-C aborted: invalid user input.");
        assert!(p.results.is_empty());
        assert!(FramaC.no_result_message().contains("statistics"));
    }

    #[test]
    fn stats_counter_reads_the_block() {
        let (proved, failed, unknown) = CCommon::parse_stats(
            "  Qed:             22 (0.7ms-2ms-11ms)\n  Timeout:        3\n  Failed:          1\n",
        );
        assert_eq!((proved, failed, unknown), (22, 1, 3));
    }
}

#[cfg(test)]
mod verdict_tests {
    use super::*;
    use crate::gates::tools::Run;

    #[test]
    fn an_unproved_goal_catches_a_mutant() {
        // Recorded shape: the mutant's goal is not proved (here left
        // undecided by the solver, which is still a rejection).
        let out = "[wp] Proved goals:   29 / 30\n  Qed:            15 (2ms-1ms-6ms)\n  Timeout:        1\n";
        assert_eq!(
            FramaC.mutant_outcome(false, out),
            MutantOutcome::VerificationError
        );
    }

    #[test]
    fn a_fully_proved_mutant_survives() {
        let out = "[wp] Proved goals:   31 / 31\n  Qed:            15 (2ms-1ms-13ms)\n";
        assert_eq!(FramaC.mutant_outcome(true, out), MutantOutcome::Survived);
    }

    #[test]
    fn no_summary_line_is_invalid() {
        let out = "[kernel] Frama-C aborted: invalid user input.\n";
        assert_eq!(FramaC.mutant_outcome(false, out), MutantOutcome::Invalid);
    }

    #[test]
    fn baseline_requires_every_goal_proved() {
        let good = Run {
            ok: true,
            output: "[wp] Proved goals:   16 / 16\n".into(),
        };
        assert!(FramaC.baseline_run_ok(&good));
        let partial = Run {
            ok: true,
            output: "[wp] Proved goals:   15 / 16\n".into(),
        };
        assert!(!FramaC.baseline_run_ok(&partial));
        let failed = Run {
            ok: false,
            output: good.output.clone(),
        };
        assert!(!FramaC.baseline_run_ok(&failed));
    }
}
