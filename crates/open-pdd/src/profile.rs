//! Standards profiles as data. See docs/profiles.md.
//!
//! A profile names the compliance standard a project is developed against
//! and is chosen once, at project start. Each profile is a TOML file in
//! `crates/open-pdd/profiles/`, compiled into the binary so the gates stay
//! offline and the profile in force is fixed by the open-pdd version (and
//! so is part of what a tool qualification covers). Adding a standard means
//! adding a file and one line to [`SOURCES`]; no gate code changes.
//!
//! A profile can only make the rules stricter or name things. It cannot
//! switch a gate off: every field either adds a configuration rule, raises a
//! floor, or is printed in the receipt.

use serde::Deserialize;
use std::sync::OnceLock;

/// The built-in profile files, in the order `open-pdd profiles` lists them.
const SOURCES: &[(&str, &str)] = &[
    ("generic.toml", include_str!("../profiles/generic.toml")),
    ("do-278a.toml", include_str!("../profiles/do-278a.toml")),
    ("ed-109a.toml", include_str!("../profiles/ed-109a.toml")),
    ("ed-153.toml", include_str!("../profiles/ed-153.toml")),
    ("do-178c.toml", include_str!("../profiles/do-178c.toml")),
];

/// The default profile when `[project] profile` is not set.
pub const DEFAULT_PROFILE: &str = "generic";

/// Names a profile's work products may use. Each resolves to a path from the
/// crate's configuration (see [`crate::receipt`]).
pub const WORK_PRODUCTS: &[&str] = &[
    "requirements",
    "register",
    "spec",
    "lock",
    "receipt",
    "approvals",
];

/// Structural coverage criteria, weakest first.
pub const CRITERIA: &[&str] = &["none", "statement", "decision", "mcdc"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub profile: Meta,
    #[serde(default, rename = "level")]
    pub levels: Vec<Level>,
    #[serde(default, rename = "objective")]
    pub objectives: Vec<Objective>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub id: String,
    /// The profile data's own version: bump it when a rule or objective
    /// changes, so a receipt names exactly which rules it was checked under.
    pub version: u32,
    pub title: String,
    pub summary: String,
    /// Whether the statements in the file have been checked against the
    /// standard's text. Printed by `open-pdd profiles` and in the receipt.
    pub status: String,
    #[serde(default)]
    pub standard: Option<String>,
    #[serde(default)]
    pub edition: Option<String>,
    /// What the standard calls its levels, for messages.
    #[serde(default)]
    pub level_name: Option<String>,
    /// `[project] assurance_level` must be set to one of the levels.
    #[serde(default)]
    pub level_required: bool,
    /// Review records must be SSH-signed (enforced by
    /// agents/tools/pdd_approve.py, whose SIGNED_PROFILES must match).
    #[serde(default)]
    pub signed_approvals: bool,
    /// The tool qualification scheme the standard uses (docs/qualification).
    #[serde(default)]
    pub tool_qualification: Option<String>,
    #[serde(default)]
    pub links: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub id: String,
    #[serde(default)]
    pub summary: String,
    /// `[register] require_signoff` must be true.
    #[serde(default)]
    pub require_signoff: bool,
    /// Minimum structural coverage criterion: the `coverage` gate must
    /// measure it (see [`CRITERIA`]).
    #[serde(default = "none")]
    pub coverage: String,
    /// Floors, in percent, for the measured coverage. A project's own
    /// `[coverage]` thresholds apply too; the higher of the two wins.
    #[serde(default)]
    pub min_line: Option<f64>,
    #[serde(default)]
    pub min_region: Option<f64>,
    #[serde(default)]
    pub min_branch: Option<f64>,
    #[serde(default)]
    pub min_mcdc: Option<f64>,
    /// Floor for the share of tested-code mutants caught (0 to 1).
    #[serde(default)]
    pub min_mutants_caught: Option<f64>,
    /// Evidence labels a requirement may carry at this level. Empty means
    /// all three (proved, tested, assumed).
    #[serde(default)]
    pub labels: Vec<String>,
    /// Reviews (R1, R2, R3) the standard expects to be independent at this
    /// level. Printed in the receipt. pdd_approve.py refuses an approver who
    /// is the author under any profile that lists independent reviews; under
    /// generic it records the approval as self-approved.
    #[serde(default)]
    pub independent_reviews: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    pub id: String,
    pub summary: String,
    /// Levels the objective applies at. Empty means every level.
    #[serde(default)]
    pub levels: Vec<String>,
    /// Gates whose passing result shows the objective.
    #[serde(default)]
    pub gates: Vec<String>,
    /// Work products (from [`WORK_PRODUCTS`]) that show the objective.
    #[serde(default)]
    pub work_products: Vec<String>,
    /// What open-pdd does not cover and who does.
    #[serde(default)]
    pub outside: Option<String>,
}

