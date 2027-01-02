//! The verification gates. See docs/cli.md section 2.

pub mod contract;
pub mod coverage;
pub mod design;
pub mod escape;
pub mod evidence;
pub mod mutate_tested;
pub mod spec_lock;
pub mod tools;
pub mod trace;

/// Gates that read text only and need no external tool.
pub const STATIC_GATES: &[&str] = &["spec-lock", "trace", "escape-hatch", "contract", "evidence"];
/// Every gate, in the order `--all` runs them.
pub const ALL_GATES: &[&str] = &[
    "spec-lock",
    "trace",
    "escape-hatch",
    "contract",
    "evidence",
    "design",
    "verify",
    "test",
    "coverage",
    "mutate",
    "mutate-tested",
];

/// Run one gate by name. `baseline` is the optional git ref for
/// `spec-lock --baseline`. Returns None for an unknown name.
pub fn run_one(
    name: &str,
    project: &crate::project::Project,
    baseline: Option<&str>,
) -> Option<crate::report::GateResult> {
    // Before the gate runs: a file changed while it runs makes the result
    // stale, never wrongly current.
    let inputs = project.inputs_sha256();
    let mut r = match name {
        "spec-lock" => spec_lock::run(&project.loaded, baseline),
        "trace" => trace::run(project),
        "escape-hatch" => escape::run(project),
        "contract" => contract::run(project),
        "evidence" => evidence::run(project),
        "design" => design::run(project),
        "verify" => tools::verify(project),
        "test" => tools::test(project),
        "coverage" => coverage::run(project),
        "mutate" => tools::mutate(project),
        "mutate-tested" => mutate_tested::run(project),
        _ => return None,
    };
    r.config_sha256 = Some(project.loaded.config_sha256.clone());
    r.inputs_sha256 = Some(inputs);
    Some(r)
}
