//! Assemble the served customer console into ONE string at compile time so the source-level
//! census tests can keep checking the REAL console after it was split (kanban t_3dc8cf4c) from
//! a single 637KB `www-app/index.html` into a thin shell plus `www-app/modules/*.js`.
//!
//! Output: `$OUT_DIR/console_aggregated.txt` = `index.html` followed by every module file in
//! sorted filename order, each separated by a blank line. Tests read it with
//! `include_str!(concat!(env!("OUT_DIR"), "/console_aggregated.txt"))`.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let shell = manifest.join("www-app/index.html");
    let modules_dir = manifest.join("www-app/modules");

    // Re-run when the shell, any module's contents, or the module SET changes.
    println!("cargo:rerun-if-changed=www-app/index.html");
    println!("cargo:rerun-if-changed=www-app/modules");

    let mut modules: Vec<PathBuf> = fs::read_dir(&modules_dir)
        .unwrap_or_else(|e| panic!("build.rs: cannot list {}: {e}", modules_dir.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|p| p.extension().is_some_and(|x| x == "js"))
        .collect();
    modules.sort();

    let mut aggregated = fs::read_to_string(&shell)
        .unwrap_or_else(|e| panic!("build.rs: cannot read {}: {e}", shell.display()));

    for module in &modules {
        println!(
            "cargo:rerun-if-changed={}",
            module.strip_prefix(&manifest).unwrap_or(module).display()
        );
        aggregated.push_str("\n\n");
        aggregated.push_str(
            &fs::read_to_string(module)
                .unwrap_or_else(|e| panic!("build.rs: cannot read {}: {e}", module.display())),
        );
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set for build scripts"))
        .join("console_aggregated.txt");
    fs::write(&out, aggregated)
        .unwrap_or_else(|e| panic!("build.rs: cannot write {}: {e}", out.display()));
}
