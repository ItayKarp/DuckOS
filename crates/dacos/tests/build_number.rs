//! The build number goes up with every commit and starts again at a release.

use std::path::{Path, PathBuf};

#[path = "../build_number.rs"]
mod build_number;

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Repo {
        let top = std::env::temp_dir().join(format!("dacos-build-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("crates")).unwrap();
        let repo = Repo(top);
        repo.git(&["init", "-q", "-b", "main"]);
        repo.write("crates/code.rs", "1");
        repo.release("0.1.0");
        repo
    }

    fn git(&self, args: &[&str]) {
        let names = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        let all: Vec<&str> = names
            .into_iter()
            .chain(["-c", "commit.gpgsign=false"])
            .chain(args.iter().copied())
            .collect();
        assert!(build_number::git(&self.0, &all).is_some(), "git {args:?}");
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "fix: Something"]);
    }

    /// What merging the release pull request puts on the main line.
    fn release(&self, version: &str) {
        self.write(".release-please-manifest.json", version);
        self.commit();
    }

    fn version(&self, version: &str) -> String {
        build_number::of(&self.0, version).0
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn every_commit_raises_it_and_a_release_starts_it_again() {
    let repo = Repo::new("count");
    assert_eq!(repo.version("0.1.0"), "0.1.0");
    repo.commit();
    assert_eq!(repo.version("0.1.0"), "0.1.0+1");
    repo.commit();
    assert_eq!(repo.version("0.1.0"), "0.1.0+2");
    repo.release("0.2.0");
    assert_eq!(repo.version("0.2.0"), "0.2.0");
    repo.commit();
    assert_eq!(repo.version("0.2.0"), "0.2.0+1");
}

#[test]
fn a_release_merged_from_a_branch_is_the_merge() {
    let repo = Repo::new("merge");
    repo.git(&["checkout", "-q", "-b", "release"]);
    repo.release("0.2.0");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit();
    repo.git(&["merge", "-q", "--no-ff", "-m", "Release", "release"]);
    assert_eq!(repo.version("0.2.0"), "0.2.0");
    repo.commit();
    assert_eq!(repo.version("0.2.0"), "0.2.0+1");
}

#[test]
fn code_that_is_not_committed_is_told_and_documents_are_not() {
    let repo = Repo::new("edited");
    repo.commit();
    repo.write("notes.md", "a document");
    assert_eq!(repo.version("0.1.0"), "0.1.0+1");
    repo.write("crates/code.rs", "2");
    assert_eq!(repo.version("0.1.0"), "0.1.0+1.edited");
    repo.commit();
    assert_eq!(repo.version("0.1.0"), "0.1.0+2");
}

#[test]
fn without_the_history_it_says_so() {
    let repo = Repo::new("shallow");
    repo.commit();
    let copy = Repo(repo.0.with_extension("copy"));
    let from = format!("file://{}", repo.0.display());
    let to = copy.0.display().to_string();
    repo.git(&["clone", "-q", "--depth", "1", &from, &to]);
    assert_eq!(copy.version("0.1.0"), "0.1.0+unknown");

    let nowhere = build_number::of(Path::new("/"), "0.1.0");
    assert_eq!(nowhere, ("0.1.0+unknown".to_owned(), String::new()));
}
