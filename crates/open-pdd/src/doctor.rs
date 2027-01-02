//! `open-pdd doctor`: is everything this project needs installed and in
//! place? It changes nothing; each problem comes with what to do about it.

use crate::config::{Loaded, CONFIG_FILE};
use crate::gates::tools::run_command;
use crate::starter;
use std::path::{Path, PathBuf};

#[derive(PartialEq, Clone, Copy)]
pub enum State {
    Ok,
    /// Worth knowing; nothing is blocked now.
    Note,
    Problem,
}

pub struct Item {
    pub state: State,
    pub what: String,
    pub fix: String,
}

#[derive(Default)]
pub struct Report(pub Vec<Item>);

impl Report {
    fn ok(&mut self, what: impl Into<String>) {
        self.add(State::Ok, what, "");
    }
    fn note(&mut self, what: impl Into<String>, fix: impl Into<String>) {
        self.add(State::Note, what, fix);
    }
    fn problem(&mut self, what: impl Into<String>, fix: impl Into<String>) {
        self.add(State::Problem, what, fix);
    }
    fn add(&mut self, state: State, what: impl Into<String>, fix: impl Into<String>) {
        self.0.push(Item {
            state,
            what: what.into(),
            fix: fix.into(),
        });
    }
    pub fn healthy(&self) -> bool {
        self.0.iter().all(|i| i.state != State::Problem)
    }
    pub fn text(&self) -> String {
        let mut o = String::new();
        for i in &self.0 {
            let label = match i.state {
                State::Ok => "ok      ",
                State::Note => "note    ",
                State::Problem => "PROBLEM ",
            };
            o.push_str(&format!("  {label}{}\n", i.what));
            if !i.fix.is_empty() {
                o.push_str(&format!("          -> {}\n", i.fix));
            }
        }
        let n = self.0.iter().filter(|i| i.state == State::Problem).count();
        o.push_str(&if n == 0 {
            "Everything needed is in place.\n".to_string()
        } else {
            format!("{n} problem(s) to fix.\n")
        });
        o
    }
}

fn run(cmd: &[&str], cwd: &Path) -> Option<String> {
    let cmd: Vec<String> = cmd.iter().map(|s| s.to_string()).collect();
    run_command(&cmd, cwd)
        .ok()
        .filter(|r| r.ok)
        .map(|r| r.output)
}

/// The first line with a digit in it that a command prints, if it runs.
fn version(cmd: &[&str], cwd: &Path) -> Option<String> {
    run(cmd, cwd)?
        .lines()
        .map(str::trim)
        // Java prints the options it took from the environment first.
        .filter(|l| !l.starts_with("Picked up "))
        .find(|l| l.chars().any(|c| c.is_ascii_digit()))
        .map(String::from)
}

