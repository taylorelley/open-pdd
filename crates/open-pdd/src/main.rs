//! `open-pdd`: verification gates, spec lock and receipts for proof-driven
//! development with Verus. The interface is documented in docs/cli.md.

use open_pdd::config::Loaded;
use open_pdd::gates::{self, ALL_GATES, STATIC_GATES};
use open_pdd::project::Project;
use open_pdd::receipt;
use open_pdd::report::{GateResult, Status, Style};
use open_pdd::{embed, find};
use serde_json::json;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

mod cli;

struct Args {
    config: Option<String>,
    command: String,
    /// What follows the command and is not an option.
    args: Vec<String>,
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
    workspace: bool,
    mode: Option<String>,
    req: Option<String>,
    kind: Option<String>,
    id: Option<String>,
    path: Option<String>,
    producer: Option<String>,
}

fn parse_args() -> Result<Option<Args>, String> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let style = Style::for_stdout();
    let help = words.first().is_some_and(|w| w == "help");
    if help || words.iter().any(|w| w == "-h" || w == "--help") {
        let mut named = words.iter().filter(|w| !w.starts_with('-') && *w != "help");
        match named.clone().find_map(|w| cli::command(w)) {
            Some(c) => print!("{}", cli::command_help(c, style)),
            None => {
                if let (true, Some(w)) = (help, named.next()) {
                    return Err(unknown_command(w));
                }
                print!("{}", cli::overview(style));
            }
        }
        return Ok(None);
    }
    let mut it = words.into_iter();
    let mut a = Args {
        config: None,
        command: String::new(),
        args: vec![],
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
        workspace: false,
        mode: None,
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
            "--mode" => a.mode = Some(value(&mut it, &arg)?),
            "--profile" => a.profile = Some(value(&mut it, &arg)?),
            "--assurance-level" => a.assurance_level = Some(value(&mut it, &arg)?),
            "--prover" => a.prover = Some(value(&mut it, &arg)?),
            "--starter" => a.starter = true,
            "--ci" => a.ci = true,
            "--workspace" => a.workspace = true,
            "--req" => a.req = Some(value(&mut it, &arg)?),
            "--kind" => a.kind = Some(value(&mut it, &arg)?),
            "--id" => a.id = Some(value(&mut it, &arg)?),
            "--path" => a.path = Some(value(&mut it, &arg)?),
            "--producer" => a.producer = Some(value(&mut it, &arg)?),
            s if s.starts_with('-') => {
                let known: Vec<&str> = match cli::command(&a.command) {
                    Some(c) => c.flags.iter().map(|f| f.name).collect(),
                    None => vec!["--config", "--help", "--version"],
                };
                return Err(cli::unknown("option", s, known, &see(&a.command)));
            }
            s if a.command.is_empty() => {
                if cli::command(s).is_none() {
                    return Err(unknown_command(s));
                }
                a.command = s.to_string();
            }
            s => a.args.push(s.to_string()),
        }
    }
    let Some(command) = cli::command(&a.command) else {
        print!("{}", cli::overview(style));
        return Err("name a command".into());
    };
    if a.args.len() > command.max_args {
        return Err(format!(
            "unexpected argument {}. {}",
            a.args[command.max_args],
            see(&a.command)
        ));
    }
    if command.args == cli::DIR {
        if let Some(dir) = a.args.pop() {
            if a.config.is_some() {
                return Err(format!(
                    "give the project once: --config or {dir}, not both"
                ));
            }
            a.config = Some(dir);
        }
    }
    if a.workspace && a.config.is_some() {
        return Err("--workspace checks every project, so it takes no directory".into());
    }
    let used = [
        ("gate", !a.gates.is_empty()),
        ("all", a.all),
        ("baseline", a.baseline.is_some()),
        ("json", a.json),
        ("check", a.check),
        ("with_results", a.with_results),
        ("out", a.out.is_some()),
        ("json", a.json_out.is_some()),
        ("name", a.name.is_some()),
        ("package", a.package.is_some()),
        ("mode", a.mode.is_some()),
        ("profile", a.profile.is_some()),
        ("assurance_level", a.assurance_level.is_some()),
        ("prover", a.prover.is_some()),
        ("starter", a.starter),
        ("ci", a.ci),
        ("workspace", a.workspace),
        ("req", a.req.is_some()),
        ("kind", a.kind.is_some()),
        ("id", a.id.is_some()),
        ("path", a.path.is_some()),
        ("producer", a.producer.is_some()),
    ];
    for (name, set) in used {
        let flag = format!("--{}", name.replace('_', "-"));
        if set && !command.flags.iter().any(|f| f.name == flag) {
            return Err(format!(
                "option {flag} does not apply to {}. {}",
                a.command,
                see(&a.command)
            ));
        }
    }
    for g in &a.gates {
        if !ALL_GATES.contains(&g.as_str()) {
            return Err(unknown_gate(g));
        }
    }
    Ok(Some(a))
}

