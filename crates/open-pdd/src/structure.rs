//! What the compiler and the prover actually read.
//!
//! The other gates read the files listed in the configuration. This module
//! checks that those are the files that get built, and that nothing around
//! them changes what the prover sees: the module tree from the crate roots,
//! attributes, conditional compilation, macros, code outside `verus!`,
//! manifests and Cargo configuration. It allows constructs known to be
//! safe and reports everything else, so a construct nobody thought of is a
//! finding, not a gap. Findings are reported by the `escape-hatch` gate.

use crate::project::{Project, Role, SourceFile};
use crate::rust;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// A problem at a line of a file. One with `tag_line` may be accepted by a
/// `TRUSTED: <ID>` tag on that line or the one before it; the others mean
/// the gates cannot tell what is built, which no register entry can excuse.
pub struct Problem {
    pub file: String,
    pub line: usize,
    pub message: String,
    pub taggable: bool,
}

/// Attributes that do not change what is compiled or what is proved.
const SAFE_ATTRS: &[&str] = &[
    "allow",
    "auto",
    "deny",
    "deprecated",
    "doc",
    "expect",
    "forbid",
    "inline",
    "must_use",
    "non_exhaustive",
    "repr",
    "rustfmt::skip",
    "test",
    "trigger",
    "warn",
    "verifier::bit_vector",
    "verifier::ext_equal",
    "verifier::inline",
    "verifier::integer_ring",
    "verifier::loop_isolation",
    "verifier::nonlinear",
    "verifier::opaque",
    "verifier::reject_recursive_types",
    "verifier::rlimit",
    "verifier::type_invariant",
];

/// Derives from the standard library or Verus. Any other derive runs a
/// procedural macro that can write code nobody reviews.
const SAFE_DERIVES: &[&str] = &[
    "Clone",
    "Copy",
    "Debug",
    "Default",
    "Eq",
    "Hash",
    "Ord",
    "PartialEq",
    "PartialOrd",
    "Structural",
];

/// Macros allowed in verified files: Verus's own, and standard macros that
/// Verus either models or refuses.
const SAFE_MACROS: &[&str] = &[
    "assert",
    "assert_by_contradiction",
    "assert_maps_equal",
    "assert_multisets_equal",
    "assert_seqs_equal",
    "assert_sets_equal",
    "calc",
    "debug_assert",
    "imap",
    "iset",
    "map",
    "matches",
    "panic",
    "seq",
    "set",
    "unreachable",
    "vec",
    "verus",
];

/// First path segments a verified file may import from.
const SAFE_USE_ROOTS: &[&str] = &[
    "alloc",
    "builtin",
    "builtin_macros",
    "core",
    "crate",
    "self",
    "std",
    "super",
    "verus_builtin",
    "verus_builtin_macros",
    "vstd",
];

fn norm(s: &str) -> String {
    s.trim_start_matches("./").replace('\\', "/")
}

