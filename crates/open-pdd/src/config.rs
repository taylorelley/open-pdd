//! `open-pdd.toml`: the per-crate gate configuration. See docs/cli.md section 3.

use serde::Deserialize;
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

/// A standards profile: the compliance standard a project is developed
/// against, chosen once at project start (`open-pdd init --profile`, or
/// `profile` in `[project]`). The gates are the same under every profile;
/// a profile adds configuration rules and is named in the receipt.
pub struct Profile {
    pub name: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
}

/// The default profile when `[project] profile` is not set.
pub const DEFAULT_PROFILE: &str = "generic";

/// Every profile this version implements. Add a profile here, with its
/// rules in [`Config::validate`] and a section in docs/cli.md.
pub const PROFILES: &[Profile] = &[
    Profile {
        name: "generic",
        title: "Generic (no compliance standard)",
        summary: "The default. No domain standard; the gates and evidence labels apply as documented. assurance_level, if set, is informative.",
    },
    Profile {
        name: "do-278a",
        title: "DO-278A (CNS/ATM ground software)",
        summary: "Requires assurance_level AL1 to AL6. AL1 to AL3 also require register.require_signoff = true. See docs/architecture.md; its standards statements are marked [verify].",
    },
];

pub fn profile(name: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.name == name)
}

fn profile_names() -> String {
    PROFILES
        .iter()
        .map(|p| format!("{:?}", p.name))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        self.backend.validate()?;
        match self.project.profile.as_deref() {
            None | Some("generic") => Ok(()),
            Some("do-278a") => {
                let Some(al) = self.project.assurance_level.as_deref() else {
                    return Err(
                        "profile \"do-278a\" requires project.assurance_level (AL1 to AL6)".into(),
                    );
                };
                let n = match al {
                    "AL1" => 1,
                    "AL2" => 2,
                    "AL3" => 3,
                    "AL4" => 4,
                    "AL5" => 5,
                    "AL6" => 6,
                    other => {
                        return Err(format!(
                        "profile \"do-278a\": assurance_level {other:?} is not one of AL1 to AL6"
                    ))
                    }
                };
                if n <= 3 && !self.register.require_signoff {
                    return Err(format!(
                        "profile \"do-278a\" at {al} requires [register] require_signoff = true"
                    ));
                }
                Ok(())
            }
            Some(other) => Err(format!(
                "unknown project profile {other:?}; expected one of {}",
                profile_names()
            )),
        }
    }

    /// The profile in force: the one set in `[project]`, or the default.
    pub fn profile(&self) -> &'static Profile {
        profile(self.project.profile.as_deref().unwrap_or(DEFAULT_PROFILE))
            .expect("validate() accepts only known profiles")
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
    /// The standards profile, one of [`PROFILES`]. Unset means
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
}

impl Default for Mutate {
    fn default() -> Self {
        Self {
            file: "mutants.json".into(),
            command: vec![],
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
}

impl Loaded {
    pub fn load(arg: Option<&str>) -> Result<Self, String> {
        let mut path = PathBuf::from(arg.unwrap_or(CONFIG_FILE));
        if path.is_dir() {
            path = path.join(CONFIG_FILE);
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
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
        Ok(Self { cfg, dir, path })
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
        assert_eq!(cfg.profile().name, "do-278a");
    }

    #[test]
    fn do278a_profile_checks_the_assurance_level() {
        let bad = parse(
            "[project]\nname = \"t\"\npackage = \"t\"\nprofile = \"do-278a\"\nassurance_level = \"DAL-B\"\n",
        )
        .unwrap();
        assert!(bad.validate().unwrap_err().contains("AL1 to AL6"));
        let al3 = "[project]\nname = \"t\"\npackage = \"t\"\nprofile = \"do-278a\"\nassurance_level = \"AL3\"\n";
        let err = parse(al3).unwrap().validate().unwrap_err();
        assert!(err.contains("require_signoff"), "{err}");
        let ok = parse(&format!("{al3}\n[register]\nrequire_signoff = true\n")).unwrap();
        ok.validate().unwrap();
    }

    #[test]
    fn unset_profile_means_generic() {
        let cfg = parse(MINIMAL).unwrap();
        assert_eq!(cfg.profile().name, DEFAULT_PROFILE);
        assert_eq!(DEFAULT_PROFILE, "generic");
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