fn see(command: &str) -> String {
    if command.is_empty() {
        "Run `open-pdd --help` for the list.".into()
    } else {
        format!("Run `open-pdd {command} --help` for its options.")
    }
}

fn unknown_command(word: &str) -> String {
    cli::unknown(
        "command",
        word,
        cli::COMMANDS.iter().map(|c| c.name),
        &see(""),
    )
}

fn unknown_gate(word: &str) -> String {
    let all = format!("The gates are {}.", ALL_GATES.join(", "));
    cli::unknown("gate", word, ALL_GATES.iter().copied(), &all)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("open-pdd: {e}");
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
        "completions" => {
            print!("{}", cli::completions(a.args.first().map_or("", |s| s))?);
            return Ok(true);
        }
        "explain" => return explain_cmd(&a),
        "init" => {
            let dir = std::path::PathBuf::from(a.config.as_deref().unwrap_or("."));
            let only_ci = a.ci
                && a.name.is_none()
                && a.package.is_none()
                && a.profile.is_none()
                && !a.starter;
            let (name, package) = if only_ci {
                (String::new(), String::new())
            } else {
                open_pdd::init::names(&dir, a.name.as_deref(), a.package.as_deref())?
            };
            let o = open_pdd::init::InitOptions {
                name,
                package,
                profile: a
                    .profile
                    .clone()
                    .unwrap_or_else(|| open_pdd::config::DEFAULT_PROFILE.into()),
                assurance_level: a.assurance_level.clone(),
                prover: a.prover.clone().unwrap_or_else(|| "verus".into()),
                workspace: None,
            };
            let existing = Loaded::load(a.config.as_deref()).ok();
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
                .map_or(String::new(), |c| format!(" {c}"));
            println!("\nNext:");
            if a.starter {
                println!("  open-pdd setup{at}         install the prover");
                println!(
                    "  open-pdd check{at} --all   every gate; spec-lock waits for your approval"
                );
                println!("  open-pdd receipt{at}       writes receipt.md; commit it, and again after each change");
                println!("  open-pdd status{at}        where you are, and what to do next");
                println!(
                    "  Then change intent.md and the spec into yours, and read and approve them:"
                );
                println!("  open-pdd review{at}");
            } else {
                println!(
                    "  Write the requirements in intent.md, then the spec and code, and name the"
                );
                println!("  files in open-pdd.toml. To begin from a working project instead, use --starter.");
            }
            return Ok(true);
        }
        "doctor" => {
            // Without a project, or with several, doctor looks at the machine.
            let config = match (&a.config, find::project(Path::new("."))) {
                (Some(c), _) => Some(c.clone()),
                (None, Ok(d)) => Some(d.to_string_lossy().into_owned()),
                (None, Err(_)) => None,
            };
            find::use_installed_tools(Path::new(config.as_deref().unwrap_or(".")));
            let r = open_pdd::doctor::check(config.as_deref(), a.prover.as_deref());
            print!("open-pdd doctor:\n{}", r.text());
            return Ok(r.healthy());
        }
        "status" => return status_cmd(&a),
        "agents" => return agents_cmd(&a),
        "check" if a.workspace => return check_workspace(&a),
        _ => {}
    }
    let dir = match &a.config {
        Some(c) => c.clone(),
        None => {
            let d = find::project(Path::new("."))?;
            if d != Path::new(".") {
                eprintln!("open-pdd: using {}", find::tidy(&d));
            }
            d.to_string_lossy().into_owned()
        }
    };
    let loaded = Loaded::load(Some(&dir))?;
    match a.command.as_str() {
        "lock" => {
            println!("open-pdd lock: {}", spec_lock::write(&loaded)?);
            if spec_lock::needs_review_records(&loaded) {
                println!("note: this records the files' hashes, not who approved them. This project has the");
                println!("      agent tools, so its approvals check also needs a review: type /pdd-approve.");
            }
            Ok(true)
        }
        "check" => check(loaded, &a),
        "setup" => setup_cmd(&loaded, &a),
        "review" => Ok(embed::Tools::unpack()?
            .python("agents/tools/pdd_review.py", &[config_dir(&dir)?])?
            .success()),
        "cite" => cite_cmd(&loaded, &a),
        "receipt" => receipt_cmd(loaded, &a),
        _ => unreachable!(),
    }
}

use open_pdd::gates::spec_lock;

