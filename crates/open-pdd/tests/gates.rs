//! End-to-end tests of the static gates. Each test copies the walking-skeleton
//! example into a temporary workspace, plants one defect, and checks that the
//! right gate fails with the right finding. The clean copy must pass.
//! These tests are evidence for TCB-04 (the gates as verification tools).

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

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let name = e.file_name();
        if name == "target" || name == "pdd" {
            continue;
        }
        let dest = to.join(&name);
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

/// A fresh copy of the example, laid out as in the repository.
struct Fixture {
    root: PathBuf,
    krate: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "open-pdd-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let repo = repo_root();
        let krate = root.join("examples/flight-plan-validator");
        copy_dir(&repo.join("examples/flight-plan-validator"), &krate);
        std::fs::create_dir_all(root.join("toolchain")).unwrap();
        std::fs::copy(
            repo.join("toolchain/verus.env"),
            root.join("toolchain/verus.env"),
        )
        .unwrap();
        std::fs::copy(repo.join("Cargo.toml"), root.join("Cargo.toml")).unwrap();
        Fixture { root, krate }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.krate.join(rel)
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.path(rel)).unwrap()
    }

    fn write(&self, rel: &str, text: &str) {
        std::fs::write(self.path(rel), text).unwrap();
    }

    fn edit(&self, rel: &str, from: &str, to: &str) {
        let t = self.read(rel);
        assert_eq!(
            t.matches(from).count(),
            1,
            "fixture text {from:?} not unique in {rel}"
        );
        self.write(rel, &t.replacen(from, to, 1));
    }

    fn run(&self, args: &[&str]) -> (i32, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_open-pdd"))
            .arg("--config")
            .arg(&self.krate)
            .args(args)
            .output()
            .unwrap();
        let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
        s.push_str(&String::from_utf8_lossy(&out.stderr));
        (out.status.code().unwrap_or(-1), s)
    }

    /// Re-lock after editing a locked file, so only the planted defect fails.
    fn relock(&self) {
        let (code, out) = self.run(&["lock"]);
        assert_eq!(code, 0, "{out}");
    }

    fn check(&self, gate: &str) -> (i32, String) {
        self.run(&["check", "--gate", gate])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn assert_fails(res: (i32, String), needle: &str) {
    assert_eq!(res.0, 1, "expected gate failure, got:\n{}", res.1);
    assert!(res.1.contains(needle), "expected {needle:?} in:\n{}", res.1);
}

#[test]
fn clean_example_passes_static_gates_and_receipt_check() {
    let f = Fixture::new();
    let (code, out) = f.run(&["check"]);
    assert_eq!(code, 0, "{out}");
    for g in ["spec-lock", "trace", "escape-hatch", "contract"] {
        assert!(out.contains(&format!("PASS  {g}")), "{out}");
    }
    let (code, out) = f.run(&["receipt", "--check"]);
    assert_eq!(code, 0, "{out}");
}

#[test]
fn json_output_and_result_files() {
    let f = Fixture::new();
    let (code, out) = f.run(&["check", "--json"]);
    assert_eq!(code, 0, "{out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["status"], "pass");
    assert_eq!(v["gates"].as_array().unwrap().len(), 5);
    let trace: serde_json::Value = serde_json::from_str(&f.read("pdd/results/trace.json")).unwrap();
    assert_eq!(trace["gate"], "trace");
    assert_eq!(trace["data"]["proved"], 6);
}

// ---- spec-lock ----------------------------------------------------------

#[test]
fn spec_lock_catches_weakened_spec() {
    let f = Fixture::new();
    f.edit(
        "src/spec.rs",
        "s.len() == 4\n        && is_octal_digit(s[0])",
        "s.len() >= 4\n        && is_octal_digit(s[0])",
    );
    assert_fails(
        f.check("spec-lock"),
        "src/spec.rs: changed since it was locked",
    );
}

#[test]
fn spec_lock_catches_edited_intent_and_config() {
    let f = Fixture::new();
    f.edit("intent.md", "from 1 to 600", "from 1 to 999");
    f.edit(
        "open-pdd.toml",
        "require_signoff = false",
        "require_signoff = false\n",
    );
    let (code, out) = f.check("spec-lock");
    assert_eq!(code, 1);
    assert!(
        out.contains("intent.md: changed since it was locked"),
        "{out}"
    );
    assert!(
        out.contains("open-pdd.toml: changed since it was locked"),
        "{out}"
    );
}

#[test]
fn spec_lock_requires_spec_files_to_be_locked() {
    let f = Fixture::new();
    f.edit("open-pdd.toml", "    \"src/spec.rs\",\n", "");
    f.relock();
    assert_fails(
        f.check("spec-lock"),
        "spec file src/spec.rs is not in [lock] files",
    );
}

#[test]
fn spec_lock_missing_lock_file() {
    let f = Fixture::new();
    std::fs::remove_file(f.path("pdd.lock")).unwrap();
    assert_fails(f.check("spec-lock"), "lock file missing");
}

impl Fixture {
    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&self.root)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Make the fixture a git repository with one commit, the baseline.
    fn commit_baseline(&self) {
        self.git(&["init", "-q"]);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "baseline"]);
    }
}

