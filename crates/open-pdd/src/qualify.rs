//! `open-pdd qualify`: run the known-answer suite and write a report for a
//! tool qualification data package. See docs/qualification/.
//!
//! The suite (`qualification/known-answers.toml`) is compiled into the
//! binary, so the report describes exactly the gates of this build. Each
//! case builds a small synthetic crate in a fresh temporary directory, runs
//! one gate, and compares the result with the known answer.
//!
//! The report is draft evidence. Whether it is enough, and at which tool
//! qualification level, is for the applicant and a competent person to
//! decide under their own processes.

use crate::config::Loaded;
use crate::gates::spec_lock;
use crate::project::Project;
use crate::report::{Severity, Status};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SUITE: &str = include_str!("../qualification/known-answers.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Suite {
    base: Vec<Base>,
    case: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Base {
    id: String,
    files: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub tor: String,
    pub gate: String,
    pub expect: String,
    #[serde(default)]
    pub finding: Option<String>,
    pub description: String,
    #[serde(default = "rust")]
    base: String,
    #[serde(default)]
    files: BTreeMap<String, String>,
    #[serde(default)]
    edit: BTreeMap<String, Vec<(String, String)>>,
    #[serde(default)]
    append: BTreeMap<String, String>,
    #[serde(default)]
    remove: Vec<String>,
    #[serde(default)]
    after: BTreeMap<String, String>,
    #[serde(default)]
    relock: bool,
}

fn rust() -> String {
    "rust".into()
}

#[derive(Serialize)]
pub struct CaseResult {
    pub id: String,
    pub tor: String,
    pub gate: String,
    pub description: String,
    pub expected: String,
    pub got: String,
    pub ok: bool,
    /// The error findings or configuration error, as the gate printed them.
    pub detail: Vec<String>,
}

#[derive(Serialize)]
pub struct Report {
    pub tool: String,
    pub version: String,
    /// SHA-256 of the running open-pdd executable.
    pub executable_sha256: Option<String>,
    /// SHA-256 of the known-answer suite compiled into it.
    pub suite_sha256: String,
    pub platform: String,
    pub total: usize,
    pub passed: usize,
    pub cases: Vec<CaseResult>,
}

fn sha256_bytes(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(b))
}

fn write(dir: &Path, rel: &str, text: &str) -> Result<(), String> {
    let p = dir.join(rel);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))
}

fn read(dir: &Path, rel: &str) -> Result<String, String> {
    std::fs::read_to_string(dir.join(rel)).map_err(|e| format!("{rel}: {e}"))
}

fn resolve_hashes(dir: &Path, rel: &str) -> Result<(), String> {
    let text = read(dir, rel)?;
    if !text.contains("@sha256:") {
        return Ok(());
    }
    let re = regex::Regex::new(r"@sha256:([^\s\x22]+)").unwrap();
    let mut out = text.clone();
    for c in re.captures_iter(&text) {
        let h =
            sha256_bytes(&std::fs::read(dir.join(&c[1])).map_err(|e| format!("{}: {e}", &c[1]))?);
        out = out.replace(&c[0], &h);
    }
    write(dir, rel, &out)
}

fn lock(dir: &Path) -> Result<(), String> {
    let l = Loaded::load(Some(&dir.display().to_string()))?;
    spec_lock::write(&l).map(|_| ())
}

