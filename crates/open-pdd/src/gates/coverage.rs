//! `coverage` gate: structural coverage of the code under test, measured by
//! LLVM source-based coverage (`cargo llvm-cov` for Rust, `clang` with
//! `llvm-cov export` for C), against thresholds from the configuration and
//! floors from the standards profile level. See docs/cli.md.
//!
//! The gate reads the LLVM coverage JSON export, whose `summary` per file has
//! `lines`, `regions`, `branches` and (LLVM 18 and later) `mcdc` counts. It
//! interprets only those counts: which files are in scope, which are excluded
//! (each exclusion names the trusted-register entry that explains it), and
//! whether each measured figure meets its threshold.

use crate::config::Coverage;
use crate::project::{rel_path, Project};
use crate::report::{Findings, GateResult};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Coverage counts for one metric.
#[derive(Debug, Default, Clone, Copy, Serialize, PartialEq)]
pub struct Count {
    pub count: u64,
    pub covered: u64,
}

impl Count {
    fn add(&mut self, o: Count) {
        self.count += o.count;
        self.covered += o.covered;
    }

    pub fn percent(&self) -> f64 {
        if self.count == 0 {
            100.0
        } else {
            self.covered as f64 * 100.0 / self.count as f64
        }
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Totals {
    pub lines: Count,
    pub regions: Count,
    pub branches: Count,
    pub mcdc: Count,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileRow {
    pub file: String,
    pub lines: Count,
    pub regions: Count,
    pub branches: Count,
    pub mcdc: Count,
}

fn count(v: &Value) -> Count {
    Count {
        count: v["count"].as_u64().unwrap_or(0),
        covered: v["covered"].as_u64().unwrap_or(0),
    }
}

/// A metric every LLVM export carries: missing or malformed is an error,
/// never a silent zero.
fn required(file: &str, s: &Value, metric: &str) -> Result<Count, String> {
    let v = &s[metric];
    match (v["count"].as_u64(), v["covered"].as_u64()) {
        (Some(count), Some(covered)) if covered <= count => Ok(Count { count, covered }),
        _ => Err(format!(
            "{file}: summary.{metric} is missing or invalid (needs count and covered, covered <= count)"
        )),
    }
}

/// The export file name in the results directory.
pub const REPORT_FILE: &str = "coverage-llvm.json";

/// The files in an LLVM coverage JSON export, with paths as written there.
pub fn parse_export(text: &str) -> Result<Vec<FileRow>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if v["type"].as_str() != Some("llvm.coverage.json.export") {
        return Err("not an LLVM coverage export (type is not llvm.coverage.json.export)".into());
    }
    let data = v["data"].as_array().ok_or("export has no data array")?;
    let mut rows = Vec::new();
    for d in data {
        for f in d["files"].as_array().into_iter().flatten() {
            let s = &f["summary"];
            let file = f["filename"].as_str().unwrap_or("").to_string();
            rows.push(FileRow {
                lines: required(&file, s, "lines")?,
                regions: required(&file, s, "regions")?,
                // Absent in older exports or uninstrumented builds: zero,
                // which the gate treats as not measured where required.
                branches: count(&s["branches"]),
                mcdc: count(&s["mcdc"]),
                file,
            });
        }
    }
    Ok(rows)
}

/// A threshold for one metric and where it came from.
#[derive(Debug, Clone, Serialize)]
pub struct Threshold {
    pub metric: &'static str,
    pub min: f64,
    pub source: String,
}

/// The thresholds in force: each metric's configured value, raised to the
/// profile level's floor. A level criterion with no floor of its own means
/// 100% of that metric (every gap is either covered or excluded with a
/// register entry), our reading of what the standards ask for [verify].
pub fn thresholds(p: &Project, c: Option<&Coverage>) -> (Vec<Threshold>, Option<String>) {
    let cfg = &p.loaded.cfg;
    let level = cfg.level();
    let criterion = level.map(|l| l.coverage.as_str()).unwrap_or("none");
    let rank = crate::profile::CRITERIA
        .iter()
        .position(|x| *x == criterion)
        .unwrap_or(0);
    let prof_id = cfg.profile().id();
    let lvl_id = level.map(|l| l.id.as_str()).unwrap_or("");
    let mut out = Vec::new();
    let mut put = |metric: &'static str, conf: Option<f64>, floor: Option<f64>, needed: bool| {
        let floor = floor.or(needed.then_some(100.0));
        let (min, source) = match (conf, floor) {
            (Some(a), Some(b)) if b > a => (b, format!("profile {prof_id} at {lvl_id}")),
            (Some(a), _) => (a, "open-pdd.toml".to_string()),
            (None, Some(b)) => (b, format!("profile {prof_id} at {lvl_id}")),
            (None, None) => return,
        };
        out.push(Threshold {
            metric,
            min,
            source,
        });
    };
    put(
        "line",
        c.and_then(|c| c.min_line),
        level.and_then(|l| l.min_line),
        rank >= 1,
    );
    // Statement coverage is measured on regions, not lines: a line counts as
    // covered when any region on it ran, which overstates statement coverage
    // (an untaken branch on a covered line still passes). A `statement`
    // criterion therefore requires regions as well as lines.
    put(
        "region",
        c.and_then(|c| c.min_region),
        level.and_then(|l| l.min_region),
        rank >= 1,
    );
    put(
        "branch",
        c.and_then(|c| c.min_branch),
        level.and_then(|l| l.min_branch),
        rank >= 2,
    );
    put(
        "mcdc",
        c.and_then(|c| c.min_mcdc),
        level.and_then(|l| l.min_mcdc),
        rank >= 3,
    );
    let required = (rank > 0).then(|| criterion.to_string());
    (out, required)
}

/// Implementation files with extension `ext` at or under `base` (itself a
/// file or a directory), recursively. Symlinked directories are not followed.
fn collect_files(base: &Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
    let Ok(md) = std::fs::metadata(base) else {
        return;
    };
    let has_ext = base.extension().is_some_and(|e| e == ext);
    if md.is_file() {
        if has_ext {
            out.push(base.to_path_buf());
        }
        return;
    }
    if !md.is_dir() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(base) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() => collect_files(&p, ext, out),
            Ok(t) if t.is_file() => {
                if p.extension().is_some_and(|e| e == ext) {
                    out.push(p);
                }
            }
            // A link to a file still counts as the file.
            _ if p.is_file() && p.extension().is_some_and(|e| e == ext) => out.push(p),
            _ => {}
        }
    }
}