#[test]
fn baseline_unchanged_passes() {
    let f = Fixture::new();
    f.commit_baseline();
    let (code, out) = f.run(&["check", "--gate", "spec-lock", "--baseline", "HEAD"]);
    assert_eq!(code, 0, "{out}");
}

#[test]
fn baseline_catches_relocked_spec_change() {
    let f = Fixture::new();
    f.commit_baseline();
    f.edit(
        "src/spec.rs",
        "s.len() == 4\n        && is_octal_digit(s[0])",
        "s.len() >= 4\n        && is_octal_digit(s[0])",
    );
    f.relock();
    assert_fails(
        f.run(&["check", "--gate", "spec-lock", "--baseline", "HEAD"]),
        "src/spec.rs changed since HEAD",
    );
}

#[test]
fn baseline_catches_moved_lock_file() {
    let f = Fixture::new();
    f.commit_baseline();
    f.edit(
        "src/spec.rs",
        "s.len() == 4\n        && is_octal_digit(s[0])",
        "s.len() >= 4\n        && is_octal_digit(s[0])",
    );
    f.edit(
        "open-pdd.toml",
        "file = \"pdd.lock\"",
        "file = \"approved.lock\"",
    );
    f.relock();
    let (code, out) = f.run(&["check", "--gate", "spec-lock", "--baseline", "HEAD"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("the lock file moved from pdd.lock"), "{out}");
    assert!(out.contains("src/spec.rs changed since HEAD"), "{out}");
}

#[test]
fn baseline_without_lock_only_warns() {
    let f = Fixture::new();
    std::fs::remove_file(f.path("pdd.lock")).unwrap();
    f.commit_baseline();
    f.relock();
    let (code, out) = f.run(&["check", "--gate", "spec-lock", "--baseline", "HEAD"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("no lock file at HEAD"), "{out}");
}

// ---- escape-hatch -------------------------------------------------------

#[test]
fn escape_hatch_catches_unregistered_assume() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "    let mut i: usize = 0;\n",
        "    let mut i: usize = 0;\n    assume(n == 3);\n",
    );
    assert_fails(
        f.check("escape-hatch"),
        "escape hatch 'assume' without a 'TRUSTED: <ID>' tag",
    );
}

#[test]
fn escape_hatch_catches_external_body_with_unknown_tag() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "/// Report whether a parsed SSR code",
        "// TRUSTED: TCB-99\n#[verifier::external_body]\n/// Report whether a parsed SSR code",
    );
    assert_fails(
        f.check("escape-hatch"),
        "TCB-99 is not an entry in trusted.md",
    );
}

