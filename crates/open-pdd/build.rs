//! Lists the agent tools, workflow and installer of this repository for
//! `src/embed.rs`, so the installed binary carries them and needs no clone.

use std::path::{Path, PathBuf};

const PARTS: &[&str] = &[
    "agents/adapters",
    "agents/hooks",
    "agents/tools",
    "agents/workflow",
    "scripts",
    "toolchain",
];

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.expect("directory entry").path())
        .collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        // What tools leave behind is not part of the product.
        if name == "__pycache__" || name == "node_modules" {
            continue;
        }
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p.clone());
        }
    }
}

fn main() {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let root = here.join("../..");
    let mut list = String::from("&[\n");
    for part in PARTS {
        println!("cargo:rerun-if-changed={}", root.join(part).display());
        let mut files = Vec::new();
        walk(&root.join(part), &mut files);
        for f in files {
            println!("cargo:rerun-if-changed={}", f.display());
            let rel = f.strip_prefix(&root).expect("under the root");
            let rel = rel.to_string_lossy().replace('\\', "/");
            let abs = f.canonicalize().expect("the file exists");
            list.push_str(&format!("    ({rel:?}, include_bytes!({abs:?})),\n"));
        }
    }
    list.push_str("]\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    std::fs::write(out.join("embedded.rs"), list).expect("cannot write embedded.rs");
}
