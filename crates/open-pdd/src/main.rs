//! `open-pdd`: verification gates, spec lock and receipts for proof-driven
//! development with Verus. The interface is documented in docs/cli.md.

use open_pdd::config::Loaded;
use open_pdd::gates::{self, ALL_GATES, STATIC_GATES};
use open_pdd::project::Project;
use open_pdd::receipt;
use open_pdd::report::GateResult;
use serde_json::json;
use std::process::ExitCode;

const USAGE: &str = "\
open-pdd: verification gates, spec lock and receipts for proof-driven development

Usage:
  open-pdd [--config <path>] check [--gate <name>]... [--all] [--baseline <git-ref>] [--json]
  open-pdd [--config <path>] lock
  open-pdd [--config <dir>] init --name <text> --package <name> [--profile <profile>]
                                [--assurance-level <AL>] [--prover <prover>] [--starter] [--ci]
  open-pdd [--config <dir>] init --ci [--prover <prover>]
  open-pdd [--config <path>] doctor [--prover <prover>]
  open-pdd profiles
  open-pdd [--config <path>] cite --req <ID> --kind <diff-run|analysis-run|proof-import>
                                --id <record id> --path <record file> --producer <tool>
  open-pdd qualify [--out <report.md>] [--json <report.json>]
  open-pdd [--config <path>] receipt [--check] [--with-results] [--out <path>] [--json <path>]
  open-pdd --version | --help

New here? `open-pdd init --starter` writes a small working project to change
into yours, and `open-pdd doctor` says what is missing on this machine.
--ci writes a GitHub Actions workflow that runs every gate.

Profiles: the compliance standard a project follows, chosen at init and
          written to open-pdd.toml. `open-pdd profiles` lists them; the
          default is generic (no domain standard).

Gates: spec-lock, trace, escape-hatch, contract, evidence (static, the default set),
       verify, test, coverage, mutate, mutate-tested (run tools; included by --all).

Exit codes: 0 pass, 1 a gate failed or the receipt is stale, 2 usage or config error.
See docs/cli.md for the configuration file and JSON output.";

