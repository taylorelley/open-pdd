//! Prover backends.
//!
//! The gates are prover-neutral text and process machinery; everything that
//! is specific to one prover/language lives behind the [`Backend`] trait:
//! escape-hatch patterns, which sources count as verified, which functions
//! carry contracts and where their clauses live, the default verify command,
//! result parsing, mutant verdicts and tool identification.
//!
//! FVA (the verification agent built on this core) adds backends here —
//! Kani for Rust, Frama-C/WP and CBMC for C — without touching the gates.
//! The selection comes from `[backend]` in open-pdd.toml; the defaults
//! (Rust + Verus) keep every configuration written before backends existed
//! working unchanged.

pub mod c;
pub mod cbmc;
pub mod frama_c;
pub mod kani;
pub mod verus;

use crate::config::Config;
use crate::rust::FnHeader;
use std::path::Path;

/// The outcome of running the prover against one mutant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutantOutcome {
    /// The prover ran clean: the mutant survived, the spec is too weak.
    Survived,
    /// The prover ran and reported a verification error: caught.
    VerificationError,
    /// The mutant broke the build or the prover could not run: invalid.
    Invalid,
}

/// Parsed verify output, in the shape the `verify` gate reports it.
pub struct VerifyParse {
    /// (verified, errors) pairs, as the prover reports them. Empty when the
    /// output carried no result line at all.
    pub results: Vec<(u64, u64)>,
    /// Total verification errors across the reported results.
    pub errors: u64,
    /// Goals the prover could not decide (timeouts, limits). Not errors:
    /// the obligation is simply unproved, which still fails the gate.
    pub unknown: u64,
    /// One-line summary, e.g. "22 verified, 0 errors".
    pub summary: String,
}

/// The contract clauses of one function, as the `contract` gate compares
/// them against the locked `[[contract]]` bindings.
pub struct ContractClauses {
    pub requires: Vec<String>,
    pub ensures: Vec<String>,
    /// Findings the gate should warn about (full messages).
    pub warnings: Vec<String>,
    /// Findings that fail the gate (full messages): for example a Kani
    /// harness that `cargo kani` would never run.
    pub errors: Vec<String>,
}

/// What the `contract` gate can see while extracting one function's
/// clauses. Verus reads clauses from the function header and ignores the
/// context; backends whose clauses live elsewhere (Kani: proof harnesses)
/// search it.
pub struct ContractContext<'a> {
    /// Spec, core and other sources under [sources] src.
    pub sources: &'a [crate::project::SourceFile],
    /// Crate root files (config-relative paths): the Cargo lib and bin
    /// target paths, from the manifest next to the configuration.
    pub crate_roots: &'a [String],
    /// Test sources under [sources] tests.
    pub tests: &'a [crate::project::SourceFile],
}

/// One prover/language backend. Implementations must be deterministic and
/// must not access the network.
pub trait Backend {
    /// Machine name, e.g. "verus", "kani", "frama-c", "cbmc".
    fn name(&self) -> &'static str;
    /// Display name used in gate findings, e.g. "Verus".
    fn display_name(&self) -> &'static str;

