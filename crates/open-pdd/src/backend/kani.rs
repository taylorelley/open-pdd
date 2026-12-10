//! The Kani backend: Rust bounded model checking with Kani.
//!
//! Kani verifies plain Rust: every source file under `[sources] src` is
//! verified (there is no `verus!` macro boundary), contracts are checked by
//! proof harnesses rather than by `requires`/`ensures` header clauses, and
//! the verdict comes from Kani's `VERIFICATION SUCCESSFUL` /
//! `VERIFICATION FAILED` output.

use super::{Backend, ContractClauses, ContractContext, MutantOutcome, VerifyParse};
use crate::gates::tools::run_command;
use crate::rust::{self, FnHeader};
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

/// Kani and Rust constructs that add unchecked assumptions, weaken the
/// proof obligation, or let the proved code differ from the shipped code.
pub const ESCAPE_HATCHES: &[&str] = &[
    // kani::assume, a bare assume() through `use kani::*`, an import
    // renaming it, core::intrinsics::assume.
    r"\bassume\b",
    r"\bassert_unchecked\b",
    // any_where(pred) is any() constrained by an assumption.
    r"\bany_where\b",
    r"kani\s*::\s*unwind",
    r"kani\s*::\s*sky",
    r"kani\s*::\s*stub",
    // Inverts a harness: it passes only if the checks fail.
    r"\bshould_panic\b",
    // Code that differs under Kani: cfg!(kani), #[cfg(kani)],
    // #[cfg(not(kani))], cfg_attr(kani, ...). The plain #[cfg(kani)]
    // wrapper on a harness module is exempt (see escape_exempt).
    r"\bcfg(?:_attr)?\s*!?\s*\(.*?\bkani\b[^)]*\)?",
    // Shadowing assert! turns every harness check into a no-op.
    r"macro_rules\s*!\s*(?:assert|assert_eq|assert_ne)\b",
    r"\bas\s+(?:assert|assert_eq|assert_ne)\b",
    // Importing a macro named assert (use dep::assert;, or through
    // #[macro_use]) shadows the standard one in the same way.
    r"\buse\b.*\b(?:assert|assert_eq|assert_ne)\b",
    r"\bmacro_use\b",
    r"\bunreachable_unchecked\b",
    r"\bunsafe\b",
];

fn cfg_kani_mod_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^\s*#\s*\[\s*cfg\s*\(\s*kani\s*\)\s*\]\s*((pub(\s*\([^)]*\))?\s+)?mod\s+\w+.*)?$",
        )
        .unwrap()
    })
}

fn mod_item_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(pub(\s*\([^)]*\))?\s+)?mod\s+\w+").unwrap())
}

/// The doc tag that binds a harness to a core function, e.g.
/// `/// Harness: write`. The word boundary keeps `Harness: read` from
/// matching `Harness: read_all`.
fn harness_tag_re(name: &str) -> Regex {
    Regex::new(&format!(r"Harness:\s*{}\b", regex::escape(name))).unwrap()
}

fn fn_item_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bfn\s+(?:r#)?([A-Za-z_][A-Za-z0-9_]*)").unwrap())
}

fn proof_attr_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"#\s*\[\s*kani\s*::\s*proof\s*\]").unwrap())
}

/// Attributes that can stop a harness from being compiled or run by
/// `cargo kani`.
fn hiding_attr_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"#\s*!?\s*\[\s*(cfg|cfg_attr|test|ignore)\b[^\]]*\]?").unwrap())
}

/// Statements that end a harness before the checks after them run.
fn early_exit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\breturn\b|process\s*::\s*exit\b|\babort\s*\(").unwrap())
}

fn assert_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bassert\s*!\s*\(").unwrap())
}

/// What one harness contributes to the bound contract.
#[derive(Default)]
struct Harness {
    /// Clauses asserted unconditionally (top-level statements).
    asserts: Vec<String>,
    warnings: Vec<String>,
    errors: Vec<String>,
}