/// `KEY=value` from a pin file.
fn pinned(text: &str, key: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The nearest directory at or above `dir` that holds `rel`.
fn holder(dir: &Path, rel: &str) -> Option<PathBuf> {
    let abs = std::path::absolute(dir).ok()?;
    abs.ancestors()
        .find(|a| a.join(rel).exists())
        .map(Path::to_path_buf)
}

/// Check the project at `config`, or only the machine when there is none.
/// `prover` says which tools to look for when there is no project yet.
/// `design` also asks for the design tools.
pub fn check(config: Option<&str>, prover: Option<&str>, design: bool) -> Report {
    let mut r = Report::default();
    let loaded = match Loaded::load(config) {
        Ok(l) => Some(l),
        Err(e) if config.is_some() || Path::new(CONFIG_FILE).is_file() => {
            r.problem(
                e,
                "fix the configuration (docs/cli.md section 3), or start one with `open-pdd init my-crate --starter`",
            );
            None
        }
        Err(_) => {
            r.note(
                "no open-pdd.toml here, so only the tools are checked",
                "start a project with `open-pdd init my-crate --starter`",
            );
            None
        }
    };
    let dir = loaded
        .as_ref()
        .map(|l| l.dir.clone())
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    // The one asked for, else the project's.
    let prover = prover
        .map(String::from)
        .or(loaded.as_ref().map(|l| l.cfg.backend.prover.clone()))
        .unwrap_or_else(|| "verus".into());
    tools(&mut r, &dir, &prover, loaded.as_ref());
    if design || loaded.as_ref().is_some_and(|l| l.cfg.design.is_some()) {
        design_tools(&mut r, &dir, loaded.as_ref());
    }
    if let Some(l) = &loaded {
        project(&mut r, l);
    }
    r
}

fn tools(r: &mut Report, dir: &Path, prover: &str, l: Option<&Loaded>) {
    let is_c = matches!(prover, "frama-c" | "cbmc");
    let compiler: (&str, &str, &str) = if is_c {
        ("cc", "no C compiler (cc)", "install gcc or clang")
    } else {
        (
            "cargo",
            "cargo is not installed",
            "install Rust from https://rustup.rs",
        )
    };
    for (cmd, missing, fix) in [
        (
            "git",
            "git is not installed",
            "install git: a receipt names the commit it is for",
        ),
        compiler,
    ] {
        match version(&[cmd, "--version"], dir) {
            Some(v) => r.ok(v),
            None => r.problem(missing, fix),
        }
    }
    let t = starter::toolchain(prover);
    let pin_dir = holder(dir, t.pin);
    let pin = pin_dir
        .as_ref()
        .and_then(|d| std::fs::read_to_string(d.join(t.pin)).ok())
        .unwrap_or_default();
    let install = match l {
        Some(l) => {
            let other = if l.cfg.backend.prover == prover {
                String::new()
            } else {
                format!(" --prover {prover}")
            };
            format!("run `{}{other}`", crate::find::setup_command(dir))
        }
        None => "start or name a project, then run `open-pdd setup` there".to_string(),
    };
    if pin_dir.is_none() {
        r.problem(
            format!("{} is missing, so the prover's version is not fixed", t.pin),
            install.clone(),
        );
    }
    // Each tool, and the key in the pin file that names its version.
    let wanted: &[(&str, &str)] = match prover {
        "kani" => &[("cargo-kani", "KANI_RELEASE")],
        "frama-c" => &[("frama-c", "FRAMA_C_VERSION"), ("alt-ergo", "")],
        "cbmc" => &[("cbmc", "CBMC_VERSION")],
        _ => &[("verus", "VERUS_RELEASE")],
    };
    for (cmd, key) in wanted {
        match (run(&[cmd, "--version"], dir), pinned(&pin, key)) {
            (None, _) => r.problem(
                format!("{cmd} is not installed or does not start"),
                install.clone(),
            ),
            (Some(out), Some(v)) if !out.contains(&v) => r.problem(
                format!("{cmd} on PATH is not the pinned version {v}"),
                install.clone(),
            ),
            (Some(_), Some(v)) => r.ok(format!("{cmd} {v} (the pinned version)")),
            (Some(_), None) => r.ok(format!("{cmd} is installed")),
        }
    }
    let python = "import sys, tomllib; print(sys.version.split()[0])";
    match version(&["python3", "-c", python], dir) {
        Some(v) => r.ok(format!("python3 {v} (for the review tools)")),
        None => r.problem(
            "python3 3.11 or newer is not installed",
            "install it: the review tools and the agent hooks need it",
        ),
    }
    let Some(cfg) = l.map(|l| &l.cfg) else { return };
    if cfg.coverage.is_some() && !is_c && run(&["cargo", "llvm-cov", "--version"], dir).is_none() {
        r.problem(
            "cargo-llvm-cov is not installed; the coverage gate needs it",
            "cargo install --locked cargo-llvm-cov",
        );
    }
    let tested = cfg.mutate.tested.as_ref();
    if tested.is_some_and(|t| t.tool == "cargo-mutants")
        && run(&["cargo", "mutants", "--version"], dir).is_none()
    {
        r.problem(
            "cargo-mutants is not installed; the mutate-tested gate needs it",
            "cargo install --locked cargo-mutants",
        );
    }
}

/// Quint with what it runs: node for itself, java for TLC, and Veil.
fn design_tools(r: &mut Report, dir: &Path, l: Option<&Loaded>) {
    let install = match l {
        Some(_) => format!("run `{} --design`", crate::find::setup_command(dir)),
        None => "start or name a project, then run `open-pdd setup --design` there".to_string(),
    };
    for (cmd, flag, fix) in [
        ("node", "--version", "install node 18 or newer, with npm"),
        ("java", "-version", "install java 17 or newer"),
    ] {
        match version(&[cmd, flag], dir) {
            Some(v) => r.ok(if v.starts_with(cmd) || cmd == "java" {
                v
            } else {
                format!("{cmd} {v}")
            }),
            None => r.problem(format!("{cmd} is not installed; Quint needs it"), fix),
        }
    }
    let pin = holder(dir, starter::QUINT.pin)
        .and_then(|d| std::fs::read_to_string(d.join(starter::QUINT.pin)).ok())
        .and_then(|t| pinned(&t, "QUINT_VERSION"));
    if pin.is_none() {
        r.problem(
            format!(
                "{} is missing, so Quint's version is not fixed",
                starter::QUINT.pin
            ),
            install.clone(),
        );
    }
    match (version(&["quint", "--version"], dir), pin) {
        (None, _) => {
            r.problem("quint is not installed or does not start", install);
            return;
        }
        (Some(got), Some(want)) if got != want => r.problem(
            format!("quint on PATH is {got}, not the pinned version {want}"),
            install.clone(),
        ),
        (Some(got), Some(_)) => r.ok(format!("quint {got} (the pinned version)")),
        (Some(got), None) => r.ok(format!("quint {got}")),
    }
    if run(&["quint", "veil", "status"], dir).is_some() {
        r.ok("Veil is installed (proofs of designs, in Lean)");
    } else {
        let what = "Veil is not installed; it proves designs for every size";
        let needed = l
            .and_then(|l| l.cfg.design.as_ref())
            .is_none_or(|d| d.checks.iter().any(|c| c.method == "veil"));
        if needed {
            r.problem(what, install);
        } else {
            r.note(what, install);
        }
    }
}

fn project(r: &mut Report, l: &Loaded) {
    let cfg = &l.cfg;
    r.ok(format!("{CONFIG_FILE} reads: {}", cfg.project.name));
    let mut missing: Vec<&str> = cfg
        .sources
        .spec
        .iter()
        .chain(&cfg.sources.core)
        .chain([&cfg.requirements.file, &cfg.register.file])
        .chain(&cfg.lock.files)
        .map(String::as_str)
        .chain(cfg.design.iter().flat_map(|d| d.files()))
        .filter(|f| !l.resolve(f).is_file())
        .collect();
    missing.sort();
    missing.dedup();
    for f in missing {
        r.problem(
            format!("{f} is named in {CONFIG_FILE} but is not there"),
            "add the file or correct its path",
        );
    }
    if cfg.sources.core.is_empty() {
        r.note(
            "no core files yet: there is nothing to prove",
            "name them in [sources] core, or begin again with `open-pdd init --starter`",
        );
    }
    if !l.resolve(&cfg.lock.file).is_file() {
        r.note(
            format!("no {} yet: nothing is approved", cfg.lock.file),
            "expected until a person approves the spec; `open-pdd explain spec-lock` says more",
        );
    }
    if cfg.backend.language == "rust" && cfg.backend.prover == "verus" {
        vstd(r, l);
    }
    // git runs in the crate, so the path is relative to it, not to where
    // open-pdd was started.
    let probe = Path::new(&cfg.results.dir).join("verify.json");
    let cmd = ["git", "check-ignore", "-q", &probe.display().to_string()].map(String::from);
    if run_command(&cmd, &l.dir).is_ok_and(|o| o.code == Some(1)) {
        r.note(
            format!("git does not ignore {}", cfg.results.dir),
            format!(
                "add `{}/` to .gitignore: results belong to a run, not to a commit",
                cfg.results.dir
            ),
        );
    }
}

/// `vstd` must be the release that goes with the pinned Verus.
fn vstd(r: &mut Report, l: &Loaded) {
    let ours = pinned(
        include_str!("../../../toolchain/verus.env"),
        "VERUS_RELEASE",
    );
    let pin = holder(&l.dir, "toolchain/verus.env")
        .and_then(|d| std::fs::read_to_string(d.join("toolchain/verus.env")).ok())
        .and_then(|t| pinned(&t, "VERUS_RELEASE"));
    let re =
        regex::Regex::new(r#"(?m)^\s*vstd\s*=\s*(?:"([^"]+)"|\{[^}]*version\s*=\s*"([^"]+)")"#)
            .expect("valid pattern");
    let found = [l.resolve("Cargo.toml"), l.workspace().join("Cargo.toml")]
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .find_map(|t| {
            let c = re.captures(&t)?;
            Some(c.get(1).or(c.get(2))?.as_str().to_string())
        });
    let want = format!("={}", starter::VSTD_VERSION);
    match found {
        None => r.problem(
            "Cargo.toml has no vstd version",
            format!("add `vstd = \"{want}\"` to [dependencies]"),
        ),
        Some(v) if pin != ours => r.note(
            format!("vstd {v:?} with a Verus release this tool does not know"),
            "check they were released together",
        ),
        Some(v) if v != want => r.problem(
            format!("vstd is {v:?}, which does not match the pinned Verus release"),
            format!("use `vstd = \"{want}\"`"),
        ),
        Some(v) => r.ok(format!("vstd {v:?} matches the pinned Verus")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_pin() {
        assert_eq!(pinned("# X=1\nX=2\n", "X").as_deref(), Some("2"));
        assert_eq!(pinned("X=\n", "X"), None);
    }

    #[test]
    fn a_problem_is_not_healthy() {
        let mut r = Report::default();
        r.note("n", "");
        assert!(r.healthy());
        r.problem("p", "do this");
        assert!(!r.healthy());
        assert!(r.text().contains("PROBLEM p\n          -> do this"));
    }
}
