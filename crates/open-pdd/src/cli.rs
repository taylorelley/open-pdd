//! What the command line looks like: each command's help, the options it
//! takes, suggestions for mistyped words, and shell completions. One table,
//! so the help, the parser and the completions cannot disagree.

use open_pdd::gates::ALL_GATES;
use open_pdd::report::Style;

pub struct Flag {
    pub name: &'static str,
    /// What the value is, or "" for a switch.
    pub value: &'static str,
    pub help: &'static str,
}

pub struct Command {
    pub name: &'static str,
    /// Positional arguments, as shown in the usage line.
    pub args: &'static str,
    pub max_args: usize,
    pub summary: &'static str,
    pub details: &'static str,
    pub flags: &'static [Flag],
    pub group: &'static str,
}

const fn flag(name: &'static str, value: &'static str, help: &'static str) -> Flag {
    Flag { name, value, help }
}

/// For commands about one project: its directory. Without it, the project
/// here or above, or the only one below.
pub const DIR: &str = "[<dir>]";

const PROVER: Flag = flag(
    "--prover",
    "<name>",
    "verus (the default), kani, frama-c or cbmc",
);

pub const COMMANDS: &[Command] = &[
    Command {
        name: "init",
        args: DIR,
        max_args: 1,
        group: "Start",
        summary: "start a project",
        details:
            "Writes open-pdd.toml, intent.md and trusted.md; nothing that exists is overwritten.\n\
                  Without --name or --package, both come from the directory's name.\n\
                  `init --ci` on its own adds only the workflow to an existing project.",
        flags: &[
            flag(
                "--starter",
                "",
                "write a small working project to change into yours",
            ),
            flag(
                "--ci",
                "",
                "also write a GitHub Actions workflow that runs every gate",
            ),
            flag("--name", "<text>", "the project's name, as people read it"),
            flag("--package", "<name>", "the Cargo package name"),
            PROVER,
            flag(
                "--profile",
                "<name>",
                "the standards profile (default generic)",
            ),
            flag(
                "--assurance-level",
                "<AL>",
                "the level, for a profile that has levels",
            ),
        ],
    },
    Command {
        name: "doctor",
        args: DIR,
        max_args: 1,
        group: "Start",
        summary: "say what is missing here, and how to get it",
        details: "Changes nothing. Exit code 1 means there is something to fix.",
        flags: &[
            PROVER,
            flag(
                "--design",
                "",
                "also look for the design tools, Quint and Veil",
            ),
        ],
    },
    Command {
        name: "setup",
        args: DIR,
        max_args: 1,
        group: "Start",
        summary: "install the project's pinned prover and design tools",
        details: "Runs the setup script for the prover that open-pdd.toml names, at the version the\n\
                  project pins, and for Quint and Veil if it has a [design]. It downloads files, and\n\
                  for C it may ask for your password. open-pdd then finds the tools by itself: PATH\n\
                  needs no change.",
        flags: &[
            PROVER,
            flag(
                "--design",
                "",
                "install only the design tools, Quint and Veil (about 5 GB)",
            ),
        ],
    },
    Command {
        name: "status",
        args: DIR,
        max_args: 1,
        group: "Every day",
        summary: "where each project is, and what to do next",
        details: "Without a directory, shows the project here, or every project in the repository.\n\
                  Changes nothing.",
        flags: &[
            flag("--all", "", "list every review, requirement group and gate"),
            flag("--json", "", "print it as JSON"),
        ],
    },
    Command {
        name: "check",
        args: DIR,
        max_args: 1,
        group: "Every day",
        summary: "run the gates",
        details: "Without options, runs the five gates that need no prover.\n\
                  WAIT marks a gate that only waits for a person's approval. It is not a pass.",
        flags: &[
            flag("--workspace", "", "check every project in the repository"),
            flag(
                "--all",
                "",
                "also run the design, prover, tests, coverage and mutants",
            ),
            flag(
                "--gate",
                "<gate>",
                "run only this gate (repeat for several)",
            ),
            flag(
                "--baseline",
                "<git-ref>",
                "also fail if the lock file differs from this ref's",
            ),
            flag("--json", "", "print one JSON report"),
        ],
    },
    Command {
        name: "traces",
        args: DIR,
        max_args: 1,
        group: "Every day",
        summary: "write runs of the protocol design for the tests to replay",
        details: "Needs [design.traces] in open-pdd.toml. The design gate fails when the traces kept\n\
                  in the repository are not the ones the design gives.",
        flags: &[],
    },
    Command {
        name: "explain",
        args: "[<gate>]",
        max_args: 1,
        group: "Every day",
        summary: "what a gate checks, why it fails and what to do",
        details: "Without a gate, lists them all.",
        flags: &[],
    },
    Command {
        name: "receipt",
        args: DIR,
        max_args: 1,
        group: "Every day",
        summary: "write receipt.md: each requirement and its evidence",
        details: "Commit the receipt, and write it again after each change.",
        flags: &[
            flag(
                "--check",
                "",
                "write nothing; fail if the receipt is out of date",
            ),
            flag("--with-results", "", "include the last gate results"),
            flag("--out", "<path>", "write it here instead"),
            flag("--json", "<path>", "also write it as JSON"),
        ],
    },
    Command {
        name: "lock",
        args: DIR,
        max_args: 1,
        group: "Reviews",
        summary: "record the hashes of the approved files (people only)",
        details:
            "Run this yourself, after you have read the files named in [lock]. It records what\n\
                  was approved, not who approved it. With the agent tools installed, /pdd-approve\n\
                  records both, and runs this for you.",
        flags: &[],
    },
    Command {
        name: "cite",
        args: DIR,
        max_args: 1,
        group: "Standards and evidence",
        summary: "print an [[evidence]] entry for an external record",
        details: "Prints the entry with the record's SHA-256, for a person to review and add to\n\
                  open-pdd.toml.",
        flags: &[
            flag("--req", "<ID>", "the requirement it is evidence for"),
            flag("--kind", "<kind>", "diff-run, analysis-run or proof-import"),
            flag("--id", "<text>", "the record's identifier"),
            flag("--path", "<file>", "the record"),
            flag("--producer", "<tool>", "what produced it"),
        ],
    },
    Command {
        name: "profiles",
        args: "",
        max_args: 0,
        group: "Standards and evidence",
        summary: "list the standards profiles",
        details: "A project picks its profile once, with `open-pdd init --profile`.",
        flags: &[],
    },
    Command {
        name: "qualify",
        args: "",
        max_args: 0,
        group: "Standards and evidence",
        summary: "run the known-answer suite on this build of open-pdd",
        details: "Draft tool qualification data; see docs/qualification/.",
        flags: &[
            flag("--out", "<path>", "write the report here"),
            flag("--json", "<path>", "also write it as JSON"),
        ],
    },
    Command {
        name: "completions",
        args: "<bash|zsh|fish>",
        max_args: 1,
        group: "Other",
        summary: "print a completion script for your shell",
        details: "bash:  save it as ~/.local/share/bash-completion/completions/open-pdd\n\
                  zsh:   save it as _open-pdd in a directory on $fpath\n\
                  fish:  save it as ~/.config/fish/completions/open-pdd.fish",
        flags: &[],
    },
    Command {
        name: "help",
        args: "[<command>]",
        max_args: 1,
        group: "Other",
        summary: "show help for a command",
        details: "",
        flags: &[],
    },
];