/// Read the harness whose tag ends at byte `tag_end` of `s`, for core
/// function `target`.
fn read_harness(s: &crate::project::SourceFile, tag_end: usize, target: &str) -> Harness {
    let mut out = Harness::default();
    let code = &s.code;
    let masked = rust::mask_attrs_and_literals(code);
    let at = |off: usize| format!("{}:{}", s.rel, rust::line_of(code, off));
    let Some(m) = fn_item_re().captures(&masked[tag_end..]) else {
        out.errors.push(format!(
            "{target}: the 'Harness: {target}' tag at {} is not followed by a function",
            at(tag_end)
        ));
        return out;
    };
    let fn_start = tag_end + m.get(0).unwrap().start();
    let harness_name = m[1].to_string();
    // Between the tag and the fn there may be only attributes and
    // modifiers, not another item.
    if masked[tag_end..fn_start].contains([';', '{', '}']) {
        out.errors.push(format!(
            "{target}: the 'Harness: {target}' tag at {} is not directly above a function",
            at(tag_end)
        ));
        return out;
    }
    let attrs = &code[tag_end..fn_start];
    if !proof_attr_re().is_match(attrs) {
        out.errors.push(format!(
            "{target}: harness '{harness_name}' at {} is not marked #[kani::proof], so `cargo kani` never runs it",
            at(fn_start)
        ));
    }
    if let Some(a) = hiding_attr_re().find(attrs) {
        out.errors.push(format!(
            "{target}: harness '{harness_name}' at {} carries '{}', which can stop `cargo kani` from running it",
            at(fn_start),
            a.as_str().trim()
        ));
    }
    // The body: the first '{' after the parameter list, to its match.
    let b = masked.as_bytes();
    let after_name = fn_start + m.get(0).unwrap().len();
    let Some(open_paren) = masked[after_name..].find('(').map(|i| after_name + i) else {
        out.errors
            .push(format!("{target}: cannot read harness '{harness_name}'"));
        return out;
    };
    let Some(close_paren) = matching_paren(b, open_paren) else {
        out.errors
            .push(format!("{target}: cannot read harness '{harness_name}'"));
        return out;
    };
    let Some(open) = masked[close_paren..].find('{').map(|i| close_paren + i) else {
        out.errors
            .push(format!("{target}: harness '{harness_name}' has no body"));
        return out;
    };
    let Some(close) = matching_paren(b, open) else {
        out.errors
            .push(format!("{target}: cannot read harness '{harness_name}'"));
        return out;
    };
    let body_masked = &masked[open + 1..close];
    let body_code = &code[open + 1..close];

    if let Some(e) = early_exit_re().find(body_masked) {
        out.errors.push(format!(
            "{target}: harness '{harness_name}' uses '{}' at {}, so checks after it may never run",
            e.as_str().trim(),
            at(open + 1 + e.start())
        ));
    }
    if let Some(a) = Regex::new(r"#\s*!?\s*\[").unwrap().find(body_code) {
        out.errors.push(format!(
            "{target}: harness '{harness_name}' has an attribute inside its body at {}; an attribute can remove a statement from the build",
            at(open + 1 + a.start())
        ));
    }
    let call = Regex::new(&format!(r"\b{}\s*\(", regex::escape(target))).unwrap();
    if !call.is_match(body_masked) {
        out.errors.push(format!(
            "{target}: harness '{harness_name}' at {} never calls '{target}', so it proves nothing about it",
            at(fn_start)
        ));
    }

    // Which top-level asserts check the target: by the time the assert
    // runs, its clause must call the target or use a value that came from
    // a call to it (its result, or a receiver or &mut argument it may have
    // changed). An assert over unrelated values proves nothing about the
    // target even if the harness calls it elsewhere.
    let linked = linked_asserts(body_masked, target);

    // Only asserts that are top-level statements of the body count: an
    // assert inside a block (if, match, loop, closure) may never run.
    let bb = body_masked.as_bytes();
    for am in assert_re().find_iter(body_masked) {
        let open_arg = am.end() - 1;
        let Some(close_arg) = matching_paren(bb, open_arg) else {
            continue;
        };
        let clause = body_code[open_arg + 1..close_arg].trim().to_string();
        let depth = depth_at(bb, am.start());
        let prev = body_masked[..am.start()]
            .trim_end()
            .chars()
            .last()
            .unwrap_or('{');
        if depth == 0 && matches!(prev, ';' | '{' | '}') {
            if !linked.contains(&am.start()) {
                out.errors.push(format!(
                    "{target}: assert!({clause}) at {} in harness '{harness_name}' uses no value produced or changed by a call to '{target}', so it does not check '{target}'",
                    at(open + 1 + am.start())
                ));
            }
            out.asserts.push(clause);
        } else {
            out.warnings.push(format!(
                "{target}: assert!({clause}) at {} is not a top-level statement of harness '{harness_name}', so Kani may never reach it; it does not count toward the bound contract",
                at(open + 1 + am.start())
            ));
        }
    }
    out
}

