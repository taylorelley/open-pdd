//! `open-pdd init --starter`: a small crate that builds, proves and passes its
//! tests, to be changed into the real one. And `init --ci`: the CI workflow.

use crate::config::{self, CONFIG_FILE};
use crate::init::{config_text, workspace_rel, InitOptions};
use std::path::{Path, PathBuf};

/// The `vstd` release that belongs to the Verus release in
/// toolchain/verus.env. A test keeps it in step with this repository.
pub const VSTD_VERSION: &str = "0.0.0-2026-11-01-0251";

/// A prover's pinned version file and the script that installs it.
pub struct Toolchain {
    pub pin: &'static str,
    pin_text: &'static str,
    pub script: &'static str,
    script_text: &'static str,
    /// Files the script reads besides the pin.
    beside: &'static [(&'static str, &'static str)],
}

const VERUS: Toolchain = Toolchain {
    pin: "toolchain/verus.env",
    pin_text: include_str!("../../../toolchain/verus.env"),
    script: "scripts/setup-verus.sh",
    script_text: include_str!("../../../scripts/setup-verus.sh"),
    beside: &[],
};
const KANI: Toolchain = Toolchain {
    pin: "toolchain/kani.env",
    pin_text: include_str!("../../../toolchain/kani.env"),
    script: "scripts/setup-kani.sh",
    script_text: include_str!("../../../scripts/setup-kani.sh"),
    beside: &[],
};
const C_TOOLS: Toolchain = Toolchain {
    pin: "toolchain/c-tools.env",
    pin_text: include_str!("../../../toolchain/c-tools.env"),
    script: "scripts/setup-c-tools.sh",
    script_text: include_str!("../../../scripts/setup-c-tools.sh"),
    beside: &[],
};
/// Quint with TLC and Veil, for projects with a `[design]`.
pub const QUINT: Toolchain = Toolchain {
    pin: "toolchain/quint.env",
    pin_text: include_str!("../../../toolchain/quint.env"),
    script: "scripts/setup-quint.sh",
    script_text: include_str!("../../../scripts/setup-quint.sh"),
    beside: &[
        (
            "toolchain/quint/package.json",
            include_str!("../../../toolchain/quint/package.json"),
        ),
        (
            "toolchain/quint/package-lock.json",
            include_str!("../../../toolchain/quint/package-lock.json"),
        ),
    ],
};

pub fn toolchain(prover: &str) -> &'static Toolchain {
    match prover {
        "kani" => &KANI,
        "frama-c" | "cbmc" => &C_TOOLS,
        _ => &VERUS,
    }
}

struct Starter {
    files: &'static [(&'static str, &'static str)],
    spec: &'static [&'static str],
    core: &'static str,
    /// Build inputs locked with the spec.
    also_locked: &'static [&'static str],
    verify: &'static [&'static str],
    test: &'static [&'static str],
    ensures: &'static str,
}

macro_rules! file {
    ($dir:literal, $name:literal) => {
        (
            $name,
            include_str!(concat!("../starter/", $dir, "/", $name)),
        )
    };
}

