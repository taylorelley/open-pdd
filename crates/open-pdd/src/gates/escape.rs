//! `escape-hatch` gate: every unchecked assumption is registered.

use crate::project::{Project, Role};
use crate::report::{Findings, GateResult};
use serde_json::json;

pub fn run(p: &Project) -> GateResult {
    let mut f = Findings::default();
    let cfg = &p.loaded.cfg;
    let reg_file = &cfg.register.file;
    let registered = p.register_ids();
    let mut hatches = 0usize;
    let mut trusted_files = 0usize;

    let patterns = p.backend.escape_patterns();
    let escape_re =
        regex::Regex::new(&patterns.join("|")).expect("backend escape patterns must compile");
    for s in &p.sources {
        if !s.verified {
            if matches!(s.role, Role::Spec | Role::Core) {
                f.error(s.rel.as_str(), p.backend.unverified_source_message());
            }
            trusted_files += 1;
            if !p.register_text.contains(&s.rel) {
                f.error(
                    s.rel.as_str(),
                    format!("not inside verus! and not named in {reg_file}"),
                );
            }
            continue;
        }
        let lines: Vec<&str> = s.text.lines().collect();
        for (n, code) in s.code.lines().enumerate() {
            let Some(m) = escape_re.find(code) else {
                continue;
            };
            hatches += 1;
            let here = lines.get(n).copied().unwrap_or("");
            let prev = if n > 0 {
                lines.get(n - 1).copied().unwrap_or("")
            } else {
                ""
            };
            let loc = format!("{}:{}", s.rel, n + 1);
            let tag = p
                .reg_tag_re
                .captures(here)
                .or_else(|| p.reg_tag_re.captures(prev));
            match tag {
                None => f.error(loc, format!("escape hatch '{}' without a 'TRUSTED: <ID>' tag on this or the previous line", m.as_str().trim())),
                Some(t) if !registered.contains(&t[1]) => {
                    f.error(loc, format!("{} is not an entry in {reg_file}", &t[1]))
                }
                Some(_) => {}
            }
        }
    }

    let mut pending = 0;
    for e in &p.register {
        if e.signoff.is_none() {
            pending += 1;
            let loc = format!("{reg_file}:{}", e.line);
            if cfg.register.require_signoff {
                f.error(loc, format!("{}: sign-off required but pending", e.id));
            } else {
                f.warn(loc, format!("{}: sign-off pending", e.id));
            }
        }
    }

    let summary = format!(
        "{hatches} escape hatches, {trusted_files} trusted source files, {} register entries ({pending} not signed off)",
        p.register.len()
    );
    f.into_result(
        "escape-hatch",
        summary,
        json!({"escape_hatches": hatches, "trusted_files": trusted_files, "register_entries": p.register.len(), "pending_signoff": pending}),
    )
}