/// Offsets (in `body`) of the top-level assert statements whose clause
/// calls `target` or names a variable tainted by a call to it. A
/// statement-by-statement approximation of dataflow: a call taints its
/// receiver (`r.target(..)`) and every `&mut x` argument; `let x = e` and
/// `x = e` taint `x` exactly when `e` calls the target or names a tainted
/// variable, so rebinding a name to an unrelated value clears it.
fn linked_asserts(body: &str, target: &str) -> std::collections::BTreeSet<usize> {
    use std::collections::{BTreeSet, HashSet};
    let call = Regex::new(&format!(r"\b{}\s*\(", regex::escape(target))).unwrap();
    let recv = Regex::new(&format!(
        r"\b([A-Za-z_][A-Za-z0-9_]*)\s*\.\s*{}\s*\(",
        regex::escape(target)
    ))
    .unwrap();
    let mut_arg = Regex::new(r"&\s*mut\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    let let_re =
        Regex::new(r"^\s*let\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*(?::[^=]*)?=([^=].*)$")
            .unwrap();
    let assign_re = Regex::new(r"^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=([^=].*)$").unwrap();
    let ident = Regex::new(r"[A-Za-z_][A-Za-z0-9_]*").unwrap();

    let mut tainted: HashSet<String> = HashSet::new();
    let mut linked = BTreeSet::new();
    let b = body.as_bytes();
    let mut depth = 0i32;
    let mut start = 0usize;
    let mut stmts: Vec<(usize, usize)> = Vec::new();
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' => depth -= 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    stmts.push((start, i + 1));
                    start = i + 1;
                }
            }
            b';' if depth == 0 => {
                stmts.push((start, i + 1));
                start = i + 1;
            }
            _ => {}
        }
    }
    stmts.push((start, b.len()));
    let mentions_taint = |text: &str, tainted: &HashSet<String>| {
        ident.find_iter(text).any(|w| tainted.contains(w.as_str()))
    };
    for (from, to) in stmts {
        let raw = &body[from..to];
        let text = raw.trim().trim_end_matches(';');
        if text.is_empty() {
            continue;
        }
        let lead = from + (raw.len() - raw.trim_start().len());
        if assert_re().find(text).is_some_and(|m| m.start() == 0) {
            if call.is_match(text) || mentions_taint(text, &tainted) {
                linked.insert(lead);
            }
            continue;
        }
        let calls = call.is_match(text);
        if let Some(c) = let_re.captures(text).or_else(|| assign_re.captures(text)) {
            let rhs = &c[2];
            if call.is_match(rhs) || mentions_taint(rhs, &tainted) {
                tainted.insert(c[1].to_string());
            } else {
                tainted.remove(&c[1]);
            }
        }
        if calls {
            for r in recv.captures_iter(text) {
                tainted.insert(r[1].to_string());
            }
            for m in mut_arg.captures_iter(text) {
                tainted.insert(m[1].to_string());
            }
        }
    }
    linked
}

