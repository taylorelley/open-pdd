//! `open-pdd init`: start a project with its standards profile chosen.
//!
//! The profile (see [`crate::config::PROFILES`]) is picked once, at project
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

/// The path from `dir` to the nearest directory at or above it whose
/// `Cargo.toml` has a `[workspace]` table, as `"."` or `"../.."`. With no
/// such directory, `"."` (the crate is its own workspace root). Worked out
/// on the path as given (made absolute, not following links), so a crate in
/// `crates/<name>` gets `"../.."`.
pub fn workspace_rel(dir: &Path) -> String {
    let abs = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(dir))
            .unwrap_or_else(|_| dir.to_path_buf())
    };
    // Lexical normalisation: drop `.` and fold `..`.
    let mut norm = std::path::PathBuf::new();
    for c in abs.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                norm.pop();
            }
            other => norm.push(other),
        }
    }
    for (up, anc) in norm.ancestors().enumerate() {
        let manifest = anc.join("Cargo.toml");
        let is_ws = std::fs::read_to_string(&manifest)
            .ok()
            .and_then(|t| t.parse::<toml::Table>().ok())
            .is_some_and(|t| t.contains_key("workspace"));
        if is_ws {
            return if up == 0 {
                ".".into()
            } else {
                vec![".."; up].join("/")
            };
        }
    }
    ".".into()
}

fn language_of(prover: &str) -> Result<&'static str, String> {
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
        prof.title
    ));
    t.push_str(&format!("profile = {}\n", q(prof.name)));
    if let Some(al) = &o.assurance_level {
        t.push_str(&format!("assurance_level = {}\n", q(al)));
    }
    t.push_str(&format!(
        "\n[backend]\nlanguage = {}\nprover = {}\n",
        q(language),
        q(&o.prover)
    ));
    let signoff = prof.name == "do-278a"
        && matches!(o.assurance_level.as_deref(), Some("AL1" | "AL2" | "AL3"));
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
    let ws = o.workspace.clone().unwrap_or_else(|| workspace_rel(dir));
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
                config::profile(&o.profile).map(|p| p.title).unwrap_or("")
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

/// The profile list, as `open-pdd profiles` prints it.
pub fn profiles_text() -> String {
    let mut o = String::new();
    for p in config::PROFILES {
        o.push_str(&format!(
            "{}{}\n    {}\n    {}\n",
            p.name,
            if p.name == DEFAULT_PROFILE {
                " (default)"
            } else {
                ""
            },
            p.title,
            p.summary
        ));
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