fn none() -> String {
    "none".into()
}

impl Profile {
    pub fn id(&self) -> &str {
        &self.profile.id
    }

    pub fn level(&self, id: &str) -> Option<&Level> {
        self.levels.iter().find(|l| l.id == id)
    }

    fn level_names(&self) -> String {
        self.levels
            .iter()
            .map(|l| l.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The level a configuration selects, if the profile defines levels and
    /// the configured value is one of them.
    pub fn level_of(&self, assurance_level: Option<&str>) -> Option<&Level> {
        assurance_level.and_then(|a| self.level(a))
    }

    /// The configuration rules this profile adds. `signoff` is
    /// `[register] require_signoff`.
    pub fn check_config(&self, assurance_level: Option<&str>, signoff: bool) -> Result<(), String> {
        let id = self.id();
        let what = self
            .profile
            .level_name
            .as_deref()
            .unwrap_or("assurance level");
        if self.levels.is_empty() {
            return Ok(());
        }
        let Some(al) = assurance_level else {
            if self.profile.level_required {
                return Err(format!(
                    "profile {id:?} requires project.assurance_level ({what}: {})",
                    self.level_names()
                ));
            }
            return Ok(());
        };
        let Some(level) = self.level(al) else {
            return Err(format!(
                "profile {id:?}: assurance_level {al:?} is not one of {}",
                self.level_names()
            ));
        };
        if level.require_signoff && !signoff {
            return Err(format!(
                "profile {id:?} at {al} requires [register] require_signoff = true"
            ));
        }
        Ok(())
    }

    /// Internal consistency of a profile file: known names only, so a typo
    /// cannot quietly weaken a rule.
    pub fn validate(&self, gates: &[&str]) -> Result<(), String> {
        let id = self.id();
        let mut seen = std::collections::BTreeSet::new();
        for l in &self.levels {
            if !seen.insert(l.id.as_str()) {
                return Err(format!("profile {id}: level {} defined twice", l.id));
            }
            if !CRITERIA.contains(&l.coverage.as_str()) {
                return Err(format!(
                    "profile {id}: level {}: coverage {:?} is not one of {}",
                    l.id,
                    l.coverage,
                    CRITERIA.join(", ")
                ));
            }
            for v in [l.min_line, l.min_region, l.min_branch, l.min_mcdc]
                .into_iter()
                .flatten()
            {
                if !(0.0..=100.0).contains(&v) {
                    return Err(format!(
                        "profile {id}: level {}: coverage floor {v} is not a percentage",
                        l.id
                    ));
                }
            }
            if let Some(m) = l.min_mutants_caught {
                if !(0.0..=1.0).contains(&m) {
                    return Err(format!(
                        "profile {id}: level {}: min_mutants_caught {m} is not between 0 and 1",
                        l.id
                    ));
                }
            }
            for lab in &l.labels {
                if !crate::gates::trace::LABELS.contains(&lab.as_str()) {
                    return Err(format!(
                        "profile {id}: level {}: unknown label {lab:?}",
                        l.id
                    ));
                }
            }
            for r in &l.independent_reviews {
                if !matches!(r.as_str(), "R1" | "R2" | "R3") {
                    return Err(format!(
                        "profile {id}: level {}: unknown review {r:?}",
                        l.id
                    ));
                }
            }
        }
        if self.profile.level_required && self.levels.is_empty() {
            return Err(format!("profile {id}: level_required but no levels"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for o in &self.objectives {
            if !seen.insert(o.id.as_str()) {
                return Err(format!("profile {id}: objective {} defined twice", o.id));
            }
            for l in &o.levels {
                if self.level(l).is_none() {
                    return Err(format!(
                        "profile {id}: objective {}: unknown level {l}",
                        o.id
                    ));
                }
            }
            for g in &o.gates {
                if !gates.contains(&g.as_str()) {
                    return Err(format!(
                        "profile {id}: objective {}: unknown gate {g}",
                        o.id
                    ));
                }
            }
            for w in &o.work_products {
                if !WORK_PRODUCTS.contains(&w.as_str()) {
                    return Err(format!(
                        "profile {id}: objective {}: unknown work product {w}",
                        o.id
                    ));
                }
            }
            if o.gates.is_empty() && o.work_products.is_empty() && o.outside.is_none() {
                return Err(format!(
                    "profile {id}: objective {} names no gate, work product or `outside` reason",
                    o.id
                ));
            }
        }
        Ok(())
    }
}

/// Parse one profile file.
pub fn parse(text: &str) -> Result<Profile, String> {
    toml::from_str(text).map_err(|e| e.to_string())
}

/// Every built-in profile, parsed once. A built-in file that does not parse
/// or validate is a build defect; the unit tests below catch it.
pub fn all() -> &'static [Profile] {
    static ALL: OnceLock<Vec<Profile>> = OnceLock::new();
    ALL.get_or_init(|| {
        SOURCES
            .iter()
            .map(|(name, text)| {
                let p = parse(text).unwrap_or_else(|e| panic!("built-in profile {name}: {e}"));
                p.validate(crate::gates::ALL_GATES)
                    .unwrap_or_else(|e| panic!("built-in profile {name}: {e}"));
                p
            })
            .collect()
    })
}

pub fn get(id: &str) -> Option<&'static Profile> {
    all().iter().find(|p| p.id() == id)
}

pub fn names() -> String {
    all()
        .iter()
        .map(|p| format!("{:?}", p.id()))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_profile_parses_and_validates() {
        assert!(all().len() >= 5);
        for (name, _) in SOURCES {
            let id = name.trim_end_matches(".toml");
            let p = get(id).unwrap_or_else(|| panic!("{name}: id does not match the file name"));
            assert_eq!(p.id(), id);
            assert!(!p.profile.status.is_empty());
        }
        assert!(get(DEFAULT_PROFILE).is_some());
    }

    #[test]
    fn non_generic_profiles_mark_their_statements_for_verification() {
        for p in all().iter().filter(|p| p.id() != "generic") {
            assert!(p.profile.status.contains("[verify]"), "{}", p.id());
            assert!(p.profile.standard.is_some(), "{}", p.id());
        }
    }

    #[test]
    fn a_typo_in_a_profile_is_refused() {
        let base =
            "[profile]\nid = \"x\"\nversion = 1\ntitle = \"t\"\nsummary = \"s\"\nstatus = \"s\"\n";
        assert!(parse(&format!("{base}level_requird = true\n")).is_err());
        let p = parse(&format!(
            "{base}[[level]]\nid = \"L1\"\ncoverage = \"mcdx\"\n"
        ))
        .unwrap();
        assert!(p
            .validate(crate::gates::ALL_GATES)
            .unwrap_err()
            .contains("coverage"));
        let p = parse(&format!(
            "{base}[[level]]\nid = \"L1\"\n[[objective]]\nid = \"O\"\nsummary = \"s\"\ngates = [\"covrage\"]\n"
        ))
        .unwrap();
        assert!(p
            .validate(crate::gates::ALL_GATES)
            .unwrap_err()
            .contains("unknown gate"));
        let p = parse(&format!(
            "{base}[[objective]]\nid = \"O\"\nsummary = \"s\"\n"
        ))
        .unwrap();
        assert!(p
            .validate(crate::gates::ALL_GATES)
            .unwrap_err()
            .contains("names no gate"));
    }

    #[test]
    fn do278a_rules_are_unchanged_from_the_coded_profile() {
        // The rules the profile had before it became data (open-pdd 0.1,
        // Config::validate): a level is required, it is AL1 to AL6, and AL1
        // to AL3 need sign-offs.
        let p = get("do-278a").unwrap();
        assert!(p
            .check_config(None, true)
            .unwrap_err()
            .contains("assurance_level"));
        assert!(p
            .check_config(Some("DAL-B"), true)
            .unwrap_err()
            .contains("AL1, AL2, AL3, AL4, AL5, AL6"));
        for al in ["AL1", "AL2", "AL3"] {
            assert!(p
                .check_config(Some(al), false)
                .unwrap_err()
                .contains("require_signoff"));
            p.check_config(Some(al), true).unwrap();
        }
        for al in ["AL4", "AL5", "AL6"] {
            p.check_config(Some(al), false).unwrap();
        }
    }
}
