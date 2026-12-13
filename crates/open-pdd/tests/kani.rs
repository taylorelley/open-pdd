//! End-to-end tests of the Kani backend's static gates, on the generic
//! ring-buffer example. The prover gates (verify, mutate) need Kani and
//! run in CI's `kani` job; these tests need nothing but the binary.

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

/// A fresh copy of the example, so gate results never touch the repo.
fn fixture() -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let root =
        std::env::temp_dir().join(format!("open-pdd-kani-test-{}-{}", std::process::id(), n));
    let _ = std::fs::remove_dir_all(&root);
    copy_dir(&repo_root().join("examples/ring-buffer-kani"), &root);
    root
}

fn check(dir: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_open-pdd"))
        .arg("--config")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

#[test]
fn clean_example_passes_the_static_gates() {
    let dir = fixture();
    let (code, out) = check(&dir, &["check"]);
    assert_eq!(code, 0, "{out}");
    for gate in ["spec-lock", "trace", "escape-hatch", "contract"] {
        assert!(out.contains(&format!("PASS  {gate}")), "{out}");
    }
}

#[test]
fn kani_backend_is_recorded_in_the_receipt_run() {
    // The config selects the backend; a wrong prover here would be a
    // silent behaviour change, so pin it.
    let dir = fixture();
    let toml = std::fs::read_to_string(dir.join("open-pdd.toml")).unwrap();
    assert!(toml.contains("prover = \"kani\""), "{toml}");
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_eq!(code, 0, "{out}");
}

#[test]
fn an_unregistered_escape_hatch_fails_the_gate() {
    let dir = fixture();
    // Plant an untagged kani::assume in a verified source.
    let src = dir.join("src/ring.rs");
    let mut text = std::fs::read_to_string(&src).unwrap();
    text.push_str(
        "\n// TRUSTED-LESS\npub fn unsafe_assume(x: bool) -> bool { kani::assume(x); x }\n",
    );
    std::fs::write(&src, text).unwrap();
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("without a 'TRUSTED: <ID>' tag"), "{out}");
}

#[test]
fn editing_a_locked_spec_fails_spec_lock() {
    let dir = fixture();
    let spec = dir.join("src/spec.rs");
    let mut text = std::fs::read_to_string(&spec).unwrap();
    text.push_str("\n/// Tampered.\npub fn rb_tamper(x: usize) -> bool { x > 99 }\n");
    std::fs::write(&spec, text).unwrap();
    let (code, out) = check(&dir, &["check", "--gate", "spec-lock"]);
    assert_ne!(code, 0, "{out}");
}

// ---------------------------------------------------------------------
// Bypasses found in review. Each test plants one way to pass the static
// gates without the proof they claim, and expects a gate to fail.
// ---------------------------------------------------------------------

fn edit(dir: &Path, rel: &str, from: &str, to: &str) {
    let p = dir.join(rel);
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains(from), "{rel} does not contain {from:?}");
    std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
}

const COUNT_HARNESS: &str = "    /// Harness: count
    #[kani::proof]
    fn proof_count() {";

#[test]
fn a_fake_harness_under_tests_is_rejected() {
    // The reproduced bypass: delete the real harness, add a tagged fn in
    // tests/ (which `cargo kani` does not run) with no proof attribute and
    // the assert inside dead code.
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "/// Harness: count",
        "/// (count harness removed)",
    );
    std::fs::write(
        dir.join("tests/fake.rs"),
        "use ring_buffer_kani::ring::Ring;\nuse ring_buffer_kani::spec::*;\n\n/// Harness: count\nfn fake() {\n    let r = Ring::new();\n    if false {\n        assert!(rb_count_in_range(r.count()));\n    }\n}\n",
    )
    .unwrap();
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("cargo kani"), "{out}");
}

#[test]
fn a_harness_without_the_proof_attribute_is_rejected() {
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        COUNT_HARNESS,
        "    /// Harness: count\n    fn proof_count() {",
    );
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("#[kani::proof]"), "{out}");
}

