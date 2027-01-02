//! What a person meets at the command line: help, mistakes, and a first
//! project, run as a new user runs them.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        let d = std::env::temp_dir().join(format!(
            "open-pdd-cli-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Exit code, and stdout and stderr together.
fn pdd(dir: &Path, args: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_open-pdd"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    (o.status.code(), text)
}

fn git_init(dir: &Path) {
    let o = Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir)
        .output();
    assert!(o.unwrap().status.success());
}

#[test]
fn a_mistake_gets_one_line_with_a_suggestion() {
    let d = Dir::new();
    for (args, says) in [
        (vec!["chekc"], "Did you mean check?"),
        (vec!["check", "--al"], "Did you mean --all?"),
        (vec!["check", "--gate", "trcae"], "Did you mean trace?"),
        (vec!["explain", "contrcat"], "Did you mean contract?"),
        (vec!["check", "--starter"], "does not apply to check"),
        (vec!["profiles", "extra"], "unexpected argument extra"),
        (vec!["deploy"], "open-pdd --help"),
    ] {
        let (code, text) = pdd(&d.0, &args);
        assert_eq!(code, Some(2), "{args:?}: {text}");
        assert!(text.contains(says), "{args:?}: {text}");
        assert_eq!(text.lines().count(), 1, "{args:?}: {text}");
    }
}

#[test]
fn help_is_for_the_command_that_was_asked_about() {
    let d = Dir::new();
    for args in [
        &["check", "--help"][..],
        &["--config", "x", "check", "-h"],
        &["help", "check"],
    ] {
        let (code, text) = pdd(&d.0, args);
        assert_eq!(code, Some(0), "{text}");
        assert!(
            text.contains("--baseline") && !text.contains("--starter"),
            "{text}"
        );
    }
    assert!(pdd(&d.0, &["--help"]).1.contains("Every day"));
    assert_eq!(pdd(&d.0, &["help", "chekc"]).0, Some(2));
}

#[test]
fn completions_are_valid_shell() {
    let d = Dir::new();
    let (code, script) = pdd(&d.0, &["completions", "bash"]);
    assert_eq!(code, Some(0));
    std::fs::write(d.0.join("c.bash"), &script).unwrap();
    let o = Command::new("bash")
        .args(["-c", ". ./c.bash; COMP_WORDS=(open-pdd explain tr); COMP_CWORD=2; _open_pdd; echo \"${COMPREPLY[@]}\""])
        .current_dir(&d.0)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "trace", "{o:?}");
    assert!(pdd(&d.0, &["completions", "fish"]).1.contains("-a explain"));
    assert_eq!(pdd(&d.0, &["completions", "tcsh"]).0, Some(2));
}

#[test]
fn a_starter_needs_no_names_and_then_only_waits_for_approval() {
    let d = Dir::new();
    git_init(&d.0);
    let (code, text) = pdd(&d.0, &["--config", "flow-limit", "init", "--starter"]);
    assert_eq!(code, Some(0), "{text}");
    let toml = std::fs::read_to_string(d.0.join("flow-limit/open-pdd.toml")).unwrap();
    assert!(toml.contains("package = \"flow-limit\""), "{toml}");

    let (code, text) = pdd(&d.0, &["--config", "flow-limit", "check"]);
    assert_eq!(code, Some(1), "waiting is not a pass: {text}");
    assert!(text.contains("WAIT  spec-lock"), "{text}");
    assert!(!text.contains("FAIL") && !text.contains("error:"), "{text}");
    let (_, json) = pdd(&d.0, &["--config", "flow-limit", "check", "--json"]);
    assert!(json.contains("\"awaiting_approval\": true"), "{json}");
    assert!(json.contains("\"status\": \"fail\""), "{json}");

    // doctor runs git in the crate: the results directory is ignored there.
    let (_, text) = pdd(&d.0, &["--config", "flow-limit", "doctor"]);
    assert!(!text.contains("does not ignore"), "{text}");
}

#[test]
fn a_lock_file_that_was_lost_is_a_failure_not_a_wait() {
    let d = Dir::new();
    git_init(&d.0);
    pdd(&d.0, &["--config", "a", "init", "--starter"]);
    std::fs::write(d.0.join("a/approvals.json"), "{\"approvals\": []}\n").unwrap();
    let (code, text) = pdd(&d.0, &["--config", "a", "check", "--gate", "spec-lock"]);
    assert_eq!(code, Some(1));
    assert!(text.contains("FAIL  spec-lock"), "{text}");
    assert!(text.contains("lock file missing"), "{text}");
}

#[test]
fn a_missing_prover_is_reported_once_and_still_fails() {
    let d = Dir::new();
    pdd(&d.0, &["--config", "a", "init", "--starter"]);
    let toml = d.0.join("a/open-pdd.toml");
    let text = std::fs::read_to_string(&toml).unwrap();
    let text = text.replace(
        "[\"cargo\", \"verus\", \"verify\", \"-p\", \"a\"]",
        "[\"no-such-prover-here\"]",
    );
    assert!(text.contains("no-such-prover-here"));
    std::fs::write(&toml, text).unwrap();
    let (code, out) = pdd(
        &d.0,
        &[
            "--config", "a", "check", "--gate", "verify", "--gate", "mutate",
        ],
    );
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("Verus is not installed"), "{out}");
    assert!(out.contains("could not run `no-such-prover-here`"), "{out}");
    assert!(out.contains("no mutant was tried"), "{out}");
    assert_eq!(out.matches("error:").count(), 2, "{out}");
}