#[test]
fn escape_hatch_accepts_registered_tag_and_ignores_comments() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "/// Report whether a parsed SSR code",
        "// We never use assume( or external_body here.\n// TRUSTED: TCB-02\n#[verifier::external_body]\n/// Report whether a parsed SSR code",
    );
    let (code, out) = f.check("escape-hatch");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1 escape hatches"), "{out}");
}

#[test]
fn escape_hatch_catches_unregistered_plain_rust_file() {
    let f = Fixture::new();
    f.write("src/extra.rs", "pub fn f() {}\n");
    assert_fails(
        f.check("escape-hatch"),
        "src/extra.rs: not inside verus! and not named in trusted.md",
    );
}

#[test]
fn escape_hatch_signoff_required() {
    let f = Fixture::new();
    f.edit(
        "open-pdd.toml",
        "require_signoff = false",
        "require_signoff = true",
    );
    f.relock();
    assert_fails(
        f.check("escape-hatch"),
        "TCB-01: sign-off required but pending",
    );
}

// ---- contract -----------------------------------------------------------

#[test]
fn contract_catches_extra_requires() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "pub fn is_emergency_code(code: u16) -> (r: bool)\n    ensures",
        "pub fn is_emergency_code(code: u16) -> (r: bool)\n    requires\n        code < 100,\n    ensures",
    );
    assert_fails(
        f.check("contract"),
        "requires clause 'code < 100' is not in the bound contract",
    );
}

#[test]
fn contract_catches_replaced_ensures() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "        aircraft_id_post(s@, r),\n",
        "        r ==> s@.len() >= 2,\n",
    );
    let (code, out) = f.check("contract");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("is not in the bound contract"), "{out}");
    assert!(
        out.contains("bound ensures clause 'aircraft_id_post(s@, r)' is missing"),
        "{out}"
    );
}

#[test]
fn contract_catches_wrong_arguments() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "        parse_level_post(s@, r),\n",
        "        parse_level_post(seq![70u8, 51u8, 53u8, 48u8], r),\n",
    );
    assert_fails(f.check("contract"), "is not in the bound contract");
}

#[test]
fn contract_catches_unbound_public_function() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "} // verus!",
        "pub fn always_true(b: u8) -> (r: bool)\n    ensures r,\n{\n    true\n}\n\n} // verus!",
    );
    assert_fails(
        f.check("contract"),
        "public core function 'always_true' has no [[contract]] binding",
    );
}

#[test]
fn contract_catches_shadowed_predicate() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "} // verus!",
        "pub open spec fn emergency_post(code: u16, r: bool) -> bool {\n    true\n}\n\n} // verus!",
    );
    assert_fails(
        f.check("contract"),
        "defines 'emergency_post', which has the same name as a locked spec function",
    );
}

#[test]
fn contract_binding_must_call_spec_fn() {
    let f = Fixture::new();
    f.edit(
        "open-pdd.toml",
        "ensures = [\"emergency_post(code, r)\"]",
        "ensures = [\"r == true\"]",
    );
    f.relock();
    assert_fails(
        f.check("contract"),
        "is not a single call to a spec function",
    );
}

// ---- trace --------------------------------------------------------------

#[test]
fn trace_catches_missing_label() {
    let f = Fixture::new();
    f.edit(
        "intent.md",
        "no other code.\n\nEvidence: proved\n",
        "no other code.\n",
    );
    f.relock();
    assert_fails(
        f.check("trace"),
        "FPV-02 has no 'Evidence: proved|tested|assumed' line",
    );
}

#[test]
fn trace_catches_tested_without_tests() {
    let f = Fixture::new();
    f.edit(
        "intent.md",
        "### FPV-05\n",
        "### FPV-07\nA new requirement with no tests.\n\nEvidence: tested\n\n### FPV-05\n",
    );
    f.relock();
    assert_fails(
        f.check("trace"),
        "FPV-07 is labelled tested but no test cites it",
    );
}

