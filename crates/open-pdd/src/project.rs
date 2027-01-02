//! Everything the gates read about one crate: requirements, the trusted
//! register, and source and test files.

use crate::backend::{self, Backend};
use crate::config::Loaded;
use crate::rust;
use regex::Regex;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Spec,
    Core,
    Other,
}

pub struct SourceFile {
    /// Path relative to the config directory, with '/' separators.
    pub rel: String,
    pub text: String,
    /// The text with comments blanked out.
    pub code: String,
    pub role: Role,
    /// True when this file is verified by the selected backend's machinery
    /// (for Verus: it contains a `verus!` block).
    pub verified: bool,
}

#[derive(Debug, Clone)]
pub struct Requirement {
    pub id: String,
    pub line: usize,
    pub body: String,
    pub evidence: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RegisterEntry {
    pub id: String,
    pub line: usize,
    pub covers: Vec<String>,
    pub what: String,
    pub evidence: String,
    pub signoff: Option<String>,
}

pub struct Project {
    pub loaded: Loaded,
    pub backend: Box<dyn Backend>,
    pub req_id_re: Regex,
    pub cite_re: Regex,
    pub reg_tag_re: Regex,
    pub reg_id_re: Regex,
    pub requirements: Vec<Requirement>,
    pub duplicate_reqs: Vec<(String, usize)>,
    pub register: Vec<RegisterEntry>,
    pub register_text: String,
    /// The intent says that a protocol design is needed.
    pub design_needed: bool,
    pub sources: Vec<SourceFile>,
    pub tests: Vec<SourceFile>,
}

impl Project {
    pub fn load(loaded: Loaded) -> Result<Self, String> {
        let cfg = &loaded.cfg;
        let backend = backend::select(cfg)?;
        let rp = &cfg.requirements.id_pattern;
        let gp = &cfg.register.id_pattern;
        let bad = |e: regex::Error| format!("invalid id_pattern: {e}");
        let req_id_re = Regex::new(&format!("^(?:{rp})$")).map_err(bad)?;
        let cite_re = Regex::new(&format!(r"\[((?:{rp}))\]")).map_err(bad)?;
        let reg_tag_re = Regex::new(&format!(r"TRUSTED:\s*((?:{gp}))")).map_err(bad)?;
        let reg_id_re = Regex::new(&format!("^(?:{gp})$")).map_err(bad)?;

        let intent = read(&loaded, &cfg.requirements.file)?;
        let (requirements, duplicate_reqs) = parse_requirements(&intent, rp)?;
        let register_text = read(&loaded, &cfg.register.file)?;
        let register = parse_register(&register_text, gp, rp)?;

        for s in &cfg.sources.spec {
            if cfg
                .sources
                .core
                .iter()
                .any(|c| same(c, s.trim_start_matches("./")))
            {
                return Err(format!(
                    "{s} is listed as both spec and core in [sources]; a file is one or the other"
                ));
            }
        }
        let exts = backend.source_extensions();
        let mut sources = Vec::new();
        let src = loaded.resolve(&cfg.sources.src);
        // A project that is still a design has no source directory yet.
        let no_code = cfg.design.is_some()
            && cfg.sources.spec.is_empty()
            && cfg.sources.core.is_empty()
            && !src.exists();
        let found = if no_code {
            Vec::new()
        } else {
            source_files(&src, exts)?
        };
        for path in found {
            let rel = rel_path(&loaded.dir, &path);
            let role = if cfg.sources.spec.iter().any(|s| same(s, &rel)) {
                Role::Spec
            } else if cfg.sources.core.iter().any(|s| same(s, &rel)) {
                Role::Core
            } else {
                Role::Other
            };
            sources.push(source(&path, rel, role, backend.as_ref())?);
        }
        for listed in cfg.sources.spec.iter().chain(&cfg.sources.core) {
            if !sources.iter().any(|s| same(listed, &s.rel)) {
                return Err(format!(
                    "{listed} is listed in [sources] but is not a {} file under {}",
                    exts.join(" or "),
                    cfg.sources.src
                ));
            }
        }
        let mut tests = Vec::new();
        for t in &cfg.sources.tests {
            let root = loaded.resolve(t);
            // An absent tests path is allowed; any other error is not. A
            // symlink counts as present, so a dangling one fails below.
            match std::fs::symlink_metadata(&root) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(format!("cannot read {}: {e}", root.display())),
            }
            for path in source_files(&root, exts)? {
                let rel = rel_path(&loaded.dir, &path);
                tests.push(source(&path, rel, Role::Other, backend.as_ref())?);
            }
        }
        Ok(Self {
            loaded,
            backend,
            req_id_re,
            cite_re,
            reg_tag_re,
            reg_id_re,
            requirements,
            duplicate_reqs,
            register,
            register_text,
            design_needed: needs_design(&intent),
            sources,
            tests,
        })
    }

