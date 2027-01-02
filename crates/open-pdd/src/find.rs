//! Finding the project a command is about when it is not named, and the
//! prover that `open-pdd setup` installed.

use crate::config::CONFIG_FILE;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Directories that never hold a project of their own.
const SKIP: &[&str] = &["target", "node_modules", "pdd"];

/// What a search for projects found.
#[derive(Default)]
pub struct Found {
    pub projects: Vec<PathBuf>,
    /// Directories that could not be read, and why. There may be a project
    /// in them, so a command that promises every project must not ignore them.
    pub unread: Vec<(PathBuf, String)>,
}

/// Every project at or below `root`, in path order. Hidden directories,
/// build output and links are not followed.
pub fn projects_below(root: &Path) -> Found {
    fn walk(dir: &Path, out: &mut Found) {
        if dir.join(CONFIG_FILE).is_file() {
            out.projects.push(dir.to_path_buf());
        }
        // The templates hold an unfilled open-pdd.toml.
        if dir.ends_with("agents/workflow") {
            return;
        }
        let mut dirs = Vec::new();
        let read = std::fs::read_dir(dir).and_then(|entries| {
            for e in entries {
                let e = e?;
                let name = e.file_name();
                let name = name.to_string_lossy();
                if name.starts_with('.') || SKIP.contains(&name.as_ref()) {
                    continue;
                }
                if e.file_type()?.is_dir() {
                    dirs.push(e.path());
                }
            }
            Ok(())
        });
        if let Err(e) = read {
            out.unread.push((dir.to_path_buf(), e.to_string()));
        }
        dirs.sort();
        for d in dirs {
            walk(&d, out);
        }
    }
    let mut out = Found::default();
    walk(root, &mut out);
    out
}

/// The root of the git checkout that holds `dir`, as a path from `dir`.
pub fn repository(dir: &Path) -> Option<PathBuf> {
    above(dir, |d| d.join(".git").exists())
}

/// The nearest directory at or above `dir` that `is` holds for, as a path
/// from `dir` (`.`, `..`, `../..`), so that output keeps short paths. Never
/// above the git checkout that holds `dir`.
fn above(dir: &Path, is: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let abs = std::path::absolute(dir).ok()?;
    for (n, a) in abs.ancestors().enumerate() {
        if is(a) {
            return Some(match n {
                0 => dir.to_path_buf(),
                n => dir.join(vec![".."; n].join("/")),
            });
        }
        if a.join(".git").exists() {
            return None;
        }
    }
    None
}

pub fn project_at_or_above(cwd: &Path) -> Option<PathBuf> {
    above(cwd, |d| d.join(CONFIG_FILE).is_file())
}

/// The project a command run in `cwd` means: the one here or above, or the
/// only one below.
pub fn project(cwd: &Path) -> Result<PathBuf, String> {
    if let Some(d) = project_at_or_above(cwd) {
        return Ok(d);
    }
    let all = projects_below(cwd).projects;
    match all.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!(
            "no {CONFIG_FILE} here, above or below. Start a project with `open-pdd init my-crate --starter`, or name its directory"
        )),
        many => Err(format!(
            "there are {} projects here. Name one, or use --workspace with check:\n{}",
            many.len(),
            many.iter()
                .map(|p| format!("  {}", tidy(p)))
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
}

/// `./a/b` as `a/b`, for people.
pub fn tidy(p: &Path) -> String {
    let t = p.strip_prefix(".").unwrap_or(p).display().to_string();
    if t.is_empty() {
        ".".into()
    } else {
        t
    }
}

/// The command that installs the prover of the project in `dir`, as it works
/// from here: a bare `open-pdd setup` cannot choose between several projects.
pub fn setup_command(dir: &Path) -> String {
    match tidy(dir).as_str() {
        "." => "open-pdd setup".into(),
        d if d.contains(char::is_whitespace) => format!("open-pdd setup \"{d}\""),
        d => format!("open-pdd setup {d}"),
    }
}

/// Put the prover that the setup scripts installed for the project in `dir`
/// at the end of PATH, so that nobody has to. Anything already on PATH is
/// found first. A project's own version applies only to that project.
pub fn use_installed_tools(dir: &Path) {
    static ORIGINAL: OnceLock<OsString> = OnceLock::new();
    let original = ORIGINAL.get_or_init(|| std::env::var_os("PATH").unwrap_or_default());
    let mut path: Vec<PathBuf> = std::env::split_paths(original).collect();
    path.extend(installed_tools(dir));
    if let Ok(joined) = std::env::join_paths(path) {
        std::env::set_var("PATH", joined);
    }
}

fn installed_tools(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(abs) = std::path::absolute(dir) {
        for a in abs.ancestors() {
            let Ok(entries) = std::fs::read_dir(a.join(".verus")) else {
                continue;
            };
            out.extend(
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.join("verus").is_file()),
            );
            break;
        }
    }
    if let Ok(abs) = std::path::absolute(dir) {
        out.extend(
            abs.ancestors()
                .map(|a| a.join(".quint/node_modules/.bin"))
                .find(|b| b.join("quint").exists()),
        );
    }
    // Lean, which Quint's Veil runs.
    out.extend(
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".elan/bin"))
            .filter(|b| b.join("lake").exists()),
    );
    // setup-c-tools.sh puts Frama-C in this opam switch.
    let opam = std::env::var_os("OPAMROOT")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".opam")));
    out.extend(
        opam.map(|o| o.join("frama/bin"))
            .filter(|b| b.join("frama-c").is_file()),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str, dirs: &[&str]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("open-pdd-find-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("repo/.git")).unwrap();
        for p in dirs {
            std::fs::create_dir_all(d.join(p).join("src")).unwrap();
            std::fs::write(d.join(p).join(CONFIG_FILE), "").unwrap();
        }
        d
    }

    #[test]
    fn finds_the_project_here_above_or_the_only_one_below() {
        let d = tree("one", &["repo/crates/a"]);
        let a = d.join("repo/crates/a");
        assert_eq!(project(&a).unwrap(), a);
        assert_eq!(project(&a.join("src")).unwrap(), a.join("src/.."));
        assert_eq!(project(&d.join("repo")).unwrap(), a);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn several_are_listed_and_the_repository_is_the_limit() {
        let d = tree("many", &[".", "repo/a", "repo/b", "repo/target/c"]);
        let e = project(&d.join("repo")).unwrap_err();
        assert!(e.contains("2 projects") && e.contains("repo/a"), "{e}");
        // The project above the checkout is somebody else's.
        std::fs::create_dir_all(d.join("repo/docs")).unwrap();
        assert!(project(&d.join("repo/docs")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn no_project_is_left_out_silently() {
        let deep = "repo/a/b/c/d/e/f/g/h/i/j";
        let d = tree("deep", &["repo/a", deep]);
        let found = projects_below(&d.join("repo"));
        assert_eq!(found.projects, [d.join("repo/a"), d.join(deep)]);
        assert!(found.unread.is_empty());
        // What cannot be read is reported.
        let found = projects_below(&d.join("not-there"));
        assert!(found.projects.is_empty());
        assert_eq!(found.unread[0].0, d.join("not-there"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_installed_verus_is_found_from_the_project() {
        let d = tree("tools", &["repo/a"]);
        let home = d.join("repo/.verus/verus-x86-linux");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("verus"), "").unwrap();
        let bin = d.join("repo/.quint/node_modules/.bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("quint"), "").unwrap();
        let found = installed_tools(&d.join("repo/a"));
        assert!(found.contains(&home) && found.contains(&bin));
        let _ = std::fs::remove_dir_all(&d);
    }
}
