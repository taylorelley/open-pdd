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
