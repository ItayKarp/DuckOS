//! The release notes hold what the commit messages say (.github/notes.py).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Repo {
        let top = std::env::temp_dir().join(format!("dacos-notes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let repo = Repo(top);
        repo.git(&["init", "-q", "-b", "main"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let done = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
        String::from_utf8(done.stdout).unwrap().trim().to_string()
    }

    /// Commits nothing under a message, and gives the commit's number.
    fn commit(&self, message: &str) -> String {
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn notes(&self, args: &[&str]) -> Output {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/notes.py");
        Command::new("python3")
            .arg(script)
            .args(args)
            .current_dir(&self.0)
            .output()
            .expect("python3")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A line of the changelog as release-please writes it.
fn line(scope: &str, title: &str, sha: &str) -> String {
    let short = &sha[..7];
    format!("* {scope}{title} ([{short}](https://github.com/o/r/commit/{sha}))\n")
}

#[test]
fn the_descriptions_are_in_the_notes_sorted_by_area() {
    let repo = Repo::new("write");
    let one = repo.commit(
        "feat(bt): One page\n\nSettings and the panel\nopen it for @you.\n\n- A point on\n  two lines.\n- Another.\n\n\
         Internal: 12 tests.\n\nNot this either.\n\nfix(ui): Taps > swipes\n\nThey were <mixed up>.",
    );
    let two = repo.commit("feat(search): Search\n\nFinds songs.\n\nRelease-As: 1.0.0");
    let three = repo.commit("feat: Something");
    let older = "## [0.1.0](https://github.com/o/r) (2026-01-01)\n\n\n### New\n\n* As it was\n";
    let release = [
        "# Changelog\n\n## [0.2.0](https://github.com/o/r) (2026-02-02)\n\n\n",
        "### ⚠ BREAKING CHANGES\n\n* **bt:** Pair again.\n\n### New\n\n",
        &line("**bt:** ", "One page", &one),
        &line("**search:** ", "Search", &two),
        &line("", "Something", &three),
        "\n\n### Fixed\n\n",
        &line("**ui:** ", "Taps &gt; swipes", &one),
        "\n",
        older,
    ]
    .concat();
    let file = repo.0.join("CHANGELOG.md");
    std::fs::write(&file, release).unwrap();
    let done = repo.notes(&["write", "CHANGELOG.md"]);
    assert!(done.status.success(), "{done:?}");
    let link = |sha: &str| format!("([{}](https://github.com/o/r/commit/{sha}))", &sha[..7]);
    let notes = [
        "## [0.2.0](https://github.com/o/r) (2026-02-02)".to_string(),
        "### In short".into(),
        "**New**\n\n- Search\n- One page\n- Something".into(),
        "**Fixed**\n\n- Taps &gt; swipes".into(),
        "### ⚠ BREAKING CHANGES\n\n* **bt:** Pair again.".into(),
        "### New\n\n#### Search".into(),
        format!("**Search** {}\n\nFinds songs.", link(&two)),
        "#### Bluetooth".into(),
        format!("**One page** {}", link(&one)),
        "Settings and the panel open it for @\u{200b}you.".into(),
        "- A point on two lines.\n- Another.".into(),
        format!("#### Everything else\n\n**Something** {}", link(&three)),
        "### Fixed\n\n#### Screens and touch".into(),
        format!("**Taps &gt; swipes** {}", link(&one)),
        "They were &lt;mixed up&gt;.".into(),
    ]
    .join("\n\n");
    assert_eq!(String::from_utf8(done.stdout).unwrap().trim_end(), notes);
    let written = std::fs::read_to_string(&file).unwrap();
    assert_eq!(written, format!("# Changelog\n\n{notes}\n\n{older}"));

    // What is written already is left as it is.
    assert!(repo.notes(&["write", "CHANGELOG.md"]).status.success());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
}

#[test]
fn a_commit_without_a_description_is_named() {
    let repo = Repo::new("check");
    let start = repo.commit("fix: Something\n\nOld.");
    repo.commit("docs: A document\n\nWhat it says now.");
    repo.commit("chore(main): release 0.2.0");
    let commits = format!("{start}..HEAD");
    let done = repo.notes(&["check", &commits]);
    assert!(done.status.success(), "{done:?}");

    repo.commit("docs: Another");
    repo.commit("feat: Two things\n\nThe first.\n\nfix(ui): The second");
    repo.commit("Not in the form\n\nWords.");
    let done = repo.notes(&["check", &commits]);
    assert!(!done.status.success());
    let said = String::from_utf8(done.stdout).unwrap();
    let named = ["\"Another\"", "\"The second\"", "\"Not in the form\""];
    assert_eq!(said.lines().count(), 3, "{said}");
    assert!(named.iter().all(|title| said.contains(title)), "{said}");
}