    pub fn req_ids(&self) -> BTreeSet<String> {
        self.requirements.iter().map(|r| r.id.clone()).collect()
    }

    pub fn register_ids(&self) -> BTreeSet<String> {
        self.register.iter().map(|r| r.id.clone()).collect()
    }

    /// Requirement IDs cited as `[ID]` in a text. Register IDs that happen to
    /// match the requirement pattern are not counted.
    pub fn citations(&self, text: &str) -> BTreeSet<String> {
        self.cite_re
            .captures_iter(text)
            .map(|c| c[1].to_string())
            .filter(|id| !self.reg_id_re.is_match(id))
            .collect()
    }

    /// Requirements a test file cites: `[ID]` anywhere, or a test function
    /// named after a requirement (`fpv01_...` cites FPV-01). Names that look
    /// like an ID but name no requirement are kept, so `trace` reports them.
    pub fn test_citations(&self, file: &SourceFile) -> BTreeSet<String> {
        let mut out = self.citations(&file.text);
        out.extend(
            test_fn_names(&file.code)
                .iter()
                .filter_map(|n| self.test_name_citation(n)),
        );
        out
    }

    /// The requirement a test function's name cites (`fpv01_..` is FPV-01).
    pub fn test_name_citation(&self, name: &str) -> Option<String> {
        id_from_test_name(name)
            .filter(|id| self.req_id_re.is_match(id) && !self.reg_id_re.is_match(id))
    }

    /// One SHA-256 over every file the gates read: the configuration,
    /// requirements, register, lock, mutants, manifests, sources and tests.
    /// A missing file counts as missing, not as an error. Cargo.lock is left
    /// out because the tools may rewrite it.
    pub fn inputs_sha256(&self) -> String {
        use sha2::{Digest, Sha256};
        let cfg = &self.loaded.cfg;
        let mut files: BTreeSet<String> = [
            self.loaded.config_rel(),
            cfg.requirements.file.clone(),
            cfg.register.file.clone(),
            cfg.lock.file.clone(),
            cfg.mutate.file.clone(),
            "Cargo.toml".into(),
            "build.rs".into(),
            format!("{}/Cargo.toml", cfg.project.workspace),
        ]
        .into();
        files.extend(cfg.lock.files.iter().cloned());
        if let Some(d) = &cfg.design {
            files.extend(d.files().iter().map(|f| f.to_string()));
            files.extend(crate::gates::design::kept_traces(&self.loaded).into_keys());
        }
        files.extend(
            self.sources
                .iter()
                .chain(&self.tests)
                .map(|s| s.rel.clone()),
        );
        let mut h = Sha256::new();
        for f in files {
            let sum = crate::gates::spec_lock::sha256_file(&self.loaded.resolve(&f))
                .unwrap_or_else(|_| "missing".into());
            h.update(format!("{sum}  {f}\n"));
        }
        format!("{:x}", h.finalize())
    }

    /// Whether a register entry names this path in its text. The characters
    /// around the match must not continue a path, so an entry for
    /// `src/shell.rs.bak` or `old/src/shell.rs` does not cover `src/shell.rs`.
    pub fn register_names(&self, rel: &str) -> bool {
        let t = &self.register_text;
        let part = |c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '/';
        t.match_indices(rel).any(|(i, _)| {
            let before = t[..i].chars().next_back();
            let mut after = t[i + rel.len()..].chars();
            let (a, b) = (after.next(), after.next());
            !before.is_some_and(|c| part(c) || c == '.')
                && !a.is_some_and(part)
                && !(a == Some('.') && b.is_some_and(part))
        })
    }

    pub fn verified_sources(&self) -> impl Iterator<Item = &SourceFile> {
        self.sources.iter().filter(|s| s.verified)
    }
}

/// The stage 1 decision, a line such as `Protocol design: needed, because ...`.
fn needs_design(intent: &str) -> bool {
    Regex::new(r"(?mi)^\**Protocol design:?\**:?\s*\**needed\b")
        .unwrap()
        .is_match(&mask_fences(intent))
}

fn read(loaded: &Loaded, rel: &str) -> Result<String, String> {
    let p = loaded.resolve(rel);
    std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))
}

fn source(
    path: &Path,
    rel: String,
    role: Role,
    backend: &dyn Backend,
) -> Result<SourceFile, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let code = backend.strip_for_analysis(&text);
    let verified = backend.verified_source(&code);
    Ok(SourceFile {
        rel,
        text,
        code,
        role,
        verified,
    })
}

