//! Gate results and their text and JSON forms. See docs/cli.md section 5.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    /// Nothing was checked, because the gate is not configured. Not a pass:
    /// it does not fail the run, and it is never counted as evidence.
    Skipped,
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub severity: Severity,
    pub location: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GateResult {
    pub gate: String,
    pub status: Status,
    pub summary: String,
    pub findings: Vec<Finding>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub data: Value,
    /// SHA-256 of the open-pdd.toml the gate ran under, so a receipt never
    /// credits a result from an earlier configuration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_sha256: Option<String>,
    /// SHA-256 over every file the gates read ([`crate::project::Project::inputs_sha256`]),
    /// so a receipt never credits a result from earlier sources.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputs_sha256: Option<String>,
    /// The gate fails only because a person has not approved anything yet.
    /// Still a failure; the text report says WAIT, so it is not mistaken
    /// for something broken.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub awaiting_approval: bool,
}

/// Colour for people at a terminal, and plain text for everything else.
#[derive(Clone, Copy)]
pub struct Style {
    colour: bool,
}

impl Style {
    pub fn plain() -> Self {
        Self { colour: false }
    }

    /// Colour when stdout is a terminal, unless NO_COLOR is set
    /// (https://no-color.org) or the terminal cannot show it.
    pub fn for_stdout() -> Self {
        use std::io::IsTerminal;
        let off = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
            || std::env::var_os("TERM").is_some_and(|t| t == "dumb");
        Self {
            colour: !off && std::io::stdout().is_terminal(),
        }
    }

    fn paint(self, code: &str, s: &str) -> String {
        if self.colour {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }

    pub fn bold(self, s: &str) -> String {
        self.paint("1", s)
    }
    pub fn good(self, s: &str) -> String {
        self.paint("32", s)
    }
    pub fn bad(self, s: &str) -> String {
        self.paint("1;31", s)
    }
    pub fn warn(self, s: &str) -> String {
        self.paint("33", s)
    }
    pub fn dim(self, s: &str) -> String {
        self.paint("2", s)
    }
}

/// Collects findings for one gate.
#[derive(Default)]
pub struct Findings(pub Vec<Finding>);

impl Findings {
    pub fn error(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.0.push(Finding {
            severity: Severity::Error,
            location: location.into(),
            message: message.into(),
        });
    }

    pub fn warn(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.0.push(Finding {
            severity: Severity::Warning,
            location: location.into(),
            message: message.into(),
        });
    }

    pub fn has_errors(&self) -> bool {
        self.0.iter().any(|f| f.severity == Severity::Error)
    }

    pub fn into_result(self, gate: &str, summary: impl Into<String>, data: Value) -> GateResult {
        let status = if self.has_errors() {
            Status::Fail
        } else {
            Status::Pass
        };
        GateResult {
            gate: gate.into(),
            status,
            summary: summary.into(),
            findings: self.0,
            data,
            config_sha256: None,
            inputs_sha256: None,
            awaiting_approval: false,
        }
    }

    /// A gate that had nothing configured to check. Errors still fail it.
    pub fn not_configured(self, gate: &str) -> GateResult {
        let mut r = self.into_result(gate, "not configured", Value::Null);
        if r.status == Status::Pass {
            r.status = Status::Skipped;
        }
        r
    }
}

/// The verdict of a run: no gate failed and at least one checked something.
pub fn passed(results: &[GateResult]) -> bool {
    results.iter().all(|r| r.status != Status::Fail)
        && results.iter().any(|r| r.status == Status::Pass)
}

pub fn print_text(project: &str, results: &[GateResult], style: Style) {
    println!("open-pdd check: {project}");
    for r in results {
        let tag = match r.status {
            Status::Pass => style.good("PASS"),
            Status::Fail if r.awaiting_approval => style.warn("WAIT"),
            Status::Fail => style.bad("FAIL"),
            Status::Skipped => style.dim("SKIP"),
        };
        println!("  {tag}  {:<13} {}", r.gate, r.summary);
        for f in &r.findings {
            let sev = match f.severity {
                Severity::Error if r.awaiting_approval => style.warn("waiting"),
                Severity::Error => style.bad("error"),
                Severity::Warning => style.warn("warning"),
            };
            if f.location.is_empty() {
                println!("        {sev}: {}", f.message);
            } else {
                println!("        {sev}: {}: {}", f.location, f.message);
            }
        }
    }
    let failed = results.iter().filter(|r| r.status == Status::Fail).count();
    let skipped: Vec<&str> = results
        .iter()
        .filter(|r| r.status == Status::Skipped)
        .map(|r| r.gate.as_str())
        .collect();
    if failed == 0 && skipped.len() == results.len() {
        println!(
            "Result: NOTHING CHECKED (not configured: {})",
            skipped.join(", ")
        );
    } else if failed == 0 {
        let ran = results.len() - skipped.len();
        let missing: Vec<&str> = crate::gates::ALL_GATES
            .iter()
            .copied()
            .filter(|g| !results.iter().any(|r| r.gate == *g))
            .collect();
        println!(
            "Result: PASS ({ran} gates){}{}",
            if skipped.is_empty() {
                String::new()
            } else {
                format!("; not configured: {}", skipped.join(", "))
            },
            if missing.is_empty() {
                String::new()
            } else {
                format!("; not run: {}", missing.join(", "))
            }
        );
    } else {
        let names = |waiting: bool| -> Vec<&str> {
            results
                .iter()
                .filter(|r| r.status == Status::Fail && r.awaiting_approval == waiting)
                .map(|r| r.gate.as_str())
                .collect()
        };
        let (waiting, broken) = (names(true), names(false));
        if broken.is_empty() {
            println!(
                "Result: {} ({}). Nothing else failed, but this is not a pass.",
                style.warn("WAITING for a person's approval"),
                waiting.join(", ")
            );
        } else {
            println!(
                "Result: {} ({} of {} gates failed{})",
                style.bad("FAIL"),
                broken.len(),
                results.len(),
                if waiting.is_empty() {
                    String::new()
                } else {
                    format!("; waiting for approval: {}", waiting.join(", "))
                }
            );
            println!("`open-pdd explain {}` says what to do.", broken[0]);
        }
    }
}