struct Args {
    config: Option<String>,
    command: String,
    gates: Vec<String>,
    all: bool,
    baseline: Option<String>,
    json: bool,
    check: bool,
    with_results: bool,
    out: Option<String>,
    json_out: Option<String>,
    name: Option<String>,
    package: Option<String>,
    profile: Option<String>,
    assurance_level: Option<String>,
    prover: Option<String>,
    starter: bool,
    ci: bool,
    req: Option<String>,
    kind: Option<String>,
    id: Option<String>,
    path: Option<String>,
    producer: Option<String>,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut it = std::env::args().skip(1);
    let mut a = Args {
        config: None,
        command: String::new(),
        gates: vec![],
        all: false,
        baseline: None,
        json: false,
        check: false,
        with_results: false,
        out: None,
        json_out: None,
        name: None,
        package: None,
        profile: None,
        assurance_level: None,
        prover: None,
        starter: false,
        ci: false,
        req: None,
        kind: None,
        id: None,
        path: None,
        producer: None,
    };
    let value = |it: &mut dyn Iterator<Item = String>, flag: &str| {
        it.next().ok_or_else(|| format!("{flag} needs a value"))
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("open-pdd {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--config" | "-c" => a.config = Some(value(&mut it, &arg)?),
            "--gate" => a.gates.push(value(&mut it, &arg)?),
            "--all" => a.all = true,
            "--baseline" => a.baseline = Some(value(&mut it, &arg)?),
            "--json" if a.command == "receipt" || a.command == "qualify" => {
                a.json_out = Some(value(&mut it, &arg)?)
            }
            "--json" => a.json = true,
            "--check" => a.check = true,
            "--with-results" => a.with_results = true,
            "--out" => a.out = Some(value(&mut it, &arg)?),
            "--name" => a.name = Some(value(&mut it, &arg)?),
            "--package" => a.package = Some(value(&mut it, &arg)?),
            "--profile" => a.profile = Some(value(&mut it, &arg)?),
            "--assurance-level" => a.assurance_level = Some(value(&mut it, &arg)?),
            "--prover" => a.prover = Some(value(&mut it, &arg)?),
            "--starter" => a.starter = true,
            "--ci" => a.ci = true,
            "--req" => a.req = Some(value(&mut it, &arg)?),
            "--kind" => a.kind = Some(value(&mut it, &arg)?),
            "--id" => a.id = Some(value(&mut it, &arg)?),
            "--path" => a.path = Some(value(&mut it, &arg)?),
            "--producer" => a.producer = Some(value(&mut it, &arg)?),
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s if a.command.is_empty() => a.command = s.to_string(),
            s => return Err(format!("unexpected argument {s}")),
        }
    }
    if a.command.is_empty() {
        return Err("no command given".into());
    }
    let allowed: &[&str] = match a.command.as_str() {
        "check" => &["gates", "all", "baseline", "json"],
        "lock" => &[],
        "receipt" => &["check", "with_results", "out", "json_out"],
        "init" => &[
            "name",
            "package",
            "profile",
            "assurance_level",
            "prover",
            "starter",
            "ci",
        ],
        "doctor" => &["prover"],
        "profiles" => &[],
        "cite" => &["req", "kind", "id", "path", "producer"],
        "qualify" => &["out", "json_out"],
        c => return Err(format!("unknown command {c}")),
    };
    let used = [
        ("gates", !a.gates.is_empty()),
        ("all", a.all),
        ("baseline", a.baseline.is_some()),
        ("json", a.json),
        ("check", a.check),
        ("with_results", a.with_results),
        ("out", a.out.is_some()),
        ("json_out", a.json_out.is_some()),
        ("name", a.name.is_some()),
        ("package", a.package.is_some()),
        ("profile", a.profile.is_some()),
        ("assurance_level", a.assurance_level.is_some()),
        ("prover", a.prover.is_some()),
        ("starter", a.starter),
        ("ci", a.ci),
        ("req", a.req.is_some()),
        ("kind", a.kind.is_some()),
        ("id", a.id.is_some()),
        ("path", a.path.is_some()),
        ("producer", a.producer.is_some()),
    ];
    for (name, set) in used {
        if set && !allowed.contains(&name) {
            return Err(format!(
                "option --{} does not apply to {}",
                name.replace('_', "-"),
                a.command
            ));
        }
    }
    for g in &a.gates {
        if !ALL_GATES.contains(&g.as_str()) {
            return Err(format!(
                "unknown gate {g}; gates are {}",
                ALL_GATES.join(", ")
            ));
        }
    }
    Ok(Some(a))
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("open-pdd: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("open-pdd: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(a: Args) -> Result<bool, String> {
    match a.command.as_str() {
        "profiles" => {
            print!("{}", open_pdd::init::profiles_text());
            return Ok(true);
        }
        "qualify" => return qualify_cmd(&a),
        "init" => {
            let dir = std::path::PathBuf::from(a.config.as_deref().unwrap_or("."));
            let o = open_pdd::init::InitOptions {
                name: a.name.clone().unwrap_or_default(),
                package: a.package.clone().unwrap_or_default(),
                profile: a
                    .profile
                    .clone()
                    .unwrap_or_else(|| open_pdd::config::DEFAULT_PROFILE.into()),
                assurance_level: a.assurance_level.clone(),
                prover: a.prover.clone().unwrap_or_else(|| "verus".into()),
                workspace: None,
            };
            let existing = Loaded::load(a.config.as_deref()).ok();
            let only_ci = a.ci && a.name.is_none() && a.package.is_none() && !a.starter;
            if !only_ci {
                let wrote = if a.starter {
                    open_pdd::starter::write(&dir, &o)?
                } else {
                    open_pdd::init::init(&dir, &o)?
                };
                for w in wrote {
                    println!("open-pdd init: wrote {w}");
                }
            }
            if a.ci {
                let prover = match &existing {
                    Some(l) if a.prover.is_none() => l.cfg.backend.prover.clone(),
                    _ => o.prover.clone(),
                };
                for w in open_pdd::starter::write_ci(&dir, &prover)? {
                    println!("open-pdd init: wrote {w}");
                }
                println!("open-pdd init: set OPEN_PDD_REV in the workflow to a commit before you rely on its result");
            }
            if only_ci {
                return Ok(true);
            }
            println!(
                "open-pdd init: standards profile {}{}",
                o.profile,
                if a.profile.is_none() {
                    " (the default; pass --profile to choose another, `open-pdd profiles` lists them)"
                } else {
                    ""
                }
            );
            let at = a
                .config
                .as_deref()
                .map_or(String::new(), |c| format!("--config {c} "));
            println!("\nNext:");
            if a.starter {
                println!("  open-pdd {at}doctor        what is missing on this machine");
                println!("  open-pdd {at}check --all   every gate; only spec-lock should fail");
                println!("  open-pdd {at}receipt       writes receipt.md; commit it, and again after each change");
                println!(
                    "  Then change intent.md and the spec into yours. spec-lock passes once you"
                );
                println!("  have read the locked files and run, as approver, open-pdd {at}lock");
            } else {
                println!(
                    "  Write the requirements in intent.md, then the spec and code, and name the"
                );
                println!("  files in open-pdd.toml. To begin from a working project instead, use --starter.");
            }
            return Ok(true);
        }
        "doctor" => {
            let r = open_pdd::doctor::check(a.config.as_deref(), a.prover.as_deref());
            print!("open-pdd doctor:\n{}", r.text());
            return Ok(r.healthy());
        }
        _ => {}
    }
    let loaded = Loaded::load(a.config.as_deref())?;
    match a.command.as_str() {
        "lock" => {
            println!("open-pdd lock: {}", spec_lock::write(&loaded)?);
            Ok(true)
        }
        "check" => check(loaded, &a),
        "cite" => cite_cmd(&loaded, &a),
        "receipt" => receipt_cmd(loaded, &a),
        _ => unreachable!(),
    }
}

use open_pdd::gates::spec_lock;

fn check(loaded: Loaded, a: &Args) -> Result<bool, String> {
    let selected: Vec<&str> = if a.all {
        ALL_GATES.to_vec()
    } else if a.gates.is_empty() {
        STATIC_GATES.to_vec()
    } else {
        ALL_GATES
            .iter()
            .copied()
            .filter(|g| a.gates.iter().any(|s| s == g))
            .collect()
    };
    if a.baseline.is_some() && !selected.contains(&"spec-lock") {
        return Err("--baseline applies only to the spec-lock gate, which is not selected".into());
    }
    let src = &loaded.cfg.sources;
    if src.spec.is_empty() && src.core.is_empty() && !loaded.resolve(&src.src).exists() {
        eprintln!("open-pdd check: nothing to check yet. This project has no spec and no code.");
        eprintln!("Write the requirements in {}, then the spec and code, and name them under [sources] in open-pdd.toml.", loaded.cfg.requirements.file);
        return Ok(false);
    }
    let project = Project::load(loaded)?;
    let mut results: Vec<GateResult> = Vec::new();
    for g in selected {
        let r =
            gates::run_one(g, &project, a.baseline.as_deref()).expect("selected gates are known");
        save_result(&project.loaded, &r);
        results.push(r);
    }
    let pass = open_pdd::report::passed(&results);
    let name = &project.loaded.cfg.project.name;
    if a.json {
        let out = json!({
            "tool": "open-pdd",
            "version": env!("CARGO_PKG_VERSION"),
            "project": name,
            "status": if pass { "pass" } else { "fail" },
            "gates": results,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    } else {
        open_pdd::report::print_text(name, &results);
    }
    Ok(pass)
}

/// Print an `[[evidence]]` entry for a record, with its SHA-256 computed,
/// for a person to review and add to open-pdd.toml (a locked file: the
/// command never writes it).
fn cite_cmd(loaded: &Loaded, a: &Args) -> Result<bool, String> {
    let need = |v: &Option<String>, f: &str| {
        v.clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("cite needs --{f}"))
    };
    let (req, kind, id, path, producer) = (
        need(&a.req, "req")?,
        need(&a.kind, "kind")?,
        need(&a.id, "id")?,
        need(&a.path, "path")?,
        need(&a.producer, "producer")?,
    );
    if !open_pdd::config::EVIDENCE_KINDS.contains(&kind.as_str()) {
        return Err(format!(
            "--kind {kind:?} is not one of {}",
            open_pdd::config::EVIDENCE_KINDS.join(", ")
        ));
    }
    let abs = loaded.resolve(&path);
    let sha = gates::evidence::sha256_file(&abs)?;
    let q = |s: &str| toml_string(s);
    println!(
        "[[evidence]]\nreq = {}\nkind = {}\nid = {}\npath = {}\nsha256 = {}\nproducer = {}",
        q(&req),
        q(&kind),
        q(&id),
        q(&path),
        q(&sha),
        q(&producer)
    );
    Ok(true)
}

fn toml_string(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                o.push_str(&format!("\\u{:04X}", c as u32))
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn qualify_cmd(a: &Args) -> Result<bool, String> {
    let report = open_pdd::qualify::run()?;
    let md = open_pdd::qualify::markdown(&report);
    if let Some(j) = &a.json_out {
        std::fs::write(
            j,
            serde_json::to_string_pretty(&report).unwrap_or_default() + "\n",
        )
        .map_err(|e| format!("cannot write {j}: {e}"))?;
    }
    match &a.out {
        Some(o) => {
            std::fs::write(o, &md).map_err(|e| format!("cannot write {o}: {e}"))?;
            println!("open-pdd qualify: wrote {o}");
        }
        None => print!("{md}"),
    }
    println!(
        "open-pdd qualify: {} of {} known-answer cases gave the expected result",
        report.passed, report.total
    );
    Ok(report.passed == report.total)
}

fn save_result(l: &Loaded, r: &GateResult) {
    let dir = l.results_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(
            dir.join(format!("{}.json", r.gate)),
            serde_json::to_string_pretty(r).unwrap_or_default() + "\n",
        );
    }
}

fn receipt_cmd(loaded: Loaded, a: &Args) -> Result<bool, String> {
    let project = Project::load(loaded)?;
    let r = receipt::build(&project, a.with_results);
    let md = receipt::markdown(&r, &project);
    let target = project
        .loaded
        .resolve(a.out.as_deref().unwrap_or(&project.loaded.cfg.receipt.file));
    if let Some(j) = &a.json_out {
        let p = project.loaded.resolve(j);
        std::fs::write(
            &p,
            serde_json::to_string_pretty(&r).unwrap_or_default() + "\n",
        )
        .map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    }
    if a.check {
        let current = std::fs::read_to_string(&target).unwrap_or_default();
        if current == md {
            println!("open-pdd receipt: {} is up to date", target.display());
            return Ok(true);
        }
        println!(
            "open-pdd receipt: {} is out of date or was edited by hand. Run `open-pdd receipt` and commit the result.",
            target.display()
        );
        for (n, (old, new)) in current.lines().zip(md.lines()).enumerate() {
            if old != new {
                println!(
                    "  first difference at line {}:\n  - {old}\n  + {new}",
                    n + 1
                );
                break;
            }
        }
        return Ok(false);
    }
    std::fs::write(&target, &md).map_err(|e| format!("cannot write {}: {e}", target.display()))?;
    println!("open-pdd receipt: wrote {}", target.display());
    Ok(true)
}