/// Three-valued cfg predicate evaluation for this build.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tri {
    Active,
    Inactive,
    Unknown,
}

fn tri_of(active: bool) -> Tri {
    if active {
        Tri::Active
    } else {
        Tri::Inactive
    }
}

fn combine_all(a: Option<Tri>, b: Option<Tri>) -> Option<Tri> {
    match (a, b) {
        (None, x) => x,
        (x, None) => x,
        (Some(Tri::Inactive), _) | (_, Some(Tri::Inactive)) => Some(Tri::Inactive),
        (Some(Tri::Active), Some(Tri::Active)) => Some(Tri::Active),
        _ => Some(Tri::Unknown),
    }
}

/// Evaluate a cfg predicate (the inside of `#[cfg(...)]`) for the build
/// that measured coverage. Known target predicates are evaluated;
/// `feature = "..."` depends on the coverage build's feature selection
/// and stays Unknown (never exempt). A bare custom cfg name (`kani`,
/// say) is Inactive: a cargo test / llvm-cov build sets no custom cfgs
/// unless RUSTFLAGS or config does, in which case the gated code is
/// compiled and appears in the report anyway.
fn cfg_eval(expr: &str) -> Tri {
    let chars: Vec<char> = expr.chars().collect();
    let mut pos = 0;
    let v = parse_cfg(&chars, &mut pos);
    skip_ws(&chars, &mut pos);
    if pos != chars.len() {
        Tri::Unknown
    } else {
        v
    }
}

fn skip_ws(c: &[char], pos: &mut usize) {
    while *pos < c.len() && c[*pos].is_whitespace() {
        *pos += 1;
    }
}

fn parse_cfg(c: &[char], pos: &mut usize) -> Tri {
    skip_ws(c, pos);
    let start = *pos;
    while *pos < c.len() && (c[*pos].is_ascii_alphanumeric() || c[*pos] == '_') {
        *pos += 1;
    }
    if start == *pos {
        return Tri::Unknown;
    }
    let ident: String = c[start..*pos].iter().collect();
    skip_ws(c, pos);
    if *pos < c.len() && c[*pos] == '(' && (ident == "all" || ident == "any" || ident == "not") {
        *pos += 1;
        let mut args = Vec::new();
        loop {
            skip_ws(c, pos);
            if *pos >= c.len() {
                return Tri::Unknown;
            }
            if c[*pos] == ')' {
                *pos += 1;
                break;
            }
            args.push(parse_cfg(c, pos));
            skip_ws(c, pos);
            if *pos < c.len() && c[*pos] == ',' {
                *pos += 1;
            }
        }
        return match ident.as_str() {
            "all" => {
                if args.iter().any(|a| *a == Tri::Inactive) {
                    Tri::Inactive
                } else if args.iter().all(|a| *a == Tri::Active) {
                    Tri::Active
                } else {
                    Tri::Unknown
                }
            }
            "any" => {
                if args.iter().any(|a| *a == Tri::Active) {
                    Tri::Active
                } else if args.iter().all(|a| *a == Tri::Inactive) {
                    Tri::Inactive
                } else {
                    Tri::Unknown
                }
            }
            _ => match args.as_slice() {
                [Tri::Active] => Tri::Inactive,
                [Tri::Inactive] => Tri::Active,
                _ => Tri::Unknown,
            },
        };
    }
    if *pos < c.len() && c[*pos] == '=' {
        *pos += 1;
        skip_ws(c, pos);
        if *pos >= c.len() || c[*pos] != '"' {
            return Tri::Unknown;
        }
        *pos += 1;
        let vstart = *pos;
        while *pos < c.len() && c[*pos] != '"' {
            *pos += 1;
        }
        let value: String = c[vstart..*pos].iter().collect();
        if *pos < c.len() {
            *pos += 1;
        }
        return cfg_key(&ident, &value);
    }
    cfg_ident(&ident)
}

fn cfg_ident(name: &str) -> Tri {
    match name {
        "unix" => tri_of(cfg!(unix)),
        "windows" => tri_of(cfg!(windows)),
        "test" => Tri::Active,
        "debug_assertions" => tri_of(cfg!(debug_assertions)),
        // Custom cfg: not set by a cargo test / llvm-cov build.
        _ => Tri::Inactive,
    }
}