#[test]
fn trace_catches_assumed_without_register_entry() {
    let f = Fixture::new();
    f.edit(
        "intent.md",
        "### FPV-05\n",
        "### FPV-07\nThe clock is monotonic.\n\nEvidence: assumed\n\n### FPV-05\n",
    );
    f.relock();
    assert_fails(
        f.check("trace"),
        "FPV-07 is labelled assumed but no register entry covers it",
    );
}

#[test]
fn trace_catches_unknown_citation() {
    let f = Fixture::new();
    f.edit(
        "tests/shell.rs",
        "// [FPV-06] Leading and trailing",
        "// [FPV-09] Leading and trailing",
    );
    assert_fails(f.check("trace"), "cites [FPV-09]");
}

// ---- receipt ------------------------------------------------------------

#[test]
fn receipt_check_catches_hand_edit() {
    let f = Fixture::new();
    f.edit(
        "receipt.md",
        "| FPV-06 | Typed text",
        "| FPV-06 | Edited text",
    );
    let (code, out) = f.run(&["receipt", "--check"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("out of date"), "{out}");
}

#[test]
fn receipt_with_results_lists_gates_and_hashes() {
    let f = Fixture::new();
    assert_eq!(f.run(&["check"]).0, 0);
    let (code, out) = f.run(&[
        "receipt",
        "--with-results",
        "--out",
        "pdd/results/receipt.md",
        "--json",
        "pdd/results/receipt.json",
    ]);
    assert_eq!(code, 0, "{out}");
    let md = f.read("pdd/results/receipt.md");
    assert!(md.contains("| `trace` | pass |"), "{md}");
    assert!(md.contains("| `verify` | not run |"), "{md}");
    assert!(md.contains("`src/spec.rs`"), "{md}");
    let j: serde_json::Value = serde_json::from_str(&f.read("pdd/results/receipt.json")).unwrap();
    assert_eq!(j["requirements"].as_array().unwrap().len(), 7);
}

// ---- command line -------------------------------------------------------

#[test]
fn usage_errors_exit_2() {
    let f = Fixture::new();
    assert_eq!(f.run(&["check", "--gate", "nonsense"]).0, 2);
    assert_eq!(f.run(&["frobnicate"]).0, 2);
    assert_eq!(f.run(&["lock", "--json"]).0, 2);
    let out = Command::new(env!("CARGO_BIN_EXE_open-pdd"))
        .args(["--config", "/nonexistent/open-pdd.toml", "check"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

// ---- review findings (second round) -------------------------------------

#[test]
fn contract_catches_import_alias_of_locked_name() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "pub use crate::spec::*;\n",
        "pub use crate::spec::*;\nuse self::fake_post as emergency_post;\n",
    );
    f.edit(
        "src/verified.rs",
        "} // verus!",
        "pub open spec fn fake_post(code: u16, r: bool) -> bool {\n    true\n}\n\n} // verus!",
    );
    let (code, out) = f.check("contract");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("imports 'emergency_post' by name"), "{out}");
    assert!(
        out.contains("defines spec fn 'fake_post' outside the locked spec files"),
        "{out}"
    );
}

#[test]
fn contract_not_fooled_by_spec_in_attribute() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "} // verus!",
        "#[doc = \"spec\"]\npub fn unbound(b: u8) -> (r: bool)\n    ensures r,\n{\n    true\n}\n\n} // verus!",
    );
    assert_fails(
        f.check("contract"),
        "public core function 'unbound' has no [[contract]] binding",
    );
}

#[test]
fn contract_keeps_token_boundaries() {
    let f = Fixture::new();
    f.edit(
        "open-pdd.toml",
        "ensures = [\"emergency_post(code, r)\"]",
        "ensures = [\"emergency_post(code as u16, r)\"]",
    );
    f.relock();
    f.edit(
        "src/verified.rs",
        "        emergency_post(code, r),\n",
        "        emergency_post(codeasu16, r),\n",
    );
    assert_fails(f.check("contract"), "is not in the bound contract");
}

