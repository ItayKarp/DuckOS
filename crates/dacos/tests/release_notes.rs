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
fn the_descriptions_and_pictures_are_in_the_notes_sorted_by_area() {
    let repo = Repo::new("write");
    let one = repo.commit(
        "feat(bt): One page\n\nSettings and the panel\nopen it for @you.\n\n- A point on\n  two lines.\n- Another.\n\n\
         Internal: 12 tests.\n\nNot this either.\n\nfix(ui): Taps > swipes\n\nThey were <mixed up>.",
    );
    let screens = "crates/dacos-ui/tests/golden";
    std::fs::create_dir_all(repo.0.join(screens)).unwrap();
    std::fs::write(repo.0.join(screens).join("a.png"), "a picture").unwrap();
    repo.git(&["add", "-A"]);
    let two = repo.commit(
        "feat(search): Search\n\nFinds songs.\n\nPicture: a.png | While you type\nPicture: a.png\n\nRelease-As: 1.0.0",
    );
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
    let small = format!(
        "<img src=\"https://raw.githubusercontent.com/o/r/{two}/{screens}/a.png\" width=\"200\" alt=\""
    );
    let picture = format!(
        "| <img src=\"https://raw.githubusercontent.com/o/r/{two}/{screens}/a.png\" width=\"200\" \
         alt=\"While you type\"> | {small}a\"> |\n| :---: | :---: |\n| While you type |   |"
    );
    let notes = [
        "## [0.2.0](https://github.com/o/r) (2026-02-02)".to_string(),
        "### ⚠ BREAKING CHANGES\n\n* **bt:** Pair again.".into(),
        "### Highlights\n\n#### Search\n\nFinds songs.".into(),
        picture,
        format!("<sub>{}</sub>", link(&two)),
        "### Also new\n\n#### Bluetooth".into(),
        format!(
            "- **One page** {}<br>Settings and the panel open it for @\u{200b}you.",
            link(&one)
        ),
        "  - A point on two lines.\n  - Another.".into(),
        format!("#### Everything else\n\n- **Something** {}", link(&three)),
        "### Fixed\n\n#### Screens and touch".into(),
        format!(
            "- **Taps &gt; swipes** {}<br>They were &lt;mixed up&gt;.",
            link(&one)
        ),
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
    repo.commit("feat: A picture\n\nOf it.\n\nPicture: none.png | Nothing");
    let done = repo.notes(&["check", &commits]);
    assert!(!done.status.success());
    let said = String::from_utf8(done.stdout).unwrap();
    let named = [
        "\"Another\"",
        "\"The second\"",
        "\"Not in the form\"",
        "none.png",
    ];
    assert_eq!(said.lines().count(), 4, "{said}");
    assert!(named.iter().all(|title| said.contains(title)), "{said}");
}

#[test]
fn everything_new_has_a_picture_or_says_why_not() {
    let repo = Repo::new("pictures");
    let start = repo.commit("feat: Before\n\nOld.");
    let commits = format!("{start}..HEAD");
    repo.commit("feat: Seen\n\nOn the screen.\n\nPicture: a.png | It");
    repo.commit("feat: Heard\n\nIn the ear.\n\nNo picture: it is a sound");
    repo.commit("fix: Other\n\nThis needs none.");
    let done = repo.notes(&["pictures", &commits]);
    assert!(done.status.success(), "{done:?}");
    repo.commit("fix: One\n\nText.\n\nfeat(ui): Forgotten\n\nText.");
    let done = repo.notes(&["pictures", &commits]);
    assert!(!done.status.success());
    let said = String::from_utf8(done.stdout).unwrap();
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(said.contains("\"Forgotten\""), "{said}");
}