/// Run the selected gates on one project. None: it has nothing to check yet.
fn run_gates(loaded: Loaded, a: &Args) -> Result<Option<(String, Vec<GateResult>)>, String> {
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
        eprintln!(
            "open-pdd check: nothing to check yet. {} has no spec and no code.",
            loaded.cfg.project.name
        );
        eprintln!("Write the requirements in {}, then the spec and code, and name them under [sources] in open-pdd.toml.", loaded.cfg.requirements.file);
        return Ok(None);
    }
    find::use_installed_tools(&loaded.dir);
    let project = Project::load(loaded)?;
    let mut results: Vec<GateResult> = Vec::new();
    for g in selected {
        let r = with_progress(g, || {
            gates::run_one(g, &project, a.baseline.as_deref()).expect("selected gates are known")
        });
        save_result(&project.loaded, &r);
        results.push(r);
    }
    Ok(Some((project.loaded.cfg.project.name.clone(), results)))
}

fn report_json(name: &str, results: &[GateResult]) -> serde_json::Value {
    json!({
        "tool": "open-pdd",
        "version": env!("CARGO_PKG_VERSION"),
        "project": name,
        "status": if open_pdd::report::passed(results) { "pass" } else { "fail" },
        "gates": results,
    })
}

fn check(loaded: Loaded, a: &Args) -> Result<bool, String> {
    let Some((name, results)) = run_gates(loaded, a)? else {
        return Ok(false);
    };
    if a.json {
        let out = report_json(&name, &results);
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    } else {
        open_pdd::report::print_text(&name, &results, Style::for_stdout());
    }
    Ok(open_pdd::report::passed(&results))
}