#[test]
fn file_cannot_be_both_spec_and_core() {
    let f = Fixture::new();
    f.edit(
        "open-pdd.toml",
        "core = [\"src/verified.rs\"]",
        "core = [\"src/verified.rs\", \"src/spec.rs\"]",
    );
    let (code, out) = f.check("contract");
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("listed as both spec and core"), "{out}");
}

#[test]
fn trace_catches_unknown_test_name() {
    let f = Fixture::new();
    f.edit(
        "tests/shell.rs",
        "fn shell_reports_emergency()",
        "fn fpv99_reports_emergency()",
    );
    assert_fails(f.check("trace"), "cites [FPV-99]");
}

#[test]
fn baseline_needs_spec_lock_gate() {
    let f = Fixture::new();
    let (code, out) = f.run(&["check", "--gate", "trace", "--baseline", "HEAD"]);
    assert_eq!(code, 2, "{out}");
    assert!(
        out.contains("--baseline applies only to the spec-lock gate"),
        "{out}"
    );
}

#[test]
fn lock_paths_with_dot_slash() {
    let f = Fixture::new();
    f.edit(
        "open-pdd.toml",
        "    \"src/spec.rs\",\n    \"mutants.json\"",
        "    \"./src/spec.rs\",\n    \"mutants.json\"",
    );
    f.edit(
        "open-pdd.toml",
        "spec = [\"src/spec.rs\"]",
        "spec = [\"./src/spec.rs\"]",
    );
    f.relock();
    let (code, out) = f.check("spec-lock");
    assert_eq!(code, 0, "{out}");
}

#[test]
fn trace_ignores_headings_in_code_fences() {
    let f = Fixture::new();
    f.edit(
        "intent.md",
        "no other code.\n\nEvidence: proved\n",
        "no other code.\n\n```rust\n#[derive(Debug)]\n# not a heading\n```\n\nEvidence: proved\n",
    );
    f.relock();
    let (code, out) = f.check("trace");
    assert_eq!(code, 0, "{out}");
}

#[cfg(unix)]
#[test]
fn symlink_cycles_are_not_followed() {
    let f = Fixture::new();
    std::os::unix::fs::symlink(f.path("src"), f.path("src/loop")).unwrap();
    let (code, out) = f.run(&["check"]);
    assert_eq!(code, 0, "{out}");
}

#[cfg(unix)]
#[test]
fn dangling_rs_symlink_is_an_error() {
    let f = Fixture::new();
    std::os::unix::fs::symlink(f.path("src/no-such-target.rs"), f.path("src/ghost.rs")).unwrap();
    let (code, out) = f.check("trace");
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("ghost.rs"), "{out}");
}

#[cfg(unix)]
#[test]
fn dangling_configured_tests_symlink_is_an_error() {
    let f = Fixture::new();
    f.edit(
        "open-pdd.toml",
        "tests = [\"tests\"]",
        "tests = [\"tests\", \"ghost.rs\"]",
    );
    std::os::unix::fs::symlink(f.path("no-such-target.rs"), f.path("ghost.rs")).unwrap();
    let (code, out) = f.check("trace");
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("ghost.rs"), "{out}");
}

#[test]
fn absent_configured_tests_path_is_allowed() {
    let f = Fixture::new();
    f.edit(
        "open-pdd.toml",
        "tests = [\"tests\"]",
        "tests = [\"tests\", \"no-such-dir\"]",
    );
    let (code, out) = f.check("trace");
    assert_eq!(code, 0, "{out}");
}

#[test]
fn unreadable_source_dir_is_an_error() {
    let f = Fixture::new();
    f.edit("open-pdd.toml", "src = \"src\"", "src = \"no-such-dir\"");
    let (code, _) = f.check("trace");
    assert_eq!(code, 2);
}