fn same(listed: &str, rel: &str) -> bool {
    listed.trim_start_matches("./") == rel
}

/// All `.rs` files under a path (or the path itself), sorted. Any directory
/// or entry that cannot be read is an error, so no gate sees a partial
/// inventory. Directory symlinks are not followed (no cycles, no duplicates);
/// a `.rs` symlink must resolve to a readable file.
pub fn source_files(root: &Path, exts: &[&str]) -> Result<Vec<PathBuf>, String> {
    let err = |p: &Path, e: std::io::Error| format!("cannot read {}: {e}", p.display());
    let mut out = Vec::new();
    if root.is_file() {
        out.push(root.to_path_buf());
        return Ok(out);
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).map_err(|e| err(&dir, e))? {
            let e = e.map_err(|e| err(&dir, e))?;
            let p = e.path();
            let ty = e.file_type().map_err(|e| err(&p, e))?;
            if ty.is_dir() {
                stack.push(p);
            } else if p
                .extension()
                .is_some_and(|x| exts.contains(&x.to_string_lossy().as_ref()))
            {
                // A symlinked `.rs` entry must resolve: an unreadable or
                // dangling target is an error, not a silent omission.
                let is_file = ty.is_file()
                    || (ty.is_symlink()
                        && std::fs::metadata(&p).map_err(|e| err(&p, e))?.is_file());
                if is_file {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

pub fn rel_path(base: &Path, path: &Path) -> String {
    let p = path.strip_prefix(base).unwrap_or(path);
    p.components()
        .filter(|c| !matches!(c, std::path::Component::CurDir))
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

struct Section {
    id: String,
    line: usize,
    body: String,
}

/// Headings `##` to `####` that start with an ID, and the text under each up
/// to the next heading.
fn sections(text: &str, id_pattern: &str) -> Result<Vec<Section>, String> {
    let head = Regex::new(&format!(r"(?m)^#{{2,4}}[ \t]+((?:{id_pattern}))\b"))
        .map_err(|e| format!("invalid id_pattern: {e}"))?;
    let any_head = Regex::new(r"(?m)^#{1,6}[ \t]").unwrap();
    // Headings inside fenced code blocks do not count.
    let masked = mask_fences(text);
    let mut out = Vec::new();
    for c in head.captures_iter(&masked) {
        let m = c.get(0).unwrap();
        let body_start = text[m.end()..]
            .find('\n')
            .map(|p| m.end() + p + 1)
            .unwrap_or(text.len());
        let body_end = any_head
            .find_at(&masked, body_start)
            .map(|n| n.start())
            .unwrap_or(text.len());
        out.push(Section {
            id: c[1].to_string(),
            line: rust::line_of(text, m.start()),
            body: text[body_start..body_end].trim().to_string(),
        });
    }
    Ok(out)
}

/// Requirements, and IDs defined more than once (with their line).
type ParsedRequirements = (Vec<Requirement>, Vec<(String, usize)>);

/// The text with every line inside a ``` or ~~~ fence blanked (same length).
fn mask_fences(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // CommonMark: a fence is 3 or more backticks or tildes; it closes only on
    // a line of the same character, at least as long, with nothing after it.
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let run = |c: char| t.chars().take_while(|&x| x == c).count();
        let marker = ['`', '~']
            .into_iter()
            .map(|c| (c, run(c)))
            .find(|&(_, n)| n >= 3)
            // A backtick fence's info string may not contain a backtick
            // (```code``` on one line is inline code, not a fence).
            .filter(|&(c, n)| fence.is_some() || c != '`' || !t[n..].contains('`'));
        let inside = fence.is_some();
        let mut is_fence_line = false;
        match (fence, marker) {
            (None, Some(m)) => {
                fence = Some(m);
                is_fence_line = true;
            }
            (Some((fc, fl)), Some((c, n))) if c == fc && n >= fl && t[n..].trim().is_empty() => {
                fence = None;
            }
            _ => {}
        }
        if inside || is_fence_line {
            for c in line.chars() {
                if c == '\n' {
                    out.push('\n');
                } else {
                    out.extend(std::iter::repeat_n(' ', c.len_utf8()));
                }
            }
        } else {
            out.push_str(line);
        }
    }
    out
}

fn parse_requirements(text: &str, id_pattern: &str) -> Result<ParsedRequirements, String> {
    let evidence_re = Regex::new(r"(?m)^\s*\**Evidence:?\**:?\s*\**([A-Za-z]+)").unwrap();
    let mut seen = BTreeSet::new();
    let mut reqs = Vec::new();
    let mut dups = Vec::new();
    for s in sections(text, id_pattern)? {
        if !seen.insert(s.id.clone()) {
            dups.push((s.id.clone(), s.line));
            continue;
        }
        // A label inside a fenced example does not count.
        let evidence = evidence_re
            .captures(&mask_fences(&s.body))
            .map(|c| c[1].to_lowercase());
        reqs.push(Requirement {
            id: s.id,
            line: s.line,
            body: s.body,
            evidence,
        });
    }
    Ok((reqs, dups))
}

fn parse_register(
    text: &str,
    id_pattern: &str,
    req_pattern: &str,
) -> Result<Vec<RegisterEntry>, String> {
    let req_re = Regex::new(&format!(r"\b((?:{req_pattern}))\b"))
        .map_err(|e| format!("invalid id_pattern: {e}"))?;
    let mut out = Vec::new();
    for s in sections(text, id_pattern)? {
        let field = |name: &str| -> Option<String> {
            s.body.lines().find_map(|l| {
                let t = l.trim().trim_start_matches(['-', '*', ' ']);
                let t = t.strip_prefix(name)?;
                Some(t.trim_start_matches(['*', ':', ' ']).trim().to_string())
            })
        };
        let covers = field("Covers requirement")
            .map(|t| {
                let t = t.trim_start_matches('s');
                req_re.captures_iter(t).map(|c| c[1].to_string()).collect()
            })
            .unwrap_or_default();
        let signoff = field("Sign-off").filter(|v| {
            let v = v.trim_matches(['_', '*', ' ']).to_lowercase();
            !(v.is_empty() || v == "pending" || v == "tbd" || v == "none")
        });
        out.push(RegisterEntry {
            id: s.id,
            line: s.line,
            covers,
            what: field("What").unwrap_or_default(),
            evidence: field("Evidence").unwrap_or_default(),
            signoff,
        });
    }
    Ok(out)
}

fn test_fn_names(code: &str) -> Vec<String> {
    let re = Regex::new(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    re.captures_iter(code).map(|c| c[1].to_string()).collect()
}

/// `fpv01_name` -> `FPV-01`; `fpv03a_name` -> `FPV-03a`.
fn id_from_test_name(name: &str) -> Option<String> {
    let re = Regex::new(r"^([a-z]+)([0-9]+[a-z]?)_").unwrap();
    let c = re.captures(name)?;
    Some(format!("{}-{}", c[1].to_uppercase(), &c[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_requirements() {
        let t = "# T\n## 2. Reqs\n### AB-01\nFirst.\n\nEvidence: proved\n\n### AB-01a\nSecond.\nEvidence: **Tested**\n### AB-01\ndup\n## 3. Other\n";
        let (r, d) = parse_requirements(t, crate::config::DEFAULT_REQ_PATTERN).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].id, "AB-01");
        assert_eq!(r[0].evidence.as_deref(), Some("proved"));
        assert_eq!(r[1].id, "AB-01a");
        assert_eq!(r[1].evidence.as_deref(), Some("tested"));
        assert_eq!(d, vec![("AB-01".to_string(), 11)]);
    }

    #[test]
    fn reads_register() {
        let t = "### TCB-01\n- **What:** `src/shell.rs`\n- **Covers requirement:** FPV-06. Also FPV-01.\n- **Sign-off:** _pending_\n### TCB-02\n- **Sign-off:** A. Reviewer, 1 Dec\n";
        let r = parse_register(t, "TCB-[0-9]+", crate::config::DEFAULT_REQ_PATTERN).unwrap();
        assert_eq!(r[0].covers, ["FPV-06", "FPV-01"]);
        assert_eq!(r[0].what, "`src/shell.rs`");
        assert!(r[0].signoff.is_none());
        assert_eq!(r[1].signoff.as_deref(), Some("A. Reviewer, 1 Dec"));
    }

    #[test]
    fn reads_the_design_decision() {
        assert!(needs_design("Protocol design: needed, because ..."));
        assert!(needs_design("**Protocol design:** needed. Why"));
        assert!(!needs_design("Protocol design: not needed, one function"));
        assert!(!needs_design("Protocol design: <needed or not needed>"));
        assert!(!needs_design("```\nProtocol design: needed\n```"));
    }

    #[test]
    fn test_names() {
        assert_eq!(id_from_test_name("fpv01_ssr").as_deref(), Some("FPV-01"));
        assert_eq!(id_from_test_name("fpv03a_zero").as_deref(), Some("FPV-03a"));
        assert_eq!(id_from_test_name("helper"), None);
    }
}
