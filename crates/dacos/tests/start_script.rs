//! `os/card/start.sh`, which starts DACOS on the player, and the lines that
//! call it, run here with a stand-in for DACOS and for the card.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

struct Card(PathBuf);

impl Card {
    fn new(name: &str, dacos: &str) -> Card {
        let at = std::env::temp_dir().join(format!("dacos-start-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(at.join(".dacos")).unwrap();
        let card = Card(at);
        std::fs::copy(os("start.sh"), card.file("start.sh")).unwrap();
        let program = format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\n{dacos}\n",
            card.file("ran").display()
        );
        std::fs::write(card.file("dacos"), program).unwrap();
        let all = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(card.file("dacos"), all).unwrap();
        card
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(".dacos").join(name)
    }

    /// The player is turned on. What `start.sh` says; `soon` is in seconds.
    fn on(&self, soon: u32) -> i32 {
        let status = Command::new("sh")
            .arg(self.file("start.sh"))
            .env("DACOS_SOON", soon.to_string())
            .env("DACOS_DOWN", "0")
            .status()
            .unwrap();
        status.code().unwrap()
    }

    /// How often DACOS was started.
    fn ran(&self) -> usize {
        let ran = std::fs::read_to_string(self.file("ran")).unwrap_or_default();
        ran.lines().count()
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn os(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../os/card")
        .join(name)
}

#[test]
fn dacos_that_does_not_work_leaves_the_player_to_the_stock_system() {
    // Ends at once, whatever it says; or is not there.
    for (name, dacos) in [
        ("fails", "exit 1"),
        ("ends", "exit 0"),
        ("killed", "kill -9 $$"),
    ] {
        let card = Card::new(name, dacos);
        assert_eq!((card.on(15), card.ran()), (1, 1), "{name}");
        assert!(!card.file("starting").exists());
    }
    let card = Card::new("gone", "");
    std::fs::remove_file(card.file("dacos")).unwrap();
    assert_eq!((card.on(15), card.ran()), (1, 0));

    // It had worked for a while: once more, and then no more.
    let card = Card::new("later", "exit 1");
    assert_eq!((card.on(0), card.ran()), (1, 2));
    let ran = std::fs::read_to_string(card.file("ran")).unwrap();
    let wanted = format!("run --alone --music {}", card.0.display());
    assert!(ran.lines().all(|line| line == wanted), "{ran}");
    let logs =
        ["run.log", "run-before.log"].map(|l| std::fs::read_to_string(card.file(l)).unwrap());
    assert!(logs.iter().all(|log| log.contains("ended with 1")));
}

#[test]
fn nothing_read_before_is_used_for_the_next_start() {
    // What it is told is there before each start, and used up by DACOS.
    let card = Card::new(
        "memory",
        "cat \"$DACOS_MEMORY\" >> \"$DACOS_MEMORY.seen\"; : > \"$DACOS_MEMORY\"; exit 1",
    );
    let memory = card.file("memory");
    std::fs::write(&memory, "").unwrap();
    let status = Command::new("sh")
        .arg(card.file("start.sh"))
        .env("DACOS_SOON", "0")
        .env("DACOS_MEMORY", &memory)
        .status()
        .unwrap();
    assert_eq!((status.code(), card.ran()), (Some(1), 2));
    let seen = std::fs::read_to_string(card.file("memory.seen")).unwrap();
    assert_eq!(seen, "3\n3\n");
}

#[test]
fn turned_off_by_the_listener_nothing_is_started_again() {
    let card = Card::new("off", "exit 10");
    card.on(0);
    assert_eq!(card.ran(), 1);
}

#[test]
fn the_stock_player_is_started_once_when_asked_for_or_after_two_crashes() {
    let card = Card::new("once", "exit 1");
    std::fs::write(card.file("stock-once"), "").unwrap();
    assert_eq!((card.on(15), card.ran()), (1, 0));
    card.on(15);
    assert_eq!(card.ran(), 1, "only that time");

    // The whole player goes down under DACOS: nothing after it is run. Here
    // the script is killed, as it is then.
    let card = Card::new("crash", "kill -9 $PPID");
    let crashes = |times: usize| {
        let killed = Command::new("sh")
            .arg(card.file("start.sh"))
            .env("DACOS_SOON", "15")
            .status()
            .unwrap();
        assert_eq!((killed.code(), card.ran()), (None, times));
    };
    crashes(1);
    crashes(2);
    assert_eq!((card.on(15), card.ran()), (1, 2), "not a third time");
    crashes(3); // But it is tried again the time after.
}

/// The lines in the stock system, with the card and its mounting made up.
/// Whether the stock player was started, and what was mounted.
fn turned_on(card: &Card, there: bool, mounted: bool, mounts: bool) -> (bool, String) {
    let bin = card.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = card.0.join("log");
    let _ = std::fs::remove_file(&log);
    for (name, code) in [("mount", i32::from(!mounts)), ("umount", 0)] {
        let text = format!(
            "#!/bin/sh\necho {name} >> '{}'\nexit {code}\n",
            log.display()
        );
        std::fs::write(bin.join(name), text).unwrap();
        let all = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(bin.join(name), all).unwrap();
    }
    let table = card.0.join("mounts");
    let line = format!("/dev/x {} exfat rw\n", card.0.display());
    std::fs::write(&table, if mounted { line } else { String::new() }).unwrap();
    let lines = std::fs::read_to_string(os("hook.sh"))
        .unwrap()
        .replace("/usr/data/mnt/sd_0", card.0.to_str().unwrap())
        .replace("/proc/mounts", table.to_str().unwrap())
        .replace("[ -b $PART ]", if there { "true" } else { "false" });
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let began = Instant::now();
    let said = Command::new("sh")
        .args(["-c", &format!("{lines}\necho the stock player")])
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "it waits for too long"
    );
    let stock = String::from_utf8_lossy(&said.stdout).contains("the stock player");
    let mounted = std::fs::read_to_string(&log).unwrap_or_default();
    (
        stock,
        mounted.split_whitespace().collect::<Vec<_>>().join(" "),
    )
}

#[test]
fn without_a_card_or_with_a_bad_one_it_is_a_stock_player() {
    let card = Card::new("hook", "");
    let start = |says: &str| std::fs::write(card.file("start.sh"), says).unwrap();
    let no = String::new;
    start("exit 0");
    assert_eq!(turned_on(&card, true, true, true), (false, no()), "DACOS");
    assert_eq!(
        turned_on(&card, false, false, true),
        (true, no()),
        "no card"
    );
    start("exit 1");
    assert_eq!(
        turned_on(&card, true, true, true),
        (true, no()),
        "it gave up"
    );
    start("\u{0}\u{1})(;; if");
    assert_eq!(turned_on(&card, true, true, true), (true, no()), "spoilt");
    std::fs::remove_file(card.file("start.sh")).unwrap();
    assert_eq!(turned_on(&card, true, true, true), (true, no()), "no DACOS");
    // A card that nobody has mounted is, and is left as it was found.
    start("exit 0");
    assert_eq!(turned_on(&card, true, false, true), (false, "mount".into()));
    start("exit 1");
    let both = "mount umount".to_string();
    assert_eq!(turned_on(&card, true, false, true), (true, both));
    std::fs::remove_file(card.file("start.sh")).unwrap();
    assert_eq!(turned_on(&card, true, false, false), (true, "mount".into()));
}

#[test]
fn bluetooth_that_a_crash_left_stopped_is_started_for_the_stock_player() {
    let card = Card::new("bluetooth", "exit 1");
    let bin = card.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["bt_suspend", "bt_resume"] {
        let program = format!(
            "#!/bin/sh\necho {name} >> '{}'\n",
            card.file("told").display()
        );
        std::fs::write(bin.join(name), program).unwrap();
        let all = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(bin.join(name), all).unwrap();
    }
    let rests = card.file("rests");
    let on = || {
        let path = std::env::var("PATH").unwrap();
        let status = Command::new("sh")
            .arg(card.file("start.sh"))
            .env("PATH", format!("{}:{path}", bin.display()))
            .env("DACOS_RESTS", &rests)
            .status();
        assert_eq!(status.unwrap().code(), Some(1));
    };
    let told = || std::fs::read_to_string(card.file("told")).unwrap_or_default();
    on();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(told(), "", "it was not stopped");

    std::fs::write(&rests, "").unwrap();
    on();
    let began = Instant::now();
    while told() != "bt_suspend\nbt_resume\n" {
        assert!(began.elapsed() < Duration::from_secs(5), "{}", told());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!rests.exists());
}

#[test]
fn charging_that_a_crash_left_held_goes_on() {
    let card = Card::new("charger", "exit 1");
    let charger = card.file("charger");
    std::fs::write(&charger, "0").unwrap();
    let status = Command::new("sh")
        .arg(card.file("start.sh"))
        .env("DACOS_CHARGER", &charger)
        .status();
    assert_eq!(status.unwrap().code(), Some(1));
    assert_eq!(std::fs::read_to_string(&charger).unwrap(), "1\n");
}