#[test]
fn trace_fence_closes_only_on_long_enough_marker() {
    let f = Fixture::new();
    f.edit(
        "intent.md",
        "no other code.\n\nEvidence: proved\n",
        "no other code.\n\n````rust\n```\n# still inside the fence\n````\n\nEvidence: proved\n",
    );
    f.relock();
    let (code, out) = f.check("trace");
    assert_eq!(code, 0, "{out}");
}

#[test]
fn trace_inline_code_line_is_not_a_fence() {
    let f = Fixture::new();
    f.edit("intent.md", "### FPV-02", "```inline```\n\n### FPV-02");
    f.edit(
        "intent.md",
        "no other code.\n\nEvidence: proved\n",
        "no other code.\n",
    );
    f.relock();
    assert_fails(
        f.check("trace"),
        "FPV-02 has no 'Evidence: proved|tested|assumed' line",
    );
}

#[test]
fn trace_ignores_evidence_label_in_fence() {
    let f = Fixture::new();
    f.edit(
        "intent.md",
        "no other code.\n\nEvidence: proved\n",
        "no other code.\n\n```text\nEvidence: tested\n```\n\nEvidence: proved\n",
    );
    f.relock();
    let (code, out) = f.check("trace");
    assert_eq!(code, 0, "{out}");
}

#[test]
fn contract_catches_raw_identifier_function() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "} // verus!",
        "pub fn r#match(b: u8) -> (r: bool)\n    ensures r,\n{\n    true\n}\n\n} // verus!",
    );
    assert_fails(
        f.check("contract"),
        "public core function 'match' has no [[contract]] binding",
    );
}

#[test]
fn contract_ignores_use_in_string_literal() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "pub use crate::spec::*;\n",
        "pub use crate::spec::*;\n\npub const HELP: &str = \"use crate::shell::*; use x::emergency_post;\";\n",
    );
    let (code, out) = f.check("contract");
    assert_eq!(code, 0, "{out}");
}

#[test]
fn contract_catches_braced_use_alias() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "pub use crate::spec::*;\n",
        "pub use crate::spec::*;\nuse{crate::spec::parse_ssr_post as emergency_post};\n",
    );
    let (code, out) = f.check("contract");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("imports 'emergency_post' by name"), "{out}");
}

#[test]
fn mutate_refuses_spec_file_by_another_spelling() {
    let f = Fixture::new();
    f.edit(
        "mutants.json",
        "\"file\": \"src/verified.rs\"",
        "\"file\": \"./src/spec.rs\"",
    );
    std::fs::create_dir_all(f.path("pdd/results")).unwrap();
    std::fs::write(
        f.path("pdd/results/mutate-mutants.json"),
        "[{\"id\": \"old\"}]",
    )
    .unwrap();
    let (code, out) = f.check("mutate");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("a spec file"), "{out}");
    assert_eq!(f.read("pdd/results/mutate-mutants.json").trim(), "[]");
}

#[cfg(unix)]
#[test]
fn mutate_refuses_symlinked_target() {
    // No Verus needed: the gate stops before running any command.
    let f = Fixture::new();
    let real = f.root.join("outside.rs");
    std::fs::write(&real, f.read("src/verified.rs")).unwrap();
    std::fs::remove_file(f.path("src/verified.rs")).unwrap();
    std::os::unix::fs::symlink(&real, f.path("src/verified.rs")).unwrap();
    let before = std::fs::read_to_string(&real).unwrap();
    let (code, out) = f.check("mutate");
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("does not resolve inside the workspace copy"),
        "{out}"
    );
    assert_eq!(std::fs::read_to_string(&real).unwrap(), before);
}

#[test]
fn contract_catches_attribute_with_brace() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "} // verus!",
        "#[doc = \"{ proof\"]\npub fn unbound(b: u8) -> (r: bool)\n    ensures r,\n{\n    true\n}\n\n} // verus!",
    );
    assert_fails(
        f.check("contract"),
        "public core function 'unbound' has no [[contract]] binding",
    );
}

