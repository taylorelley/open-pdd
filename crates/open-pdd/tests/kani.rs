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
