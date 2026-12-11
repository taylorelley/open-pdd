//! `contract` gate: public functions of the verified core state exactly the
//! locked spec predicates bound to them in the configuration.

use crate::project::{Project, Role};
use crate::report::{Findings, GateResult};
use crate::rust;
use regex::Regex;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

fn use_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\buse\b[^;]*;").unwrap())
}

pub fn run(p: &Project) -> GateResult {
    let mut f = Findings::default();
    let cfg = &p.loaded.cfg;
    let conf = p.loaded.config_rel();

    if cfg.sources.core.is_empty() {
        f.error(
            conf.as_str(),
            "[sources] core lists no files, so no contract can be checked",
        );
    }
    if cfg.sources.spec.is_empty() {
        f.error(
            conf.as_str(),
            "[sources] spec lists no files, so contracts cannot be bound to locked predicates",
        );
    }

    // Spec functions defined in the locked spec files.
    let mut spec_fns: BTreeSet<String> = BTreeSet::new();
    for s in p.sources.iter().filter(|s| s.role == Role::Spec) {
        for h in p.backend.fn_headers(&s.code) {
            if p.backend.is_spec_fn(&h) {
                spec_fns.insert(h.name);
            }
        }
    }
    // A function with the same name outside the spec files could shadow a
    // locked predicate (for example through a glob import).
    for s in p.sources.iter().filter(|s| s.role != Role::Spec) {
        for h in p.backend.fn_headers(&s.code) {
            if spec_fns.contains(&h.name) {
                f.error(
                    format!("{}:{}", s.rel, h.line),
                    format!(
                        "defines '{}', which has the same name as a locked spec function",
                        h.name
                    ),
                );
            } else if p.backend.spec_fn_syntax(&h) {
                f.error(
                    format!("{}:{}", s.rel, h.line),
                    format!(
                        "defines spec fn '{}' outside the locked spec files; spec functions belong in a spec file",
                        h.name
                    ),
                );
            }
        }
        // An explicit import (or `use ... as`) of a locked name takes
        // precedence over a glob import, so it could swap in another
        // definition. Only glob imports of the spec module are allowed.
        // Rust-only check.
        if !p.backend.checks_imports() {
            continue;
        }
        let code = rust::mask_attrs_and_literals(&s.code);
        for m in use_re().find_iter(&code) {
            for name in rust::words(m.as_str()) {
                if spec_fns.contains(name) {
                    f.error(
                        format!("{}:{}", s.rel, rust::line_of(&code, m.start())),
                        format!(
                            "imports '{name}' by name; import the spec module with a glob (`use crate::spec::*;`) so locked names cannot be redirected"
                        ),
                    );
                }
            }
        }
    }

    // A glob import from any other module could also bring in a function
    // with a locked name. In core files, only the spec modules and the
    // pinned vstd prelude may be glob-imported. Rust-only check.
    let mut allowed_globs: BTreeSet<String> = if p.backend.checks_imports() {
        BTreeSet::from(["vstd::prelude::*".to_string()])
    } else {
        BTreeSet::new()
    };
    for s in p.sources.iter().filter(|s| s.role == Role::Spec) {
        if let Some(m) = module_path(&cfg.sources.src, &s.rel) {
            allowed_globs.insert(format!("{m}::*"));
        }
    }
    for s in p.sources.iter().filter(|s| s.role == Role::Core) {
        if !p.backend.checks_imports() {
            continue;
        }
        let code = rust::mask_attrs_and_literals(&s.code);
        for m in use_re().find_iter(&code) {
            let item: String = m.as_str().chars().filter(|c| !c.is_whitespace()).collect();
            let item = item.trim_end_matches(';');
            let item = item.split_once("use").map(|x| x.1).unwrap_or(item);
            if item.contains('*') && !allowed_globs.contains(item) {
                f.error(
                    format!("{}:{}", s.rel, rust::line_of(&code, m.start())),
                    format!(
                        "glob import '{item}' in a core file; only {} may be glob-imported, so a locked name cannot come from elsewhere",
                        allowed_globs.iter().cloned().collect::<Vec<_>>().join(", ")
                    ),
                );
            }
        }
    }

    let mut bindings: BTreeMap<&str, &crate::config::Contract> = BTreeMap::new();
    for c in &cfg.contracts {
        if bindings.insert(c.func.as_str(), c).is_some() {
            f.error(
                conf.as_str(),
                format!("more than one contract binding for {}", c.func),
            );
        }
        if !p.backend.checks_contract_clauses() && !(c.requires.is_empty() && c.ensures.is_empty())
        {
            f.error(
                conf.as_str(),
                format!(
                    "{}: binds requires/ensures clauses, but {} does not check them; select a prover that does (for C, prover = \"frama-c\")",
                    c.func,
                    p.backend.display_name()
                ),
            );
        }
        for clause in c.requires.iter().chain(&c.ensures) {
            if !p.backend.clause_must_be_spec_call() {
                break;
            }
            match rust::called_predicate(clause) {
                None => f.error(conf.as_str(), format!("{}: bound clause '{clause}' is not a single call to a spec function", c.func)),
                Some(name) if !spec_fns.contains(&name) => f.error(
                    conf.as_str(),
                    format!("{}: bound clause '{clause}' calls '{name}', which is not a spec fn in the spec files", c.func),
                ),
                Some(_) => {}
            }
        }
    }

    let crate_roots = crate_roots(p);
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let mut checked = 0usize;
    for s in p.sources.iter().filter(|s| s.role == Role::Core) {
        for h in p.backend.fn_headers(&s.code) {
            if !p.backend.is_contract_target(&h) {
                continue;
            }
            let loc = format!("{}:{}", s.rel, h.line);
            if let Some(prev) = seen.insert(h.name.clone(), loc.clone()) {
                f.error(loc, format!("public function name '{}' is not unique in the core (also at {prev}); bindings are by name", h.name));
                continue;
            }
            let Some(b) = bindings.get(h.name.as_str()) else {
                f.error(
                    loc,
                    format!(
                        "public core function '{}' has no [[contract]] binding in {conf}",
                        h.name
                    ),
                );
                continue;
            };
            checked += 1;
            let clauses = p.backend.contract_clauses(
                &h,
                crate::backend::ContractContext {
                    sources: &p.sources,
                    crate_roots: &crate_roots,
                    tests: &p.tests,
                },
            );
            compare(
                &mut f,
                &loc,
                &h.name,
                "requires",
                &clauses.requires,
                &b.requires,
            );
            compare(
                &mut f,
                &loc,
                &h.name,
                "ensures",
                &clauses.ensures,
                &b.ensures,
            );
            for w in clauses.warnings {
                f.warn(loc.as_str(), w);
            }
            for e in clauses.errors {
                f.error(loc.as_str(), e);
            }
        }
    }
    for c in &cfg.contracts {
        if !seen.contains_key(&c.func) {
            f.error(conf.as_str(), format!("contract binding for '{}', but no public exec fn of that name in the core files", c.func));
        }
    }

    let summary = format!(
        "{checked} public core functions bound to {} locked spec functions",
        spec_fns.len()
    );
    f.into_result(
        "contract",
        summary,
        json!({"functions": checked, "spec_functions": spec_fns.len()}),
    )
}