const VERUS_STARTER: Starter = Starter {
    files: &[
        file!("verus", "Cargo.toml"),
        file!("verus", "src/lib.rs"),
        file!("verus", "src/spec.rs"),
        file!("verus", "src/spec_proofs.rs"),
        file!("verus", "src/verified.rs"),
        file!("verus", "src/shell.rs"),
        file!("verus", "tests/compiled.rs"),
        file!("verus", "trusted.md"),
        file!("verus", "mutants.json"),
    ],
    spec: &["src/spec.rs", "src/spec_proofs.rs"],
    core: "src/verified.rs",
    also_locked: &["Cargo.toml", "src/lib.rs", "mutants.json"],
    verify: &["cargo", "verus", "verify", "-p", "__PACKAGE__"],
    test: &["cargo", "test", "-p", "__PACKAGE__"],
    ensures: "next_value_post(current, requested, max_step, r)",
};
const KANI_STARTER: Starter = Starter {
    files: &[
        file!("kani", "Cargo.toml"),
        file!("kani", "src/lib.rs"),
        file!("kani", "src/spec.rs"),
        file!("kani", "src/limiter.rs"),
        file!("kani", "src/harnesses.rs"),
        file!("kani", "tests/compiled.rs"),
        file!("kani", "trusted.md"),
        file!("kani", "mutants.json"),
    ],
    spec: &["src/spec.rs"],
    core: "src/limiter.rs",
    also_locked: &["Cargo.toml", "src/lib.rs", "mutants.json"],
    verify: &["cargo", "kani"],
    test: &["cargo", "test"],
    ensures: "next_value_post(current, requested, max_step, r)",
};
const C_STARTER: Starter = Starter {
    files: &[
        file!("c", "src/limiter.h"),
        file!("c", "src/limiter.c"),
        file!("c", "tests/test_limiter.c"),
        file!("c", "tests/run.sh"),
        file!("c", "verify.sh"),
        file!("c", "trusted.md"),
        file!("c", "mutants.json"),
    ],
    spec: &["src/limiter.h"],
    core: "src/limiter.c",
    also_locked: &["verify.sh", "tests/run.sh", "mutants.json"],
    verify: &["bash", "verify.sh"],
    test: &["bash", "tests/run.sh"],
    ensures: "next_value_post(current, requested, max_step, \\result)",
};

const INTENT: &str = include_str!("../starter/intent.md");
const REQ04: &str = "
### REQ-04
The requested value may be given as text: a whole number in decimal digits, with spaces around it ignored. Any other text, and any number too large to store, is refused.
Traces to: INT-01.

Evidence: tested
";
const GITIGNORE: &str = include_str!("../starter/gitignore");
const CI: &str = include_str!("../starter/ci/open-pdd.yml");

fn starter_for(prover: &str) -> Result<&'static Starter, String> {
    match prover {
        "verus" => Ok(&VERUS_STARTER),
        "kani" => Ok(&KANI_STARTER),
        "frama-c" => Ok(&C_STARTER),
        _ => Err(format!(
            "there is no starter for prover {prover:?}: it cannot check contracts. Use --prover frama-c for C, or init without --starter"
        )),
    }
}

/// The nearest directory at or above `dir` that holds `rel`, as the number
/// of levels up.
fn levels_up(dir: &Path, rel: &str) -> Option<usize> {
    let abs = std::path::absolute(dir).ok()?;
    abs.ancestors().position(|a| a.join(rel).exists())
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    items
        .into_iter()
        .map(|i| format!("    {},\n", toml::Value::String(i)))
        .collect()
}

