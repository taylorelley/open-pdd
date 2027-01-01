//! End-to-end tests of the C backends' static gates, on the
//! ring-buffer example. The prover gates (verify with Frama-C/WP and
//! CBMC, mutate) need the C toolchain and run in CI's `c-gates` job;
//! these tests need nothing but the binary.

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
        if name == "pdd" {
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

fn fixture() -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("open-pdd-c-test-{}-{}", std::process::id(), n));
    let _ = std::fs::remove_dir_all(&root);
    copy_dir(&repo_root().join("examples/c-ring-buffer"), &root);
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
fn backend_is_recorded_as_c_frama_c() {
    let dir = fixture();
    let toml = std::fs::read_to_string(dir.join("open-pdd.toml")).unwrap();
    assert!(toml.contains("language = \"c\""), "{toml}");
    assert!(toml.contains("prover = \"frama-c\""), "{toml}");
}

#[test]
fn an_unregistered_escape_hatch_fails_the_gate() {
    let dir = fixture();
    let src = dir.join("src/rb.c");
    let mut text = std::fs::read_to_string(&src).unwrap();
    // Inline asm is outside the verification model: unregistered, it
    // must fail the escape-hatch gate.
    text.push_str("\nvoid asm_hook(void) { __asm__ volatile (\"nop\"); }\n");
    std::fs::write(&src, text).unwrap();
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("without a 'TRUSTED: <ID>' tag"), "{out}");
}

#[test]
fn editing_a_locked_spec_fails_spec_lock() {
    let dir = fixture();
    let spec = dir.join("src/rb.h");
    let mut text = std::fs::read_to_string(&spec).unwrap();
    text.push_str("\n/*@ predicate rb_tamper(rb_t *r) = r->count > 99; */\n");
    std::fs::write(&spec, text).unwrap();
    let (code, out) = check(&dir, &["check", "--gate", "spec-lock"]);
    assert_ne!(code, 0, "{out}");
}

// ---------------------------------------------------------------------
// Bypasses found in review. Each test plants one way to pass the static
// gates without the proof they claim, and expects a gate to fail.
// ---------------------------------------------------------------------

fn append(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    let mut t = std::fs::read_to_string(&p).unwrap();
    t = format!("{text}\n{t}");
    std::fs::write(&p, t).unwrap();
}

