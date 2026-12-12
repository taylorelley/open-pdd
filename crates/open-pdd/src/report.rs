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
        }
    }
}

pub fn print_text(project: &str, results: &[GateResult]) {
    println!("open-pdd check: {project}");
    for r in results {
        let tag = match r.status {
            Status::Pass => "PASS",
            Status::Fail => "FAIL",
        };
        println!("  {tag}  {:<13} {}", r.gate, r.summary);
        for f in &r.findings {
            let sev = match f.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            };
            if f.location.is_empty() {
                println!("        {sev}: {}", f.message);
            } else {
                println!("        {sev}: {}: {}", f.location, f.message);
            }
        }
    }
    let failed = results.iter().filter(|r| r.status == Status::Fail).count();
    if failed == 0 {
        println!("Result: PASS ({} gates)", results.len());
    } else {
        println!("Result: FAIL ({failed} of {} gates failed)", results.len());
    }
}
