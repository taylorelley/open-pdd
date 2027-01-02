//! `open-pdd.toml`: the per-crate gate configuration. See docs/cli.md section 3.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = "open-pdd.toml";
pub const DEFAULT_REQ_PATTERN: &str = "[A-Z]{2,}-[0-9]+[a-z]?";
pub const DEFAULT_REGISTER_PATTERN: &str = "TCB-[0-9]+";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub project: Project,
    #[serde(default)]
    pub requirements: Requirements,
    #[serde(default)]
    pub register: Register,
    #[serde(default)]
    pub sources: Sources,
    #[serde(default)]
    pub lock: Lock,
    #[serde(default)]
    pub results: Results,
    #[serde(default)]
    pub receipt: Receipt,
    #[serde(default)]
    pub verify: Command,
    #[serde(default)]
    pub test: Command,
    #[serde(default)]
    pub mutate: Mutate,
    #[serde(default)]
    pub backend: Backend,
    #[serde(default, rename = "contract")]
    pub contracts: Vec<Contract>,
    /// Structural coverage thresholds for the `coverage` gate. Unset: the
    /// gate passes with a warning, unless the profile level sets a criterion.
    #[serde(default)]
    pub coverage: Option<Coverage>,
    /// External evidence (differential runs, analysis runs, imported
    /// proofs) cited per requirement and checked by hash by the `evidence`
    /// gate. See docs/evidence.md.
    #[serde(default, rename = "evidence")]
    pub evidence: Vec<EvidenceCite>,
    /// The design of a protocol between components, written in Quint and
    /// checked by the `design` gate. Only for projects that have one.
    #[serde(default)]
    pub design: Option<Design>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    #[serde(default, rename = "check")]
    pub checks: Vec<DesignCheck>,
    /// Executions of the design kept in the repository for tests to replay.
    #[serde(default)]
    pub traces: Option<DesignTraces>,
}

/// One run of Quint. The requirements it is for are the `[ID]`s in the
/// comments of the properties it names.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignCheck {
    /// The Quint file, relative to this file.
    pub file: String,
    /// The module to check.
    pub main: String,
    /// "veil" (prove for every size), "tlc" (search every state of a finite
    /// instance) or "simulate" (random runs, to show what can happen).
    pub method: String,
    #[serde(default)]
    pub invariants: Vec<String>,
    /// tlc only: temporal properties ("eventually").
    #[serde(default)]
    pub temporal: Vec<String>,
    /// simulate only: situations that a run must reach.
    #[serde(default)]
    pub observations: Vec<String>,
    /// veil only: the Lean file with the proofs.
    #[serde(default)]
    pub proofs: Option<String>,
    /// "holds", or "violated" for a property that must be found false (a
    /// wrong design kept to show that the check can fail).
    #[serde(default = "holds")]
    pub expect: String,
    /// simulate only.
    #[serde(default = "one")]
    pub seed: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignTraces {
    pub file: String,
    pub main: String,
    /// Where the traces are kept, relative to this file.
    pub dir: String,
    #[serde(default = "one")]
    pub seed: u64,
    #[serde(default = "ten")]
    pub count: u32,
    #[serde(default = "twenty")]
    pub max_steps: u32,
}

fn holds() -> String {
    "holds".into()
}
fn one() -> u64 {
    1
}
fn ten() -> u32 {
    10
}
fn twenty() -> u32 {
    20
}

/// How a `[[design.check]]` can be checked.
pub const DESIGN_METHODS: &[&str] = &["veil", "tlc", "simulate"];

impl DesignCheck {
    /// Every property the check names.
    pub fn properties(&self) -> impl Iterator<Item = &String> {
        self.invariants
            .iter()
            .chain(&self.temporal)
            .chain(&self.observations)
    }

    /// Whether a pass says that its properties hold of the design.
    pub fn claims(&self) -> bool {
        self.expect == "holds" && self.method != "simulate"
    }

