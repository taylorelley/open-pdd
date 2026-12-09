//! The verification gates. See docs/cli.md section 2.

pub mod contract;
pub mod escape;
pub mod spec_lock;
pub mod tools;
pub mod trace;

/// Gates that read text only and need no Verus.
pub const STATIC_GATES: &[&str] = &["spec-lock", "trace", "escape-hatch", "contract"];
/// Every gate, in the order `--all` runs them.
pub const ALL_GATES: &[&str] = &[
    "spec-lock",
    "trace",
    "escape-hatch",
    "contract",
    "verify",
    "test",
    "mutate",
];