/// `check --workspace`: every project in the repository. A project that
/// cannot be read fails the run, and the others are still checked.
fn check_workspace(a: &Args) -> Result<bool, String> {
    let root = find::repository(Path::new(".")).unwrap_or_else(|| ".".into());
    let find::Found {
        projects: dirs,
        unread,
    } = find::projects_below(&root);
    if dirs.is_empty() && unread.is_empty() {
        return Err("no open-pdd.toml in this repository".into());
    }
    let style = Style::for_stdout();
    let (mut all_pass, mut reports, mut lines) = (true, Vec::new(), Vec::new());
    for dir in &dirs {
        let path = find::tidy(dir);
        let done = Loaded::load(Some(&dir.to_string_lossy())).and_then(|l| run_gates(l, a));
        let (pass, report, verdict) = match done {
            Ok(Some((name, results))) => {
                if !a.json {
                    open_pdd::report::print_text(&name, &results, style);
                    println!();
                }
                let pass = open_pdd::report::passed(&results);
                let failed = results.iter().filter(|r| r.status == Status::Fail);
                let (waiting, broken): (Vec<_>, Vec<_>) = failed.partition(|r| r.awaiting_approval);
                let names = |v: &[&GateResult]| {
                    let v: Vec<&str> = v.iter().map(|r| r.gate.as_str()).collect();
                    v.join(", ")
                };
                let verdict = if pass {
                    style.good("PASS")
                } else if broken.is_empty() && !waiting.is_empty() {
                    format!("{}  {}", style.warn("WAIT"), names(&waiting))
                } else {
                    format!("{}  {}", style.bad("FAIL"), names(&broken))
                };
                (pass, report_json(&name, &results), verdict)
            }
            Ok(None) => (
                false,
                json!({"status": "fail", "error": "nothing to check yet"}),
                format!("{}  nothing to check yet", style.bad("FAIL")),
            ),
            Err(e) => {
                let verdict = format!("{}  {e}", style.bad("FAIL"));
                (false, json!({"status": "fail", "error": e}), verdict)
            }
        };
        all_pass &= pass;
        let mut report = report;
        report["path"] = json!(path);
        reports.push(report);
        lines.push(format!("  {path:<36} {verdict}"));
    }
    // A project there would go unchecked, so this is not a pass.
    for (dir, why) in &unread {
        all_pass = false;
        let path = find::tidy(dir);
        let e = format!("cannot look for projects here: {why}");
        lines.push(format!("  {path:<36} {}  {e}", style.bad("FAIL")));
        reports.push(json!({"path": path, "status": "fail", "error": e}));
    }
    if a.json {
        let out = json!({
            "tool": "open-pdd",
            "version": env!("CARGO_PKG_VERSION"),
            "status": if all_pass { "pass" } else { "fail" },
            "projects": reports,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    } else {
        println!("{} projects:\n{}", dirs.len(), lines.join("\n"));
    }
    Ok(all_pass)
}

/// `status`: the review tools' own view, so that the command line, the
/// panels and the agents all say the same.
fn status_cmd(a: &Args) -> Result<bool, String> {
    let mut args = vec!["status".to_string()];
    match &a.config {
        Some(c) => args.push(config_dir(c)?),
        None => {
            if let Some(d) = find::project_at_or_above(Path::new(".")) {
                args.push(d.to_string_lossy().into_owned());
            }
        }
    }
    if a.json {
        args.push("--json".into());
    } else if a.all {
        args.push("--all".into());
    }
    Ok(embed::Tools::unpack()?
        .python("agents/tools/pdd_panel.py", &args)?
        .success())
}

/// `agents`: the installer, for one project. Its `--global` mode points at a
/// clone that stays, so it is only in the clone's own script.
fn agents_cmd(a: &Args) -> Result<bool, String> {
    let act = a.args.first().map_or("", |s| s.as_str());
    if !["install", "check"].contains(&act) {
        return Err("say `open-pdd agents install` or `open-pdd agents check`".into());
    }
    let dir = match (a.args.get(1), &a.config) {
        (Some(d), None) => d.into(),
        (None, Some(c)) => c.into(),
        (Some(_), Some(_)) => return Err("give the project once".into()),
        (None, None) => find::repository(Path::new(".")).unwrap_or_else(|| ".".into()),
    };
    if !dir.is_dir() {
        return Err(format!("{} is not a directory", dir.display()));
    }
    if dir.join("agents/workflow/steps").is_dir() && dir.join("scripts/pdd_agents.py").is_file() {
        return Err(
            "this is the open-pdd repository: use `python3 scripts/pdd_agents.py install .`".into(),
        );
    }
    let mut args = vec![act.to_string(), dir.to_string_lossy().into_owned()];
    if let Some(m) = &a.mode {
        args.extend(["--mode".into(), m.clone()]);
    }
    Ok(embed::Tools::unpack()?
        .python("scripts/pdd_agents.py", &args)?
        .success())
}

/// The directory of the project that `--config` names.
fn config_dir(config: &str) -> Result<String, String> {
    let p = Path::new(config);
    let dir = if p.is_file() {
        match p.parent() {
            Some(d) if !d.as_os_str().is_empty() => d,
            _ => Path::new("."),
        }
    } else {
        p
    };
    if !dir.is_dir() {
        return Err(format!("{config} is not a directory"));
    }
    Ok(dir.to_string_lossy().into_owned())
}

/// `setup`: run the setup script of the project's prover.
fn setup_cmd(loaded: &Loaded, a: &Args) -> Result<bool, String> {
    let prover = a.prover.as_deref().unwrap_or(&loaded.cfg.backend.prover);
    open_pdd::init::language_of(prover)?;
    let (script, wrote) = open_pdd::starter::setup_script(&loaded.dir, prover)?;
    for w in wrote {
        println!("open-pdd setup: wrote {w}");
    }
    println!("open-pdd setup: running {}", script.display());
    let ok = std::process::Command::new("bash")
        .arg(&script)
        .status()
        .map_err(|e| format!("could not run bash: {e}"))?
        .success();
    if !ok {
        return Err("setup did not finish; see the messages above".into());
    }
    find::use_installed_tools(&loaded.dir);
    let dir = loaded.dir.to_string_lossy();
    let r = open_pdd::doctor::check(Some(&dir), Some(prover));
    print!("\nopen-pdd doctor:\n{}", r.text());
    Ok(r.healthy())
}

/// Run a gate that starts other tools with a line on stderr saying how long
/// it has been running. Only on a terminal, and gone when the gate ends.
fn with_progress<T>(gate: &str, run: impl FnOnce() -> T) -> T {
    if STATIC_GATES.contains(&gate) || !std::io::stderr().is_terminal() {
        return run();
    }
    let (done, wait) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|s| {
        s.spawn(move || {
            let start = std::time::Instant::now();
            let second = std::time::Duration::from_secs(1);
            loop {
                eprint!("\r  running {gate} ({} s)", start.elapsed().as_secs());
                // Anything but a timeout means the gate has ended.
                if wait.recv_timeout(second) != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    eprint!("\r\x1b[2K");
                    return;
                }
            }
        });
        // Dropped when the gate returns or panics, so the thread always ends.
        let _done = done;
        run()
    })
}

fn explain_cmd(a: &Args) -> Result<bool, String> {
    let style = Style::for_stdout();
    match a.args.first() {
        Some(g) => {
            let text = cli::explain(g).ok_or_else(|| unknown_gate(g))?;
            println!("{}: {text}", style.bold(g));
        }
        None => {
            for g in ALL_GATES {
                let text = cli::explain(g).unwrap_or_default();
                let what = text.split("\n\n").next().unwrap_or_default();
                println!("{}\n  {}\n", style.bold(g), what.replace('\n', "\n  "));
            }
            println!("`open-pdd explain <gate>` says why one fails and what to do.");
        }
    }
    Ok(true)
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