    fn validate(&self) -> Result<(), String> {
        let fail = |why: &str| {
            Err(format!(
                "[[design.check]] {} {}: {why}",
                self.file, self.main
            ))
        };
        quint_target(&self.file, &self.main)?;
        if let Some(p) = self.properties().find(|p| !is_name(p)) {
            return fail(&format!("{p:?} is not the name of a property"));
        }
        if !DESIGN_METHODS.contains(&self.method.as_str()) {
            return fail(&format!(
                "method {:?} is not one of {}",
                self.method,
                DESIGN_METHODS.join(", ")
            ));
        }
        if !["holds", "violated"].contains(&self.expect.as_str()) {
            return fail("expect must be \"holds\" or \"violated\"");
        }
        let kinds = [&self.invariants, &self.temporal, &self.observations];
        if kinds.iter().filter(|k| !k.is_empty()).count() != 1 {
            return fail(
                "name properties under exactly one of invariants, temporal and observations",
            );
        }
        if !self.temporal.is_empty() && self.method != "tlc" {
            return fail("temporal properties need method = \"tlc\"");
        }
        if !self.observations.is_empty() && self.method != "simulate" {
            return fail("observations need method = \"simulate\"");
        }
        let violated = self.expect == "violated";
        if violated && (self.properties().count() != 1 || !self.observations.is_empty()) {
            return fail("expect = \"violated\" needs exactly one invariant or temporal property");
        }
        match (self.method.as_str(), &self.proofs) {
            ("veil", None) => fail("method = \"veil\" needs proofs, the Lean file"),
            ("veil", Some(_)) if violated => {
                fail("veil proves what holds; use tlc or simulate to find a violation")
            }
            ("veil", Some(_)) => Ok(()),
            (_, Some(_)) => fail("proofs need method = \"veil\""),
            ("simulate", None) if !violated && !self.invariants.is_empty() => {
                fail("random runs cannot show that an invariant holds; use tlc or veil")
            }
            _ => Ok(()),
        }
    }
}

fn is_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn quint_target(file: &str, main: &str) -> Result<(), String> {
    if !file.ends_with(".qnt") {
        return Err(format!("[design] file {file:?} is not a .qnt file"));
    }
    if !is_name(main) {
        return Err(format!("[design] main {main:?} is not a module name"));
    }
    Ok(())
}

impl Design {
    fn validate(&self) -> Result<(), String> {
        if self.checks.is_empty() {
            return Err("[design] has no [[design.check]]".into());
        }
        for c in &self.checks {
            c.validate()?;
        }
        if let Some(t) = &self.traces {
            quint_target(&t.file, &t.main)?;
            if t.dir.trim().is_empty() || t.count == 0 || t.max_steps == 0 {
                return Err("[design.traces] needs a dir, and count and max_steps above 0".into());
            }
        }
        Ok(())
    }

