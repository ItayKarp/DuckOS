// Which build this is: the last release, and how many commits came after it
// (docs/versioning.md §2). Used by build.rs, and by tests/build_number.rs.

use std::path::Path;
use std::process::Command;

/// release-please writes the new version here, and nothing else touches it,
/// so the commit that last changed it is the last release.
const MANIFEST: &str = ".release-please-manifest.json";
/// What the program is made from. Edited documents do not make it another.
const SOURCES: [&str; 4] = ["crates", "Cargo.toml", "Cargo.lock", ".cargo"];

/// What a git command prints, or nothing if it fails.
pub fn git(top: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(top)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The version with its build number, and the commit it was made from:
///
/// - `0.2.0` is the release itself;
/// - `0.2.0+23` is 23 commits after it;
/// - `0.2.0+23.edited` is that with changes not committed;
/// - `0.2.0+unknown` is a build made without the repository's history.
pub fn of(top: &Path, version: &str) -> (String, String) {
    let unknown = || (format!("{version}+unknown"), String::new());
    let Some(commit) = git(top, &["rev-parse", "--short=7", "HEAD"]) else {
        return unknown();
    };
    // Along the main line only: a pull request merged counts once, and a
    // release merged is the merge.
    let released = git(
        top,
        &[
            "log",
            "-1",
            "--first-parent",
            "-m",
            "--format=%H",
            "--",
            MANIFEST,
        ],
    );
    let whole = git(top, &["rev-parse", "--is-shallow-repository"]).as_deref() == Some("false");
    let Some(released) = released.filter(|r| whole && !r.is_empty()) else {
        return (unknown().0, commit);
    };
    let range = format!("{released}..HEAD");
    let Some(count) = git(top, &["rev-list", "--count", "--first-parent", &range]) else {
        return (unknown().0, commit);
    };
    let mut status = vec!["status", "--porcelain", "--"];
    status.extend(SOURCES.iter().filter(|s| top.join(s).exists()));
    let edited = git(top, &status).is_none_or(|changes| !changes.is_empty());
    let version = match (count.as_str(), edited) {
        ("0", false) => version.to_owned(),
        (_, false) => format!("{version}+{count}"),
        (_, true) => format!("{version}+{count}.edited"),
    };
    (version, commit)
}
