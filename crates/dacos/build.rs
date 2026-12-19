//! Gives the program its version with the build number in it.

use std::path::Path;

#[path = "build_number.rs"]
mod build_number;

fn main() {
    let here = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it");
    let top = Path::new(&here)
        .parent()
        .and_then(Path::parent)
        .expect("crates/dacos sits two folders down");
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets it");
    let (version, commit) = build_number::of(top, &version);
    let full = if commit.is_empty() {
        version
    } else {
        format!("{version} ({commit})")
    };
    println!("cargo:rustc-env=DACOS_VERSION={full}");

    // Looked at again when the code changes and after every commit.
    let mut watched = vec![
        top.join("crates"),
        top.join("Cargo.toml"),
        top.join("Cargo.lock"),
    ];
    if let Some(log) = build_number::git(top, &["rev-parse", "--git-path", "logs/HEAD"]) {
        watched.push(top.join(log));
    }
    for path in watched.iter().filter(|path| path.exists()) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}