    /// The Quint and Lean files it names, each once.
    pub fn files(&self) -> std::collections::BTreeSet<&str> {
        self.checks
            .iter()
            .flat_map(|c| [Some(c.file.as_str()), c.proofs.as_deref()])
            .chain([self.traces.as_ref().map(|t| t.file.as_str())])
            .flatten()
            .collect()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coverage {
    /// Command that writes an LLVM coverage JSON export (`llvm-cov export`
    /// or `cargo llvm-cov --json`) to the path in OPEN_PDD_COVERAGE_REPORT
    /// (`<results dir>/coverage-llvm.json`). Runs in the workspace root.
    /// Default (Rust): `cargo llvm-cov -p <package> --json --summary-only`.
    #[serde(default)]
    pub command: Vec<String>,
    /// Add `--branch` to the default Rust command (needs a nightly toolchain).
    #[serde(default)]
    pub branch: bool,
    #[serde(default)]
    pub min_line: Option<f64>,
    #[serde(default)]
    pub min_region: Option<f64>,
    #[serde(default)]
    pub min_branch: Option<f64>,
    #[serde(default)]
    pub min_mcdc: Option<f64>,
    /// Files or directories (relative to this file) measured. Default: the
    /// `[sources] src` directory. Spec files are never measured.
    #[serde(default)]
    pub paths: Vec<String>,
    /// A register entry recording that a person checked the measured code
    /// has no decision with two or more conditions, so an MC/DC count of zero
    /// is accepted. Without it, a required MC/DC metric with no conditions
    /// in the report fails (uninstrumented builds look the same).
    #[serde(default)]
    pub mcdc_none_entry: Option<String>,
    /// Files left out of the figures. Each names the trusted-register entry
    /// that says why.
    #[serde(default)]
    pub exclude: Vec<CoverageExclude>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoverageExclude {
    pub path: String,
    pub entry: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceCite {
    pub req: String,
    pub kind: String,
    pub id: String,
    /// The run record, relative to this file.
    pub path: String,
    pub sha256: String,
    pub producer: String,
}

/// Which language and prover a crate is verified with. Defaults keep every
/// configuration written before this section existed working exactly as
/// before: Rust with Verus.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Backend {
    pub language: String,
    pub prover: String,
}

impl Default for Backend {
    fn default() -> Self {
        Self {
            language: "rust".into(),
            prover: "verus".into(),
        }
    }
}

impl Backend {
    pub fn validate(&self) -> Result<(), String> {
        match self.language.as_str() {
            "rust" => {}
            "c" => {}
            other => {
                return Err(format!(
                    "unknown backend language {other:?}; expected \"rust\" or \"c\""
                ))
            }
        }
        match (self.language.as_str(), self.prover.as_str()) {
            ("rust", "verus") | ("rust", "kani") => Ok(()),
            ("c", "frama-c") | ("c", "cbmc") => Ok(()),
            (_, other) => Err(format!(
                "unknown prover {other:?} for language {:?}; Rust supports \"verus\" and \"kani\", C supports \"frama-c\" and \"cbmc\"",
                self.language
            )),
        }
    }
}

pub use crate::profile::{Profile, DEFAULT_PROFILE};

/// A built-in standards profile by id (see [`crate::profile`]).
pub fn profile(name: &str) -> Option<&'static Profile> {
    crate::profile::get(name)
}

/// Kinds of external evidence a `[[evidence]]` entry may cite.
pub const EVIDENCE_KINDS: &[&str] = &["diff-run", "analysis-run", "proof-import"];

/// Tools the `mutate-tested` gate can read.
pub const MUTATION_TOOLS: &[&str] = &["cargo-mutants", "planted"];

fn percent(what: &str, v: Option<f64>) -> Result<(), String> {
    match v {
        Some(x) if !(0.0..=100.0).contains(&x) => {
            Err(format!("{what} = {x} is not a percentage (0 to 100)"))
        }
        _ => Ok(()),
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        self.backend.validate()?;
        let name = self.project.profile.as_deref().unwrap_or(DEFAULT_PROFILE);
        let prof = profile(name).ok_or_else(|| {
            format!(
                "unknown project profile {name:?}; expected one of {}",
                crate::profile::names()
            )
        })?;
        prof.check_config(
            self.project.assurance_level.as_deref(),
            self.register.require_signoff,
        )?;
        if let Some(c) = &self.coverage {
            percent("coverage.min_line", c.min_line)?;
            percent("coverage.min_region", c.min_region)?;
            percent("coverage.min_branch", c.min_branch)?;
            percent("coverage.min_mcdc", c.min_mcdc)?;
            for e in &c.exclude {
                if e.path.trim().is_empty() || e.entry.trim().is_empty() {
                    return Err("each [[coverage.exclude]] needs a path and the register entry that explains it".into());
                }
            }
        }
        if let Some(t) = &self.mutate.tested {
            if !MUTATION_TOOLS.contains(&t.tool.as_str()) {
                return Err(format!(
                    "mutate.tested.tool {:?} is not one of {}",
                    t.tool,
                    MUTATION_TOOLS.join(", ")
                ));
            }
            if !(0.0..=1.0).contains(&t.min_caught) {
                return Err(format!(
                    "mutate.tested.min_caught = {} is not between 0 and 1",
                    t.min_caught
                ));
            }
        }
        if let Some(d) = &self.design {
            d.validate()?;
        }
        let mut ids = std::collections::BTreeSet::new();
        for e in &self.evidence {
            if !EVIDENCE_KINDS.contains(&e.kind.as_str()) {
                return Err(format!(
                    "[[evidence]] {}: kind {:?} is not one of {}",
                    e.id,
                    e.kind,
                    EVIDENCE_KINDS.join(", ")
                ));
            }
            if e.sha256.len() != 64
                || !e
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(format!(
                    "[[evidence]] {}: sha256 must be 64 lowercase hex digits",
                    e.id
                ));
            }
            if e.id.trim().is_empty() || e.path.trim().is_empty() || e.producer.trim().is_empty() {
                return Err(
                    "each [[evidence]] needs req, kind, id, path, sha256 and producer".into(),
                );
            }
            if !ids.insert((e.req.as_str(), e.id.as_str())) {
                return Err(format!(
                    "[[evidence]] {} is cited twice for {}",
                    e.id, e.req
                ));
            }
        }
        Ok(())
    }

    /// The profile in force: the one set in `[project]`, or the default.
    pub fn profile(&self) -> &'static Profile {
        profile(self.project.profile.as_deref().unwrap_or(DEFAULT_PROFILE))
            .expect("validate() accepts only known profiles")
    }

