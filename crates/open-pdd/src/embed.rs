//! The Python review tools, the agent workflow and its installer, carried in
//! the binary. They are unpacked into a private temporary directory for one
//! command and removed after it. No gate uses them.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// Path in this repository, and content.
pub const FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

/// An unpacked copy, removed when dropped.
pub struct Tools(PathBuf);

impl Tools {
    pub fn unpack() -> Result<Self, String> {
        let fail = |p: &Path, e: std::io::Error| format!("cannot write {}: {e}", p.display());
        let base = std::env::temp_dir();
        let mut n = 0u32;
        let dir = loop {
            let d = base.join(format!("open-pdd-tools-{}-{n}", std::process::id()));
            let mut b = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            // Creating it fails if anything is there, so nobody else's files
            // are ever run.
            match b.create(&d) {
                Ok(()) => break d,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => return Err(fail(&d, e)),
            }
        };
        let tools = Tools(dir);
        for (rel, bytes) in FILES {
            let p = tools.0.join(rel);
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d).map_err(|e| fail(d, e))?;
            }
            std::fs::write(&p, bytes).map_err(|e| fail(&p, e))?;
        }
        Ok(tools)
    }

    /// Run one of the Python tools with this terminal, and this binary as the
    /// `open-pdd` it calls.
    pub fn python(&self, script: &str, args: &[String]) -> Result<ExitStatus, String> {
        let exe = std::env::current_exe().map_err(|e| format!("cannot find open-pdd: {e}"))?;
        let found = Command::new("python3")
            .args(["-c", "import tomllib"])
            .output()
            .is_ok_and(|o| o.status.success());
        if !found {
            return Err("this command needs python3 3.11 or newer (`open-pdd doctor`)".into());
        }
        Command::new("python3")
            .arg(self.0.join(script))
            .args(args)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("OPEN_PDD", exe)
            .env("OPEN_PDD_EMBEDDED", "1")
            .status()
            .map_err(|e| format!("could not run python3: {e}"))
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_the_tools_and_cleans_up() {
        let t = Tools::unpack().unwrap();
        let dir = t.0.clone();
        for f in ["agents/tools/pdd_panel.py", "scripts/pdd_agents.py"] {
            assert!(dir.join(f).is_file(), "{f}");
        }
        assert!(!FILES.iter().any(|(p, _)| p.contains("__pycache__")));
        drop(t);
        assert!(!dir.exists());
    }
}