fn cfg_key(key: &str, value: &str) -> Tri {
    let known: Option<bool> = match key {
        "target_os" => Some(value == std::env::consts::OS),
        "target_arch" => Some(value == std::env::consts::ARCH),
        "target_family" => Some(value == if cfg!(unix) { "unix" } else { "windows" }),
        "target_env" => Some(value == option_env!("CARGO_CFG_TARGET_ENV").unwrap_or("")),
        "target_pointer_width" => Some(value == (std::mem::size_of::<usize>() * 8).to_string()),
        "target_endian" => Some(
            value
                == if cfg!(target_endian = "little") {
                    "little"
                } else {
                    "big"
                },
        ),
        "target_vendor" => Some(value == option_env!("CARGO_CFG_TARGET_VENDOR").unwrap_or("")),
        "panic" => Some(
            value
                == if cfg!(panic = "unwind") {
                    "unwind"
                } else {
                    "abort"
                },
        ),
        _ => None,
    };
    match known {
        Some(b) => tri_of(b),
        None => Tri::Unknown,
    }
}

/// The source with comments and string/char literal contents blanked
/// (same length, newlines kept), so braces inside them cannot be
/// mistaken for item boundaries. Lifetimes are not char literals.
fn skeleton(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let mut out = cs.clone();
    let n = cs.len();
    let blank = |out: &mut Vec<char>, from: usize, to: usize| {
        for k in from..to.min(n) {
            if out[k] != '\n' {
                out[k] = ' ';
            }
        }
    };
    let raw_string_end = |cs: &[char], mut i: usize| -> Option<usize> {
        if cs.get(i) == Some(&'b') {
            i += 1;
        }
        if cs.get(i) != Some(&'r') {
            return None;
        }
        i += 1;
        let mut hashes = 0;
        while cs.get(i) == Some(&'#') {
            hashes += 1;
            i += 1;
        }
        if cs.get(i) != Some(&'"') {
            return None;
        }
        i += 1;
        while i < cs.len() {
            if cs[i] == '"' {
                let mut h = 0;
                while cs.get(i + 1 + h) == Some(&'#') {
                    h += 1;
                }
                if h >= hashes {
                    return Some(i + 1 + hashes);
                }
            }
            i += 1;
        }
        Some(cs.len())
    };
    let mut i = 0;
    while i < n {
        if cs[i] == '/' && cs.get(i + 1) == Some(&'/') {
            let mut j = i;
            while j < n && cs[j] != '\n' {
                j += 1;
            }
            blank(&mut out, i, j);
            i = j;
        } else if cs[i] == '/' && cs.get(i + 1) == Some(&'*') {
            let mut depth = 1;
            let mut j = i + 2;
            while j < n && depth > 0 {
                if cs[j] == '/' && cs.get(j + 1) == Some(&'*') {
                    depth += 1;
                    j += 2;
                } else if cs[j] == '*' && cs.get(j + 1) == Some(&'/') {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            blank(&mut out, i, j);
            i = j;
        } else if cs[i] == '"' {
            let mut j = i + 1;
            while j < n {
                if cs[j] == '\\' {
                    j += 2;
                    continue;
                }
                if cs[j] == '"' {
                    j += 1;
                    break;
                }
                j += 1;
            }
            blank(&mut out, i, j.min(n));
            i = j;
        } else if cs[i] == '\'' {
            let end = if cs.get(i + 1) == Some(&'\\') {
                let mut j = i + 2;
                let mut found = None;
                while j < n {
                    if cs[j] == '\\' {
                        j += 2;
                        continue;
                    }
                    if cs[j] == '\'' {
                        found = Some(j + 1);
                        break;
                    }
                    if cs[j] == '\n' {
                        break;
                    }
                    j += 1;
                }
                found
            } else if i + 2 < n && cs[i + 2] == '\'' && cs[i + 1] != '\'' {
                Some(i + 3)
            } else {
                None
            };
            match end {
                Some(j) => {
                    blank(&mut out, i, j);
                    i = j;
                }
                None => i += 1,
            }
        } else if cs[i] == 'r' || cs[i] == 'b' {
            match raw_string_end(&cs, i) {
                Some(j) => {
                    blank(&mut out, i, j);
                    i = j;
                }
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    out.into_iter().collect()
}

fn find_sub(hay: &[char], needle: &str, from: usize) -> Option<usize> {
    let nd: Vec<char> = needle.chars().collect();
    if nd.is_empty() || hay.len() < nd.len() || from >= hay.len() {
        return None;
    }
    (from..=hay.len() - nd.len()).find(|&i| hay[i..i + nd.len()] == nd[..])
}

/// Blank items gated by a cfg that is Inactive for this build: from the
/// `#[cfg(...)]` through the item's `;` or balanced block (on the
/// skeleton, so string/comment braces do not count).
fn remove_inactive_cfg(skel: &str, orig: &str) -> String {
    let mut out: Vec<char> = skel.chars().collect();
    let origc: Vec<char> = orig.chars().collect();
    let n = out.len();
    let mut search = 0;
    while let Some(start) = find_sub(&out, "#[cfg(", search) {
        let open = start + 5;
        let mut depth = 0i32;
        let mut close = None;
        for j in open..n {
            match out[j] {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(j);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else { break };
        let expr: String = origc[open + 1..close].iter().collect();
        if cfg_eval(&expr) != Tri::Inactive {
            search = close + 1;
            continue;
        }
        let mut depth = 0i32;
        let mut end = n;
        for j in close + 1..n {
            match out[j] {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = j + 1;
                        break;
                    }
                }
                ';' if depth == 0 => {
                    end = j + 1;
                    break;
                }
                _ => {}
            }
        }
        for k in start..end.min(n) {
            if out[k] != '\n' {
                out[k] = ' ';
            }
        }
        search = end;
    }
    out.into_iter().collect()
}

/// Whether a Rust file has no code left once inactive-cfg items,
/// comments, and literals are removed: in the measured build it
/// contributes no lines (a `cfg(kani)` harness file, for example).
fn compiled_out(text: &str) -> bool {
    let skel = skeleton(text);
    remove_inactive_cfg(&skel, text).trim().is_empty()
}

/// Whether a crate root still has implementation code after inactive
/// cfg items, attributes, and `mod`/`use` declarations are removed.
fn root_has_code(text: &str) -> bool {
    let skel = skeleton(text);
    let mut work: Vec<char> = remove_inactive_cfg(&skel, text).chars().collect();
    let n = work.len();
    // Strip remaining #[...] / #![...] attribute spans.
    let mut search = 0;
    let find_attr = |work: &[char], from: usize| -> Option<usize> {
        (from..work.len()).find(|&i| {
            work[i] == '#'
                && (work.get(i + 1) == Some(&'[')
                    || (work.get(i + 1) == Some(&'!') && work.get(i + 2) == Some(&'[')))
        })
    };
    while let Some(start) = find_attr(&work, search) {
        let mut depth = 0i32;
        let mut end = n;
        for j in start..n {
            match work[j] {
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        end = j + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        for k in start..end.min(n) {
            if work[k] != '\n' {
                work[k] = ' ';
            }
        }
        search = end;
    }
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    for kw in ["mod", "use"] {
        let mut i = 0;
        while i < work.len() {
            let hit = work[i..].starts_with(&kw.chars().collect::<Vec<_>>()[..])
                && (i == 0 || !is_ident(work[i - 1]))
                && work.get(i + kw.len()).is_none_or(|c| !is_ident(*c));
            if !hit {
                i += 1;
                continue;
            }
            // Blank through the terminating `;` (for `mod`, only a
            // declaration: an inline `mod x { ... }` keeps its body).
            let mut j = i + kw.len();
            let mut end = None;
            while j < work.len() {
                if work[j] == ';' {
                    end = Some(j + 1);
                    break;
                }
                if work[j] == '{' && kw == "mod" {
                    break;
                }
                j += 1;
            }
            match end {
                Some(e) => {
                    // Include a preceding `pub` / `pub(...)` so visibility
                    // alone does not count as code.
                    let mut start = i;
                    let mut k = i;
                    while k > 0 && work[k - 1] == ' ' {
                        k -= 1;
                    }
                    if k >= 3
                        && work[k - 3..k] == ['p', 'u', 'b']
                        && (k == 3 || !is_ident(work[k - 4]))
                    {
                        start = k - 3;
                    } else if k > 0 && work[k - 1] == ')' {
                        let mut depth = 0i32;
                        let mut m = k;
                        let mut open = None;
                        while m > 0 {
                            m -= 1;
                            match work[m] {
                                ')' => depth += 1,
                                '(' => {
                                    depth -= 1;
                                    if depth == 0 {
                                        open = Some(m);
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if let Some(o) = open {
                            let mut b = o;
                            while b > 0 && work[b - 1] == ' ' {
                                b -= 1;
                            }
                            if b >= 3 && work[b - 3..b] == ['p', 'u', 'b'] {
                                start = b - 3;
                            }
                        }
                    }
                    for k in start..e {
                        if work[k] != '\n' {
                            work[k] = ' ';
                        }
                    }
                    i = e;
                }
                None => i += kw.len(),
            }
        }
    }
    !work.iter().collect::<String>().trim().is_empty()
}

/// Module paths declared under an inactive cfg, resolved against the
/// declaring file: `dir/name.rs` and `dir/name/mod.rs`. An attribute
/// belongs to the first item that follows it.
fn cfg_declared_paths(
    text: &str,
    declaring_rel: &str,
    into: &mut std::collections::BTreeSet<String>,
) {
    let skel = skeleton(text);
    let mut pending: Option<Tri> = None;
    for (sline, oline) in skel.lines().zip(text.lines()) {
        // cfg attributes on this line (positions from the skeleton,
        // predicate text from the original).
        let sc: Vec<char> = sline.chars().collect();
        let oc: Vec<char> = oline.chars().collect();
        let mut line_tri: Option<Tri> = None;
        let mut search = 0;
        while let Some(at) = find_sub(&sc, "#[cfg(", search) {
            let open = at + 5;
            let mut depth = 0i32;
            let mut close = None;
            for j in open..sc.len() {
                match sc[j] {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            match close {
                Some(cl) => {
                    let expr: String = oc[open + 1..cl].iter().collect();
                    line_tri = combine_all(line_tri, Some(cfg_eval(&expr)));
                    search = cl + 1;
                }
                None => {
                    line_tri = combine_all(line_tri, Some(Tri::Unknown));
                    break;
                }
            }
        }
        let tokens: Vec<String> = sline
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|t| !t.is_empty())
            .map(String::from)
            .collect();
        let module = tokens
            .windows(2)
            .find(|w| w[0] == "mod")
            .map(|w| w[1].clone());
        let item = module.is_some()
            || tokens.iter().any(|t| {
                matches!(
                    t.as_str(),
                    "fn" | "struct"
                        | "enum"
                        | "trait"
                        | "impl"
                        | "const"
                        | "static"
                        | "type"
                        | "use"
                )
            });
        if item {
            let pred = combine_all(pending, line_tri);
            if let (Some(name), Some(Tri::Inactive)) = (&module, pred) {
                let dir = declaring_rel
                    .rsplit_once('/')
                    .map(|(d, _)| format!("{d}/"))
                    .unwrap_or_default();
                into.insert(format!("{dir}{name}.rs"));
                into.insert(format!("{dir}{name}/mod.rs"));
            }
            pending = None;
        } else if line_tri.is_some() {
            pending = combine_all(pending, line_tri);
        }
    }
}

fn under(rel: &str, scope: &str) -> bool {
    let scope = scope.trim_start_matches("./").trim_end_matches('/');
    scope.is_empty() || scope == "." || rel == scope || rel.starts_with(&format!("{scope}/"))
}

pub fn run(p: &Project) -> GateResult {
    let l = &p.loaded;
    let cfg = &l.cfg;
    let mut f = Findings::default();
    let (ths, required) = thresholds(p, cfg.coverage.as_ref());
    let Some(c) = &cfg.coverage else {
        if let Some(crit) = &required {
            f.error(
                l.config_rel(),
                format!(
                    "profile {} at {} requires {crit} coverage; add a [coverage] section (docs/cli.md)",
                    cfg.profile().id(),
                    cfg.project.assurance_level.as_deref().unwrap_or("")
                ),
            );
            return f.into_result("coverage", "not configured", json!(null));
        }
        f.warn(
            l.config_rel(),
            "no [coverage] section; coverage not measured",
        );
        return f.into_result("coverage", "not configured", json!(null));
    };

    // Exclusions must each name a register entry.
    let reg = p.register_ids();
    for e in &c.exclude {
        if !reg.contains(&e.entry) {
            f.error(
                l.config_rel(),
                format!(
                    "coverage exclusion {} names {}, which {} does not define; every exclusion needs a register entry giving the reason",
                    e.path, e.entry, cfg.register.file
                ),
            );
        }
    }

    // The export always goes to a fixed file in the results directory, which
    // belongs to open-pdd, so clearing a stale report can never remove a
    // project input.
    let rep = format!("{}/{REPORT_FILE}", cfg.results.dir);
    let results = l.results_dir();
    if let Err(e) = std::fs::create_dir_all(&results) {
        f.error("", format!("cannot create {}: {e}", cfg.results.dir));
        return f.into_result("coverage", "not run", json!(null));
    }
    let report = results.join(REPORT_FILE);
    if let Err(e) = std::fs::remove_file(&report) {
        if e.kind() != std::io::ErrorKind::NotFound {
            f.error("", format!("cannot remove the old report {rep}: {e}"));
            return f.into_result("coverage", "not run", json!(null));
        }
    }
    let report_abs = results
        .canonicalize()
        .map(|d| d.join(REPORT_FILE))
        .unwrap_or(report.clone());
    let cmd = if c.command.is_empty() {
        if cfg.backend.language != "rust" {
            f.error(
                l.config_rel(),
                "[coverage] command is required for C crates (for example a script that builds with clang -fprofile-instr-generate -fcoverage-mapping and runs llvm-cov export)",
            );
            return f.into_result("coverage", "not run", json!(null));
        }
        let mut v: Vec<String> = [
            "cargo",
            "llvm-cov",
            "-p",
            &cfg.project.package,
            "--no-default-ignore-filename-regex",
            "--json",
            "--summary-only",
            "--output-path",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        v.push(report_abs.display().to_string());
        if c.branch {
            v.push("--branch".into());
        }
        v
    } else {
        c.command.clone()
    };
    let ws = l.workspace();
    let run = match std::process::Command::new(&cmd[0])
        .args(&cmd[1..])
        .current_dir(&ws)
        .env("OPEN_PDD_COVERAGE_REPORT", &report_abs)
        .output()
    {
        Ok(o) => crate::gates::tools::Run {
            ok: o.status.success(),
            output: format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
            code: o.status.code(),
        },
        Err(e) => {
            f.error(
                "",
                format!(
                    "could not run `{}`: {e}. For Rust install cargo-llvm-cov (cargo install cargo-llvm-cov; rustup component add llvm-tools-preview)",
                    cmd.join(" ")
                ),
            );
            return f.into_result("coverage", "coverage tool did not run", json!(null));
        }
    };
    let _ = std::fs::create_dir_all(l.results_dir())
        .and_then(|_| std::fs::write(l.results_dir().join("coverage-output.txt"), &run.output));
    if !run.ok {
        f.error(
            "",
            format!(
                "`{}` failed; see {}/coverage-output.txt",
                cmd.join(" "),
                cfg.results.dir
            ),
        );
        return f.into_result("coverage", "coverage run failed", json!({"command": cmd}));
    }
    // Check before reading: reading a link to a pipe would block instead of
    // reporting the bad report.
    let is_file = std::fs::symlink_metadata(&report).is_ok_and(|m| m.file_type().is_file());
    let text = match if is_file {
        std::fs::read_to_string(&report).map_err(|e| e.to_string())
    } else {
        Err("not a regular file".into())
    } {
        Ok(t) => t,
        Err(e) => {
            f.error(
                "",
                format!("the coverage command wrote no report at {rep} ($OPEN_PDD_COVERAGE_REPORT): {e}"),
            );
            return f.into_result("coverage", "no report", json!({"command": cmd}));
        }
    };
    let rows = match parse_export(&text) {
        Ok(r) => r,
        Err(e) => {
            f.error(rep.as_str(), e);
            return f.into_result("coverage", "unreadable report", json!({"command": cmd}));
        }
    };
    let mut tool = tool_of(&text);
    // Tool versions the command printed (the C runner prints clang's and
    // llvm-cov's), kept for the receipt.
    let printed: Vec<String> = run
        .output
        .lines()
        .map(str::trim)
        .filter(|l| l.to_ascii_lowercase().contains(" version ") && l.len() < 200)
        .take(5)
        .map(String::from)
        .collect();
    if !printed.is_empty() {
        tool["printed"] = json!(printed);
    }
    evaluate(p, c, &ths, required.as_deref(), &rows, &ws, cmd, tool, f)
}

fn tool_of(text: &str) -> Value {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    json!({
        "export_version": v["version"],
        "cargo_llvm_cov": v["cargo_llvm_cov"]["version"],
    })
}

/// Score the export against the thresholds. Split from [`run`] so the
/// known-answer suite can check it on recorded exports.
#[allow(clippy::too_many_arguments)]
pub fn evaluate(
    p: &Project,
    c: &Coverage,
    ths: &[Threshold],
    required: Option<&str>,
    rows: &[FileRow],
    ws: &Path,
    cmd: Vec<String>,
    tool: Value,
    mut f: Findings,
) -> GateResult {
    let l = &p.loaded;
    let cfg = &l.cfg;
    let rep = format!("{}/{REPORT_FILE}", cfg.results.dir);
    let dir = l.dir.canonicalize().unwrap_or(l.dir.clone());
    let ws = ws.canonicalize().unwrap_or(ws.to_path_buf());
    let scope: Vec<String> = if c.paths.is_empty() {
        vec![cfg.sources.src.clone()]
    } else {
        c.paths.clone()
    };
    // Spec files compared by resolved path, the same way report paths are.
    let spec: Vec<String> = cfg
        .sources
        .spec
        .iter()
        .map(|s| {
            let abs = l.resolve(s);
            let abs = abs.canonicalize().unwrap_or(abs);
            abs.strip_prefix(&dir)
                .map(|r| rel_path(Path::new(""), r))
                .unwrap_or_else(|_| s.trim_start_matches("./").to_string())
        })
        .collect();
    let mut totals = Totals::default();
    let mut measured = Vec::new();
    let mut excluded = Vec::new();
    let mut used_exclusions = std::collections::BTreeSet::new();
    for r in rows {
        let path = Path::new(&r.file);
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            ws.join(path)
        };
        let abs = abs.canonicalize().unwrap_or(abs);
        let Ok(inside) = abs.strip_prefix(&dir) else {
            continue;
        };
        let rel = rel_path(Path::new(""), inside);
        if !scope.iter().any(|s| under(&rel, s)) || spec.contains(&rel) {
            continue;
        }
        if let Some(e) = c.exclude.iter().find(|e| under(&rel, &e.path)) {
            used_exclusions.insert(e.path.clone());
            excluded.push(json!({"file": rel, "entry": e.entry}));
            continue;
        }
        totals.lines.add(r.lines);
        totals.regions.add(r.regions);
        totals.branches.add(r.branches);
        totals.mcdc.add(r.mcdc);
        measured.push(FileRow {
            file: rel,
            ..r.clone()
        });
    }
    // Files in scope that the report never mentions were not built into the
    // measured runs at all (for example a C file the coverage script does
    // not compile), so counting only reported files would overstate the
    // figures. Fail unless each such file is excluded with a register
    // entry. Rust files compiled out of this build are exempt: the cfg
    // on their module declaration (matched by resolved path) or on
    // every item in the file (say a cfg(kani) harness file) is false
    // for this build, so they have no lines to measure here. An
    // ordinary declared module is not exempt: declared or not, its
    // lines belong in the figures. Crate roots are exempt only when
    // they hold no implementation code beyond declarations.
    {
        let ext = if cfg.backend.language == "c" {
            "c"
        } else {
            "rs"
        };
        let mut on_disk: Vec<PathBuf> = Vec::new();
        for s in &scope {
            collect_files(&dir.join(s), ext, &mut on_disk);
        }
        let mut rels: Vec<String> = Vec::new();
        for abs in &on_disk {
            let abs = abs.canonicalize().unwrap_or_else(|_| abs.clone());
            if let Ok(inside) = abs.strip_prefix(&dir) {
                let rel = rel_path(Path::new(""), inside);
                if scope.iter().any(|s| under(&rel, s)) && !spec.contains(&rel) {
                    rels.push(rel);
                }
            }
        }
        rels.sort();
        rels.dedup();
        let text_of = |rel: &str| -> String {
            for abs in &on_disk {
                let abs = abs.canonicalize().unwrap_or_else(|_| abs.clone());
                if let Ok(inside) = abs.strip_prefix(&dir) {
                    if rel_path(Path::new(""), inside) == rel {
                        return std::fs::read_to_string(&abs).unwrap_or_default();
                    }
                }
            }
            String::new()
        };
        let cfg_declared: std::collections::BTreeSet<String> = if ext == "rs" {
            let mut paths = std::collections::BTreeSet::new();
            for rel in &rels {
                cfg_declared_paths(&text_of(rel), rel, &mut paths);
            }
            paths
        } else {
            std::collections::BTreeSet::new()
        };
        let compiled_out_files: std::collections::BTreeSet<String> = if ext == "rs" {
            rels.iter()
                .filter(|rel| compiled_out(&text_of(rel)))
                .cloned()
                .collect()
        } else {
            std::collections::BTreeSet::new()
        };
        let reported: std::collections::BTreeSet<&str> =
            measured.iter().map(|r| r.file.as_str()).collect();
        for rel in &rels {
            if let Some(e) = c.exclude.iter().find(|e| under(rel, &e.path)) {
                used_exclusions.insert(e.path.clone());
                continue;
            }
            if reported.contains(rel.as_str())
                || excluded.iter().any(|e| e["file"].as_str() == Some(rel))
            {
                continue;
            }
            if ext == "rs" {
                let base = rel.rsplit('/').next().unwrap_or(rel);
                if base == "lib.rs" || base == "main.rs" {
                    // A crate root is exempt only when it holds no
                    // implementation code of its own.
                    if !root_has_code(&text_of(rel)) {
                        continue;
                    }
                } else if cfg_declared.contains(rel.as_str())
                    || compiled_out_files.contains(rel.as_str())
                {
                    continue;
                }
            }
            f.error(
                rel,
                format!(
                    "{rel} is in scope but not in the coverage report and not excluded; \
                     build it into the measured runs or exclude it with a register entry \
                     ([coverage] exclude)"
                ),
            );
        }
    }
    for e in &c.exclude {
        if !used_exclusions.contains(&e.path) {
            f.warn(
                l.config_rel(),
                format!("coverage exclusion {} matches no measured file", e.path),
            );
        }
    }
    if measured.is_empty() {
        f.error(
            rep.as_str(),
            format!(
                "no file under {} is in the report; check the command and [coverage] paths",
                scope.join(", ")
            ),
        );
    }
    // A metric with no counts at all, in code that has lines, was not
    // measured (for example branch coverage on stable Rust).
    let has_code = totals.lines.count > 0;
    if !measured.is_empty() && !has_code {
        f.error(
            rep.as_str(),
            "the files in scope have no line counts: nothing was measured",
        );
    }
    let mut checks = Vec::new();
    for t in ths {
        let n = match t.metric {
            "line" => totals.lines,
            "region" => totals.regions,
            "branch" => totals.branches,
            _ => totals.mcdc,
        };
        let pct = n.percent();
        if n.count == 0 && has_code {
            match t.metric {
                "branch" => {
                    f.error(
                        rep.as_str(),
                        format!(
                            "branch coverage is required ({}) but the report has no branches; for Rust use a nightly toolchain with `cargo llvm-cov --branch` ([coverage] branch = true)",
                            t.source
                        ),
                    );
                    checks.push(json!({"metric": t.metric, "min": t.min, "source": t.source, "measured": null}));
                    continue;
                }
                "mcdc" => {
                    // LLVM counts MC/DC only for decisions with two or more
                    // conditions; none can mean none exist, or that the build
                    // was not instrumented for it. The gate cannot tell, so
                    // it fails unless a register entry records that a person
                    // checked there are no such decisions.
                    match c.mcdc_none_entry.as_deref() {
                        Some(e) if p.register_ids().contains(e) => f.warn(
                            rep.as_str(),
                            format!("the report has no MC/DC conditions; accepted on register entry {e}, which says no decision has two or more conditions"),
                        ),
                        Some(e) => {
                            f.error(
                                l.config_rel(),
                                format!("coverage.mcdc_none_entry names {e}, which {} does not define", cfg.register.file),
                            );
                            checks.push(json!({"metric": t.metric, "min": t.min, "source": t.source, "measured": null}));
                            continue;
                        }
                        None => {
                            f.error(
                                rep.as_str(),
                                format!(
                                    "MC/DC coverage is required ({}) but the report has no MC/DC conditions: either the build was not instrumented (clang -fcoverage-mcdc) or no decision has two or more conditions. The gate cannot tell which; if a person has checked the second, record it in a register entry and name it in [coverage] mcdc_none_entry",
                                    t.source
                                ),
                            );
                            checks.push(json!({"metric": t.metric, "min": t.min, "source": t.source, "measured": null}));
                            continue;
                        }
                    }
                }
                _ => {}
            }
        }
        let ok = pct + 1e-9 >= t.min;
        if !ok {
            f.error(
                rep.as_str(),
                format!(
                    "{} coverage {:.2}% ({} of {}) is below {:.2}% ({})",
                    t.metric, pct, n.covered, n.count, t.min, t.source
                ),
            );
        }
        checks.push(json!({"metric": t.metric, "min": t.min, "source": t.source, "measured": pct, "covered": n.covered, "count": n.count, "ok": ok}));
    }
    if ths.is_empty() {
        f.warn(
            l.config_rel(),
            "no coverage thresholds set; figures are recorded but not checked",
        );
    }
    let fmt = |name: &str, n: Count| {
        if n.count == 0 {
            format!("{name} -")
        } else {
            format!("{name} {:.1}%", n.percent())
        }
    };
    let summary = format!(
        "{}, {}, {}, {} ({} files{})",
        fmt("line", totals.lines),
        fmt("region", totals.regions),
        fmt("branch", totals.branches),
        fmt("MC/DC", totals.mcdc),
        measured.len(),
        if excluded.is_empty() {
            String::new()
        } else {
            format!(", {} excluded", excluded.len())
        }
    );
    f.into_result(
        "coverage",
        summary,
        json!({
            "command": cmd,
            "tool": tool,
            "criterion": required,
            "totals": totals,
            "thresholds": checks,
            "files": measured,
            "excluded": excluded,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cfg_predicates_evaluate_for_this_build() {
        assert_eq!(cfg_eval("unix"), tri_of(cfg!(unix)));
        assert_eq!(cfg_eval("windows"), tri_of(cfg!(windows)));
        assert_eq!(cfg_eval("not(unix)"), tri_of(!cfg!(unix)));
        assert_eq!(cfg_eval("any()"), Tri::Inactive);
        assert_eq!(cfg_eval("all()"), Tri::Active);
        assert_eq!(cfg_eval("kani"), Tri::Inactive);
        assert_eq!(cfg_eval("feature = \"x\""), Tri::Unknown);
        assert_eq!(
            cfg_eval("target_os = \"linux\""),
            tri_of(std::env::consts::OS == "linux")
        );
        assert_eq!(
            cfg_eval("all(unix, feature = \"x\")"),
            if cfg!(unix) {
                Tri::Unknown
            } else {
                Tri::Inactive
            }
        );
        assert_eq!(cfg_eval("any(kani, windows)"), tri_of(cfg!(windows)));
    }

    #[test]
    fn compiled_out_respects_predicates_strings_and_lifetimes() {
        // Every item cfg-gated off (custom cfg): compiled out.
        assert!(compiled_out("#[cfg(kani)]\nmod v { pub fn f() {} }\n"));
        // Always-true cfg: live code, never compiled out.
        assert!(!compiled_out("#[cfg(all())]\npub fn live() {}\n"));
        // Active cfg (unix on unix, windows on windows): live code.
        assert!(!compiled_out("pub fn live() {}\n"));
        if cfg!(unix) {
            assert!(!compiled_out("#[cfg(unix)]\nfn x() {}\n"));
        }
        // Braces in strings do not swallow the following live item.
        assert!(!compiled_out(
            "#[cfg(any())]\npub fn disabled() { let _ = \"{\"; }\npub fn live() {}\n"
        ));
        // Braces in comments and char literals likewise.
        assert!(!compiled_out(
            "#[cfg(any())]\nfn d() { let _ = '}'; } // }\npub fn live() {}\n"
        ));
        // A lifetime is not a char literal ending the scan early.
        assert!(!compiled_out(
            "#[cfg(any())]\nfn d(x: &'static str) -> &'static str { x }\npub fn live() {}\n"
        ));
        // Raw strings with hashes.
        assert!(!compiled_out(
            "#[cfg(any())]\nfn d() { let _ = r#\"}\"#; }\npub fn live() {}\n"
        ));
    }

    #[test]
    fn cfg_declared_paths_associate_and_resolve() {
        let text = "#[cfg(test)]\nmod tests;\npub mod real;\n\n#[cfg(kani)]\npub mod sub;\n";
        let mut into = std::collections::BTreeSet::new();
        cfg_declared_paths(text, "src/lib.rs", &mut into);
        // cfg(test) is active in a test build, and in any case belongs
        // to `tests`, not to the following `real` declaration.
        assert!(!into.contains("src/real.rs"));
        assert!(into.contains("src/sub.rs"));
        assert!(into.contains("src/sub/mod.rs"));
        // Resolved against the declaring file's directory.
        let mut into2 = std::collections::BTreeSet::new();
        cfg_declared_paths("#[cfg(kani)]\npub mod common;\n", "src/a/b.rs", &mut into2);
        assert!(into2.contains("src/a/common.rs"));
        assert!(!into2.contains("src/common.rs"));
        // An always-true cfg on the declaration is not an exemption.
        let mut into3 = std::collections::BTreeSet::new();
        cfg_declared_paths(
            "#[cfg(all())]\npub mod untested;\n",
            "src/lib.rs",
            &mut into3,
        );
        assert!(!into3.contains("src/untested.rs"));
    }

    #[test]
    fn crate_roots_without_code_are_exempt_only() {
        assert!(!root_has_code("pub mod ring;\npub mod spec;\n"));
        assert!(!root_has_code(
            "#![allow(dead_code)]\nuse std::fmt;\npub mod x;\n#[cfg(kani)]\nfn proof() {}\n"
        ));
        assert!(root_has_code("pub mod ring;\npub fn live() {}\n"));
        assert!(root_has_code("pub struct S;\n"));
    }
}
