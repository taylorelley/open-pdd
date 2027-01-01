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
    let role_re = |role: Role| {
        let extra = p.backend.role_escape_patterns(role);
        (!extra.is_empty()).then(|| {
            regex::Regex::new(&extra.join("|")).expect("backend escape patterns must compile")
        })
    };
    let role_res = [
        (Role::Spec, role_re(Role::Spec)),
        (Role::Core, role_re(Role::Core)),
        (Role::Other, role_re(Role::Other)),
    ];
    // Lines already reported or accepted below, so one construct counts once.
    let mut done: std::collections::BTreeSet<(String, usize)> = Default::default();
    for pr in crate::structure::check(p) {
        if pr.taggable && !done.insert((pr.file.clone(), pr.line)) {
            continue;
        }
        let loc = if pr.line == 0 {
            pr.file.clone()
        } else {
            format!("{}:{}", pr.file, pr.line)
        };
        let tag = pr
            .taggable
            .then(|| p.sources.iter().find(|s| s.rel == pr.file))
            .flatten()
            .and_then(|s| {
                let lines: Vec<&str> = s.text.lines().collect();
                [pr.line, pr.line.saturating_sub(1)]
                    .into_iter()
                    .filter_map(|n| lines.get(n.checked_sub(1)?))
                    .find_map(|l| p.reg_tag_re.captures(l))
                    .map(|c| c[1].to_string())
            });
        match tag {
            Some(id) if registered.contains(&id) => hatches += 1,
            Some(id) => f.error(loc, format!("{id} is not an entry in {reg_file}")),
            None => f.error(loc, pr.message),
        }
    }
    for s in &p.sources {
        let extra_re = role_res
            .iter()
            .find(|(r, _)| *r == s.role)
            .and_then(|(_, re)| re.as_ref());
        if !s.verified {
            if matches!(s.role, Role::Spec | Role::Core) {
                f.error(s.rel.as_str(), p.backend.unverified_source_message());
            }
            trusted_files += 1;
            if !p.register_names(&s.rel) {
                f.error(
                    s.rel.as_str(),
                    format!("not inside verus! and not named in {reg_file}"),
                );
            }
            continue;
        }
        if p.backend.name() == "verus" && s.role == Role::Other && !p.register_names(&s.rel) {
            f.error(
                s.rel.as_str(),
                "has a verus! block but is not listed under [sources] spec or core, so no gate binds its contracts",
            );
        }
        let lines: Vec<&str> = s.text.lines().collect();
        let source_view = p.backend.escape_source(&s.code);
        let code_lines: Vec<&str> = source_view.lines().collect();
        // The next nonblank line after each line, found in one reverse pass.
        let mut next_nonblank: Vec<&str> = vec![""; code_lines.len() + 1];
        for i in (0..code_lines.len()).rev() {
            next_nonblank[i] = if code_lines[i].trim().is_empty() {
                next_nonblank[i + 1]
            } else {
                code_lines[i]
            };
        }
        let mut reported: Vec<(usize, usize)> = Vec::new();
        let check_tag = |f: &mut Findings, n: usize, what: &str| {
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
                None => f.error(loc, format!("escape hatch '{what}' without a 'TRUSTED: <ID>' tag on this or the previous line")),
                Some(t) if !registered.contains(&t[1]) => {
                    f.error(loc, format!("{} is not an entry in {reg_file}", &t[1]))
                }
                Some(_) => {}
            }
        };
        let mut n = 0;
        while n < code_lines.len() {
            // A logical line: physical lines joined at a trailing
            // backslash (C and macro continuations), so `#\` + newline +
            // ` define` reads as `# define`. Reported at its first line.
            let first = n;
            let mut logical = code_lines[n].to_string();
            while logical.trim_end().ends_with('\\') && n + 1 < code_lines.len() {
                let t = logical.trim_end();
                logical = format!("{}{}", &t[..t.len() - 1], code_lines[n + 1]);
                n += 1;
            }
            n += 1;
            let next = next_nonblank[n.min(code_lines.len())];
            let view = p.backend.escape_view(&logical, next);
            let Some(m) = escape_re
                .find(&view)
                .or_else(|| extra_re.and_then(|re| re.find(&view)))
            else {
                continue;
            };
            reported.push((first, n - 1));
            if done.contains(&(s.rel.clone(), first + 1)) {
                continue;
            }
            hatches += 1;
            check_tag(&mut f, first, m.as_str().trim());
        }
        // Languages with a preprocessor: also check the logical lines it
        // sees, where a comment or continuation can join physical lines.
        for (first, _last, text, bare) in p.backend.preprocessor_lines(&s.text).unwrap_or_default()
        {
            // Skip only when the first pass already checked a tag at this
            // same first line; a match on a later physical line of the
            // directive does not cover its first line.
            if reported.iter().any(|&(a, _)| a == first) {
                continue;
            }
            // Annotation patterns (axiom, admit) need the ACSL text;
            // directive patterns need the comment-free text, where a
            // leading comment is one space.
            let Some(m) = escape_re
                .find(&text)
                .or_else(|| escape_re.find(&bare))
                .or_else(|| extra_re.and_then(|re| re.find(&bare)))
            else {
                continue;
            };
            hatches += 1;
            check_tag(&mut f, first, m.as_str().trim());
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