/// Bracket depth at byte `pos` of `b`, counting from 0 at the start.
fn depth_at(b: &[u8], pos: usize) -> i32 {
    let mut d = 0;
    for &c in &b[..pos] {
        match c {
            b'(' | b'[' | b'{' => d += 1,
            b')' | b']' | b'}' => d -= 1,
            _ => {}
        }
    }
    d
}

/// Problems with the file a harness lives in: `cargo kani` must compile
/// it, and nothing in it may hide a harness behind a cfg.
fn harness_file_errors(
    s: &crate::project::SourceFile,
    sources: &[crate::project::SourceFile],
    target: &str,
) -> Vec<String> {
    let mut errors = Vec::new();
    // Any cfg other than the plain #[cfg(kani)] wrapper can hide the
    // harness (or the module holding it) from `cargo kani`.
    for (n, line) in s.code.lines().enumerate() {
        for a in hiding_attr_re().find_iter(line) {
            if cfg_kani_mod_re().is_match(a.as_str())
                || a.as_str().replace(' ', "") == "#[cfg(kani)]"
            {
                continue;
            }
            errors.push(format!(
                "{target}: {}:{} has '{}' in a harness file; only the plain #[cfg(kani)] wrapper is allowed, so no harness can be hidden from `cargo kani`",
                s.rel,
                n + 1,
                a.as_str().trim()
            ));
        }
    }
    // `use` items in a harness file: none may name an assertion macro (it
    // would shadow the standard one), and glob imports may come only from
    // this crate or kani, since a dependency's glob could bring one in.
    let masked_file = rust::mask_attrs_and_literals(&s.code);
    let use_item = Regex::new(r"\buse\b[^;]*;").unwrap();
    let assert_name = Regex::new(r"\b(?:assert|assert_eq|assert_ne)\b").unwrap();
    for u in use_item.find_iter(&masked_file) {
        let item: String = u.as_str().chars().filter(|c| !c.is_whitespace()).collect();
        let line = rust::line_of(&s.code, u.start());
        if assert_name.is_match(u.as_str()) {
            errors.push(format!(
                "{target}: {}:{line} imports an assertion macro by name; harness asserts must be the standard assert!",
                s.rel
            ));
        }
        let path = item
            .trim_start_matches("pub")
            .trim_start_matches("use")
            .trim_end_matches(';');
        let local = ["crate::", "self::", "super::", "kani::", "::kani::"]
            .iter()
            .any(|p| path.starts_with(p));
        if item.contains('*') && !local {
            errors.push(format!(
                "{target}: {}:{line} glob-imports '{path}' in a harness file; a dependency's glob could shadow assert!, so import names explicitly",
                s.rel
            ));
        }
    }
    // The file must be part of the crate: the crate root, or a module
    // that some source declares with `mod <name>;`.
    let path = std::path::Path::new(&s.rel);
    let stem = path.file_stem().and_then(|x| x.to_str()).unwrap_or("");
    let module = if stem == "mod" {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|x| x.to_str())
            .unwrap_or("")
    } else {
        stem
    };
    if !matches!(module, "lib" | "main") {
        let decl = Regex::new(&format!(r"\bmod\s+(?:r#)?{}\s*;", regex::escape(module))).unwrap();
        let mut declared = false;
        for o in sources {
            let masked = rust::mask_attrs_and_literals(&o.code);
            for d in decl.find_iter(&masked) {
                declared = true;
                // Attributes on the declaration: only #[cfg(kani)] is allowed.
                let from = masked[..d.start()]
                    .rfind([';', '{', '}'])
                    .map(|p| p + 1)
                    .unwrap_or(0);
                let attrs = &o.code[from..d.start()];
                for a in hiding_attr_re().find_iter(attrs) {
                    if a.as_str().replace(' ', "") != "#[cfg(kani)]" {
                        errors.push(format!(
                            "{target}: the module declaration for {} in {} carries '{}', which can stop `cargo kani` from compiling it",
                            s.rel,
                            o.rel,
                            a.as_str().trim()
                        ));
                    }
                }
            }
        }
        if !declared {
            errors.push(format!(
                "{target}: {} holds a harness but no source declares `mod {module};`, so `cargo kani` never compiles it",
                s.rel
            ));
        }
    }
    errors
}

