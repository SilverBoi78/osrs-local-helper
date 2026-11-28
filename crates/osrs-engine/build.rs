//! Embeds the curated data (`data/money/*.toml` and `data/training/*.toml`)
//! into the binary, so the app works without any data files next to it.

use std::fmt::Write;
use std::path::PathBuf;

/// Generate `static NAME: &[(&str, &str)]` of (file stem, contents).
fn embed(code: &mut String, name: &str, folder: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../data")
        .join(folder);
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|_| panic!("data/{folder} exists"))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();

    writeln!(code, "pub static {name}: &[(&str, &str)] = &[").unwrap();
    for path in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let id = path.file_stem().unwrap().to_string_lossy();
        // CARGO_MANIFEST_DIR is already absolute. Don't canonicalize: on
        // Windows that turns paths into `\\?\C:\...` form.
        writeln!(
            code,
            "    ({id:?}, include_str!({:?})),",
            path.display().to_string()
        )
        .unwrap();
    }
    code.push_str("];\n");
}

fn main() {
    let mut code = String::new();
    embed(&mut code, "CURATED", "money");
    embed(&mut code, "TRAINING", "training");
    embed(&mut code, "BOSSES", "bosses");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("curated.rs");
    std::fs::write(out, code).unwrap();
}
