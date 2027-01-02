//! `spec-lock` gate and the `lock` command: approved files keep the hashes
//! recorded when they were approved.

use crate::config::Loaded;
use crate::report::{Findings, GateResult};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

const HEADER: &str = "# open-pdd lock file. Written by `open-pdd lock` when the files below are\n\
# approved (R2 spec review, R3 register sign-off). Do not edit by hand.\n\
# SHA-256 and path, relative to the directory of open-pdd.toml.\n";

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(hex(&Sha256::digest(&bytes)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Current hashes of every locked file, in configuration order.
pub fn current(l: &Loaded) -> Vec<(String, Result<String, String>)> {
    l.cfg
        .lock
        .files
        .iter()
        .map(|f| (f.clone(), sha256_file(&l.resolve(f))))
        .collect()
}

pub fn parse(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (h, p) = l.split_once(char::is_whitespace)?;
            Some((p.trim().to_string(), h.to_string()))
        })
        .collect()
}

/// `open-pdd lock`: write the lock file.
pub fn write(l: &Loaded) -> Result<String, String> {
    if l.cfg.lock.files.is_empty() {
        return Err("[lock] files is empty: nothing to lock".into());
    }
    let mut out = String::from(HEADER);
    for (f, h) in current(l) {
        out.push_str(&format!("{}  {f}\n", h?));
    }
    let path = l.resolve(&l.cfg.lock.file);
    std::fs::write(&path, &out).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(format!(
        "wrote {} ({} files)",
        path.display(),
        l.cfg.lock.files.len()
    ))
}

/// Whether this project has had an approval: a review record, or a lock file
/// in the last commit. A lock file that is missing then was lost or removed.
fn once_locked(l: &Loaded) -> bool {
    l.resolve("approvals.json").exists()
        || Command::new("git")
            .args(["cat-file", "-e", &format!("HEAD:./{}", l.cfg.lock.file)])
            .current_dir(&l.dir)
            .output()
            .is_ok_and(|o| o.status.success())
}

/// Whether the project has the agent tools but no review record: writing the
/// lock file alone then does not satisfy its approvals check.
pub fn needs_review_records(l: &Loaded) -> bool {
    let tool = "pdd/agent/tools/pdd_approve.py";
    !l.resolve("approvals.json").exists()
        && std::path::absolute(&l.dir).is_ok_and(|d| d.ancestors().any(|a| a.join(tool).is_file()))
}

pub fn run(l: &Loaded, baseline: Option<&str>) -> GateResult {
    let mut f = Findings::default();
    let cfg = &l.cfg;
    let lock_rel = cfg.lock.file.as_str();
    let conf = l.config_rel();
    let locked = |name: &str| {
        let name = name.trim_start_matches("./");
        cfg.lock
            .files
            .iter()
            .any(|x| x.trim_start_matches("./") == name)
    };

    if cfg.lock.files.is_empty() {
        f.error(conf.as_str(), "[lock] files is empty: nothing is protected");
    }
    for (what, name) in [
        ("requirements file", &cfg.requirements.file),
        ("register", &cfg.register.file),
    ] {
        if !locked(name) {
            f.error(
                conf.as_str(),
                format!("the {what} {name} is not in [lock] files"),
            );
        }
    }
    for s in &cfg.sources.spec {
        if !locked(s) {
            f.error(
                conf.as_str(),
                format!("spec file {s} is not in [lock] files"),
            );
        }
    }
    if !locked(&conf) {
        f.error(
            conf.as_str(),
            format!("{conf} (the gate configuration) is not in [lock] files"),
        );
    }
    if !locked(&cfg.mutate.file) && l.resolve(&cfg.mutate.file).exists() {
        f.warn(
            conf.as_str(),
            format!("mutants file {} is not locked", cfg.mutate.file),
        );
    }

    if cfg.backend.language == "rust" && l.resolve("Cargo.toml").exists() {
        let open: Vec<&str> = ["Cargo.toml", "src/lib.rs"]
            .into_iter()
            .filter(|f| l.resolve(f).exists() && !locked(f))
            .collect();
        if !open.is_empty() {
            f.warn(
                conf.as_str(),
                format!(
                    "{} decide what is compiled and are not locked: the escape-hatch gate checks them, but they can change without review",
                    open.join(" and ")
                ),
            );
        }
    }

    let mut waiting = false;
    let lock_text = match std::fs::read_to_string(l.resolve(lock_rel)) {
        Ok(t) => Some(t),
        Err(_) => {
            // A configuration problem above, or a lock file this project had
            // and lost, is broken, not waiting.
            waiting = !f.has_errors() && baseline.is_none() && !once_locked(l);
            f.error(
                lock_rel,
                if waiting {
                    "nothing is approved yet. A person reads the locked files, then approves them: /pdd-approve in the agent, or `open-pdd lock` without the agent tools"
                } else {
                    "lock file missing: restore it, or run `open-pdd lock` after the spec and register are approved"
                },
            );
            None
        }
    };
    let mut matched = 0usize;
    if let Some(text) = &lock_text {
        let recorded = parse(text);
        for (file, hash) in current(l) {
            match (hash, recorded.get(&file)) {
                (Err(e), _) => f.error(file.as_str(), e),
                (Ok(_), None) => f.error(lock_rel, format!("{file} is in [lock] files but has no recorded hash")),
                (Ok(h), Some(r)) if &h != r => f.error(
                    file.as_str(),
                    "changed since it was locked: this needs a change request and re-review, not a code change",
                ),
                (Ok(_), Some(_)) => matched += 1,
            }
        }
        for file in recorded.keys() {
            if !locked(file) {
                f.error(
                    lock_rel,
                    format!("{file} is recorded but no longer in [lock] files"),
                );
            }
        }
    }

    let mut baseline_status = serde_json::Value::Null;
    if let (Some(base), Some(text)) = (baseline, &lock_text) {
        baseline_status = json!(compare_baseline(l, base, text, &mut f));
    }

    let summary = format!(
        "{matched} of {} locked files match {lock_rel}",
        cfg.lock.files.len()
    );
    let mut data = json!({"locked": cfg.lock.files.len(), "matched": matched});
    if !baseline_status.is_null() {
        data["baseline"] = baseline_status;
    }
    let mut r = f.into_result("spec-lock", summary, data);
    r.awaiting_approval = waiting;
    r
}