#[test]
fn a_dead_assert_in_a_harness_is_rejected() {
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "        assert!(rb_count_in_range(r.count()));\n    }\n}",
        "        if false {\n            assert!(rb_count_in_range(r.count()));\n        }\n    }\n}",
    );
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("rb_count_in_range(r.count())"), "{out}");
}

#[test]
fn an_early_return_before_the_asserts_is_rejected() {
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "        let r = Ring::new();\n        assert!",
        "        let r = Ring::new();\n        return;\n        assert!",
    );
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("return"), "{out}");
}

#[test]
fn a_harness_that_never_calls_its_function_is_rejected() {
    let dir = fixture();
    // The `new` harness builds its buffer another way.
    edit(
        &dir,
        "src/harnesses.rs",
        "        let r = Ring::new();\n        assert!",
        "        let r = make();\n        assert!",
    );
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("never calls 'new'"), "{out}");
}

#[test]
fn a_cfg_attribute_that_hides_a_harness_is_rejected() {
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        COUNT_HARNESS,
        &format!("    #[cfg(any())]\n{COUNT_HARNESS}"),
    );
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn a_bare_assume_through_a_glob_import_is_an_escape_hatch() {
    // `use kani::*;` is already in the harness module.
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "        let b: u8 = any();\n        let before",
        "        let b: u8 = any();\n        assume(b == 0);\n        let before",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("assume"), "{out}");
}

