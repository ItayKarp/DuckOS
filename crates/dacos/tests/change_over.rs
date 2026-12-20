//! A new version put in by `os/card/start.sh`, its trial, and the way back
//! to the one before: run here with stand-ins for DACOS that say their
//! number and end as told.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Card(PathBuf);

/// Runs well for its minute and is then turned off by the listener.
const GOOD: &str = "/bin/rm -f \"$D/trial\"; exit 10";
/// Is turned off in the middle of its trial.
const TURNED_OFF: &str = "exit 10";
const CRASHES: &str = "exit 1";
/// The whole player goes down with it.
const TAKES_IT_ALL_DOWN: &str = "kill -9 $PPID";
/// The listener has chosen what is in `install` or `go-back`.
const CHANGES: &str = "[ -e \"$D/install\" ] || [ -e \"$D/go-back\" ] && exit 11; exit 10";

impl Card {
    fn new(name: &str) -> Card {
        let at = std::env::temp_dir().join(format!("dacos-change-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(at.join(".dacos")).unwrap();
        let card = Card(at);
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../os/card/start.sh");
        std::fs::copy(script, card.file("start.sh")).unwrap();
        card
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(".dacos").join(name)
    }

    fn put(&self, name: &str, text: &str) {
        std::fs::write(self.file(name), text).unwrap();
    }

    fn program(&self, name: &str, version: &str, then: &str) {
        let text = format!(
            "#!/bin/sh\nD='{}'\nif [ \"$1\" = version ]; then echo 'dacos {version} (abc)'; exit; fi\necho {version} >> \"$D/ran\"\n{then}\n",
            self.file("").display()
        );
        self.put(name, &text);
        let all = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(self.file(name), all).unwrap();
    }

    fn says(&self, name: &str) -> Option<String> {
        let text = std::fs::read_to_string(self.file(name)).ok()?;
        Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    /// The version in a file of programs, which is not started.
    fn version(&self, name: &str) -> Option<String> {
        let text = std::fs::read_to_string(self.file(name)).ok()?;
        let (_, rest) = text.split_once("echo 'dacos ")?;
        Some(rest.split_once(' ')?.0.to_string())
    }

    /// The player is turned on; the versions that ran, in order. With `cut`,
    /// the power goes after so many steps on the card; `None` says that
    /// it did not come to that.
    fn on(&self, cut: Option<u32>) -> Option<String> {
        let _ = std::fs::remove_file(self.file("ran"));
        let bin = self.0.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let count = self.0.join("count");
        std::fs::write(&count, "0").unwrap();
        for tool in ["mv", "rm", "sync"] {
            // Nothing here needs to be brought onto a disk.
            let real = if tool == "sync" { ":" } else { tool };
            let text = format!(
                "#!/bin/sh\nPATH=/bin:/usr/bin\n{real} \"$@\"; code=$?\nn=$(($(cat '{0}') + 1)); echo $n > '{0}'\n[ $n = {1} ] && kill -9 $PPID\nexit $code\n",
                count.display(),
                cut.unwrap_or(0)
            );
            std::fs::write(bin.join(tool), text).unwrap();
            let all = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(bin.join(tool), all).unwrap();
        }
        let status = Command::new("sh")
            .arg(self.file("start.sh"))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("DACOS_SOON", "15")
            .env("DACOS_DOWN", "0")
            .status()
            .unwrap();
        let ran = self.says("ran").unwrap_or_default();
        (cut.is_none() || status.code().is_none()).then_some(ran)
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 0.3.0 in use and 0.4.0 downloaded, as DACOS leaves them.
fn ready(name: &str, old: &str, new: &str) -> Card {
    let card = Card::new(name);
    card.program("dacos", "0.3.0", old);
    card.program("dacos-new", "0.4.0", new);
    card
}

#[test]
fn a_new_version_is_put_in_when_asked_for_and_stays_when_it_works() {
    let card = ready("works", CHANGES, GOOD);
    assert_eq!(card.on(None).unwrap(), "0.3.0", "not unasked");
    assert_eq!(card.version("dacos-new").unwrap(), "0.4.0");

    // Chosen while 0.3.0 runs: that ends, and 0.4.0 follows at once.
    card.put("install", "0.4.0\n");
    assert_eq!(card.on(None).unwrap(), "0.4.0");
    assert_eq!(card.version("dacos").unwrap(), "0.4.0");
    assert_eq!(card.version("dacos-before").unwrap(), "0.3.0");
    for gone in ["dacos-new", "install", "trial", "went-back"] {
        assert!(!card.file(gone).exists(), "{gone}");
    }
    assert_eq!(card.on(None).unwrap(), "0.4.0");

    // Back by the listener's choice.
    card.put("go-back", "0.4.0\n");
    assert_eq!(card.on(None).unwrap(), "0.3.0");
    assert_eq!(card.says("went-back").unwrap(), "0.4.0 asked");
    assert!(!card.file("go-back").exists());
}

#[test]
fn a_choice_made_while_dacos_runs_is_carried_out_when_it_ends() {
    let card = Card::new("running");
    card.program("dacos", "0.3.0", "echo 0.4.0 > \"$D/install\"; exit 11");
    card.program("dacos-new", "0.4.0", GOOD);
    assert_eq!(card.on(None).unwrap(), "0.3.0 0.4.0");
    // It says "change" and has left nothing to change to: it just ended.
    card.program("dacos", "0.4.0", "exit 11");
    assert_eq!(card.on(None).unwrap(), "0.4.0");
}

#[test]
fn one_that_does_not_work_is_taken_back() {
    // It ends by itself.
    let card = ready("crashes", GOOD, CRASHES);
    card.put("install", "0.4.0\n");
    assert_eq!(card.on(None).unwrap(), "0.4.0 0.3.0");
    assert_eq!(card.says("went-back").unwrap(), "0.4.0 failed");
    assert_eq!(card.on(None).unwrap(), "0.3.0");

    // It hangs, or the player crashes: it is off, and turned on again.
    let card = ready("hangs", GOOD, TAKES_IT_ALL_DOWN);
    card.put("install", "0.4.0\n");
    assert_eq!(card.on(None).unwrap(), "0.4.0");
    assert_eq!(card.on(None).unwrap(), "0.3.0");
    assert_eq!(card.says("went-back").unwrap(), "0.4.0 failed");
    assert!(!card.file("trial").exists());

    // It is not what it should be, or no program at all.
    let card = ready("other", GOOD, GOOD);
    card.put("install", "0.5.0\n");
    assert_eq!(card.on(None).unwrap(), "0.3.0");
    assert_eq!(card.says("went-back").unwrap(), "0.5.0 failed");
    assert!(!card.file("dacos-new").exists());
    card.put("dacos-new", "\u{7f}ELF no");
    card.put("install", "0.4.0\n");
    assert_eq!(card.on(None).unwrap(), "0.3.0");
}

#[test]
fn turned_off_during_its_trial_it_has_another() {
    let card = ready("again", GOOD, TURNED_OFF);
    card.put("install", "0.4.0\n");
    for _ in 0..3 {
        assert_eq!(card.on(None).unwrap(), "0.4.0");
        assert_eq!(card.says("trial").unwrap(), "0.4.0");
    }
    assert_eq!(card.version("dacos-before").unwrap(), "0.3.0");
}

#[test]
fn both_bad_is_the_stock_player() {
    let card = ready("both", CRASHES, CRASHES);
    card.put("install", "0.4.0\n");
    assert_eq!(card.on(None).unwrap(), "0.4.0 0.3.0", "and then no more");
}

/// The power goes after the first step on the card, the second, and so
/// on, and then it is turned on again and left alone.
#[test]
fn whenever_the_power_goes_there_is_a_version_that_starts() {
    for (name, asked, new, allowed) in [
        // Cut between being marked as tried and being started, it looks as
        // if it had failed: 0.3.0 then, which is safe.
        ("cut-in", "install", GOOD, &["0.4.0", "0.3.0"][..]),
        ("cut-bad", "install", CRASHES, &["0.3.0", "0.4.0 0.3.0"][..]),
        ("cut-back", "go-back", GOOD, &["0.3.0"][..]),
    ] {
        let mut cuts = 0;
        for cut in 1.. {
            let card = ready(name, GOOD, new);
            if asked == "go-back" {
                card.program("dacos", "0.4.0", GOOD);
                card.program("dacos-before", "0.3.0", GOOD);
                std::fs::remove_file(card.file("dacos-new")).unwrap();
            }
            card.put(asked, "0.4.0\n");
            if card.on(Some(cut)).is_none() {
                break;
            }
            cuts += 1;
            let ran = card.on(None).unwrap();
            assert!(
                allowed.contains(&ran.as_str()),
                "{name}, cut {cut}: {ran:?}"
            );
            assert!(!card.file(asked).exists(), "{name}, cut {cut}");
            assert!(!card.file("trial").exists(), "{name}, cut {cut}");
        }
        assert!(cuts >= 8, "{name}: only {cuts} cuts");
    }
}
