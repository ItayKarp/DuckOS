//! The release settings agree with the workspace.
//!
//! The release pull request writes the new version into `Cargo.toml` and,
//! crate by crate, into `Cargo.lock` (release-please-config.json). A crate
//! added to the workspace and not to that list would be left at the old
//! number in the lock file.

use std::path::Path;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn top() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/dacos sits two folders down")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(top().join(name)).unwrap_or_else(|why| panic!("{name}: {why}"))
}

#[test]
fn every_crate_of_the_workspace_is_in_the_release_settings() {
    let config = read("release-please-config.json");
    let lock = read("Cargo.lock");
    let mut crates = 0;
    for entry in std::fs::read_dir(top().join("crates")).expect("the crates folder") {
        let entry = entry.expect("an entry of the crates folder");
        if !entry.path().join("Cargo.toml").is_file() {
            continue;
        }
        let name = entry.file_name().into_string().expect("a crate's name");
        assert!(
            config.contains(&format!("@.name.value=='{name}'")),
            "{name} is not in release-please-config.json: add its Cargo.lock line to extra-files"
        );
        assert!(
            lock.contains(&format!("name = \"{name}\"\nversion = \"{VERSION}\"")),
            "{name} is not in Cargo.lock at {VERSION}"
        );
        crates += 1;
    }
    assert!(crates >= 11, "only {crates} crates found");
}

#[test]
fn the_last_release_written_down_is_the_version_built() {
    let manifest = read(".release-please-manifest.json");
    assert!(
        manifest.contains(&format!("\".\": \"{VERSION}\"")),
        "the manifest says {manifest} and Cargo.toml says {VERSION}"
    );
    let tracker = read("docs/PRD-status.md");
    assert!(
        tracker.contains(&format!(
            "| **Version** | {VERSION} <!-- x-release-please-version -->"
        )),
        "the tracker's header does not say {VERSION}"
    );
}