/// Build one case's crate in `dir`.
fn build(case: &Case, base: &Base, dir: &Path) -> Result<(), String> {
    for (rel, text) in &base.files {
        write(dir, rel, text)?;
    }
    lock(dir)?;
    let mut touched: Vec<&str> = Vec::new();
    for (rel, text) in &case.files {
        write(dir, rel, text)?;
        touched.push(rel);
    }
    for (rel, edits) in &case.edit {
        let mut text = read(dir, rel)?;
        for (from, to) in edits {
            let n = text.matches(from.as_str()).count();
            if n != 1 {
                return Err(format!("suite error: {rel}: {from:?} occurs {n} times"));
            }
            text = text.replacen(from.as_str(), to, 1);
        }
        write(dir, rel, &text)?;
        touched.push(rel);
    }
    for (rel, extra) in &case.append {
        let text = read(dir, rel)?;
        write(dir, rel, &format!("{text}\n{extra}"))?;
        touched.push(rel);
    }
    for rel in &case.remove {
        std::fs::remove_file(dir.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
    }
    for rel in touched {
        resolve_hashes(dir, rel)?;
    }
    if case.relock {
        lock(dir)?;
    }
    for (rel, text) in &case.after {
        write(dir, rel, text)?;
    }
    Ok(())
}

/// Run one case and return (what happened, details).
fn outcome(dir: &Path, gate: &str) -> (String, Vec<String>) {
    let loaded = match Loaded::load(Some(&dir.display().to_string())) {
        Ok(l) => l,
        Err(e) => return ("config-error".into(), vec![e]),
    };
    let project = match Project::load(loaded) {
        Ok(p) => p,
        Err(e) => return ("config-error".into(), vec![e]),
    };
    let Some(r) = crate::gates::run_one(gate, &project, None) else {
        return ("config-error".into(), vec![format!("unknown gate {gate}")]);
    };
    let detail = r
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .map(|f| {
            if f.location.is_empty() {
                f.message.clone()
            } else {
                format!("{}: {}", f.location, f.message)
            }
        })
        .collect();
    let got = match r.status {
        Status::Pass => "pass",
        Status::Fail => "fail",
        Status::Skipped => "skipped",
    };
    (got.into(), detail)
}

fn suite() -> Result<Suite, String> {
    toml::from_str(SUITE).map_err(|e| format!("known-answer suite: {e}"))
}

/// The cases in the suite, for the TOR coverage check and the docs.
pub fn cases() -> Result<Vec<Case>, String> {
    Ok(suite()?.case)
}

/// Run every case. Each runs in its own directory under the system
/// temporary directory, removed afterwards.
pub fn run() -> Result<Report, String> {
    let s = suite()?;
    let root = crate::gates::mutate_tested::unique_temp("open-pdd-qualify");
    let _ = std::fs::remove_dir_all(&root);
    let mut cases = Vec::new();
    for (i, c) in s.case.iter().enumerate() {
        let base = s
            .base
            .iter()
            .find(|b| b.id == c.base)
            .ok_or_else(|| format!("{}: unknown base {}", c.id, c.base))?;
        let dir: PathBuf = root.join(format!("{i:03}"));
        let (got, detail) = match build(c, base, &dir) {
            Ok(()) => outcome(&dir, &c.gate),
            Err(e) => ("suite-error".into(), vec![e]),
        };
        let finding_ok = match (&c.finding, c.expect.as_str()) {
            (Some(want), "fail" | "config-error") => {
                detail.iter().any(|d| d.contains(want.as_str()))
            }
            _ => true,
        };
        let ok = got == c.expect && finding_ok;
        cases.push(CaseResult {
            id: c.id.clone(),
            tor: c.tor.clone(),
            gate: c.gate.clone(),
            description: c.description.clone(),
            expected: match &c.finding {
                Some(f) => format!("{} ({f})", c.expect),
                None => c.expect.clone(),
            },
            got,
            ok,
            detail,
        });
    }
    let _ = std::fs::remove_dir_all(&root);
    let passed = cases.iter().filter(|c| c.ok).count();
    Ok(Report {
        tool: "open-pdd".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        executable_sha256: std::env::current_exe()
            .ok()
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| sha256_bytes(&b)),
        suite_sha256: sha256_bytes(SUITE.as_bytes()),
        platform: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
        total: cases.len(),
        passed,
        cases,
    })
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

pub fn markdown(r: &Report) -> String {
    let mut o = String::new();
    o.push_str("# open-pdd known-answer report\n\n");
    o.push_str("Draft tool qualification evidence, generated by `open-pdd qualify`. The tool operational requirements (TOR) are in docs/qualification/tool-operational-requirements.md. Whether this evidence is enough, and for which qualification level, is for a competent person to decide under the applicant's processes **[verify]**.\n\n");
    o.push_str(&format!(
        "- Tool: {} {}\n- Executable SHA-256: {}\n- Known-answer suite SHA-256: `{}`\n- Platform: {}\n- Result: {} of {} cases gave the expected result\n\n",
        r.tool,
        r.version,
        r.executable_sha256
            .as_deref()
            .map(|h| format!("`{h}`"))
            .unwrap_or_else(|| "unknown".into()),
        r.suite_sha256,
        r.platform,
        r.passed,
        r.total
    ));
    o.push_str("| Case | TOR | Gate | What it shows | Expected | Got | Result |\n|---|---|---|---|---|---|---|\n");
    for c in &r.cases {
        o.push_str(&format!(
            "| {} | {} | `{}` | {} | {} | {} | {} |\n",
            c.id,
            c.tor,
            c.gate,
            cell(&c.description),
            cell(&c.expected),
            c.got,
            if c.ok {
                "as expected"
            } else {
                "**UNEXPECTED**"
            }
        ));
    }
    let bad: Vec<&CaseResult> = r.cases.iter().filter(|c| !c.ok).collect();
    if !bad.is_empty() {
        o.push_str("\n## Unexpected results\n\n");
        for c in bad {
            o.push_str(&format!("### {}\n\n", c.id));
            for d in &c.detail {
                o.push_str(&format!("- {}\n", cell(d)));
            }
            if c.detail.is_empty() {
                o.push_str("- (no error findings)\n");
            }
            o.push('\n');
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_suite_parses_and_ids_are_unique() {
        let s = suite().unwrap();
        let mut ids = std::collections::BTreeSet::new();
        for c in &s.case {
            assert!(ids.insert(c.id.clone()), "duplicate case {}", c.id);
            assert!(
                crate::gates::ALL_GATES.contains(&c.gate.as_str()),
                "{}: unknown gate {}",
                c.id,
                c.gate
            );
            assert!(
                matches!(
                    c.expect.as_str(),
                    "pass" | "fail" | "skipped" | "config-error"
                ),
                "{}",
                c.id
            );
            if !matches!(c.expect.as_str(), "pass" | "skipped") {
                assert!(
                    c.finding.is_some(),
                    "{}: a failing case names its finding",
                    c.id
                );
            }
        }
    }

    /// Every case names a tool operational requirement that the TOR
    /// document defines, and every TOR shown only by known-answer cases has
    /// at least one.
    #[test]
    fn cases_and_tor_document_agree() {
        let doc = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/qualification/tool-operational-requirements.md"),
        )
        .unwrap();
        let re = regex::Regex::new(r"(?m)^\| (TOR-[A-Z]+-\d+) \|(.*)$").unwrap();
        let tors: BTreeMap<String, String> = re
            .captures_iter(&doc)
            .map(|c| (c[1].to_string(), c[2].to_string()))
            .collect();
        let s = suite().unwrap();
        for c in &s.case {
            assert!(
                tors.contains_key(&c.tor),
                "{} names {}, not in the TOR document",
                c.id,
                c.tor
            );
            let row = &tors[&c.tor];
            assert!(
                row.contains(&c.id) || row.contains(&c.id[..c.id.rfind('-').unwrap()]),
                "{}: the TOR row for {} does not list it",
                c.id,
                c.tor
            );
        }
        for (tor, row) in &tors {
            if row.contains("KAT-") {
                assert!(
                    s.case.iter().any(|c| &c.tor == tor),
                    "{tor} lists known-answer cases but none names it"
                );
            }
        }
    }

    /// The whole suite gives its known answers on this build. The stand-in
    /// commands need a POSIX shell, `cp` and `grep`.
    #[cfg(unix)]
    #[test]
    fn every_known_answer_case_gives_its_answer() {
        let r = run().unwrap();
        let bad: Vec<String> = r
            .cases
            .iter()
            .filter(|c| !c.ok)
            .map(|c| format!("{}: got {} {:?}", c.id, c.got, c.detail))
            .collect();
        assert!(bad.is_empty(), "{bad:#?}");
        assert_eq!(r.passed, r.total);
    }
}