/// A git repository with two starter projects, `a` and `b`.
fn two_projects(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("open-pdd-two-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".git")).unwrap();
    for d in ["a", "b"] {
        let out = open_pdd_in(&root, &["init", d, "--starter"]);
        assert!(out.status.success(), "{out:?}");
    }
    root
}

fn open_pdd_in(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_open-pdd"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn the_project_is_found_or_the_choices_are_listed() {
    let root = two_projects("find");
    let gate = ["check", "--gate", "trace"];
    // Inside a project, from any depth.
    let out = open_pdd_in(&root.join("a/src"), &gate);
    assert!(out.status.success(), "{out:?}");
    assert!(text(&out.stderr).contains("using .."), "{out:?}");
    // Named, with the old and the new spelling.
    for args in [
        ["check", "b", "--gate", "trace"].as_slice(),
        ["--config", "b", "check", "--gate", "trace"].as_slice(),
    ] {
        let out = open_pdd_in(&root, args);
        assert!(text(&out.stdout).contains("open-pdd check: b"), "{out:?}");
    }
    let out = open_pdd_in(&root, &["check", "--config", "a", "b"]);
    assert_eq!(out.status.code(), Some(2));
    // Ambiguous: say what there is, and never pick one.
    let out = open_pdd_in(&root, &gate);
    assert_eq!(out.status.code(), Some(2));
    let err = text(&out.stderr);
    assert!(
        err.contains("2 projects") && err.contains("--workspace"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn workspace_checks_every_project_and_one_failure_fails_it() {
    let root = two_projects("workspace");
    let args = ["check", "--workspace", "--gate", "trace"];
    let out = open_pdd_in(&root.join("a"), &args);
    assert!(out.status.success(), "{out:?}");
    assert!(text(&out.stdout).contains("2 projects"), "{out:?}");
    std::fs::write(root.join("a/open-pdd.toml"), "not toml [").unwrap();
    let out = open_pdd_in(
        &root,
        &["check", "--workspace", "--gate", "trace", "--json"],
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["status"], "fail");
    assert_eq!(v["projects"][0]["status"], "fail");
    assert_eq!(v["projects"][1]["status"], "pass");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn status_shows_every_project_and_the_next_command() {
    let root = two_projects("status");
    let out = open_pdd_in(&root, &["status"]);
    assert!(out.status.success(), "{out:?}");
    let s = text(&out.stdout);
    assert!(s.contains("a (a)") && s.contains("b (b)"), "{s}");
    assert!(
        s.contains("Next: Read") && s.contains("open-pdd review a"),
        "{s}"
    );
    let one = text(&open_pdd_in(&root.join("a/src"), &["status"]).stdout);
    assert!(!one.contains("b (b)"), "{one}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn review_needs_a_person_at_a_terminal() {
    let root = two_projects("review");
    let out = open_pdd_in(&root, &["review", "a"]);
    assert!(!out.status.success(), "{out:?}");
    let err = text(&out.stderr);
    assert!(
        err.contains("for people") || err.contains("needs a terminal"),
        "{err}"
    );
    assert!(!root.join("a/approvals.json").exists() && !root.join("a/pdd.lock").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn agents_installs_from_the_binary_and_says_when_it_is_stale() {
    let root = two_projects("agents");
    assert!(!open_pdd_in(&root, &["agents", "check"]).status.success());
    // From inside a crate it still means the repository.
    let out = open_pdd_in(&root.join("a"), &["agents", "install"]);
    assert!(out.status.success(), "{out:?}");
    for f in [
        "pdd/agent/tools/pdd_review.py",
        "AGENTS.md",
        "pdd-agent.json",
    ] {
        assert!(root.join(f).is_file(), "{f}");
    }
    assert!(open_pdd_in(&root, &["agents", "check"]).status.success());
    std::fs::write(root.join("pdd/agent/tools/pdd_gates.py"), "old").unwrap();
    let out = open_pdd_in(&root, &["agents", "check"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stdout).contains("open-pdd agents install"),
        "{out:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_missing_workspace_is_not_a_missing_prover() {
    let d = Dir::new();
    pdd(&d.0, &["--config", "a", "init", "--starter"]);
    let toml = d.0.join("a/open-pdd.toml");
    let text = std::fs::read_to_string(&toml).unwrap();
    let mut doc: toml::Value = toml::from_str(&text).unwrap();
    doc["project"]
        .as_table_mut()
        .unwrap()
        .insert("workspace".into(), "no-such-directory".into());
    std::fs::write(&toml, toml::to_string(&doc).unwrap()).unwrap();
    let (code, out) = pdd(&d.0, &["--config", "a", "check", "--gate", "verify"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("no-such-directory` does not exist"), "{out}");
    assert!(out.contains("`workspace`"), "{out}");
    assert!(!out.contains("not installed"), "{out}");
}

#[test]
fn setup_and_doctor_are_about_the_prover_and_project_named() {
    let root = two_projects("setup");
    // A typo installs nothing and writes nothing.
    let out = open_pdd_in(&root, &["setup", "a", "--prover", "kanii"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(text(&out.stderr).contains("kanii"), "{out:?}");
    assert!(!text(&out.stdout).contains("running"), "{out:?}");
    // The advice works from here, where there are two projects.
    let out = text(&open_pdd_in(&root, &["doctor", "a", "--prover", "cbmc"]).stdout);
    assert!(out.contains("cbmc") && !out.contains("verus "), "{out}");
    if out.contains("open-pdd setup") {
        assert!(out.contains("`open-pdd setup a --prover cbmc`"), "{out}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