pub fn command(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

/// The whole tool on one screen.
pub fn overview(s: Style) -> String {
    let mut o = format!(
        "open-pdd: verification gates, spec lock and receipts for proof-driven development\n\n{} open-pdd <command> [<dir>] [options]\n",
        s.bold("Usage:")
    );
    let mut group = "";
    for c in COMMANDS {
        if c.group != group {
            group = c.group;
            o.push_str(&format!("\n{}\n", s.bold(group)));
        }
        o.push_str(&format!("  {:<12} {}\n", c.name, c.summary));
    }
    o.push_str(
        "\nNew here? Run `open-pdd init my-crate --starter`, then `open-pdd status`.\n\
         `open-pdd <command> --help` shows a command's options; docs/cli.md has the rest.\n\
         Exit codes: 0 pass, 1 a check failed or waits for approval, 2 usage or config error.\n",
    );
    o
}

pub fn command_help(c: &Command, s: Style) -> String {
    let mut o = format!("open-pdd {}: {}\n\n", c.name, c.summary);
    o.push_str(&format!("{} open-pdd {}", s.bold("Usage:"), c.name));
    if !c.args.is_empty() {
        o.push_str(&format!(" {}", c.args));
    }
    if !c.flags.is_empty() {
        o.push_str(" [options]");
    }
    o.push('\n');
    if !c.flags.is_empty() {
        o.push_str(&format!("\n{}\n", s.bold("Options:")));
        for f in c.flags {
            let left = format!("{} {}", f.name, f.value);
            o.push_str(&format!("  {left:<26} {}\n", f.help));
        }
    }
    if !c.details.is_empty() {
        o.push_str(&format!("\n{}\n", c.details));
    }
    if c.args == DIR && c.name != "init" && c.name != "status" {
        o.push_str("\nWithout <dir>, uses the project here or above, or the only one below.\n");
    }
    o
}

/// The word in `known` a typing mistake probably meant.
pub fn nearest<'a>(word: &str, known: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let limit = (word.chars().count() / 3).clamp(1, 3);
    known
        .into_iter()
        .map(|k| (distance(word, k), k))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, k)| k)
}