#[test]
fn any_where_is_an_escape_hatch() {
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "        let b: u8 = any();\n        let before",
        "        let b: u8 = any_where(|x: &u8| *x == 0);\n        let before",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn cfg_kani_divergence_in_core_is_an_escape_hatch() {
    // Kani would prove one body while the shipped build runs another.
    let dir = fixture();
    edit(
        &dir,
        "src/ring.rs",
        "    pub fn count(&self) -> usize {\n        self.count\n",
        "    pub fn count(&self) -> usize {\n        if cfg!(kani) { self.count } else { self.count + 99 }\n",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("cfg!(kani)"), "{out}");
}

#[test]
fn cfg_not_kani_attribute_in_core_is_an_escape_hatch() {
    let dir = fixture();
    edit(
        &dir,
        "src/ring.rs",
        "    /// Number of bytes currently stored. [RB-001]\n",
        "    /// Number of bytes currently stored. [RB-001]\n    #[cfg(not(kani))]\n",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn a_cfg_kani_module_that_also_needs_another_cfg_is_flagged() {
    // Only the plain `#[cfg(kani)] mod ...` wrapper is exempt.
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "#[cfg(kani)]\nmod verification",
        "#[cfg(all(kani, any()))]\nmod verification",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn should_panic_on_a_harness_is_an_escape_hatch() {
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        COUNT_HARNESS,
        "    /// Harness: count\n    #[kani::proof]\n    #[kani::should_panic]\n    fn proof_count() {",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn shadowing_the_assert_macro_is_an_escape_hatch() {
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "    use kani::*;\n",
        "    use kani::*;\n    macro_rules! assert { ($($t:tt)*) => {}; }\n",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn library_check_rejects_an_unknown_gate_name() {
    let dir = fixture();
    let loaded = open_pdd::Loaded::load(Some(dir.to_str().unwrap())).unwrap();
    let err = open_pdd::check(loaded, &["verfy"], false, None)
        .err()
        .expect("a misspelt gate name must be an error, not an empty result");
    assert!(err.contains("verfy"), "{err}");
}

#[test]
fn code_after_the_cfg_kani_wrapper_on_the_same_line_is_checked() {
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "#[cfg(kani)]\nmod verification {",
        "#[cfg(kani)] mod verification { fn restrict() { kani::assume(false); }",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn a_multiline_string_cannot_hide_an_assumption() {
    // The closing line of a two-line string, read alone, looked like it
    // opened a string, so the assume after it was blanked.
    let dir = fixture();
    edit(
        &dir,
        "src/harnesses.rs",
        "        let b: u8 = any();\n        let before",
        "        let b: u8 = any();\n        let _ = \"start\n\"; kani::assume(b == 0); let _ = \"end\";\n        let before",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("assume"), "{out}");
}

#[test]
fn a_harness_in_an_automatic_binary_target_is_reached() {
    // Cargo builds src/bin/<name>.rs without a [[bin]] entry.
    let dir = fixture();
    std::fs::create_dir_all(dir.join("src/bin")).unwrap();
    std::fs::rename(dir.join("src/harnesses.rs"), dir.join("src/bin/check.rs")).unwrap();
    edit(&dir, "src/lib.rs", "pub mod harnesses;", "");
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_eq!(code, 0, "{out}");
}

// ---- external evidence (docs/evidence.md) ------------------------------------

#[test]
fn cited_evidence_passes_and_tampering_with_either_record_fails() {
    let dir = fixture();
    let (code, out) = check(&dir, &["check", "--gate", "evidence"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("2 of 2 cited records present and unchanged"),
        "{out}"
    );
    for rec in ["evidence/DIFF-0001.json", "evidence/RUN-0001.json"] {
        let dir = fixture();
        let p = dir.join(rec);
        let text = std::fs::read_to_string(&p).unwrap();
        std::fs::write(
            &p,
            text.replacen("\"synthetic\": true", "\"synthetic\": false", 1),
        )
        .unwrap();
        let (code, out) = check(&dir, &["check", "--gate", "evidence"]);
        assert_eq!(code, 1, "{rec}: {out}");
        assert!(out.contains("has changed since it was cited"), "{out}");
    }
    let dir = fixture();
    std::fs::remove_file(dir.join("evidence/RUN-0001.json")).unwrap();
    let (code, out) = check(&dir, &["check", "--gate", "evidence"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("not found"), "{out}");
}

#[test]
fn the_receipt_lists_cited_evidence_per_requirement() {
    let dir = fixture();
    let r = std::fs::read_to_string(dir.join("receipt.md")).unwrap();
    assert!(r.contains("## External evidence"), "{r}");
    assert!(r.contains("diff-run DIFF-0001 (example-diff-tool"), "{r}");
    assert!(
        r.contains("analysis-run RUN-0001 (example-analysis-tool"),
        "{r}"
    );
}

#[test]
fn cite_prints_an_entry_with_the_records_hash() {
    let dir = fixture();
    let (code, out) = check(
        &dir,
        &[
            "cite",
            "--req",
            "RB-002",
            "--kind",
            "diff-run",
            "--id",
            "DIFF-0001",
            "--path",
            "evidence/DIFF-0001.json",
            "--producer",
            "example-diff-tool",
        ],
    );
    assert_eq!(code, 0, "{out}");
    let cfg = std::fs::read_to_string(dir.join("open-pdd.toml")).unwrap();
    // The printed entry is the one in the example's configuration.
    assert!(cfg.contains(out.trim()), "{out}");
    let (code, out) = check(
        &dir,
        &[
            "cite",
            "--req",
            "RB-002",
            "--kind",
            "hunch",
            "--id",
            "X",
            "--path",
            "evidence/DIFF-0001.json",
            "--producer",
            "p",
        ],
    );
    assert_eq!(code, 2, "{out}");
}

// ---- standards profiles as data (docs/profiles.md) -------------------------

fn set_profile(dir: &Path, profile: &str, level: &str) {
    let p = dir.join("open-pdd.toml");
    let t = std::fs::read_to_string(&p).unwrap();
    let t = t
        .replacen(
            "profile = \"generic\"",
            &format!("profile = \"{profile}\"\nassurance_level = \"{level}\""),
            1,
        )
        .replacen("require_signoff = false", "require_signoff = true", 1);
    std::fs::write(&p, t).unwrap();
}

#[test]
fn do178c_receipt_prints_the_objective_matrix_for_the_level() {
    let dir = fixture();
    set_profile(&dir, "do-178c", "DAL-C");
    let (code, out) = check(&dir, &["receipt", "--out", "r.md"]);
    assert_eq!(code, 0, "{out}");
    let r = std::fs::read_to_string(dir.join("r.md")).unwrap();
    assert!(r.contains("## Objectives (do-178c)"), "{r}");
    assert!(r.contains("Profile data: version 1; draft"), "{r}");
    assert!(
        r.contains("Profile rules at DAL-C: structural coverage criterion statement"),
        "{r}"
    );
    // MC/DC applies at DAL-A only.
    assert!(r.contains("| A-7.5 | Structural coverage (modified condition/decision) is achieved | gate `coverage` | n/a | applies at DAL-A only; this project is at DAL-C |"), "{r}");
    assert!(
        r.contains(
            "| A-7.7 | Structural coverage (statement) is achieved | gate `coverage` | by gates |"
        ),
        "{r}"
    );
    assert!(
        r.contains("| A-2.1 | High-level requirements are developed | `intent.md` | met |"),
        "{r}"
    );
    assert!(r.contains("| A-9.1 |"), "{r}");
    assert!(
        r.contains("software quality assurance is the applicant's process"),
        "{r}"
    );
}

#[test]
fn ed153_receipt_and_level_rules() {
    let dir = fixture();
    set_profile(&dir, "ed-153", "SWAL2");
    let (code, out) = check(&dir, &["receipt", "--out", "r.md"]);
    assert_eq!(code, 0, "{out}");
    let r = std::fs::read_to_string(dir.join("r.md")).unwrap();
    assert!(r.contains("## Objectives (ed-153)"), "{r}");
    assert!(r.contains("| ED153-VER-COV |"), "{r}");
    // ED-153 sets no coverage criterion in this profile, so the gate uses
    // the example's own thresholds and still passes the static check.
    assert!(!r.contains("structural coverage criterion"), "{r}");
    let dir = fixture();
    set_profile(&dir, "ed-153", "SWAL5");
    let (code, out) = check(&dir, &["check", "--gate", "trace"]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("SWAL1, SWAL2, SWAL3, SWAL4"), "{out}");
}

#[test]
fn an_unknown_gate_is_a_usage_error_not_a_pass() {
    let dir = fixture();
    let (code, out) = check(&dir, &["check", "--gate", "coverag"]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("unknown gate coverag"), "{out}");
    let loaded = open_pdd::Loaded::load(Some(dir.to_str().unwrap())).unwrap();
    let e = open_pdd::check(loaded, &["mutate-tsted"], false, None).unwrap_err();
    assert!(e.contains("unknown gate"), "{e}");
}

#[test]
fn objectives_need_current_results_and_nothing_left_outside() {
    let dir = fixture();
    set_profile(&dir, "do-178c", "DAL-C");
    let (code, out) = check(&dir, &["check", "--gate", "trace"]);
    assert_eq!(code, 0, "{out}");
    let (code, out) = check(&dir, &["receipt", "--with-results", "--out", "r.md"]);
    assert_eq!(code, 0, "{out}");
    let r = std::fs::read_to_string(dir.join("r.md")).unwrap();
    assert!(r.contains("| A-5.5 | Source code is traceable to low-level requirements | gate `trace` | met | gates passed |"), "{r}");
    // A-7.3 passes its gate but has a part outside open-pdd: never met.
    assert!(r.contains("| A-7.3 | Test coverage of high-level requirements is achieved | gate `trace` | open | gates passed; still open:"), "{r}");
    // A gate with no result keeps its objective open.
    assert!(r.contains("| A-7.7 | Structural coverage (statement) is achieved | gate `coverage` | open | `coverage` not run |"), "{r}");
    // A result from an earlier configuration is stale, not evidence.
    let cfg = dir.join("open-pdd.toml");
    let t = std::fs::read_to_string(&cfg).unwrap();
    std::fs::write(&cfg, format!("{t}\n# changed\n")).unwrap();
    let (code, out) = check(&dir, &["receipt", "--with-results", "--out", "r.md"]);
    assert_eq!(code, 0, "{out}");
    let r = std::fs::read_to_string(dir.join("r.md")).unwrap();
    assert!(r.contains("| A-5.5 | Source code is traceable to low-level requirements | gate `trace` | open | `trace` stale |"), "{r}");
}
