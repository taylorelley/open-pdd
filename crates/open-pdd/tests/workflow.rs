//! Keeps the agent workflow (agents/workflow) in step with the CLI it tells
//! agents to run. `/pdd-intent` asks the person for the standards profile
//! and runs `open-pdd init --profile`; these tests fail if that command, the
//! profiles it offers, or the template that stage 2 completes drift from
//! what the CLI accepts.

use open_pdd::config::DEFAULT_PROFILE;
use open_pdd::profile;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel)).unwrap()
}

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "open-pdd-workflow-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// The `open-pdd ... init ...` command line given in the intent step,
/// with its placeholders filled in.
fn intent_init_command(profile: &str, level: Option<&str>) -> Vec<String> {
    let step = read("agents/workflow/steps/01-intent.md");
    let line = step
        .split('`')
        .find(|s| s.starts_with("open-pdd ") && s.contains(" init "))
        .expect("01-intent.md gives an `open-pdd ... init ...` command");
    for flag in ["--config", "--name", "--package", "--profile"] {
        assert!(line.contains(flag), "init command lacks {flag}: {line}");
    }
    let filled = line
        .replace("\"<human-readable name>\"", "Demo")
        .replace("<cargo package name>", "demo")
        .replace("<crate>", "demo")
        .replace("<profile>", profile);
    assert!(!filled.contains('<'), "unknown placeholder in: {line}");
    let mut args: Vec<String> = filled
        .split_whitespace()
        .skip(1)
        .map(String::from)
        .collect();
    if let Some(l) = level {
        args.push("--assurance-level".into());
        args.push(l.into());
    }
    args
}

fn run_init(profile: &str, level: Option<&str>) -> (PathBuf, std::process::Output) {
    let dir = scratch();
    std::fs::create_dir_all(&dir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_open-pdd"))
        .args(intent_init_command(profile, level))
        .current_dir(&dir)
        .output()
        .unwrap();
    (dir, out)
}

#[test]
fn intent_step_init_command_writes_the_chosen_profile() {
    for p in profile::all() {
        // The first (most stringent) level, so sign-off rules are exercised.
        let level = p.levels.first().map(|l| l.id.as_str());
        let (dir, out) = run_init(p.id(), level);
        assert!(
            out.status.success(),
            "init with profile {} failed: {}",
            p.id(),
            String::from_utf8_lossy(&out.stderr)
        );
        let cfg = std::fs::read_to_string(dir.join("demo/open-pdd.toml")).unwrap();
        assert!(cfg.contains(&format!("profile = \"{}\"", p.id())), "{cfg}");
        if let Some(l) = p.levels.first() {
            assert!(
                cfg.contains(&format!("assurance_level = \"{}\"", l.id)),
                "{cfg}"
            );
            assert_eq!(
                cfg.contains("require_signoff = true"),
                l.require_signoff,
                "{cfg}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn intent_step_init_refuses_do_278a_without_a_level() {
    let (dir, out) = run_init("do-278a", None);
    assert!(!out.status.success(), "init accepted do-278a with no level");
    assert!(!dir.join("demo/open-pdd.toml").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn intent_step_asks_for_the_profile_and_lists_profiles_from_the_cli() {
    let step = read("agents/workflow/steps/01-intent.md");
    assert!(step.contains("## Standards profile"));
    assert!(step.contains("`open-pdd profiles`"));
    assert!(step.contains(&format!("recommend `{DEFAULT_PROFILE}`")));
    // Profiles the step names must be ones the CLI implements.
    for name in ["generic", "do-278a", "ed-109a", "ed-153", "do-178c"] {
        if step.contains(&format!("`{name}`")) {
            assert!(
                profile::get(name).is_some(),
                "01-intent.md names unknown profile {name}"
            );
        }
    }
    // The agent must not pick the profile or the level for the person.
    assert!(step.contains("the person chooses it"));
    assert!(step.contains("give no recommended answer"));
}

#[test]
fn spec_step_and_template_keep_the_profile_init_wrote() {
    let tpl = read("agents/workflow/templates/open-pdd.toml");
    let project = tpl
        .split("\n[")
        .find(|s| s.starts_with("project]"))
        .expect("template has [project]");
    assert!(project.contains("\nprofile = "), "{project}");
    let spec = read("agents/workflow/steps/02-spec.md");
    assert!(spec.contains("keep the `profile`"));
    assert!(spec.contains("open-pdd init"));
}