/// Edits between two words; swapping two neighbouring letters is one.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// "unknown gate trcae. Did you mean trace?"
pub fn unknown<'a>(
    what: &str,
    word: &str,
    known: impl IntoIterator<Item = &'a str>,
    see: &str,
) -> String {
    match nearest(word, known) {
        Some(k) => format!("unknown {what} {word}. Did you mean {k}?"),
        None => format!("unknown {what} {word}. {see}"),
    }
}

const SHELLS: [&str; 3] = ["bash", "zsh", "fish"];
const PROVERS: &str = "verus kani frama-c cbmc";

pub fn completions(shell: &str) -> Result<String, String> {
    let names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
    match shell {
        "bash" | "zsh" => {
            let mut cases = String::new();
            for c in COMMANDS {
                let mut w: Vec<&str> = c.flags.iter().map(|f| f.name).collect();
                w.push("--help");
                match c.name {
                    "explain" => w.extend(ALL_GATES),
                    "completions" => w.extend(SHELLS),
                    "help" => w.extend(&names),
                    _ => {}
                }
                cases.push_str(&format!("    {}) words=\"{}\" ;;\n", c.name, w.join(" ")));
            }
            let body = include_str!("completions.bash")
                .replace("@GATES@", &ALL_GATES.join(" "))
                .replace("@PROVERS@", PROVERS)
                .replace("@ALTERNATIVES@", &names.join("|"))
                .replace("@COMMANDS@", &names.join(" "))
                .replace("@CASES@\n", &cases);
            Ok(if shell == "bash" {
                body
            } else {
                format!("#compdef open-pdd\nautoload -U +X bashcompinit && bashcompinit\n{body}")
            })
        }
        "fish" => Ok(fish(&names)),
        "" => Err("name a shell: open-pdd completions bash, zsh or fish".into()),
        other => Err(unknown("shell", other, SHELLS, "Use bash, zsh or fish.")),
    }
}

fn fish(names: &[&str]) -> String {
    let quote = |s: &str| s.replace('\'', "\\'");
    let none = format!("not __fish_seen_subcommand_from {}", names.join(" "));
    let mut o = String::from(
        "complete -c open-pdd -f\ncomplete -c open-pdd -l config -s c -r -F -d 'the project directory'\ncomplete -c open-pdd -n '__fish_seen_subcommand_from DIRS' -a '(__fish_complete_directories)'\n",
    );
    let about_a_dir = COMMANDS.iter().filter(|c| c.args == DIR);
    let about_a_dir: Vec<&str> = about_a_dir.map(|c| c.name).collect();
    o = o.replace("DIRS", &about_a_dir.join(" "));
    for c in COMMANDS {
        o.push_str(&format!(
            "complete -c open-pdd -n '{none}' -a {} -d '{}'\n",
            c.name,
            quote(c.summary)
        ));
        for f in c.flags {
            let value = match f.name {
                "--gate" => format!(" -x -a '{}'", ALL_GATES.join(" ")),
                "--prover" => format!(" -x -a '{PROVERS}'"),
                _ if f.value.is_empty() => String::new(),
                _ => " -r -F".into(),
            };
            o.push_str(&format!(
                "complete -c open-pdd -n '__fish_seen_subcommand_from {}' -l {}{value} -d '{}'\n",
                c.name,
                f.name.trim_start_matches('-'),
                quote(f.help)
            ));
        }
    }
    o.push_str(&format!(
        "complete -c open-pdd -n '__fish_seen_subcommand_from explain' -a '{}'\n",
        ALL_GATES.join(" ")
    ));
    o
}

