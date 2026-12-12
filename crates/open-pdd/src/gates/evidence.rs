//! `evidence` gate: every external evidence record cited in `[[evidence]]`
//! exists, is unchanged since it was cited (its SHA-256 matches), sits inside
//! the workspace, and is cited for a requirement the intent defines. See
//! docs/evidence.md.
//!
//! open-pdd does not read or interpret the record: a differential run, an
//! analysis run or an imported proof is produced and judged by another tool
//! and by the reviewer. This gate only shows that what the receipt cites is
//! there and is the version that was reviewed.

use crate::project::Project;
use crate::report::{Findings, GateResult};
use serde_json::json;
use sha2::{Digest, Sha256};

pub fn sha256_file(path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

pub fn run(p: &Project) -> GateResult {
    let l = &p.loaded;
    let mut f = Findings::default();
    let reqs = p.req_ids();
    let cites = &l.cfg.evidence;
    let ws = l.workspace().canonicalize().ok();
    let mut ok = 0usize;
    let mut rows = Vec::new();
    for e in cites {
        let loc = format!("{} [[evidence]] {}", l.config_rel(), e.id);
        if !reqs.contains(&e.req) {
            f.error(
                loc.as_str(),
                format!(
                    "cites evidence for {}, which {} does not define",
                    e.req, l.cfg.requirements.file
                ),
            );
        }
        let path = l.resolve(&e.path);
        let status = match path.canonicalize() {
            Err(err) => {
                f.error(loc.as_str(), format!("record {} not found: {err}", e.path));
                "missing"
            }
            Ok(abs) if ws.as_ref().is_some_and(|w| !abs.starts_with(w)) => {
                f.error(
                    loc.as_str(),
                    format!("record {} is outside the workspace; keep evidence in the repository or its evidence bundle", e.path),
                );
                "outside"
            }
            Ok(abs) => match sha256_file(&abs) {
                Err(err) => {
                    f.error(loc.as_str(), err);
                    "unreadable"
                }
                Ok(h) if h != e.sha256 => {
                    f.error(
                        loc.as_str(),
                        format!(
                            "record {} has changed since it was cited: SHA-256 is {h}, the citation says {}",
                            e.path, e.sha256
                        ),
                    );
                    "changed"
                }
                Ok(_) => {
                    ok += 1;
                    "ok"
                }
            },
        };
        rows.push(json!({"req": e.req, "kind": e.kind, "id": e.id, "path": e.path, "producer": e.producer, "sha256": e.sha256, "status": status}));
    }
    let summary = if cites.is_empty() {
        "no external evidence cited".to_string()
    } else {
        format!(
            "{ok} of {} cited records present and unchanged",
            cites.len()
        )
    };
    f.into_result("evidence", summary, json!({"cited": rows}))
}