/// Write the starter into `dir`. Nothing that exists is overwritten: if any
/// file is in the way, nothing is written. Returns the paths written.
pub fn write(dir: &Path, o: &InitOptions) -> Result<Vec<String>, String> {
    let s = starter_for(&o.prover)?;
    if o.package.is_empty()
        || !o
            .package
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || o.package.starts_with(|c: char| !c.is_ascii_alphabetic())
    {
        return Err(format!(
            "{:?} is not a Cargo package name: use letters, digits, - and _, starting with a letter",
            o.package
        ));
    }
    let profile = config::profile(&o.profile).ok_or_else(|| {
        format!(
            "unknown profile {:?}; run `open-pdd profiles` to list them",
            o.profile
        )
    })?;
    let fill = |t: &str| {
        t.replace("__NAME__", o.name.trim())
            .replace("__PACKAGE__", &o.package)
            .replace("__CRATE__", &o.package.replace('-', "_"))
            .replace("__VSTD__", VSTD_VERSION)
            .replace("__PROFILE__", &profile.profile.title)
            .replace("__REQ04__", if o.prover == "verus" { REQ04 } else { "" })
    };
    let is_c = o.prover == "frama-c";
    // The prover runs in the crate, except for a member of a workspace that
    // names it: there Cargo needs the workspace root.
    let ws = if is_c { ".".into() } else { workspace_rel(dir) };
    let tools = toolchain(&o.prover);
    let found = levels_up(dir, tools.pin);
    let pin = match found {
        Some(n) => "../".repeat(n) + tools.pin,
        None => tools.pin.to_string(),
    };

    let mut cfg = config_text(&InitOptions {
        name: o.name.clone(),
        package: o.package.clone(),
        profile: o.profile.clone(),
        assurance_level: o.assurance_level.clone(),
        prover: o.prover.clone(),
        workspace: Some(ws.clone()),
    })?;
    let cut = cfg
        .find("\n[sources]")
        .ok_or("internal error: no [sources] in the generated configuration")?;
    cfg.truncate(cut);
    let words = |w: &[&str]| {
        w.iter()
            .map(|x| toml::Value::String(fill(x)).to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let locked = ["open-pdd.toml", "intent.md", "trusted.md"]
        .iter()
        .chain(s.spec)
        .chain(s.also_locked)
        .map(|f| f.to_string())
        .chain([pin.clone()]);
    cfg.push_str(&format!(
        "\n[sources]\nsrc = \"src\"\nspec = [{}]    # what the code must do: approved and locked\ncore = [{}]    # the code that is proved\ntests = [\"tests\"]\n\
         \n[lock]\nfile = \"pdd.lock\"\n# Everything that decides what the proofs mean.\nfiles = [\n{}]\n\
         \n[verify]\ncommand = [{}]\n\n[test]\ncommand = [{}]\n\n[mutate]\nfile = \"mutants.json\"\n\
         \n# What each public function promises. The code must state exactly this.\n[[contract]]\nfn = \"next_value\"\nreq = \"REQ-01\"\nensures = [{}]\n",
        words(s.spec),
        words(&[s.core]),
        list(locked),
        words(s.verify),
        words(s.test),
        words(&[s.ensures]),
    ));
    let parsed: config::Config =
        toml::from_str(&cfg).map_err(|e| format!("internal error, generated config: {e}"))?;
    parsed.validate()?;

    let mut files: Vec<(PathBuf, String)> = vec![
        (dir.join(CONFIG_FILE), cfg),
        (dir.join("intent.md"), fill(INTENT)),
    ];
    for (name, text) in s.files {
        let mut text = fill(text);
        if *name == "trusted.md" {
            // The register names the pinned version file by its real path.
            let bare = tools.pin.trim_start_matches("toolchain/");
            text = text.replace(&format!("`{bare}`"), &format!("`{pin}`"));
        }
        if *name == "Cargo.toml" && ws == "." {
            // On its own, even inside another workspace's folder.
            text.push_str("\n[workspace]\n");
        }
        files.push((dir.join(name), text));
    }
    if found.is_none() {
        files.push((dir.join(tools.pin), tools.pin_text.into()));
        files.push((dir.join(tools.script), tools.script_text.into()));
    }
    if !dir.join(".gitignore").exists() {
        files.push((dir.join(".gitignore"), GITIGNORE.into()));
    }
    write_all(&files)
}

/// The setup script of a toolchain for the project in `dir`, and what was
/// written to have one. A script installs the version pinned beside it, so it
/// must be the one next to the project's pin: the nearest, as `doctor` reads
/// it. Whichever of its files is missing is written there.
pub fn setup_script(dir: &Path, t: &Toolchain) -> Result<(PathBuf, Vec<String>), String> {
    let home = levels_up(dir, t.pin)
        .or_else(|| levels_up(dir, t.script))
        .map_or_else(|| dir.to_path_buf(), |n| dir.join("../".repeat(n)));
    let missing: Vec<(PathBuf, String)> = [(t.script, t.script_text), (t.pin, t.pin_text)]
        .iter()
        .chain(t.beside)
        .map(|(rel, text)| (home.join(rel), text.to_string()))
        .filter(|(p, _)| !p.exists())
        .collect();
    Ok((home.join(t.script), write_all(&missing)?))
}

/// Write `.github/workflows/open-pdd.yml` at the root of the git checkout
/// that holds `dir`, and the prover's pin and setup script if the crate and
/// the root have none.
pub fn write_ci(dir: &Path, prover: &str) -> Result<Vec<String>, String> {
    let abs = std::path::absolute(dir).map_err(|e| e.to_string())?;
    let up = levels_up(dir, ".git")
        .ok_or("--ci needs a git repository: run `git init` at the project root first")?;
    let root = abs.ancestors().nth(up).unwrap_or(&abs).to_path_buf();
    let mut files = vec![(root.join(".github/workflows/open-pdd.yml"), CI.to_string())];
    let t = toolchain(prover);
    if ![&root, &abs].iter().any(|d| d.join(t.script).exists()) {
        files.push((root.join(t.script), t.script_text.into()));
        if ![&root, &abs].iter().any(|d| d.join(t.pin).exists()) {
            files.push((root.join(t.pin), t.pin_text.into()));
        } else if !root.join(t.pin).exists() {
            return Err(format!(
                "{} is in the crate but {} is not beside it; add it from the open-pdd repository",
                t.pin, t.script
            ));
        }
    }
    write_all(&files)
}

fn write_all(files: &[(PathBuf, String)]) -> Result<Vec<String>, String> {
    // symlink_metadata sees an entry even when it is a dangling link.
    if let Some((p, _)) = files
        .iter()
        .find(|(p, _)| std::fs::symlink_metadata(p).is_ok())
    {
        return Err(format!(
            "{} already exists; nothing was written",
            p.display()
        ));
    }
    let mut written: Vec<&PathBuf> = Vec::new();
    let put = |p: &PathBuf, text: &str| -> std::io::Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)?;
        std::io::Write::write_all(&mut f, text.as_bytes())?;
        #[cfg(unix)]
        if p.extension().is_some_and(|x| x == "sh") {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    };
    for (p, text) in files {
        if let Err(e) = put(p, text) {
            // create_new failed on an existing file, or wrote part of ours.
            let partial = (e.kind() != std::io::ErrorKind::AlreadyExists).then_some(p);
            for w in written.into_iter().chain(partial) {
                let _ = std::fs::remove_file(w);
            }
            return Err(format!("cannot write {}: {e}", p.display()));
        }
        written.push(p);
    }
    Ok(files.iter().map(|(p, _)| p.display().to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_uses_the_script_beside_the_nearest_pin() {
        let root = std::env::temp_dir().join(format!("open-pdd-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let krate = root.join("crates/a");
        let put = |p: &Path, text: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        std::fs::create_dir_all(root.join(".git")).unwrap();
        put(&root.join("scripts/setup-verus.sh"), "root script");
        std::fs::create_dir_all(&krate).unwrap();
        // The script has no pin beside it: that is written, not the script.
        let (script, wrote) = setup_script(&krate, &VERUS).unwrap();
        assert_eq!(std::fs::read_to_string(&script).unwrap(), "root script");
        assert_eq!(wrote.len(), 1);
        assert!(root.join("toolchain/verus.env").is_file());
        // The crate has a pin of its own, so the root's script is the wrong one.
        put(&krate.join("toolchain/verus.env"), "own pin");
        let (script, wrote) = setup_script(&krate, &VERUS).unwrap();
        assert_eq!(script, krate.join("scripts/setup-verus.sh"));
        assert_eq!(wrote.len(), 1);
        let pin = std::fs::read_to_string(krate.join("toolchain/verus.env")).unwrap();
        assert_eq!(pin, "own pin");
        // With both in place nothing is written.
        assert!(setup_script(&krate, &VERUS).unwrap().1.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_quint_pins_agree() {
        let version = QUINT
            .pin_text
            .lines()
            .find_map(|l| l.strip_prefix("QUINT_VERSION="));
        let package = format!("\"@informalsystems/quint\": \"{}\"", version.unwrap());
        for (name, text) in QUINT.beside {
            assert!(text.contains(&package), "{name}");
        }
    }

    #[test]
    fn vstd_matches_this_repository() {
        let t = include_str!("../../../Cargo.toml");
        let want = format!("vstd = \"={VSTD_VERSION}\"");
        assert!(t.contains(&want), "{t}");
        let standalone = include_str!("../../../agents/workflow/templates/standalone-Cargo.toml");
        assert!(standalone.contains(&want), "{standalone}");
    }
}
