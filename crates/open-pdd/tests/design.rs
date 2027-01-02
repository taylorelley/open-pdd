//! The `design` gate end to end, with a stand-in for `quint` that prints what
//! the real one prints. The real Quint, TLC and Veil run in CI on
//! examples/control-grant.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const TOML: &str = r#"
[project]
name = "Design"
package = "design"
profile = "generic"

[lock]
files = ["open-pdd.toml", "intent.md", "trusted.md", "design.qnt", "proofs.lean"]

[[design.check]]
file = "design.qnt"
main = "m"
method = "veil"
invariants = ["safe"]
proofs = "proofs.lean"

[[design.check]]
file = "design.qnt"
main = "m3"
method = "tlc"
temporal = ["live"]

[[design.check]]
file = "design.qnt"
main = "m3"
method = "simulate"
observations = ["seen"]

[design.traces]
file = "design.qnt"
main = "m3"
dir = "tests/traces"
count = 2
"#;
const INTENT: &str = "# I\n\nProtocol design: needed, because two parts act together.\n\n### AB-01\nNever two.\nEvidence: assumed\n\n### AB-02\nAlways again.\nEvidence: assumed\n";
const TRUSTED: &str =
    "### TCB-01\n- **What:** the code follows the design.\n- **Covers requirement:** AB-01, AB-02\n- **Sign-off:** _pending_\n";
const DESIGN: &str = "module m {\n  assume ok = true\n  /// [AB-01] Never two.\n  val safe: bool = true\n  /// [AB-02] Again.\n  temporal live: bool = true\n  val seen = true\n}\n";

/// What the stand-in does; `$FAKE` picks a failure.
const QUINT: &str = r##"#!/bin/sh
echo "$@" >> "$FAKE_LOG"
case "$*" in
  --version) echo 0.35.1 ;;
  *--trust-smt*) exit 9 ;;
  *--backend=veil*)
    if [ "$FAKE" = sorry ]; then echo "✗ safe is not proved: its proof rests on sorryAx"; echo "error: safe is not proved"; exit 1; fi
    echo "✓ safe is proved"; echo "[ok] Every proof checks" ;;
  *--backend=tlc*)
    [ "$FAKE" = silent ] && exit 0
    if [ "$FAKE" = bad ]; then echo "[violation] Found an issue (1ms)."; echo "error: found a counterexample"; exit 1; fi
    echo "Model checking completed. No error has been found."; echo "[ok] No violation found (1ms)." ;;
  *--out-itf=*)
    for i in 0 1; do echo "{\"states\":[{\"x\":$i}],\"#meta\":{\"timestamp\":$$}}" > "traces/t$i.itf.json"; done ;;
  *--observation=*)
    n=1; [ "$FAKE" = unreached ] && n=0
    echo "seen was observed in $n trace(s) out of 10 explored (10.00%)" ;;
  *) exit 1 ;;
esac
"##;

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("open-pdd-design-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let f = Fixture(root);
        for (rel, text) in [
            ("open-pdd.toml", TOML),
            ("intent.md", INTENT),
            ("trusted.md", TRUSTED),
            ("design.qnt", DESIGN),
            ("proofs.lean", ""),
            ("bin/quint", QUINT),
        ] {
            std::fs::write(f.0.join(rel), text).unwrap();
        }
        std::fs::set_permissions(
            f.0.join("bin/quint"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        f
    }

    fn edit(&self, rel: &str, from: &str, to: &str) {
        let t = std::fs::read_to_string(self.0.join(rel)).unwrap();
        assert!(t.contains(from), "{rel}: {from}");
        std::fs::write(self.0.join(rel), t.replace(from, to)).unwrap();
    }

    fn run(&self, args: &[&str], fake: &str) -> (bool, String) {
        let path = format!(
            "{}:{}",
            self.0.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        self.run_on(&path, args, fake)
    }

    fn run_on(&self, path: &str, args: &[&str], fake: &str) -> (bool, String) {
        let out = Command::new(Path::new(env!("CARGO_BIN_EXE_open-pdd")))
            .args(args)
            .current_dir(&self.0)
            .env("PATH", path)
            .env("HOME", &self.0)
            .env("FAKE", fake)
            .env("FAKE_LOG", self.0.join("log"))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        (out.status.success(), text)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const GATE: &[&str] = &["check", "--gate", "design"];

#[test]
fn a_design_is_checked_before_any_code_exists() {
    let f = Fixture::new("ok");
    let (ok, out) = f.run(GATE, "");
    assert!(!ok && out.contains("kept traces"), "{out}");
    let (ok, out) = f.run(&["traces"], "");
    assert!(ok && out.contains("wrote 2 traces"), "{out}");
    // The date in the raw trace does not count, so the same design passes.
    let (ok, out) = f.run(GATE, "");
    assert!(ok && out.contains("3 of 3 design checks"), "{out}");
    // A stale trace is removed when they are written again.
    std::fs::write(f.0.join("tests/traces/t9.itf.json"), "{}").unwrap();
    assert!(!f.run(GATE, "").0);
    assert!(f.run(&["traces"], "").0);
    assert!(f.run(GATE, "").0);
    let log = std::fs::read_to_string(f.0.join("log")).unwrap();
    assert!(log.contains("--server-endpoint=localhost:"), "{log}");
}

#[test]
fn every_kind_of_failure_fails_the_gate() {
    let f = Fixture::new("bad");
    f.run(&["traces"], "");
    for (fake, why) in [
        ("sorry", "safe is not proved"),
        ("bad", "live does not hold"),
        ("silent", "without a verdict"),
        ("unreached", "seen was not reached"),
    ] {
        let (ok, out) = f.run(GATE, fake);
        assert!(!ok && out.contains(why), "{fake}: {out}");
    }
}

#[test]
fn a_missing_quint_is_said_plainly() {
    let f = Fixture::new("missing");
    let (ok, out) = f.run_on("/nonexistent", GATE, "");
    assert!(
        !ok && out.contains("Quint is not installed") && out.contains("open-pdd setup"),
        "{out}"
    );
}

#[test]
fn trace_links_the_design_to_the_requirements() {
    let f = Fixture::new("trace");
    std::fs::create_dir(f.0.join("src")).unwrap();
    let trace = &["check", "--gate", "trace"];
    let (ok, out) = f.run(trace, "");
    assert!(ok, "{out}");
    let (ok, out) = f.run(&["receipt"], "");
    assert!(ok, "{out}");
    let receipt = std::fs::read_to_string(f.0.join("receipt.md")).unwrap();
    assert!(
        receipt.contains("| AB-01 | `safe` | `m` in `design.qnt` | Veil |"),
        "{receipt}"
    );
    assert!(
        receipt.contains("assumes, without proof: `ok`"),
        "{receipt}"
    );

    f.edit(
        "intent.md",
        "Never two.\nEvidence: assumed",
        "Never two.\nEvidence: proved",
    );
    let (ok, out) = f.run(trace, "");
    assert!(
        !ok && out.contains("about the design, not this code"),
        "{out}"
    );
    f.edit("design.qnt", "[AB-01] ", "");
    assert!(f.run(trace, "").1.contains("safe names no requirement"));
    f.edit("design.qnt", "val safe", "val other");
    assert!(f.run(trace, "").1.contains("does not define safe"));
    // The intent asks for a design, so taking it out of the configuration fails.
    let t = std::fs::read_to_string(f.0.join("open-pdd.toml")).unwrap();
    std::fs::write(f.0.join("open-pdd.toml"), &t[..t.find("[[design").unwrap()]).unwrap();
    assert!(f.run(trace, "").1.contains("a protocol design is needed"));
}
