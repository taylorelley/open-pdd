//! `open-pdd init`: start a project with its standards profile chosen.
//!
//! The profile (see [`crate::profile`]) is picked once, at project
//! start, and written into `open-pdd.toml` explicitly, so a project never
//! falls into a standard by accident. Agent commands (for example
//! `/pdd-intent`) ask the person which profile applies and call this.

use crate::config::{self, CONFIG_FILE, DEFAULT_PROFILE};
use std::path::Path;

/// What `init` needs to write a starting configuration.
pub struct InitOptions {
    pub name: String,
    pub package: String,
    pub profile: String,
    pub assurance_level: Option<String>,
    pub prover: String,
    /// The Cargo workspace root, relative to the crate directory. `None`:
    /// `init` finds it (see [`workspace_rel`]).
    pub workspace: Option<String>,
}

impl Default for InitOptions {
    fn default() -> Self {
        Self {
            name: String::new(),
            package: String::new(),
            profile: DEFAULT_PROFILE.into(),
            assurance_level: None,
            prover: "verus".into(),
            workspace: None,
        }
    }
}

/// The project name and Cargo package name. Each one not given comes from
/// the other, and then from the directory's name.
pub fn names(
    dir: &Path,
    name: Option<&str>,
    package: Option<&str>,
) -> Result<(String, String), String> {
    let dir_name = resolve(dir)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = name.or(package).unwrap_or(&dir_name).to_string();
    let package = match package {
        Some(p) => p.to_string(),
        None => name
            .to_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join("-"),
    };
    if !package.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Err(format!(
            "cannot make a package name from {name:?}: give one with --package (letters, digits, - and _, starting with a letter)"
        ));
    }
    Ok((name, package))
}

/// The path from `dir` to the Cargo workspace root that `dir` belongs to,
/// as `"."` or `"../.."`. That is the nearest directory at or above `dir`
/// whose `Cargo.toml` has a `[workspace]` table that does not exclude `dir`
/// and, if it lists `members`, includes it. With none, `"."` (the crate is
/// its own root). The path is resolved through any links that exist, so a
/// crate in `crates/<name>` gets `"../.."`.
pub fn workspace_rel(dir: &Path) -> String {
    let abs = resolve(dir);
    for (up, anc) in abs.ancestors().enumerate() {
        let manifest = anc.join("Cargo.toml");
        let Some(ws) = std::fs::read_to_string(&manifest)
            .ok()
            .and_then(|t| t.parse::<toml::Table>().ok())
            .and_then(|t| t.get("workspace").and_then(|w| w.as_table()).cloned())
        else {
            continue;
        };
        let rel: Vec<String> = abs
            .strip_prefix(anc)
            .map(|r| {
                r.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let list = |key: &str| -> Vec<String> {
            ws.get(key)
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        };
        let excluded = list("exclude").iter().any(|e| {
            let e: Vec<&str> = e
                .split('/')
                .filter(|c| !c.is_empty() && *c != ".")
                .collect();
            !e.is_empty() && rel.len() >= e.len() && rel.iter().zip(&e).all(|(a, b)| a == b)
        });
        let members = list("members");
        let member = up == 0 || members.iter().any(|m| glob_path(m, &rel));
        // The nearest workspace decides: Cargo does not look further up.
        return if excluded || !member {
            ".".into()
        } else if up == 0 {
            ".".into()
        } else {
            vec![".."; up].join("/")
        };
    }
    ".".into()
}

/// `dir` made absolute, with its longest existing prefix resolved through
/// links and the rest normalised lexically.
fn resolve(dir: &Path) -> std::path::PathBuf {
    let abs = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(dir))
            .unwrap_or_else(|_| dir.to_path_buf())
    };
    let mut base = std::path::PathBuf::new();
    let mut rest: Vec<std::path::Component> = Vec::new();
    for c in abs.components() {
        if rest.is_empty() {
            let next = base.join(c);
            if next.exists() {
                base = next.canonicalize().unwrap_or(next);
                continue;
            }
        }
        rest.push(c);
    }
    for c in rest {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                base.pop();
            }
            other => base.push(other),
        }
    }
    base
}

/// Whether a workspace `members` entry (path components, `*` and `?`
/// within one component) names the path `rel`.
fn glob_path(pattern: &str, rel: &[String]) -> bool {
    let pat: Vec<&str> = pattern
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect();
    pat.len() == rel.len() && pat.iter().zip(rel).all(|(p, r)| glob_one(p, r))
}