/// Index of the paren matching the one at `open`.
fn matching_paren(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (k, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// (verified, failed) from the " ** <failed> of <total> failed" line.
fn summary_counts(output: &str) -> Option<(u64, u64)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\*\*\s+(\d+) of (\d+) failed").unwrap());
    re.captures(output).map(|c| {
        let failed: u64 = c[1].parse().unwrap_or(0);
        let total: u64 = c[2].parse().unwrap_or(0);
        (total.saturating_sub(failed), failed)
    })
}

pub struct Kani;

impl Backend for Kani {
    fn name(&self) -> &'static str {
        "kani"
    }
    fn display_name(&self) -> &'static str {
        "Kani"
    }

    fn escape_patterns(&self) -> &'static [&'static str] {
        ESCAPE_HATCHES
    }
    fn verified_source(&self, _code: &str) -> bool {
        // Kani verifies plain Rust: every source under src is verified.
        true
    }
    fn unverified_source_message(&self) -> String {
        // Unreachable for Kani (every source is verified), kept for the trait.
        "listed as a spec or core file but Kani does not verify it".into()
    }

    fn is_spec_fn(&self, h: &FnHeader) -> bool {
        // In a Kani project the locked spec predicates are public plain
        // functions in the spec files.
        h.kind == crate::rust::FnKind::Exec && h.public
    }
    fn spec_fn_syntax(&self, _h: &FnHeader) -> bool {
        // Plain Rust has no spec-function syntax to flag.
        false
    }
    fn is_contract_target(&self, h: &FnHeader) -> bool {
        h.kind == crate::rust::FnKind::Exec && h.public
    }
    fn contract_clauses(&self, h: &FnHeader, ctx: ContractContext) -> ContractClauses {
        // Kani functions carry no header clauses: the bound contract is the
        // set of assert! arguments in the function's proof harnesses. All
        // bound clauses go in `ensures`; a non-empty `requires` binding is
        // rejected by the gate's comparison (actual requires is empty).
        //
        // A harness counts only if `cargo kani` runs it and the asserts
        // run in it: it lives in a compiled source under src (not tests/),
        // carries #[kani::proof], is not hidden by a cfg, calls the bound
        // function, does not return early, and asserts each bound clause
        // as a top-level statement.
        let tag = harness_tag_re(&h.name);
        let mut c = ContractClauses {
            requires: Vec::new(),
            ensures: Vec::new(),
            warnings: Vec::new(),
            errors: Vec::new(),
        };
        for t in ctx.tests {
            if tag.is_match(&t.text) {
                c.errors.push(format!(
                    "{}: 'Harness: {}' in {} is under the tests directory, which `cargo kani` does not run; put proof harnesses under src",
                    h.name, h.name, t.rel
                ));
            }
        }
        let mut found = false;
        for s in ctx.sources {
            let mut in_file = false;
            for m in tag.find_iter(&s.text) {
                found = true;
                in_file = true;
                let hv = read_harness(s, m.end(), &h.name);
                c.ensures.extend(hv.asserts);
                c.warnings.extend(hv.warnings);
                c.errors.extend(hv.errors);
            }
            if in_file {
                c.errors
                    .extend(harness_file_errors(s, ctx.sources, &h.name));
            }
        }
        if !found {
            c.errors.push(format!(
                "{}: no proof harness found; add a function under src whose doc line is 'Harness: {}' with #[kani::proof], asserting the bound clauses",
                h.name, h.name
            ));
        }
        c
    }

    fn escape_exempt(&self, line: &str, next: &str) -> bool {
        // The plain #[cfg(kani)] wrapper on a module of harnesses: it can
        // only add proof code, not change what the shipped build runs.
        let Some(c) = cfg_kani_mod_re().captures(line) else {
            return false;
        };
        c.get(1).is_some() || mod_item_re().is_match(next)
    }

    fn proved_meaning(&self) -> String {
        "Kani checks the bound clauses in proof harnesses, for every input the harness allows, within its bounds".into()
    }

    fn default_verify_command(&self, _l: &crate::config::Loaded, _files: &[String]) -> Vec<String> {
        vec!["cargo".into(), "kani".into()]
    }
    fn parse_verify(&self, output: &str) -> VerifyParse {
        // Kani 0.68 reports one verdict line per run:
        // "VERIFICATION:- SUCCESSFUL" or "VERIFICATION:- FAILED", plus a
        // " ** <failed> of <total> failed" summary line. (Captured from
        // real runs; the fixtures in tests/fixtures/kani-output/ are the
        // recorded outputs these parsers are tested against.)
        let failed = output.contains("VERIFICATION:- FAILED");
        let successful = output.contains("VERIFICATION:- SUCCESSFUL");
        let (results, summary) = if successful && !failed {
            let counts = summary_counts(output).unwrap_or((1, 0));
            (
                vec![counts],
                format!("verification successful ({} checks)", counts.0 + counts.1),
            )
        } else if failed {
            let counts = summary_counts(output).unwrap_or((0, 1));
            (
                vec![counts],
                format!(
                    "verification failed ({} of {} checks failed)",
                    counts.1,
                    counts.0 + counts.1
                ),
            )
        } else {
            (Vec::new(), "no verification result".to_string())
        };
        let errors: u64 = results.iter().map(|r| r.1).sum();
        VerifyParse {
            results,
            errors,
            unknown: 0,
            summary,
        }
    }
    fn no_result_message(&self) -> String {
        "no 'VERIFICATION:- SUCCESSFUL' or 'VERIFICATION:- FAILED' line in the Kani output".into()
    }
    fn mutant_outcome(&self, ok: bool, output: &str) -> MutantOutcome {
        if output.contains("VERIFICATION:- FAILED") {
            MutantOutcome::VerificationError
        } else if ok {
            MutantOutcome::Survived
        } else {
            MutantOutcome::Invalid
        }
    }
    fn locates_functions(&self) -> bool {
        // Kani failure output does not reliably map locations to the named
        // proof functions the way Verus does; spec mutants are not
        // supported for Kani in this version.
        false
    }
    fn failing_functions(&self, _output: &str, _text: &str, _file_suffix: &str) -> Vec<String> {
        Vec::new()
    }

    fn tool_version(&self, cwd: &Path) -> Option<String> {
        let r = run_command(&["cargo".into(), "kani".into(), "--version".into()], cwd).ok()?;
        let lines: Vec<String> = r
            .output
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("Kani Rust Verifier") || l.starts_with("CBMC"))
            .map(String::from)
            .collect();
        (!lines.is_empty()).then(|| lines.join(", "))
    }
    fn install_hint(&self) -> String {
        "Install the Kani release pinned in toolchain/kani.env (see the kani job in .github/workflows/verify.yml) and put cargo-kani on PATH.".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Role, SourceFile};

    /// Recorded from real `cargo kani` runs (Kani 0.68.0, nightly
    /// 2026-08-21); see tests/fixtures/kani-output/.
    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/kani-output/{name}.txt",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn source(rel: &str, text: &str) -> SourceFile {
        SourceFile {
            rel: rel.into(),
            text: text.into(),
            code: rust::strip_comments(text),
            role: Role::Other,
            verified: true,
        }
    }

    #[test]
    fn parses_recorded_successful_run() {
        let out = fixture("success");
        let p = Kani.parse_verify(&out);
        assert_eq!(p.errors, 0, "{}", p.summary);
        assert!(!p.results.is_empty());
        assert!(p.summary.starts_with("verification successful"));
        assert_eq!(Kani.mutant_outcome(true, &out), MutantOutcome::Survived);
    }

    #[test]
    fn parses_recorded_failed_run() {
        let out = fixture("failure");
        let p = Kani.parse_verify(&out);
        assert_eq!(p.errors, 1, "{}", p.summary);
        assert!(p.summary.starts_with("verification failed"));
        assert_eq!(
            Kani.mutant_outcome(false, &out),
            MutantOutcome::VerificationError
        );
    }

    #[test]
    fn output_without_a_verdict_has_no_result() {
        let out = "error[E0425]: cannot find value `x`";
        let p = Kani.parse_verify(out);
        assert!(p.results.is_empty());
        assert!(Kani.no_result_message().contains("VERIFICATION:-"));
        assert_eq!(Kani.mutant_outcome(false, out), MutantOutcome::Invalid);
    }

    #[test]
    fn description_lines_alone_are_not_a_verdict() {
        // Even a successful run prints "- Description: assertion failed..."
        // lines describing the harness's checks; only the verdict line counts.
        let out = " - Description: \"assertion failed: whatever\"\nSUMMARY:\n ** 0 of 1 failed\n";
        assert!(Kani.parse_verify(out).results.is_empty());
    }

    fn target(name: &str) -> FnHeader {
        crate::rust::fn_headers(&format!("pub fn {name}(x: u8) -> u8 {{ x }}"))
            .into_iter()
            .next()
            .unwrap()
    }

    fn clauses_from(rel: &str, text: &str, name: &str) -> ContractClauses {
        let s = source(rel, text);
        let ctx = ContractContext {
            sources: std::slice::from_ref(&s),
            tests: &[],
        };
        Kani.contract_clauses(&target(name), ctx)
    }

    #[test]
    fn contract_clauses_come_from_the_harness() {
        let harness = r#"
/// Harness: add_one
#[kani::proof]
fn proof_add_one() {
    let x: u8 = any();
    assert!(add_one_post(x, add_one(x)));
    let y = add_one(x);
    assert!(add_one_bounded(y));
}
"#;
        let clauses = clauses_from("src/lib.rs", harness, "add_one");
        assert_eq!(clauses.requires, Vec::<String>::new());
        assert_eq!(
            clauses.ensures,
            vec!["add_one_post(x, add_one(x))", "add_one_bounded(y)"]
        );
        assert!(clauses.warnings.is_empty(), "{:?}", clauses.warnings);
        assert!(clauses.errors.is_empty(), "{:?}", clauses.errors);
    }

    #[test]
    fn missing_harness_is_an_error() {
        let clauses = clauses_from("src/lib.rs", "// nothing here\n", "add_one");
        assert_eq!(clauses.errors.len(), 1, "{:?}", clauses.errors);
        assert!(clauses.errors[0].contains("Harness: add_one"));
    }

    #[test]
    fn a_harness_under_tests_does_not_count() {
        let harness = "/// Harness: add_one\n#[kani::proof]\nfn p() { assert!(q(add_one(1))); }\n";
        let t = source("tests/h.rs", harness);
        let ctx = ContractContext {
            sources: &[],
            tests: std::slice::from_ref(&t),
        };
        let clauses = Kani.contract_clauses(&target("add_one"), ctx);
        assert!(clauses.ensures.is_empty());
        assert!(
            clauses.errors.iter().any(|e| e.contains("does not run")),
            "{:?}",
            clauses.errors
        );
    }

    #[test]
    fn one_harness_does_not_collect_another_s_asserts() {
        let two = r#"
/// Harness: first
#[kani::proof]
fn proof_first() {
    assert!(p(first(x)));
}

/// Harness: second
#[kani::proof]
fn proof_second() {
    assert!(q(second(x)));
}
"#;
        let clauses = clauses_from("src/lib.rs", two, "first");
        assert_eq!(clauses.ensures, vec!["p(first(x))"]);
    }

    #[test]
    fn a_tag_for_a_longer_name_is_not_this_function_s_harness() {
        // `Harness: read_all` must not be read as `Harness: read`.
        let text = r#"
/// Harness: read_all
#[kani::proof]
fn proof_read_all() {
    assert!(all(read_all()));
}

/// Harness: read
#[kani::proof]
fn proof_read() {
    assert!(one(read()));
}
"#;
        let clauses = clauses_from("src/lib.rs", text, "read");
        assert_eq!(clauses.ensures, vec!["one(read())"]);
        assert!(clauses.errors.is_empty(), "{:?}", clauses.errors);
    }

    #[test]
    fn an_assert_unrelated_to_the_target_is_rejected() {
        // The harness calls f, but asserts over a constant.
        let text = r#"
/// Harness: f
#[kani::proof]
fn proof_f() {
    let x = f(any());
    let y = 5;
    assert!(p(y));
}
"#;
        let c = clauses_from("src/lib.rs", text, "f");
        assert!(
            c.errors.iter().any(|e| e.contains("does not check 'f'")),
            "{:?}",
            c.errors
        );
    }

    #[test]
    fn state_changed_by_the_target_links_later_asserts() {
        let text = r#"
/// Harness: write
#[kani::proof]
fn proof_write() {
    let mut r = Ring::new();
    let before = r.count();
    let wrote = r.write(any());
    let after = r.count();
    assert!(post(before, wrote, after));
    let after = 3;
    assert!(q(after));
}
"#;
        let c = clauses_from("src/lib.rs", text, "write");
        // The first assert uses wrote and after; the second uses a
        // rebound, unrelated `after`.
        assert_eq!(c.errors.len(), 1, "{:?}", c.errors);
        assert!(c.errors[0].contains("q(after)"), "{:?}", c.errors);
    }

    #[test]
    fn importing_an_assert_macro_is_rejected() {
        let text = "use dep::{\n    assert,\n};\nuse other::*;\n/// Harness: f\n#[kani::proof]\nfn proof_f() { let y = f(1); assert!(p(y)); }\n";
        let c = clauses_from("src/lib.rs", text, "f");
        assert!(
            c.errors.iter().any(|e| e.contains("assertion macro")),
            "{:?}",
            c.errors
        );
        assert!(
            c.errors
                .iter()
                .any(|e| e.contains("glob-imports 'other::*'")),
            "{:?}",
            c.errors
        );
    }

    #[test]
    fn nested_asserts_do_not_count() {
        let text = r#"
/// Harness: f
#[kani::proof]
fn proof_f() {
    let x = f(1);
    if x > 0 { assert!(p(x)); }
    match x { _ => assert!(q(x)) }
    let c = || assert!(r(x));
    assert!(s(x));
}
"#;
        let clauses = clauses_from("src/lib.rs", text, "f");
        assert_eq!(clauses.ensures, vec!["s(x)"]);
        assert_eq!(clauses.warnings.len(), 3, "{:?}", clauses.warnings);
    }

    #[test]
    fn a_harness_file_outside_the_module_tree_is_rejected() {
        let text = "/// Harness: f\n#[kani::proof]\nfn proof_f() { assert!(p(f(1))); }\n";
        let clauses = clauses_from("src/orphan.rs", text, "f");
        assert!(
            clauses.errors.iter().any(|e| e.contains("mod orphan;")),
            "{:?}",
            clauses.errors
        );
    }

    #[test]
    fn the_cfg_kani_module_wrapper_is_exempt_and_nothing_else() {
        assert!(Kani.escape_exempt("#[cfg(kani)]", "mod verification {"));
        assert!(Kani.escape_exempt("#[cfg(kani)] mod verification {", ""));
        assert!(Kani.escape_exempt("#[cfg(kani)]", "pub(crate) mod proofs;"));
        assert!(!Kani.escape_exempt("#[cfg(kani)]", "fn count() -> usize {"));
        assert!(!Kani.escape_exempt("#[cfg(not(kani))]", "mod verification {"));
        assert!(!Kani.escape_exempt("if cfg!(kani) { 1 } else { 2 }", ""));
    }
}
