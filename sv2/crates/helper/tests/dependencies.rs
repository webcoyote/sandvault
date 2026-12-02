//! sv2-helper runs as root, so every crate it builds from is code that runs
//! as root: libc is the one third-party crate it may use (sv2/Cargo.toml,
//! and docs/SANDVAULT2.md, "Language and structure"). This test makes that
//! rule fail the build rather than rely on a reviewer noticing.
//!
//! Normal and build dependencies count, on every target; dev-dependencies
//! do not, as they are linked only into tests.

use std::collections::BTreeSet;
use std::process::Command;

/// The crates sv2-helper may be built from, itself included.
const ALLOWED: &[&str] = &["sv2-helper", "sv2-common", "libc"];

#[test]
fn sv2_helper_depends_only_on_libc() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let out = Command::new(cargo)
        .args([
            "tree",
            "--locked",
            "--offline",
            "--package",
            "sv2-helper",
            "--edges",
            "normal,build",
            "--target",
            "all",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo tree");
    assert!(
        out.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let names: BTreeSet<String> = String::from_utf8(out.stdout)
        .expect("cargo tree output is UTF-8")
        .lines()
        // `NAME vVERSION`, and a path for a workspace crate.
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_string)
        .collect();
    assert!(
        names.contains("libc"),
        "cargo tree listed nothing: {names:?}"
    );
    let extra: Vec<&String> = names
        .iter()
        .filter(|n| !ALLOWED.contains(&n.as_str()))
        .collect();
    assert!(
        extra.is_empty(),
        "sv2-helper runs as root and may depend only on {ALLOWED:?}; it now also builds from {extra:?}"
    );
}