#[test]
fn contract_catches_attribute_with_raw_string() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "} // verus!",
        "#[doc = r#\" \" ] \"#]\npub fn unbound(b: u8) -> (r: bool)\n    ensures r,\n{\n    true\n}\n\n} // verus!",
    );
    assert_fails(
        f.check("contract"),
        "public core function 'unbound' has no [[contract]] binding",
    );
}

#[test]
fn contract_catches_other_glob_import() {
    let f = Fixture::new();
    f.edit(
        "src/verified.rs",
        "pub use crate::spec::*;\n",
        "pub use crate::spec::*;\nuse crate::shell::*;\n",
    );
    assert_fails(
        f.check("contract"),
        "glob import 'crate::shell::*' in a core file",
    );
}

// ---- spec mutants ----------------------------------------------------------

/// Point `[mutate] command` at a fake verifier: a shell script that reports a
/// verification error at `line` of src/spec.rs whenever the spec contains the
/// planted marker, and verifies cleanly otherwise. No Verus needed.
fn fake_verifier(f: &Fixture, line: usize) {
    let script = format!(
        "if grep -q OPEN_PDD_TEST_MUTANT examples/flight-plan-validator/src/spec.rs; then \
         echo 'error: postcondition not satisfied'; \
         echo '   --> examples/flight-plan-validator/src/spec.rs:{line}:9'; \
         echo 'verification results:: 3 verified, 1 errors'; exit 1; fi; \
         echo 'verification results:: 4 verified, 0 errors'"
    );
    f.edit(
        "open-pdd.toml",
        "[mutate]\nfile = \"mutants.json\"\n",
        &format!("[mutate]\nfile = \"mutants.json\"\ncommand = [\"sh\", \"-c\", '''{script}''']\n"),
    );
}

fn spec_mutants_file(file: &str, expect: &str) -> String {
    format!(
        r#"{{"file": "src/verified.rs", "mutants": [],
  "spec_mutants": [{{"id": "S01", "req": "FPV-03", "what": "planted spec error",
    "file": "{file}", "from": "pub proof fn lemma_accepted_levels_in_range",
    "to": "// OPEN_PDD_TEST_MUTANT\npub proof fn lemma_accepted_levels_in_range",
    "expect_fail_in": ["{expect}"]}}]}}"#
    )
}

fn line_in_lemma(f: &Fixture) -> usize {
    // A line inside the lemma's ensures clause, after the planted marker
    // line has shifted everything below it down by one.
    f.read("src/spec.rs")
        .lines()
        .position(|l| l.contains("pub proof fn lemma_accepted_levels_in_range"))
        .unwrap()
        + 3
}

#[cfg(unix)]
#[test]
fn spec_mutant_caught_by_named_lemma() {
    let f = Fixture::new();
    let line = line_in_lemma(&f);
    fake_verifier(&f, line);
    f.write(
        "mutants.json",
        &spec_mutants_file("src/spec.rs", "lemma_accepted_levels_in_range"),
    );
    let (code, out) = f.check("mutate");
    assert_eq!(code, 0, "{out}");
    let list: serde_json::Value =
        serde_json::from_str(&f.read("pdd/results/mutate-mutants.json")).unwrap();
    assert_eq!(list[0]["status"], "caught", "{list}");
    assert_eq!(list[0]["failed_in"][0], "lemma_accepted_levels_in_range");
}

#[cfg(unix)]
#[test]
fn spec_mutant_rejected_elsewhere_is_missed() {
    let f = Fixture::new();
    // Report the error on line 1 of the spec, before any function.
    fake_verifier(&f, 1);
    f.write(
        "mutants.json",
        &spec_mutants_file("src/spec.rs", "lemma_accepted_levels_in_range"),
    );
    assert_fails(
        f.check("mutate"),
        "rejected, but not by lemma_accepted_levels_in_range",
    );
}