#[test]
fn a_macro_redefining_a_spec_predicate_is_an_escape_hatch() {
    // The reproduced bypass: the bound clause text still reads
    // rb_invariant(r), but the preprocessor makes it 1.
    let dir = fixture();
    append(&dir, "src/rb.c", "#define rb_invariant(r) 1");
    let (code, out) = check(&dir, &["check"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("#define"), "{out}");
}

#[test]
fn framac_conditional_code_is_an_escape_hatch() {
    let dir = fixture();
    append(&dir, "src/rb.c", "#ifdef __FRAMAC__\n#endif");
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn an_acsl_axiom_is_an_escape_hatch() {
    let dir = fixture();
    append(
        &dir,
        "src/rb.c",
        "/*@ axiomatic Cheat { axiom everything_fits: \\forall rb_t *r; r->count <= RB_CAP; } */",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("axiom"), "{out}");
}

#[test]
fn a_cbmc_assumption_is_an_escape_hatch() {
    let dir = fixture();
    append(
        &dir,
        "src/rb.c",
        "void cheat(size_t n) { __CPROVER_assume(n < 4); }",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn the_cbmc_prover_cannot_claim_acsl_contracts() {
    // CBMC does not check ACSL requires/ensures, so binding them under
    // prover = "cbmc" would pass the contract gate for unchecked clauses.
    let dir = fixture();
    let p = dir.join("open-pdd.toml");
    let t = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, t.replace("prover = \"frama-c\"", "prover = \"cbmc\"")).unwrap();
    let (code, out) = check(&dir, &["check", "--gate", "contract"]);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("CBMC does not check"), "{out}");
}

#[test]
fn a_define_split_by_a_line_continuation_is_still_caught() {
    let dir = fixture();
    append(&dir, "src/rb.c", "#\\\n define rb_invariant(r) 1");
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn a_define_split_by_a_comment_and_continuation_is_still_caught() {
    // The comment stripper used to remove the backslash before lines
    // were joined; the preprocessor still reads this as `# define`.
    let dir = fixture();
    append(&dir, "src/rb.c", "#/*\\\n*/define rb_invariant(r) 1");
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn a_tag_on_a_later_line_does_not_cover_a_split_define() {
    // The second physical line matches `__CPROVER` and carries a valid
    // tag; the directive starting on the first line still needs its own.
    let dir = fixture();
    append(
        &dir,
        "trusted.md",
        "\n### TCB-01\n- **What:** test entry.\n- **Covers requirement:** RB-001\n- **Sign-off:** _pending_\n",
    );
    let body = "define rb_invariant(r) (1 + 0 * sizeof(\"__CPROVER\")) /* TRUSTED: TCB-01 */";
    // Control: with the tag also on the directive's first line, it passes.
    let ok = fixture();
    std::fs::copy(dir.join("trusted.md"), ok.join("trusted.md")).unwrap();
    append(
        &ok,
        "src/rb.c",
        &format!("#/* TRUSTED: TCB-01 *\\\n*/{body}"),
    );
    let (code, out) = check(&ok, &["check", "--gate", "escape-hatch"]);
    assert_eq!(code, 0, "{out}");
    append(&dir, "src/rb.c", &format!("#/*\\\n*/{body}"));
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn a_define_split_by_a_multiline_comment_is_still_caught() {
    // A comment is one space to the preprocessor, newlines and all.
    let dir = fixture();
    append(&dir, "src/rb.c", "#/*\n*/define rb_invariant(r) 1");
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn a_cprover_name_split_by_a_continuation_is_still_caught() {
    let dir = fixture();
    append(
        &dir,
        "src/rb.c",
        "void rb_x(void) { __CPRO\\\nVER_assume(0); }",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn an_acsl_comment_before_a_define_does_not_hide_it() {
    let dir = fixture();
    append(&dir, "src/rb.c", "/*@ */ #define HIDE_ASSERT(x) ((void)0)");
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_ne!(code, 0, "{out}");
}

#[test]
fn a_directive_after_a_leading_comment_is_placed_at_its_own_line() {
    // The tag is on the directive's line; the comment that leads it
    // starts a line earlier and must not move the check there.
    let dir = fixture();
    append(
        &dir,
        "trusted.md",
        "\n### TCB-01\n- **What:** test entry.\n- **Covers requirement:** RB-001\n- **Sign-off:** _pending_\n",
    );
    append(
        &dir,
        "src/rb.c",
        "/* docs\n*/ #define P(x) 1 /* TRUSTED: TCB-01 */",
    );
    let (code, out) = check(&dir, &["check", "--gate", "escape-hatch"]);
    assert_eq!(code, 0, "{out}");
}

#[test]
fn the_receipt_says_when_only_an_agent_approved() {
    let dir = fixture();
    let receipt = || {
        let (code, out) = check(&dir, &["receipt"]);
        assert_eq!(code, 0, "{out}");
        std::fs::read_to_string(dir.join("receipt.md")).unwrap()
    };
    let agent = r#"{"review": "R1", "autonomous": true, "files": {"intent.md": "0"}}"#;
    let person = r#"{"review": "R1", "approver": "Rae", "files": {"intent.md": "0"}}"#;
    let write = |records: &str| {
        let text = format!(r#"{{"approvals": [{records}]}}"#);
        std::fs::write(dir.join("approvals.json"), text).unwrap();
    };
    write(agent);
    let text = receipt();
    assert!(text.contains("no person has reviewed this"), "{text}");
    assert!(text.contains("R1 (`intent.md`)"), "{text}");
    // A person's later review of the same file supersedes the agent's.
    write(&format!("{agent}, {person}"));
    assert!(!receipt().contains("no person has reviewed"));
    std::fs::write(dir.join("approvals.json"), "{").unwrap();
    let text = receipt();
    assert!(text.contains("Approval status unknown"), "{text}");
    assert!(!text.contains("An agent approved"), "{text}");
}