    /// The profile level the configuration selects, if the profile has levels.
    pub fn level(&self) -> Option<&'static crate::profile::Level> {
        self.profile()
            .level_of(self.project.assurance_level.as_deref())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub name: String,
    pub package: String,
    #[serde(default = "dot")]
    pub workspace: String,
    #[serde(default)]
    pub assurance_level: Option<String>,
    /// The standards profile, a built-in profile id. Unset means
    /// [`DEFAULT_PROFILE`] ("generic"); `open-pdd init` always writes it
    /// so the choice is explicit from project start.
    #[serde(default)]
    pub profile: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Requirements {
    pub file: String,
    pub id_pattern: String,
}

impl Default for Requirements {
    fn default() -> Self {
        Self {
            file: "intent.md".into(),
            id_pattern: DEFAULT_REQ_PATTERN.into(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Register {
    pub file: String,
    pub id_pattern: String,
    pub require_signoff: bool,
}

impl Default for Register {
    fn default() -> Self {
        Self {
            file: "trusted.md".into(),
            id_pattern: DEFAULT_REGISTER_PATTERN.into(),
            require_signoff: false,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sources {
    pub src: String,
    pub spec: Vec<String>,
    pub core: Vec<String>,
    pub tests: Vec<String>,
}

impl Default for Sources {
    fn default() -> Self {
        Self {
            src: "src".into(),
            spec: vec![],
            core: vec![],
            tests: vec!["tests".into()],
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Lock {
    pub file: String,
    pub files: Vec<String>,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            file: "pdd.lock".into(),
            files: vec![],
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Results {
    pub dir: String,
}

impl Default for Results {
    fn default() -> Self {
        Self {
            dir: "pdd/results".into(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Receipt {
    pub file: String,
}

impl Default for Receipt {
    fn default() -> Self {
        Self {
            file: "receipt.md".into(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Command {
    pub command: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Mutate {
    pub file: String,
    pub command: Vec<String>,
    /// Mutation testing of code whose requirements are labelled `tested`
    /// (the `mutate-tested` gate).
    pub tested: Option<MutateTested>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutateTested {
    /// "cargo-mutants" (Rust) or "planted" (the implementation mutants in
    /// the mutants file whose requirement is labelled tested, each run
    /// against the `[test] command`; works for any language).
    pub tool: String,
    /// cargo-mutants only: the command. Default:
    /// `cargo mutants -p <package> --no-shuffle -o <results dir> --file <f>...`.
    #[serde(default)]
    pub command: Vec<String>,
    /// cargo-mutants only: files to mutate, relative to this file. Default:
    /// the core files.
    #[serde(default)]
    pub files: Vec<String>,
    /// Minimum share of viable mutants the tests must catch (0 to 1).
    pub min_caught: f64,
    /// Count cargo-mutants timeouts as caught (default true: a timeout
    /// means the tests stopped the mutant, if slowly). Set false to keep
    /// timeouts viable but uncaught, so a stricter programme does not
    /// credit them; they are still reported separately.
    #[serde(default = "default_true")]
    pub timeouts_caught: bool,
}

fn default_true() -> bool {
    true
}

impl Default for Mutate {
    fn default() -> Self {
        Self {
            file: "mutants.json".into(),
            command: vec![],
            tested: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    #[serde(rename = "fn")]
    pub func: String,
    pub req: String,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub ensures: Vec<String>,
}

fn dot() -> String {
    ".".into()
}

/// A loaded configuration and the directory every path in it is relative to.
pub struct Loaded {
    pub cfg: Config,
    pub dir: PathBuf,
    pub path: PathBuf,
    /// SHA-256 of the configuration bytes as loaded, so a gate result is
    /// stamped with the configuration it actually ran under even if the
    /// file changes while the gate runs.
    pub config_sha256: String,
}

impl Loaded {
    pub fn load(arg: Option<&str>) -> Result<Self, String> {
        let mut path = PathBuf::from(arg.unwrap_or(CONFIG_FILE));
        if path.is_dir() {
            path = path.join(CONFIG_FILE);
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let config_sha256: String = Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let cfg: Config =
            toml::from_str(&text).map_err(|e| format!("invalid {}: {e}", path.display()))?;
        cfg.validate()
            .map_err(|e| format!("invalid {}: {e}", path.display()))?;
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let dir = if dir.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            dir
        };
        Ok(Self {
            cfg,
            dir,
            path,
            config_sha256,
        })
    }

    pub fn resolve(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    pub fn workspace(&self) -> PathBuf {
        self.resolve(&self.cfg.project.workspace)
    }

    pub fn results_dir(&self) -> PathBuf {
        self.resolve(&self.cfg.results.dir)
    }

    pub fn test_command(&self) -> Vec<String> {
        if self.cfg.test.command.is_empty() {
            ["cargo", "test", "-p", &self.cfg.project.package]
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            self.cfg.test.command.clone()
        }
    }

    /// The config file's own path relative to the config directory.
    pub fn config_rel(&self) -> String {
        self.path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
[project]
name = "t"
package = "t"
"#;

    fn parse(text: &str) -> Result<Config, toml::de::Error> {
        toml::from_str(text)
    }

    #[test]
    fn defaults_keep_verus_rust_and_generic_profile() {
        let cfg = parse(MINIMAL).unwrap();
        assert_eq!(cfg.backend.language, "rust");
        assert_eq!(cfg.backend.prover, "verus");
        assert!(cfg.project.profile.is_none());
        cfg.validate().unwrap();
    }

    #[test]
    fn kani_backend_is_accepted() {
        let cfg = parse(&format!(
            "{MINIMAL}\n[backend]\nlanguage = \"rust\"\nprover = \"kani\"\n"
        ))
        .unwrap();
        cfg.validate().unwrap();
    }

    #[test]
    fn unknown_prover_is_rejected() {
        let bad = parse(&format!(
            "{MINIMAL}\n[backend]\nlanguage = \"rust\"\nprover = \"z3\"\n"
        ))
        .unwrap();
        let err = bad.validate().unwrap_err();
        assert!(err.contains("unknown prover"), "{err}");
    }

    #[test]
    fn unknown_profile_is_rejected() {
        let cfg = parse(
            r#"
[project]
name = "t"
package = "t"
profile = "mislaid"
"#,
        )
        .unwrap();
        let err = cfg.validate().unwrap_err();
        assert!(err.contains("unknown project profile"), "{err}");
    }

    #[test]
    fn unknown_backend_field_is_rejected_at_parse_time() {
        // deny_unknown_fields keeps the schema strict.
        assert!(parse(&format!(
            "{MINIMAL}\n[backend]\nlanguage = \"rust\"\nproover = \"verus\"\n"
        ))
        .is_err());
    }

    #[test]
    fn do278a_profile_requires_assurance_level() {
        let cfg = parse(
            r#"
[project]
name = "t"
package = "t"
profile = "do-278a"
"#,
        )
        .unwrap();
        let err = cfg.validate().unwrap_err();
        assert!(err.contains("assurance_level"), "{err}");
        let cfg = parse(
            r#"
[project]
name = "t"
package = "t"
profile = "do-278a"
assurance_level = "AL4"
"#,
        )
        .unwrap();
        cfg.validate().unwrap();
        assert_eq!(cfg.profile().id(), "do-278a");
    }

    #[test]
    fn do278a_profile_checks_the_assurance_level() {
        let bad = parse(
            "[project]\nname = \"t\"\npackage = \"t\"\nprofile = \"do-278a\"\nassurance_level = \"DAL-B\"\n",
        )
        .unwrap();
        assert!(bad
            .validate()
            .unwrap_err()
            .contains("AL1, AL2, AL3, AL4, AL5, AL6"));
        let al3 = "[project]\nname = \"t\"\npackage = \"t\"\nprofile = \"do-278a\"\nassurance_level = \"AL3\"\n";
        let err = parse(al3).unwrap().validate().unwrap_err();
        assert!(err.contains("require_signoff"), "{err}");
        let ok = parse(&format!("{al3}\n[register]\nrequire_signoff = true\n")).unwrap();
        ok.validate().unwrap();
    }

    #[test]
    fn unset_profile_means_generic() {
        let cfg = parse(MINIMAL).unwrap();
        assert_eq!(cfg.profile().id(), DEFAULT_PROFILE);
        assert_eq!(DEFAULT_PROFILE, "generic");
    }

    #[test]
    fn design_checks_that_could_mislead_are_rejected() {
        let check = |rest: &str| {
            parse(&format!(
                "{MINIMAL}\n[[design.check]]\nfile = \"d.qnt\"\nmain = \"m\"\n{rest}"
            ))
            .map_err(|e| e.to_string())
            .and_then(|c| c.validate())
        };
        for ok in [
            "method = \"veil\"\nproofs = \"p.lean\"\ninvariants = [\"a\", \"b\"]",
            "method = \"tlc\"\ntemporal = [\"a\"]\nexpect = \"violated\"",
            "method = \"simulate\"\nobservations = [\"a\"]",
            "method = \"simulate\"\ninvariants = [\"a\"]\nexpect = \"violated\"",
        ] {
            check(ok).unwrap();
        }
        for (bad, why) in [
            ("method = \"simulate\"\ninvariants = [\"a\"]", "random runs"),
            ("method = \"veil\"\ninvariants = [\"a\"]", "needs proofs"),
            ("method = \"tlc\"\ninvariants = [\"--x\"]", "not the name"),
            ("method = \"tlc\"", "exactly one of"),
            (
                "method = \"veil\"\nproofs = \"p\"\ntemporal = [\"a\"]",
                "temporal",
            ),
            (
                "method = \"tlc\"\ninvariants = [\"a\", \"b\"]\nexpect = \"violated\"",
                "exactly one invariant",
            ),
            ("method = \"apalache\"\ninvariants = [\"a\"]", "not one of"),
        ] {
            let e = check(bad).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn c_backends_are_accepted() {
        for prover in ["frama-c", "cbmc"] {
            let cfg = parse(&format!(
                "{MINIMAL}\n[backend]\nlanguage = \"c\"\nprover = \"{prover}\"\n"
            ))
            .unwrap();
            cfg.validate().unwrap();
        }
        let bad = parse(&format!(
            "{MINIMAL}\n[backend]\nlanguage = \"c\"\nprover = \"verus\"\n"
        ))
        .unwrap();
        assert!(bad.validate().is_err());
    }
}