    // -- escape-hatch gate --
    /// Regex patterns for constructs that add unchecked assumptions.
    fn escape_patterns(&self) -> &'static [&'static str];
    /// Further patterns that count as escape hatches only in files of the
    /// given role. C uses this for preprocessor directives outside the
    /// locked spec: a `#define` in core code can rewrite a bound clause.
    fn role_escape_patterns(&self, _role: crate::project::Role) -> &'static [&'static str] {
        &[]
    }
    /// The text of one logical line that the escape patterns are matched
    /// against. `line` and `next` are comment-free code lines (`next` is
    /// the next non-blank one). Rust backends blank string literals (so a
    /// string "assume" is not an assumption); Kani also blanks the plain
    /// `#[cfg(kani)]` wrapper on a harness module, which can only add
    /// proof code, while the rest of that line is still checked.
    fn escape_view(&self, line: &str, _next: &str) -> String {
        line.to_string()
    }
    /// The whole-file text the escape gate splits into lines, made once
    /// so state that spans lines (a multi-line string) is read right. The
    /// default (Rust) blanks string and character literals outside
    /// attributes, so text in a string is never read as code.
    fn escape_source(&self, code: &str) -> String {
        crate::rust::mask_literals_outside_attrs(code)
    }
    /// For languages with a preprocessor: the logical lines it sees, as
    /// (first line, last line, text with annotation comments kept, text
    /// with every comment as a space). The escape gate checks these too,
    /// so a directive or name split by a comment or continuation is
    /// still caught. `None` for languages without one.
    fn preprocessor_lines(&self, _text: &str) -> Option<Vec<(usize, usize, String, String)>> {
        None
    }
    /// Whether a source file is verified by this backend's machinery
    /// (Verus: contains a `verus!` block; Kani: any Rust source under src).
    fn verified_source(&self, code: &str) -> bool;
    /// Message for a spec/core file that is not a verified source.
    fn unverified_source_message(&self) -> String;

    // -- contract gate --
    /// Source file extensions this backend's language uses.
    fn source_extensions(&self) -> &'static [&'static str] {
        &["rs"]
    }
    /// Blank out comments for analysis, keeping what this language's
    /// contracts need: Rust blanks everything; C keeps ACSL blocks.
    fn strip_for_analysis(&self, text: &str) -> String {
        crate::rust::strip_comments(text)
    }
    /// Function definitions and logic/predicate definitions in source
    /// text, in the language this backend verifies. The default is the
    /// Rust reader; C backends use the ACSL-aware reader.
    fn fn_headers(&self, code: &str) -> Vec<FnHeader> {
        crate::rust::fn_headers(code)
    }
    /// Bound clauses must each be a single call to a locked spec function.
    /// True for Verus and Kani; C contracts are ACSL expressions, so C
    /// backends answer false and the clauses are compared as text.
    fn clause_must_be_spec_call(&self) -> bool {
        true
    }
    /// Whether this prover checks the bound requires/ensures clauses. CBMC
    /// does not check ACSL contracts, so it answers false and the gate
    /// rejects any bound clause rather than pass it unchecked.
    fn checks_contract_clauses(&self) -> bool {
        true
    }
    /// Whether the gate's import/glob checks apply (they read Rust
    /// `use` items). True for Rust backends; false for C.
    fn checks_imports(&self) -> bool {
        true
    }
    /// Whether this header defines a spec (predicate) function, judged by
    /// context: the `contract` gate only asks this about files in the
    /// locked spec set.
    fn is_spec_fn(&self, h: &FnHeader) -> bool;
    /// Whether the header syntactically declares a spec function, judged
    /// without file context (for the gate's "spec function outside the
    /// locked spec files" check). Verus can tell (`spec fn`); Kani cannot
    /// (plain functions), so it answers false there.
    fn spec_fn_syntax(&self, h: &FnHeader) -> bool;
    /// Whether this header is a function whose contract the gate binds.
    fn is_contract_target(&self, h: &FnHeader) -> bool;
    /// The function's contract clauses, compared against the bindings.
    fn contract_clauses(&self, h: &FnHeader, ctx: ContractContext) -> ContractClauses;

    // -- verify / mutate gates --
    /// Default verify command when `[verify] command` is unset. `files`
    /// are the config-relative paths of the verified sources (C backends
    /// need them on the command line; Rust backends ignore them).
    fn default_verify_command(&self, l: &crate::config::Loaded, files: &[String]) -> Vec<String>;
    /// Parse a verify run's output.
    fn parse_verify(&self, output: &str) -> VerifyParse;
    /// Message when the output carried no result line.
    fn no_result_message(&self) -> String;
    /// Verdict for one mutant run.
    fn mutant_outcome(&self, ok: bool, output: &str) -> MutantOutcome;
    /// Whether a run counts as a clean verification of the UNMUTATED
    /// code (the mutate gate's baseline). Exit code alone is not enough
    /// for some provers: Frama-C exits 0 even when goals are unproved.
    fn baseline_run_ok(&self, run: &crate::gates::tools::Run) -> bool {
        run.ok
    }
    /// Whether the prover's output locations identify functions, so spec
    /// mutants can require rejection inside named proof functions.
    fn locates_functions(&self) -> bool;
    /// Names of the functions in `text` that contain an error location the
    /// prover reported for that file.
    fn failing_functions(&self, output: &str, text: &str, file_suffix: &str) -> Vec<String>;

    // -- receipt --
    /// What "proved" means for this backend, for the receipt's legend.
    fn proved_meaning(&self) -> String {
        format!(
            "{} checks the bound contract or cited spec",
            self.display_name()
        )
    }
    /// Best-effort tool identification for the receipt.
    fn tool_version(&self, cwd: &Path) -> Option<String>;
    /// Help shown when the prover binary is missing.
    fn install_hint(&self, project: &Path) -> String {
        format!(
            "Run `{}` to install the version this project pins.",
            crate::find::setup_command(project)
        )
    }
}

/// Select the backend named in `[backend]`. Validation has already run, so
/// only syntactically valid combinations reach here; a combination whose
/// backend is not implemented in this version is an error, not a panic.
pub fn select(cfg: &Config) -> Result<Box<dyn Backend>, String> {
    match (cfg.backend.language.as_str(), cfg.backend.prover.as_str()) {
        ("rust", "verus") => Ok(Box::new(verus::Verus)),
        ("rust", "kani") => Ok(Box::new(kani::Kani)),
        ("c", "frama-c") => Ok(Box::new(frama_c::FramaC)),
        ("c", "cbmc") => Ok(Box::new(cbmc::Cbmc)),
        (lang, prover) => Err(format!(
            "unsupported backend {lang:?}/{prover:?}; this version of open-pdd implements rust/verus, rust/kani, c/frama-c and c/cbmc"
        )),
    }
}
