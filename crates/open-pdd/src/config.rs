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
    /// True for the Verus-on-Rust combination every gate was written for.
    pub fn is_verus_rust(&self) -> bool {
        self.language == "rust" && self.prover == "verus"
    }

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
            ("c", _) => Err(
                "the C backend is not implemented in this version of open-pdd".into(),
            ),
            (_, other) => Err(format!(
                "unknown prover {other:?} for language {:?}; Rust supports \"verus\" and \"kani\"",
                self.language
            )),
        }
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        self.backend.validate()?;
        match self.project.profile.as_deref() {
            None | Some("generic") => Ok(()),
            Some("do-278a") => {
                if self.project.assurance_level.is_none() {
                    Err("profile \"do-278a\" requires project.assurance_level to be set".into())
                } else {
                    Ok(())
                }
            }
            Some(other) => Err(format!(
                "unknown project profile {other:?}; expected \"generic\" or \"do-278a\""
            )),
        }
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
    /// \"generic\" (default) or \"do-278a\". The domain is never built in;
    /// DO-278A is an optional profile (FVA BUILD_BRIEF.md non-negotiable 5).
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
        cfg.validate().map_err(|e| format!("invalid {}: {e}", path.display()))?;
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

    pub fn verify_command(&self) -> Vec<String> {
        if self.cfg.verify.command.is_empty() {
            ["cargo", "verus", "verify", "-p", &self.cfg.project.package]
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            self.cfg.verify.command.clone()
        }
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

    pub fn mutate_command(&self) -> Vec<String> {
        if self.cfg.mutate.command.is_empty() {
            self.verify_command()
        } else {
            self.cfg.mutate.command.clone()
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
        assert!(cfg.backend.is_verus_rust());
        assert!(cfg.project.profile.is_none());
        cfg.validate().unwrap();
    }

    #[test]
    fn kani_backend_is_accepted() {
        let cfg = parse(&format!(
            "{MINIMAL}\n[backend]\nlanguage = \"rust\"\nprover = \"kani\"\n"
        ))
        .unwrap();
        assert!(!cfg.backend.is_verus_rust());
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
    }

    #[test]
    fn c_backend_reports_not_implemented() {
        let cfg = parse(&format!(
            "{MINIMAL}\n[backend]\nlanguage = \"c\"\nprover = \"frama-c\"\n"
        ))
        .unwrap();
        let err = cfg.validate().unwrap_err();
        assert!(err.contains("C backend"), "{err}");
    }
}