fn glob_one(p: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (p.chars().collect(), s.chars().collect());
    fn go(p: &[char], s: &[char]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some('*') => (0..=s.len()).any(|i| go(&p[1..], &s[i..])),
            Some('?') => !s.is_empty() && go(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    go(&p, &s)
}

pub fn language_of(prover: &str) -> Result<&'static str, String> {
    match prover {
        "verus" | "kani" => Ok("rust"),
        "frama-c" | "cbmc" => Ok("c"),
        other => Err(format!(
            "unknown prover {other:?}; expected verus, kani, frama-c or cbmc"
        )),
    }
}

/// The starting `open-pdd.toml` text. Validated before it is returned.
pub fn config_text(o: &InitOptions) -> Result<String, String> {
    let language = language_of(&o.prover)?;
    let prof = config::profile(&o.profile).ok_or_else(|| {
        format!(
            "unknown profile {:?}; run `open-pdd profiles` to list them",
            o.profile
        )
    })?;
    // TOML basic strings: escape with the toml crate, not Rust Debug.
    let q = |s: &str| toml::Value::String(s.to_string()).to_string();
    let mut t = String::new();
    t.push_str("# open-pdd gate configuration. See docs/cli.md section 3.\n\n");
    t.push_str("[project]\n");
    t.push_str(&format!("name = {}\n", q(&o.name)));
    t.push_str(&format!("package = {}\n", q(&o.package)));
    t.push_str(&format!(
        "workspace = {}    # Cargo workspace root, relative to this file\n",
        q(o.workspace.as_deref().unwrap_or("."))
    ));
    t.push_str(&format!(
        "# Standards profile, chosen at project start: {}.\n",
        prof.profile.title
    ));
    t.push_str(&format!("profile = {}\n", q(prof.id())));
    if let Some(al) = &o.assurance_level {
        t.push_str(&format!("assurance_level = {}\n", q(al)));
    }
    t.push_str(&format!(
        "\n[backend]\nlanguage = {}\nprover = {}\n",
        q(language),
        q(&o.prover)
    ));
    let signoff = prof
        .level_of(o.assurance_level.as_deref())
        .is_some_and(|l| l.require_signoff);
    t.push_str(&format!(
        "\n[register]\nfile = \"trusted.md\"\nrequire_signoff = {signoff}\n"
    ));
    t.push_str(
        "\n[sources]\nsrc = \"src\"\nspec = []    # locked spec files\ncore = []    # verified implementation files\ntests = [\"tests\"]\n",
    );
    t.push_str(
        "\n[lock]\nfile = \"pdd.lock\"\nfiles = [\"open-pdd.toml\", \"intent.md\", \"trusted.md\"]\n",
    );
    // Check the result parses and meets the profile's rules.
    let cfg: config::Config =
        toml::from_str(&t).map_err(|e| format!("internal error, generated config: {e}"))?;
    cfg.validate()?;
    Ok(t)
}

/// Write `open-pdd.toml`, and `intent.md` and `trusted.md` if absent, in
/// `dir`. Refuses to overwrite an existing configuration. Returns the
/// paths written.
pub fn init(dir: &Path, o: &InitOptions) -> Result<Vec<String>, String> {
    if o.name.trim().is_empty() || o.package.trim().is_empty() {
        return Err("init needs --name and --package".into());
    }
    // symlink_metadata sees an entry even when it is a dangling link.
    let entry = |p: &Path| std::fs::symlink_metadata(p).is_ok();
    let cfg_path = dir.join(CONFIG_FILE);
    if entry(&cfg_path) {
        return Err(format!(
            "{} already exists; the profile of an existing project is changed by editing it, which is a locked-file change",
            cfg_path.display()
        ));
    }
    // intent.md and trusted.md are kept if present, but a dangling link
    // would make init write through it, outside this project.
    for name in ["intent.md", "trusted.md"] {
        let p = dir.join(name);
        if entry(&p) && !p.exists() {
            return Err(format!(
                "{} is a link to nothing; remove it first",
                p.display()
            ));
        }
    }
    // C backends pass crate-relative source paths to their tools, which run
    // from the workspace directory, so a C crate stays its own root.
    let c_backend = matches!(o.prover.as_str(), "frama-c" | "cbmc");
    let ws = o.workspace.clone().unwrap_or_else(|| {
        if c_backend {
            ".".into()
        } else {
            workspace_rel(dir)
        }
    });
    let text = config_text(&InitOptions {
        name: o.name.clone(),
        package: o.package.clone(),
        profile: o.profile.clone(),
        assurance_level: o.assurance_level.clone(),
        prover: o.prover.clone(),
        workspace: Some(ws),
    })?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    // Paths this call creates, recorded before the write so a write that
    // creates the file and then fails is still rolled back.
    let mut written: Vec<std::path::PathBuf> = Vec::new();
    let mut write = |name: &str, body: &str| -> Result<(), String> {
        let p = dir.join(name);
        written.push(p.clone());
        // create_new: never follow or replace an entry that appeared since
        // the checks above.
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .map_err(|e| {
                written.pop();
                format!("cannot write {}: {e}", p.display())
            })?;
        std::io::Write::write_all(&mut f, body.as_bytes())
            .map_err(|e| format!("cannot write {}: {e}", p.display()))
    };
    let result = (|| -> Result<(), String> {
        write(CONFIG_FILE, &text)?;
        if !dir.join("intent.md").exists() {
            write(
            "intent.md",
            &format!(
                "# Intent: {}\n\nStandards profile: {}.\n\n## Requirements\n\n<!-- One heading per requirement, then its text and one line:\n     Evidence: proved | tested | assumed -->\n",
                o.name,
                config::profile(&o.profile).map(|p| p.profile.title.as_str()).unwrap_or("")
            ),
        )?;
        }
        if !dir.join("trusted.md").exists() {
            write(
                "trusted.md",
                &format!("# Trusted register: {}\n\nNo entries yet.\n", o.name),
            )?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        // Leave no partial project behind: remove the files this call made.
        for f in &written {
            let _ = std::fs::remove_file(f);
        }
        return Err(e);
    }
    Ok(written.iter().map(|p| p.display().to_string()).collect())
}

/// The profile list, as `open-pdd profiles` prints it: each profile's id,
/// title, source edition, verification status and summary, and its levels.
pub fn profiles_text() -> String {
    let mut o = String::new();
    for p in crate::profile::all() {
        let m = &p.profile;
        o.push_str(&format!(
            "{}{}\n    {}\n",
            m.id,
            if m.id == DEFAULT_PROFILE {
                " (default)"
            } else {
                ""
            },
            m.title,
        ));
        if let Some(std) = &m.standard {
            o.push_str(&format!(
                "    Source: {}{}\n",
                std,
                m.edition
                    .as_deref()
                    .map(|e| format!(", edition {e}"))
                    .unwrap_or_default()
            ));
        }
        o.push_str(&format!(
            "    Profile data: version {}; {}\n",
            m.version, m.status
        ));
        if !p.levels.is_empty() {
            o.push_str(&format!(
                "    Levels ({}{}): {}\n",
                m.level_name.as_deref().unwrap_or("assurance level"),
                if m.level_required { ", required" } else { "" },
                p.levels
                    .iter()
                    .map(|l| if l.coverage == "none" {
                        l.id.clone()
                    } else {
                        format!("{} ({})", l.id, l.coverage)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        o.push_str(&format!("    {}\n", m.summary));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(profile: &str, al: Option<&str>) -> InitOptions {
        InitOptions {
            name: "Demo".into(),
            package: "demo".into(),
            profile: profile.into(),
            assurance_level: al.map(String::from),
            prover: "verus".into(),
            workspace: None,
        }
    }

    #[test]
    fn names_come_from_the_directory_when_they_are_not_given() {
        let d = Path::new("/somewhere/My Crate");
        let ok = |n, p| names(d, n, p).unwrap();
        assert_eq!(ok(None, None), ("My Crate".into(), "my-crate".into()));
        assert_eq!(ok(Some("Flow rate"), None).1, "flow-rate");
        assert_eq!(ok(None, Some("abc")), ("abc".into(), "abc".into()));
        assert!(names(Path::new("/x/42"), None, None).is_err());
        assert!(names(d, None, Some("")).is_err());
    }

    #[test]
    fn workspace_path_points_at_the_cargo_workspace_root() {
        let root = std::env::temp_dir().join(format!("open-pdd-init-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("crates")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n",
        )
        .unwrap();
        // A crate in crates/<name>: the root is two levels up.
        let dir = root.join("crates/demo");
        init(&dir, &opts("generic", None)).unwrap();
        let t = std::fs::read_to_string(dir.join(CONFIG_FILE)).unwrap();
        let cfg: config::Config = toml::from_str(&t).unwrap();
        assert_eq!(cfg.project.workspace, "../..", "{t}");
        // A package Cargo.toml in between is not a workspace root.
        std::fs::create_dir_all(root.join("crates/pkg")).unwrap();
        std::fs::write(
            root.join("crates/pkg/Cargo.toml"),
            "[package]\nname = \"pkg\"\n",
        )
        .unwrap();
        assert_eq!(workspace_rel(&root.join("crates/pkg")), "../..");
        // Relative paths with `.` and `..` resolve the same way.
        assert_eq!(workspace_rel(&root.join("crates/./x/../demo")), "../..");
        // The crate at the root itself.
        assert_eq!(workspace_rel(&root), ".");
        // An excluded package, or one the members list does not name, is its own root.
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"crates/standalone\"]\n",
        )
        .unwrap();
        assert_eq!(workspace_rel(&root.join("crates/standalone")), ".");
        assert_eq!(workspace_rel(&root.join("tools/other")), ".");
        assert_eq!(workspace_rel(&root.join("crates/demo")), "../..");
        // A link is followed before `..` is applied.
        #[cfg(unix)]
        {
            std::fs::create_dir_all(root.join("deep/d1/d2")).unwrap();
            std::fs::create_dir_all(root.join("sub")).unwrap();
            std::os::unix::fs::symlink(root.join("deep/d1/d2"), root.join("sub/link")).unwrap();
            // sub/link/../gen is deep/d1/gen: not a member of crates/*.
            assert_eq!(workspace_rel(&root.join("sub/link/../gen")), ".");
        }
        // A C crate keeps "." so its tools find crate-relative sources.
        let mut c = opts("generic", None);
        c.prover = "frama-c".into();
        let cdir = root.join("crates/cdemo");
        init(&cdir, &c).unwrap();
        let t = std::fs::read_to_string(cdir.join(CONFIG_FILE)).unwrap();
        assert!(t.contains("workspace = \".\""), "{t}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_profile_is_always_written_explicitly() {
        let t = config_text(&InitOptions {
            name: "Demo".into(),
            package: "demo".into(),
            ..Default::default()
        })
        .unwrap();
        assert!(t.contains("profile = \"generic\""), "{t}");
    }

    #[test]
    fn do278a_needs_an_assurance_level() {
        assert!(config_text(&opts("do-278a", None)).is_err());
        let t = config_text(&opts("do-278a", Some("AL3"))).unwrap();
        assert!(t.contains("require_signoff = true"), "{t}");
        let t = config_text(&opts("do-278a", Some("AL4"))).unwrap();
        assert!(t.contains("require_signoff = false"), "{t}");
    }

    #[test]
    fn unknown_profile_is_rejected() {
        let e = config_text(&opts("iso-26262", None)).unwrap_err();
        assert!(e.contains("open-pdd profiles"), "{e}");
    }

    #[test]
    fn init_refuses_to_overwrite() {
        let dir = std::env::temp_dir().join(format!("open-pdd-init-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        init(&dir, &opts("generic", None)).unwrap();
        assert!(dir.join("intent.md").exists());
        let e = init(&dir, &opts("generic", None)).unwrap_err();
        assert!(e.contains("already exists"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_are_escaped_as_toml_strings() {
        let mut o = opts("generic", None);
        o.name = "Caf\u{e9} \"core\"\tv2\u{7f}".into();
        let t = config_text(&o).unwrap();
        let cfg: config::Config = toml::from_str(&t).unwrap();
        assert_eq!(cfg.project.name, o.name);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_write_leaves_no_partial_project() {
        let dir = std::env::temp_dir().join(format!("open-pdd-init-rb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A dangling link: intent.md does not "exist", but writing through
        // it would put the file outside the project.
        std::os::unix::fs::symlink(dir.join("missing/intent.md"), dir.join("intent.md")).unwrap();
        assert!(init(&dir, &opts("generic", None)).is_err());
        assert!(!dir.join(CONFIG_FILE).exists());
        // The link was there before, so it is left alone.
        assert!(std::fs::symlink_metadata(dir.join("intent.md")).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_config_link_is_refused_and_not_written_through() {
        let dir = std::env::temp_dir().join(format!("open-pdd-init-ln-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
        let target = dir.join("elsewhere/open-pdd.toml");
        std::os::unix::fs::symlink(&target, dir.join(CONFIG_FILE)).unwrap();
        let e = init(&dir, &opts("generic", None)).unwrap_err();
        assert!(e.contains("already exists"), "{e}");
        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