/// `git show <base>:./<rel>` run in the config directory.
fn git_show(dir: &Path, base: &str, rel: &str) -> Option<String> {
    let o = Command::new("git")
        .args([
            "show",
            &format!("{base}:./{}", rel.trim_start_matches("./")),
        ])
        .current_dir(dir)
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The lock file path that the baseline's own configuration names, so a
/// change that moves the lock file is compared with the old one.
fn baseline_lock_rel(l: &Loaded, base: &str) -> Option<String> {
    let mut names = vec![l.config_rel()];
    if names[0] != crate::config::CONFIG_FILE {
        names.push(crate::config::CONFIG_FILE.to_string());
    }
    let text = names.iter().find_map(|n| git_show(&l.dir, base, n))?;
    let v: toml::Value = toml::from_str(&text).ok()?;
    Some(
        v.get("lock")
            .and_then(|t| t.get("file"))
            .and_then(|f| f.as_str())
            .unwrap_or("pdd.lock")
            .to_string(),
    )
}

fn compare_baseline(l: &Loaded, base: &str, now: &str, f: &mut Findings) -> &'static str {
    let lock_rel = l.cfg.lock.file.as_str();
    let ok = Command::new("git")
        .args([
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{base}^{{commit}}"),
        ])
        .current_dir(&l.dir)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        f.error(
            lock_rel,
            format!("baseline '{base}' is not a commit in this repository"),
        );
        return "error";
    }
    let base_rel = baseline_lock_rel(l, base).unwrap_or_else(|| lock_rel.to_string());
    let moved = base_rel.trim_start_matches("./") != lock_rel.trim_start_matches("./");
    let out = git_show(&l.dir, base, &base_rel);
    if moved && out.is_some() {
        f.error(
            lock_rel,
            format!("the lock file moved from {base_rel} (at {base}) to {lock_rel}: needs a change request and re-review"),
        );
    }
    match out {
        Some(text) => {
            let old = parse(&text);
            let new = parse(now);
            if old == new {
                return if moved { "moved" } else { "unchanged" };
            }
            for (file, h) in &new {
                match old.get(file) {
                    None => f.error(
                        lock_rel,
                        format!("{file} newly locked since {base}: needs review and approval"),
                    ),
                    Some(o) if o != h => f.error(
                        lock_rel,
                        format!(
                            "{file} changed since {base}: needs a change request and re-review"
                        ),
                    ),
                    _ => {}
                }
            }
            for file in old.keys().filter(|k| !new.contains_key(*k)) {
                f.error(
                    lock_rel,
                    format!("{file} was locked at {base} and is no longer locked"),
                );
            }
            "changed"
        }
        _ => {
            f.warn(lock_rel, format!("no lock file at {base}: this change introduces it, so all locked files need approval"));
            "new"
        }
    }
}
