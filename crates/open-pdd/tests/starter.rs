//! `init --starter`, `init --ci` and `doctor`, run as a new user runs them.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        let d = std::env::temp_dir().join(format!(
            "open-pdd-starter-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.0.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pdd(dir: &Path, args: &[&str]) -> (Output, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_open-pdd"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    (o, text)
}

fn starter(dir: &Path, prover: &str, extra: &[&str]) -> (Output, String) {
    let mut a = vec![
        "--config",
        "my-crate",
        "init",
        "--starter",
        "--name",
        "My crate",
        "--package",
        "my-crate",
        "--prover",
        prover,
    ];
    a.extend(extra);
    pdd(dir, &a)
}

#[test]
fn every_starter_passes_every_static_gate_but_the_lock() {
    for prover in ["verus", "kani", "frama-c"] {
        let d = Dir::new();
        let (o, text) = starter(&d.0, prover, &[]);
        assert!(o.status.success(), "{prover}: {text}");
        let (_, text) = pdd(&d.0, &["--config", "my-crate", "check"]);
        for g in ["trace", "escape-hatch", "contract", "evidence"] {
            assert!(
                text.lines()
                    .any(|l| l.trim_start().starts_with(&format!("PASS  {g}"))),
                "{prover} {g}: {text}"
            );
        }
        // A person locks; the starter never claims an approval.
        assert!(text.contains("WAIT  spec-lock"), "{prover}: {text}");
        assert!(!d.0.join("my-crate/pdd.lock").exists());
        assert!(!d.0.join("my-crate/approvals.json").exists());
        for f in ["open-pdd.toml", "intent.md", "trusted.md", "mutants.json"] {
            assert!(
                !d.read(&format!("my-crate/{f}")).contains("__"),
                "{prover} {f}"
            );
        }
    }
}

#[test]
fn a_starter_overwrites_nothing() {
    let d = Dir::new();
    std::fs::create_dir_all(d.0.join("my-crate/src")).unwrap();
    std::fs::write(d.0.join("my-crate/src/lib.rs"), "mine").unwrap();
    let (o, text) = starter(&d.0, "verus", &[]);
    assert!(!o.status.success());
    assert!(
        text.contains("already exists; nothing was written"),
        "{text}"
    );
    assert_eq!(d.read("my-crate/src/lib.rs"), "mine");
    assert!(!d.0.join("my-crate/open-pdd.toml").exists());
}

#[test]
fn a_starter_uses_the_pin_of_the_project_around_it() {
    let d = Dir::new();
    std::fs::create_dir_all(d.0.join("toolchain")).unwrap();
    std::fs::write(d.0.join("toolchain/verus.env"), "VERUS_RELEASE=x\n").unwrap();
    assert!(starter(&d.0, "verus", &[]).0.status.success());
    assert!(!d.0.join("my-crate/toolchain").exists());
    assert!(d
        .read("my-crate/open-pdd.toml")
        .contains("\"../toolchain/verus.env\""));
    assert!(d
        .read("my-crate/trusted.md")
        .contains("`../toolchain/verus.env`"));
}

#[test]
fn a_starter_follows_the_profile() {
    let d = Dir::new();
    let (o, text) = starter(
        &d.0,
        "verus",
        &["--profile", "do-278a", "--assurance-level", "AL3"],
    );
    assert!(o.status.success(), "{text}");
    let c = d.read("my-crate/open-pdd.toml");
    assert!(
        c.contains("profile = \"do-278a\"") && c.contains("require_signoff = true"),
        "{c}"
    );
    let (o, text) = starter(&Dir::new().0, "verus", &["--profile", "do-278a"]);
    assert!(!o.status.success(), "{text}");
}

#[test]
fn a_starter_refuses_what_it_cannot_do() {
    let d = Dir::new();
    let (o, text) = starter(&d.0, "cbmc", &[]);
    assert!(!o.status.success() && text.contains("no starter"), "{text}");
    let (o, text) = pdd(
        &d.0,
        &["init", "--starter", "--name", "X", "--package", "a b"],
    );
    assert!(
        !o.status.success() && text.contains("not a Cargo package name"),
        "{text}"
    );
}

#[test]
fn ci_writes_the_workflow_and_the_prover_script() {
    let d = Dir::new();
    let (o, text) = pdd(&d.0, &["init", "--ci"]);
    assert!(!o.status.success() && text.contains("git init"), "{text}");
    std::fs::create_dir(d.0.join(".git")).unwrap();
    assert!(starter(&d.0, "kani", &["--ci"]).0.status.success());
    let w = d.read(".github/workflows/open-pdd.yml");
    for need in ["check --all", "receipt --check", "--with-results", "doctor"] {
        assert!(w.contains(need), "{need}");
    }
    assert!(d.0.join("my-crate/scripts/setup-kani.sh").exists());
    let (o, text) = pdd(&d.0, &["--config", "my-crate", "init", "--ci"]);
    assert!(
        !o.status.success() && text.contains("already exists"),
        "{text}"
    );
}

#[test]
fn a_bare_init_then_check_says_what_to_do() {
    let d = Dir::new();
    let (o, _) = pdd(&d.0, &["init", "--name", "X", "--package", "x"]);
    assert!(o.status.success());
    let (o, text) = pdd(&d.0, &["check"]);
    assert_eq!(o.status.code(), Some(1), "{text}");
    assert!(text.contains("nothing to check yet"), "{text}");
}

#[test]
fn doctor_finds_a_wrong_vstd_and_a_missing_file() {
    let d = Dir::new();
    assert!(starter(&d.0, "verus", &[]).0.status.success());
    let (_, text) = pdd(&d.0, &["--config", "my-crate", "doctor"]);
    assert!(text.contains("matches the pinned Verus"), "{text}");
    let c = d.0.join("my-crate/Cargo.toml");
    let t = std::fs::read_to_string(&c)
        .unwrap()
        .replace("vstd = \"=", "vstd = \"=9.");
    std::fs::write(&c, t).unwrap();
    std::fs::remove_file(d.0.join("my-crate/mutants.json")).unwrap();
    let (o, text) = pdd(&d.0, &["--config", "my-crate", "doctor"]);
    assert!(!o.status.success());
    assert!(
        text.contains("does not match the pinned Verus release"),
        "{text}"
    );
    assert!(text.contains("PROBLEM mutants.json is named"), "{text}");
}

#[test]
fn c_runtime_errors_count_as_proved_only_when_frama_c_is_asked_for_them() {
    let d = Dir::new();
    assert!(starter(&d.0, "frama-c", &[]).0.status.success());
    let sh = d.0.join("my-crate/verify.sh");
    let t = std::fs::read_to_string(&sh).unwrap();
    // Naming the option in a comment is not asking for it.
    let t = t.replace("frama-c -wp -wp-rte", "# -wp-rte\nframa-c -wp");
    std::fs::write(&sh, t).unwrap();
    let (_, text) = pdd(&d.0, &["--config", "my-crate", "check", "--gate", "trace"]);
    assert!(
        text.contains("REQ-03 is labelled proved but nothing"),
        "{text}"
    );
}