#[test]
fn spec_mutant_must_target_a_spec_file() {
    let f = Fixture::new();
    f.write(
        "mutants.json",
        &spec_mutants_file("src/verified.rs", "lemma_accepted_levels_in_range"),
    );
    assert_fails(f.check("mutate"), "which is not a spec file");
}

#[test]
fn spec_mutant_must_name_a_proof_fn() {
    let f = Fixture::new();
    f.write(
        "mutants.json",
        &spec_mutants_file("src/spec.rs", "spec_parse_level"),
    );
    assert_fails(
        f.check("mutate"),
        "expect_fail_in names 'spec_parse_level', which is not a proof fn",
    );
}

// ---- implementation mutants: where Verus rejected them ---------------------

/// A fake verifier that, when the core file holds the planted marker, reports
/// `msg` at the line of src/verified.rs that holds `at` (after the marker).
fn fake_core_verifier(f: &Fixture, msg: &str, at: &str) {
    let text = f.read("src/verified.rs").replacen(
        "pub fn parse_ssr_code",
        "// OPEN_PDD_TEST_MUTANT\npub fn parse_ssr_code",
        1,
    );
    let line = text.lines().position(|l| l.contains(at)).unwrap() + 2;
    let script = format!(
        "if grep -q OPEN_PDD_TEST_MUTANT examples/flight-plan-validator/src/verified.rs; then \
         echo 'error: {msg}'; \
         echo '   --> examples/flight-plan-validator/src/verified.rs:{line}:9'; \
         echo 'error: aborting due to 1 previous error'; \
         echo 'verification results:: 3 verified, 1 errors'; exit 1; fi; \
         echo 'verification results:: 4 verified, 0 errors'"
    );
    f.edit(
        "open-pdd.toml",
        "[mutate]\nfile = \"mutants.json\"\n",
        &format!("[mutate]\nfile = \"mutants.json\"\ncommand = [\"sh\", \"-c\", '''{script}''']\n"),
    );
    f.write(
        "mutants.json",
        r#"{"file": "src/verified.rs", "mutants": [
  {"id": "M01", "req": "FPV-01", "what": "planted bug",
   "from": "pub fn parse_ssr_code", "to": "// OPEN_PDD_TEST_MUTANT\npub fn parse_ssr_code"}]}"#,
    );
}

#[cfg(unix)]
#[test]
fn impl_mutant_caught_by_public_postcondition_has_no_warning() {
    let f = Fixture::new();
    fake_core_verifier(&f, "postcondition not satisfied", "pub fn parse_ssr_code");
    let (code, out) = f.check("mutate");
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("no postcondition failure"), "{out}");
    let list: serde_json::Value =
        serde_json::from_str(&f.read("pdd/results/mutate-mutants.json")).unwrap();
    assert_eq!(list[0]["status"], "caught", "{list}");
    assert_eq!(list[0]["contract_failure"], true, "{list}");
    assert_eq!(list[0]["failed_in"][0], "parse_ssr_code");
    assert!(f
        .read("pdd/results/mutate-M01-output.txt")
        .contains("postcondition"));
}

#[cfg(unix)]
#[test]
fn impl_mutant_caught_only_by_private_check_is_flagged() {
    let f = Fixture::new();
    // An invariant failure inside a private helper, not the public contract.
    fake_core_verifier(
        &f,
        "invariant not satisfied at end of loop body",
        "fn is_octal_byte",
    );
    let (code, out) = f.check("mutate");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("rejected, but Verus reported no postcondition failure")
            && out.contains("invariant not satisfied at end of loop body (in is_octal_byte)"),
        "{out}"
    );
    let list: serde_json::Value =
        serde_json::from_str(&f.read("pdd/results/mutate-mutants.json")).unwrap();
    assert_eq!(list[0]["status"], "caught", "{list}");
    assert_eq!(list[0]["contract_failure"], false, "{list}");
    assert!(f
        .read("pdd/results/mutate-M01-output.txt")
        .contains("invariant"));
}