fn compare(
    f: &mut Findings,
    loc: &str,
    func: &str,
    what: &str,
    actual: &[String],
    bound: &[String],
) {
    let mut want: BTreeMap<String, (usize, &str)> = BTreeMap::new();
    for b in bound {
        want.entry(rust::normalise_clause(b)).or_insert((0, b)).0 += 1;
    }
    let mut have: BTreeMap<String, (usize, &str)> = BTreeMap::new();
    for a in actual {
        have.entry(rust::normalise_clause(a)).or_insert((0, a)).0 += 1;
    }
    for (k, (n, text)) in &have {
        let w = want.get(k).map(|x| x.0).unwrap_or(0);
        if *n > w {
            f.error(
                loc,
                format!("{func}: {what} clause '{text}' is not in the bound contract"),
            );
        }
    }
    for (k, (n, text)) in &want {
        let h = have.get(k).map(|x| x.0).unwrap_or(0);
        if *n > h {
            f.error(
                loc,
                format!("{func}: bound {what} clause '{text}' is missing"),
            );
        }
    }
}

/// The crate root files, relative to the config directory: the `[lib]`
/// and `[[bin]]` paths in the Cargo.toml next to the configuration, or
/// Cargo's defaults (`src/lib.rs`, `src/main.rs`).
fn crate_roots(p: &Project) -> Vec<String> {
    let mut roots = Vec::new();
    let manifest = std::fs::read_to_string(p.loaded.resolve("Cargo.toml"))
        .ok()
        .and_then(|t| t.parse::<toml::Table>().ok());
    let norm = |s: &str| s.trim_start_matches("./").replace('\\', "/");
    match manifest
        .as_ref()
        .and_then(|m| m.get("lib"))
        .and_then(|l| l.get("path"))
        .and_then(|v| v.as_str())
    {
        Some(path) => roots.push(norm(path)),
        None => roots.push("src/lib.rs".into()),
    }
    roots.push("src/main.rs".into());
    if let Some(bins) = manifest
        .as_ref()
        .and_then(|m| m.get("bin"))
        .and_then(|b| b.as_array())
    {
        for b in bins {
            if let Some(path) = b.get("path").and_then(|v| v.as_str()) {
                roots.push(norm(path));
            }
        }
    }
    // Binaries Cargo discovers on its own (unless `autobins = false`):
    // src/bin/<name>.rs and src/bin/<name>/main.rs.
    let autobins = manifest
        .as_ref()
        .and_then(|m| m.get("package"))
        .and_then(|pk| pk.get("autobins"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if autobins {
        for s in &p.sources {
            let Some(rest) = s.rel.strip_prefix("src/bin/") else {
                continue;
            };
            let parts: Vec<&str> = rest.split('/').collect();
            let auto = match parts.as_slice() {
                [file] => file.ends_with(".rs"),
                [_, "main.rs"] => true,
                _ => false,
            };
            if auto && !roots.contains(&s.rel) {
                roots.push(s.rel.clone());
            }
        }
    }
    roots
}

/// The module path of a source file, for example `src/spec.rs` -> `crate::spec`
/// and `src/a/mod.rs` -> `crate::a`. None for the crate root.
fn module_path(src: &str, rel: &str) -> Option<String> {
    let src = src.trim_start_matches("./").trim_end_matches('/');
    let inner = rel
        .strip_prefix(src)?
        .trim_start_matches('/')
        .strip_suffix(".rs")?;
    let mut parts: Vec<&str> = inner.split('/').collect();
    if parts.last() == Some(&"mod") {
        parts.pop();
    }
    if parts.is_empty() || parts == ["lib"] || parts == ["main"] {
        return None;
    }
    Some(format!("crate::{}", parts.join("::")))
}