/// The crate root files, relative to the config directory: the `[lib]` and
/// `[[bin]]` paths in the Cargo.toml next to the configuration, or Cargo's
/// defaults (`src/lib.rs`, `src/main.rs`, `src/bin/*`).
pub fn crate_roots(p: &Project) -> Vec<String> {
    let mut roots = Vec::new();
    let manifest = manifest(&p.loaded.resolve("Cargo.toml"));
    let path_of = |t: &toml::Value| t.get("path").and_then(|v| v.as_str()).map(norm);
    let m = manifest.as_ref();
    roots.push(
        m.and_then(|m| m.get("lib"))
            .and_then(path_of)
            .unwrap_or_else(|| "src/lib.rs".into()),
    );
    roots.push("src/main.rs".into());
    roots.extend(
        m.and_then(|m| m.get("bin"))
            .and_then(|b| b.as_array())
            .into_iter()
            .flatten()
            .filter_map(path_of),
    );
    // Binaries Cargo discovers on its own (unless `autobins = false`).
    let autobins = m
        .and_then(|m| m.get("package"))
        .and_then(|pk| pk.get("autobins"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if autobins {
        for s in &p.sources {
            let Some(rest) = s.rel.strip_prefix("src/bin/") else {
                continue;
            };
            let auto = match rest.split('/').collect::<Vec<_>>().as_slice() {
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

fn manifest(path: &Path) -> Option<toml::Table> {
    std::fs::read_to_string(path).ok()?.parse().ok()
}

/// Every problem with how the crate is put together (Rust backends only).
pub fn check(p: &Project) -> Vec<Problem> {
    let mut out = Vec::new();
    if p.loaded.cfg.backend.language != "rust" {
        return out;
    }
    let verus = p.backend.name() == "verus";
    let roots = crate_roots(p);
    let tree = module_tree(p, &roots, &mut out);
    let strict = strict_files(p, &tree);
    for s in &p.sources {
        let view = rust::mask_literals_outside_attrs(&s.code);
        check_includes(s, &view, &mut out);
        if !verus {
            continue;
        }
        if s.verified || strict.contains(s.rel.as_str()) {
            check_attributes(s, &view, &mut out);
        }
        if s.verified {
            check_verified_text(s, &view, &mut out);
        }
    }
    check_manifests(p, verus, &mut out);
    out
}

/// Child file to declaring file, for every module file reached from a root.
fn module_tree(
    p: &Project,
    roots: &[String],
    out: &mut Vec<Problem>,
) -> BTreeMap<String, Option<String>> {
    let by_rel: BTreeMap<&str, &SourceFile> =
        p.sources.iter().map(|s| (s.rel.as_str(), s)).collect();
    let decl = Regex::new(r"\bmod\s+(?:r#)?([A-Za-z_][A-Za-z0-9_]*)\s*([;{])").unwrap();
    let mut tree: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut queue: Vec<(String, Option<String>)> = roots
        .iter()
        .filter(|r| by_rel.contains_key(r.as_str()))
        .map(|r| (r.clone(), None))
        .collect();
    if queue.is_empty() {
        out.push(Problem {
            file: p.loaded.config_rel(),
            line: 0,
            message: format!(
                "no crate root found ({}), so nothing shows which source files are compiled",
                roots.join(", ")
            ),
            taggable: false,
        });
        return tree;
    }
    while let Some((rel, parent)) = queue.pop() {
        if tree.contains_key(&rel) {
            continue;
        }
        tree.insert(rel.clone(), parent);
        let s = by_rel[rel.as_str()];
        let path = Path::new(&rel);
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let stem = path.file_stem().and_then(|x| x.to_str()).unwrap_or("");
        let base = if roots.contains(&rel) || stem == "mod" {
            dir
        } else {
            dir.join(stem)
        };
        let masked = rust::mask_attrs_and_literals(&s.code);
        for d in decl.captures_iter(&masked) {
            let at = d.get(0).unwrap().start();
            let mut dir = base.clone();
            for m in enclosing_modules(&masked, at) {
                dir = dir.join(m);
            }
            let found: Vec<String> = [
                dir.join(format!("{}.rs", &d[1])),
                dir.join(&d[1]).join("mod.rs"),
            ]
            .iter()
            .map(|c| c.to_string_lossy().replace('\\', "/"))
            .filter(|c| by_rel.contains_key(c.as_str()))
            .collect();
            if &d[2] == ";" {
                queue.extend(found.into_iter().map(|c| (c, Some(rel.clone()))));
            } else if let Some(f) = found.first() {
                out.push(Problem {
                    file: rel.clone(),
                    line: rust::line_of(&masked, at),
                    message: format!(
                        "module '{}' is written out here, so the compiler ignores {f}",
                        &d[1]
                    ),
                    taggable: false,
                });
            }
        }
    }
    for s in &p.sources {
        if tree.contains_key(&s.rel) {
            continue;
        }
        if s.role != Role::Other {
            out.push(Problem {
                file: s.rel.clone(),
                line: 0,
                message: "no `mod` declaration reaches this file from the crate root, so the compiler and the prover never read it".into(),
                taggable: false,
            });
        }
    }
    tree
}

/// Names of the inline modules around `at`, outermost first.
fn enclosing_modules(masked: &str, at: usize) -> Vec<String> {
    let b = masked.as_bytes();
    let head = Regex::new(r"\bmod\s+(?:r#)?([A-Za-z_][A-Za-z0-9_]*)\s*$").unwrap();
    let mut depth = 0i32;
    let mut out = Vec::new();
    for i in (0..at).rev() {
        match b[i] {
            b'}' => depth += 1,
            b'{' if depth > 0 => depth -= 1,
            b'{' => {
                if let Some(c) = head.captures(&masked[..i]) {
                    out.push(c[1].to_string());
                }
            }
            _ => {}
        }
    }
    out.reverse();
    out
}

/// Files between a crate root and a spec or core file: an attribute there
/// (`#[cfg(..)] mod spec;`, a crate-level `#![verifier::..]`) reaches the
/// verified code without touching its file.
fn strict_files(p: &Project, tree: &BTreeMap<String, Option<String>>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for s in p.sources.iter().filter(|s| s.role != Role::Other) {
        let mut cur = Some(s.rel.clone());
        while let Some(f) = cur {
            cur = tree.get(&f).cloned().flatten();
            if !out.insert(f) {
                break;
            }
        }
    }
    out
}

/// `#[path]` and `include!` bring in files the inventory does not show.
fn check_includes(s: &SourceFile, view: &str, out: &mut Vec<Problem>) {
    for (at, _, text) in attributes(view) {
        let bare: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let path = Regex::new(r"(^|[,(])path=").unwrap();
        if path.is_match(&bare) {
            out.push(Problem {
                file: s.rel.clone(),
                line: rust::line_of(view, at),
                message: "#[path] makes the compiler read a different file from the one reviewed; use the standard module layout".into(),
                taggable: false,
            });
        }
    }
    let masked = rust::mask_attrs_and_literals(view);
    for m in Regex::new(r"\binclude\s*!").unwrap().find_iter(&masked) {
        out.push(Problem {
            file: s.rel.clone(),
            line: rust::line_of(view, m.start()),
            message: "include! compiles text from another file, which no gate reads".into(),
            taggable: false,
        });
    }
}

/// Attributes as (start, end, text between the brackets).
fn attributes(view: &str) -> Vec<(usize, usize, String)> {
    let b = view.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'#' {
            let open = rust::attr_bracket(b, i);
            let close = (b.get(open) == Some(&b'['))
                .then(|| rust::matching_skipping_strings(b, open))
                .flatten();
            if let Some(close) = close {
                out.push((i, close + 1, view[open + 1..close].to_string()));
                i = close + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn check_attributes(s: &SourceFile, view: &str, out: &mut Vec<Problem>) {
    let test_mod = Regex::new(r"^(?:\s*#\s*\[[^\]]*\])*\s*mod\b").unwrap();
    let path_re = Regex::new(r"^\s*(?:::\s*)?\w+(?:\s*::\s*\w+)*").unwrap();
    let mut report = |at: usize, message: String| {
        out.push(Problem {
            file: s.rel.clone(),
            line: rust::line_of(view, at),
            message,
            taggable: true,
        })
    };
    for (at, end, text) in attributes(view) {
        let bare: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        // The path only: `trigger f(x)` is the attribute `trigger`.
        let name: String = path_re
            .find(&text)
            .map(|m| m.as_str().split_whitespace().collect())
            .unwrap_or_default();
        let name_end = name.len();
        let name = name.trim_start_matches("::");
        // `#[verifier(inline)]` is the older form of `#[verifier::inline]`.
        let name = match name {
            "verifier" => {
                let inner = bare[name_end..].trim_matches(['(', ')']);
                let inner = inner.split('(').next().unwrap_or("");
                format!("verifier::{inner}")
            }
            n => n.to_string(),
        };
        match name.as_str() {
            "derive" => {
                for d in bare[name_end..].trim_matches(['(', ')']).split(',') {
                    let last = d.rsplit("::").next().unwrap_or(d);
                    if !d.is_empty() && !SAFE_DERIVES.contains(&last) {
                        report(at, format!("derive({d}) runs a macro that can add code no gate reads"));
                    }
                }
            }
            "cfg" if bare == "cfg(test)" && test_mod.is_match(&view[end..]) => {}
            "cfg" | "cfg_attr" => report(
                at,
                format!("conditional compilation #[{bare}]: the code the prover checks can differ from the code that ships"),
            ),
            n if SAFE_ATTRS.contains(&n) => {}
            // `path` is reported by check_includes.
            "path" => {}
            n => report(
                at,
                format!("attribute '{n}' is not one the gates know to be safe in verified code"),
            ),
        }
    }
}

/// The `verus! { .. }` blocks of a file, as byte ranges that include the
/// macro name.
fn verus_blocks(masked: &str) -> Vec<(usize, usize)> {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\bverus\s*!\s*[\{\(\[]").unwrap());
    let mut out: Vec<(usize, usize)> = Vec::new();
    for m in re.find_iter(masked) {
        if out.last().is_some_and(|l| m.start() < l.1) {
            continue;
        }
        let close = rust::matching(masked.as_bytes(), m.end() - 1).unwrap_or(masked.len() - 1);
        out.push((m.start(), close + 1));
    }
    out
}

fn check_verified_text(s: &SourceFile, view: &str, out: &mut Vec<Problem>) {
    let masked = rust::mask_attrs_and_literals(view);
    let mut report = |at: usize, message: String| {
        out.push(Problem {
            file: s.rel.clone(),
            line: rust::line_of(&masked, at),
            message,
            taggable: true,
        })
    };
    // Inline `#[cfg(test)] mod` blocks are test code: blank them first.
    let mut text = masked.clone().into_bytes();
    let blank = |text: &mut Vec<u8>, from: usize, to: usize| {
        for c in &mut text[from..to] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    let test_mod = Regex::new(r"^(?:\s*(?:pub\s+)?mod\s+\w+\s*)\{").unwrap();
    for (_, end, attr) in attributes(view) {
        let bare: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
        if bare != "cfg(test)" {
            continue;
        }
        if let Some(m) = test_mod.find(&masked[end..]) {
            let open = end + m.end() - 1;
            if let Some(close) = rust::matching(masked.as_bytes(), open) {
                blank(&mut text, end, close + 1);
            }
        }
    }
    let live = String::from_utf8(text.clone()).unwrap_or_default();

    for m in Regex::new(r"\b([A-Za-z_][A-Za-z0-9_]*)\s*!\s*[\(\[\{A-Za-z_]")
        .unwrap()
        .captures_iter(&live)
    {
        let name = &m[1];
        // `return !x`, `if !(..)`: a keyword before `!` is not a macro.
        let keyword = [
            "as",
            "else",
            "if",
            "in",
            "match",
            "return",
            "while",
            "ensures",
            "requires",
            "invariant",
            "decreases",
            "recommends",
            "by",
            "when",
            "invariant_except_break",
        ]
        .contains(&name);
        if !keyword && !SAFE_MACROS.contains(&name) {
            report(
                m.get(0).unwrap().start(),
                format!(
                    "macro '{name}!' is not one the gates know: what it expands to is not checked"
                ),
            );
        }
    }
    let use_item = Regex::new(r"\buse\s+([^;]*);").unwrap();
    for m in use_item.captures_iter(&live) {
        let body: String = m[1].chars().filter(|c| !c.is_whitespace()).collect();
        // `broadcast use group;` switches on proved facts of a module.
        let root = body.trim_start_matches("::");
        let root = root
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("");
        // `broadcast use {a, b};` and `use {..}` have no first segment.
        let roots_ok = if root.is_empty() {
            rust::split_top_level(body.trim_matches(['{', '}']))
                .iter()
                .all(|x| {
                    let r = x.split("::").next().unwrap_or("");
                    SAFE_USE_ROOTS.contains(&r)
                })
        } else {
            SAFE_USE_ROOTS.contains(&root)
        };
        let broadcast = live[..m.get(0).unwrap().start()]
            .trim_end()
            .ends_with("broadcast");
        if !roots_ok && !broadcast {
            report(
                m.get(0).unwrap().start(),
                format!("imports '{body}' from a crate the gates do not know"),
            );
        }
        for w in Regex::new(r"\bas\s+(\w+)").unwrap().captures_iter(&m[1]) {
            if SAFE_MACROS.contains(&&w[1]) {
                report(
                    m.get(0).unwrap().start(),
                    format!(
                        "renames an import to '{}', the name of a known macro",
                        &w[1]
                    ),
                );
            }
        }
    }

    // What is left outside verus! must be only imports and module
    // declarations.
    for (from, to) in verus_blocks(&live) {
        blank(&mut text, from, to);
    }
    let outside = String::from_utf8(text).unwrap_or_default();
    let plain = Regex::new(
        r"^(?:;|(?:pub(?:\s*\([^)]*\))?\s+)?(?:use\b[^;]*;|mod\s+\w+\s*;)|extern\s+crate\s+(?:std|core|alloc)\s*;)",
    )
    .unwrap();
    let b = outside.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if let Some(m) = plain.find(&outside[i..]) {
            i += m.end();
            continue;
        }
        report(
            i,
            "code outside verus! in a verified file: Verus does not check it. Move it inside verus!, or to a file named in the register".into(),
        );
        // Skip this item: to its `;` or the end of its block.
        while i < b.len() && b[i] != b';' && b[i] != b'{' {
            i += 1;
        }
        i = match b.get(i) {
            Some(b'{') => rust::matching(b, i).map_or(b.len(), |c| c + 1),
            _ => (i + 1).min(b.len()),
        };
    }
}

fn check_manifests(p: &Project, verus: bool, out: &mut Vec<Problem>) {
    let crate_toml = p.loaded.resolve("Cargo.toml");
    let named = |word: &str| p.register_text.contains(word);
    let mut report = |file: &str, message: String| {
        out.push(Problem {
            file: file.into(),
            line: 0,
            message,
            taggable: false,
        })
    };
    let Some(m) = manifest(&crate_toml) else {
        report(
            "Cargo.toml",
            "cannot be read, so the gates cannot tell what is built".into(),
        );
        return;
    };
    let ws_dir = p.loaded.workspace();
    let ws = manifest(&ws_dir.join("Cargo.toml"));
    let pkg = m.get("package");
    if verus {
        let on = pkg
            .and_then(|x| x.get("metadata"))
            .and_then(|x| x.get("verus"))
            .and_then(|x| x.get("verify"))
            .and_then(|x| x.as_bool());
        if on != Some(true) {
            report(
                "Cargo.toml",
                "[package.metadata.verus] verify = true is missing, so `cargo verus` does not verify this crate".into(),
            );
        }
    }
    let build = match pkg.and_then(|x| x.get("build")) {
        Some(toml::Value::Boolean(false)) => None,
        Some(toml::Value::String(s)) => Some(norm(s)),
        _ => p
            .loaded
            .resolve("build.rs")
            .exists()
            .then(|| "build.rs".to_string()),
    };
    if let Some(b) = build {
        if !named(&b) {
            report(
                &b,
                format!(
                    "a build script can write code and set compiler flags; name it in {} ",
                    p.loaded.cfg.register.file
                )
                .trim_end()
                .to_string(),
            );
        }
    }
    // Dependencies. vstd must be the pinned release; any other local or git
    // dependency holds code no gate reads.
    let ws_deps = ws
        .as_ref()
        .and_then(|w| w.get("workspace"))
        .and_then(|w| w.get("dependencies"))
        .and_then(|d| d.as_table());
    for (name, dep) in m
        .get("dependencies")
        .and_then(|d| d.as_table())
        .into_iter()
        .flatten()
    {
        let inherited = dep.get("workspace").and_then(|v| v.as_bool()) == Some(true);
        let dep = if inherited {
            ws_deps.and_then(|d| d.get(name)).unwrap_or(dep)
        } else {
            dep
        };
        let local = ["path", "git", "registry"]
            .iter()
            .find(|k| dep.get(**k).is_some());
        let renamed = dep.get("package").and_then(|v| v.as_str());
        if verus && name == "vstd" {
            let version = dep
                .as_str()
                .or_else(|| dep.get("version").and_then(|v| v.as_str()))
                .unwrap_or("");
            if local.is_some() || renamed.is_some() {
                report(
                    "Cargo.toml",
                    "vstd must come from crates.io under its own name: another source can redefine what Verus assumes".into(),
                );
            } else if !version.trim().starts_with('=') {
                report(
                    "Cargo.toml",
                    "vstd needs an exact version (\"=...\") that matches the pinned Verus release"
                        .into(),
                );
            }
            continue;
        }
        if let Some(k) = local {
            if !named(name) {
                report(
                    "Cargo.toml",
                    format!("dependency '{name}' is a {k} dependency and not named in {}: no gate reads its code", p.loaded.cfg.register.file),
                );
            }
        }
    }
    for (label, t) in [
        ("Cargo.toml", Some(&m)),
        ("workspace Cargo.toml", ws.as_ref()),
    ] {
        for key in ["patch", "replace"] {
            if t.is_some_and(|t| t.contains_key(key)) && !named(&format!("[{key}]")) {
                report(
                    label,
                    format!("[{key}] swaps a dependency's code; name it as `[{key}]` in {} or remove it", p.loaded.cfg.register.file),
                );
            }
        }
    }
    // Cargo configuration can set compiler flags, wrappers and sources.
    let mut dirs: Vec<PathBuf> = vec![p.loaded.dir.clone()];
    if ws_dir != p.loaded.dir {
        dirs.push(ws_dir);
    }
    let mut seen = BTreeSet::new();
    for d in dirs {
        for f in [".cargo/config.toml", ".cargo/config"] {
            let path = d.join(f);
            if !path.exists() || !seen.insert(path.canonicalize().unwrap_or(path.clone())) {
                continue;
            }
            let Some(t) = manifest(&path) else {
                report(f, "cannot be read".into());
                continue;
            };
            for key in cargo_config_risks(&t) {
                if !named(f) {
                    report(
                        f,
                        format!("sets '{key}', which changes what is compiled; name {f} in {} or remove it", p.loaded.cfg.register.file),
                    );
                }
            }
        }
    }
}

/// Cargo configuration keys that change which code is built or how.
fn cargo_config_risks(t: &toml::Table) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["patch", "source", "paths", "env", "include"] {
        if t.contains_key(key) {
            out.push(key.to_string());
        }
    }
    let flags = [
        "rustflags",
        "rustc",
        "rustc-wrapper",
        "rustc-workspace-wrapper",
        "runner",
        "linker",
    ];
    let mut scan = |prefix: &str, v: &toml::Value| {
        for k in flags {
            if v.get(k).is_some() {
                out.push(format!("{prefix}.{k}"));
            }
        }
    };
    if let Some(b) = t.get("build") {
        scan("build", b);
    }
    for (name, v) in t
        .get("target")
        .and_then(|x| x.as_table())
        .into_iter()
        .flatten()
    {
        scan(&format!("target.{name}"), v);
    }
    out
}

/// Source files of `package` in the newest dependency file the last build
/// wrote: what the compiler says it read. `None` when there is none.
pub fn compiled_files(workspace: &Path, package: &str) -> Option<Vec<PathBuf>> {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(|t| workspace.join(t))
        .unwrap_or_else(|| workspace.join("target"));
    let prefix = format!("{}-", package.replace('-', "_"));
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    let mut stack = vec![(target, 0)];
    while let Some((dir, depth)) = stack.pop() {
        for e in std::fs::read_dir(&dir).ok().into_iter().flatten().flatten() {
            let Ok(ty) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if ty.is_dir() && depth < 7 && name != "incremental" {
                stack.push((e.path(), depth + 1));
            } else if name.starts_with(&prefix) && name.ends_with(".d") {
                let Ok(t) = e.metadata().and_then(|m| m.modified()) else {
                    continue;
                };
                if newest.as_ref().is_none_or(|n| t > n.0) {
                    newest = Some((t, e.path()));
                }
            }
        }
    }
    let text = std::fs::read_to_string(newest?.1).ok()?;
    // Each source also gets a rule of its own with no prerequisites.
    let mut out: Vec<PathBuf> = text
        .lines()
        .filter_map(|l| l.strip_suffix(':'))
        .map(|l| workspace.join(l.replace("\\ ", " ")))
        .collect();
    out.sort();
    out.dedup();
    (!out.is_empty()).then_some(out)
}

/// Files the build read that are not in the source inventory.
pub fn unlisted_compiled_files(p: &Project) -> Option<(usize, Vec<String>)> {
    let ws = p.loaded.workspace();
    let compiled = compiled_files(&ws, &p.loaded.cfg.project.package)?;
    let canon = |x: &Path| x.canonicalize().ok();
    let known: BTreeSet<PathBuf> = p
        .sources
        .iter()
        .chain(&p.tests)
        .filter_map(|s| canon(&p.loaded.resolve(&s.rel)))
        .collect();
    let extra = compiled
        .iter()
        .filter_map(|c| canon(c))
        .filter(|c| !known.contains(c))
        .map(|c| c.display().to_string())
        .collect();
    Some((compiled.len(), extra))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str) -> SourceFile {
        let code = rust::strip_comments(text);
        SourceFile {
            rel: "src/verified.rs".into(),
            text: text.into(),
            code,
            role: Role::Core,
            verified: true,
        }
    }

    fn problems(text: &str) -> Vec<String> {
        let s = file(text);
        let view = rust::mask_literals_outside_attrs(&s.code);
        let mut out = Vec::new();
        check_includes(&s, &view, &mut out);
        check_attributes(&s, &view, &mut out);
        check_verified_text(&s, &view, &mut out);
        out.into_iter()
            .map(|p| format!("{}: {}", p.line, p.message))
            .collect()
    }

    #[test]
    fn ordinary_verus_files_are_clean() {
        let ok = "//! Docs.\nuse vstd::prelude::*;\nuse crate::spec::*;\npub mod inner;\n\nverus! {\n#[derive(Clone, Copy, PartialEq, Eq, Debug)]\npub enum E { A }\n#[verifier::rlimit(50)]\nproof fn p() ensures forall|i: int| #[trigger] f(i) { let s = seq![1, 2]; if !(s.len() == 2) { } }\n} // verus!\n#[cfg(test)]\nmod tests { #[test] fn t() { assert_eq!(1, 1); } }\n";
        assert_eq!(problems(ok), Vec::<String>::new());
    }

    #[test]
    fn unknown_constructs_are_reported() {
        for (text, want) in [
            (
                "#[cfg(verus_keep_ghost)]\nuse a;\nverus!{}",
                "conditional compilation",
            ),
            (
                "verus!{ #[cfg(not(test))] fn f() {} }",
                "conditional compilation",
            ),
            (
                "verus!{ #[verifier::external_body] fn f() {} }",
                "'verifier::external_body'",
            ),
            (
                "verus!{ #[verifier(external)] fn f() {} }",
                "'verifier::external'",
            ),
            ("verus!{ #[derive(Evil)] struct S; }", "derive(Evil)"),
            (
                "verus!{ proof fn f() { trust_me!(); } }",
                "macro 'trust_me!'",
            ),
            (
                "macro_rules! m { () => {} }\nverus!{}",
                "macro 'macro_rules!'",
            ),
            ("verus!{}\npub(crate) fn f() {}", "2: code outside verus!"),
            (
                "use evil::*;\nverus!{}",
                "from a crate the gates do not know",
            ),
            ("use crate::x::m as seq;\nverus!{}", "name of a known macro"),
            ("verus!{ include!(\"x.rs\"); }", "include! compiles"),
            ("#[path = \"../x.rs\"] mod a;\nverus!{}", "#[path]"),
            (
                "#[cfg_attr(all(), path = \"../x.rs\")] mod a;\nverus!{}",
                "#[path]",
            ),
        ] {
            let got = problems(text);
            assert!(got.iter().any(|g| g.contains(want)), "{text}: {got:?}");
        }
    }

    #[test]
    fn finds_the_modules_around_a_declaration() {
        let t = "mod a { mod b { mod c; } } mod d;";
        assert_eq!(enclosing_modules(t, t.find("mod c").unwrap()), ["a", "b"]);
        assert!(enclosing_modules(t, t.find("mod d").unwrap()).is_empty());
    }

    #[test]
    fn cargo_config_keys() {
        let t: toml::Table = "[build]\nrustflags = [\"--cfg\", \"x\"]\n[net]\noffline = true\n"
            .parse()
            .unwrap();
        assert_eq!(cargo_config_risks(&t), ["build.rustflags"]);
    }
}
