//! `open-pdd` as a library: the verification gates, the spec lock and the
//! receipt, for tool layers that embed open-pdd (FVA's `fva-mcp` depends on
//! this crate at a pinned revision).
//!
//! The command line interface is documented in docs/cli.md and is unchanged;
//! this module surface exists so embedded callers get typed results instead
//! of parsing CLI output. The gates remain deterministic, offline and
//! AI-free either way.

pub mod backend;
pub mod c;
pub mod config;
pub mod gates;
pub mod project;
pub mod receipt;
pub mod report;
pub mod rust;

pub use config::{Config, Loaded};
pub use gates::{ALL_GATES, STATIC_GATES};
pub use project::Project;
pub use report::{Findings, GateResult, Status};

/// Run the selected gates and return their results (the library twin of
/// `open-pdd check`). `gates` empty means the static set; `all` means every
/// gate. Baseline is the optional git ref for `spec-lock --baseline`.
pub fn check(
    loaded: Loaded,
    gates: &[&str],
    all: bool,
    baseline: Option<&str>,
) -> Result<Vec<GateResult>, String> {
    let selected: Vec<&str> = if all {
        ALL_GATES.to_vec()
    } else if gates.is_empty() {
        STATIC_GATES.to_vec()
    } else {
        ALL_GATES
            .iter()
            .copied()
            .filter(|g| gates.contains(g))
            .collect()
    };
    let project = Project::load(loaded)?;
    let mut results = Vec::new();
    for g in selected {
        let r = match g {
            "spec-lock" => gates::spec_lock::run(&project.loaded, baseline),
            "trace" => gates::trace::run(&project),
            "escape-hatch" => gates::escape::run(&project),
            "contract" => gates::contract::run(&project),
            "verify" => gates::tools::verify(&project),
            "test" => gates::tools::test(&project.loaded),
            "mutate" => gates::tools::mutate(&project),
            _ => return Err(format!("unknown gate {g}")),
        };
        results.push(r);
    }
    Ok(results)
}