/// What a gate checks, the usual reasons it fails and what to do.
pub fn explain(gate: &str) -> Option<&'static str> {
    Some(match gate {
        "spec-lock" => {
            "\
The approved files still have the content that was approved.

Waits:  nothing is approved yet. Read the requirements, spec and register, then approve them.
Fails:  an approved file changed, or is no longer listed.
Do:     undo the change, or raise a change request (/pdd-change-request) for a person to
        decide. Locking again to make this pass would approve the change without a review."
        }
        "trace" => {
            "\
Every requirement in intent.md says how it is shown (proved, tested or assumed), and that
evidence exists and names the requirement.

Fails:  a requirement has no `Evidence:` line, or nothing of the right kind cites it.
Do:     cite it as [REQ-01] in the contract, lemma or test that shows it. A comment or a
        worked example is not enough for `proved`."
        }
        "escape-hatch" => {
            "\
Nothing switches the prover off unseen: no unregistered `assume`, `unsafe`, `external_body`
and so on, and every file that is compiled is one the gates read.

Fails:  verified code uses one of these, or a source file is neither proved nor registered.
Do:     prove it instead, or add an entry to trusted.md for a person to approve. A pending
        sign-off is a warning, or a failure where the profile requires sign-offs."
        }
        "contract" => {
            "\
Each public function promises exactly what the locked spec says: no clause added, dropped
or reworded.

Fails:  the code's `requires` or `ensures` differ from its [[contract]] in open-pdd.toml.
Do:     make the code state the bound clauses. If the contract is wrong, raise a change
        request."
        }
        "evidence" => {
            "\
Each external record cited in [[evidence]] is there and has the hash that was cited.

Fails:  a record moved or changed, or cites a requirement that does not exist.
Do:     restore the record, or print a new entry with `open-pdd cite` for a person to review."
        }
        "design" => {
            "\
The protocol between components does what its requirements say: Quint proves, searches or
simulates the design. This says nothing about the code, which the other gates check.

Skips:  there is no [design] section. Most projects need none: it is for a requirement about
        several components together, such as `never two controllers`.
Fails:  a property does not hold, a situation cannot be reached, a wrong design passes, the
        kept traces are old, or Quint is not installed (`open-pdd setup --design`).
Do:     read pdd/results/design-output.txt. Change the design, not the property: a property
        states a requirement, so changing it needs a person to decide."
        }
        "verify" => {
            "\
The prover accepts the code: it meets its contracts for every input they allow.

Fails:  a clause does not prove, or the prover is not installed (`open-pdd doctor`).
Do:     read pdd/results/verify-output.txt, then fix the code or help the proof along. If a
        clause cannot be proved, raise a change request; do not weaken the spec."
        }
        "test" => {
            "\
The project's tests pass on the compiled code.

Fails:  a test fails, or a requirement labelled `tested` has no passing test that cites it.
Do:     read pdd/results/test-output.txt. Name tests for what they show: `req01_...`."
        }
        "coverage" => {
            "\
The tests reach enough of the code, measured against the thresholds in [coverage].

Skips:  there is no [coverage] section. Nothing was measured, which is not a pass.
Fails:  coverage is below a threshold.
Do:     add tests for the parts named in the report."
        }
        "mutate" => {
            "\
The spec notices bugs: the prover must reject each bug planted from mutants.json.

Fails:  a mutant survives, so the spec allows that bug; or the unchanged code does not verify.
Do:     fix `verify` first. For a survivor, strengthen the spec by change request, or correct
        the mutant if it is not really a bug."
        }
        "mutate-tested" => {
            "\
The tests notice bugs in the code that is tested, not proved.

Skips:  there is no [mutate.tested] section. Nothing was checked, which is not a pass.
Fails:  too many mutants survive the tests.
Do:     add a test that fails for each survivor."
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistyped_words_get_a_suggestion_and_strange_ones_do_not() {
        let names = || COMMANDS.iter().map(|c| c.name);
        assert_eq!(nearest("chekc", names()), Some("check"));
        assert_eq!(nearest("recipt", names()), Some("receipt"));
        assert_eq!(nearest("deploy", names()), None);
    }

    #[test]
    fn every_gate_is_explained() {
        for g in ALL_GATES {
            assert!(explain(g).is_some_and(|t| t.contains("Do:")), "{g}");
        }
    }

    #[test]
    fn help_fits_on_a_screen() {
        let mut all = vec![overview(Style::plain())];
        all.extend(COMMANDS.iter().map(|c| command_help(c, Style::plain())));
        for h in all {
            assert!(h.lines().count() <= 40, "{h}");
            for l in h.lines() {
                assert!(l.chars().count() <= 92, "{l}");
            }
        }
    }
}
