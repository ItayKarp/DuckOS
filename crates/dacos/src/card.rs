//! Whether the card can be written, and what is done when it cannot.
//!
//! The player can read a piece of the card wrong (docs/hardware.md,
//! 2026-12-23). If that was a piece of the card's own table, the system takes
//! the card for broken and stops all writing to it, plays included, until it
//! is mounted again. So DACOS looks every few seconds, lets go of what was
//! read wrong and has the card made writable again.
//!
//! The card may really be broken, and writing would then make it worse. So
//! it is tried three times in a day and no more; after that the listener is
//! told, and the card is left as the system wants it.

// Off the player only the tests use most of this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MOUNTS: &str = "/proc/mounts";
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How long after the try before it each try is made. There are no more.
const TRIES: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_secs(60),
    Duration::from_secs(600),
];
/// Tries longer ago than this do not count any more.
const FORGOTTEN: Duration = Duration::from_secs(86_400);

/// The card cannot be written, and DACOS could not change that.
static STUCK: AtomicBool = AtomicBool::new(false);

pub fn is_stuck() -> bool {
    STUCK.load(Ordering::Relaxed)
}

/// What is mounted where, as the system tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mount {
    device: String,
    folder: PathBuf,
    read_only: bool,
}

/// The one `path` is on, of those in `mounts`.
fn mount_of(path: &Path, mounts: &str) -> Option<Mount> {
    let of_line = |line: &str| {
        let mut words = line.split(' ');
        let (device, folder) = (words.next()?, words.next()?);
        let options = words.nth(1)?;
        Some(Mount {
            device: device.to_string(),
            folder: folder.replace("\\040", " ").into(),
            read_only: options.split(',').any(|option| option == "ro"),
        })
    };
    let on = mounts.lines().filter_map(of_line);
    // Of two at one place the later one is seen.
    on.filter(|mount| path.starts_with(&mount.folder))
        .max_by_key(|mount| mount.folder.components().count())
}

fn mount_now(path: &Path) -> Option<Mount> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    mount_of(&path, &std::fs::read_to_string(MOUNTS).ok()?)
}

/// Whether what is written at `path` gets to the card. A file that was open
/// before the writing stopped may still take it, and lose it.
pub fn is_writable(path: &Path) -> bool {
    !mount_now(path).is_some_and(|mount| mount.read_only)
}

/// A card that may have to be made writable.
trait Card {
    fn is_writable(&self) -> bool;
    fn mend(&self) -> Result<(), String>;
}

struct RealCard(PathBuf);

impl Card for RealCard {
    fn is_writable(&self) -> bool {
        is_writable(&self.0)
    }

    fn mend(&self) -> Result<(), String> {
        let mount = mount_now(&self.0).ok_or("it is not mounted")?;
        // Never the player's own memory.
        if !mount.device.starts_with("/dev/mmcblk") {
            return Err(format!("{} is not a card", mount.device));
        }
        // What was read wrong is still in memory, and would be believed again.
        std::fs::write("/proc/sys/vm/drop_caches", "3").map_err(|e| format!("drop_caches: {e}"))?;
        let went = Command::new("mount")
            .args(["-o", "remount,rw"])
            .arg(&mount.folder)
            .output()
            .map_err(|e| format!("mount: {e}"))?;
        if !went.status.success() {
            let why = String::from_utf8_lossy(&went.stderr);
            return Err(format!("mount: {}", why.trim()));
        }
        Ok(())
    }
}

/// Looks after one card.
struct Watch {
    /// It is DACOS's to mend: it is there alone, or the card could be written
    /// before. One that somebody mounted read-only is left as it is.
    ours: bool,
    tries: Vec<Instant>,
}

impl Watch {
    /// Looks at the card, and mends it if that is to be done now. Returns
    /// whether it cannot be written and nothing more is done about it soon.
    fn look(&mut self, card: &dyn Card, now: Instant) -> bool {
        if card.is_writable() {
            self.ours = true;
            return false;
        }
        if !self.ours {
            return true;
        }
        self.tries
            .retain(|&at| now.saturating_duration_since(at) < FORGOTTEN);
        let Some(&wait) = TRIES.get(self.tries.len()) else {
            return true;
        };
        let since = self
            .tries
            .last()
            .map(|&at| now.saturating_duration_since(at));
        if since.is_some_and(|since| since < wait) {
            return true;
        }
        self.tries.push(now);
        let went = card.mend();
        let writable = card.is_writable();
        match went {
            _ if writable => println!("card     could not be written; it can again"),
            Ok(()) => println!("card     cannot be written, and still not after mounting it again"),
            Err(why) => println!("card     cannot be written, nor mounted again: {why}"),
        }
        !writable
    }
}

/// Looks at the card `folder` is on now, and from here on from a thread, on
/// which `begin` is run first.
pub fn watch(folder: &Path, alone: bool, begin: impl FnOnce() + Send + 'static) {
    let card = RealCard(folder.to_path_buf());
    let mut watch = Watch {
        ours: alone,
        tries: Vec::new(),
    };
    STUCK.store(watch.look(&card, Instant::now()), Ordering::Relaxed);
    let thread = std::thread::Builder::new().name("dacos-card".into());
    let started = thread.spawn(move || {
        begin();
        loop {
            std::thread::sleep(LOOK_EVERY);
            STUCK.store(watch.look(&card, Instant::now()), Ordering::Relaxed);
        }
    });
    if let Err(why) = started {
        println!("card     is not looked after: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const PLAYER: &str = "\
/dev/root / squashfs ro,relatime 0 0
/dev/ubi0_0 /usr/data ubifs rw,relatime 0 0
/dev/mmcblk0p1 /usr/data/mnt/sd_0 exfat rw,relatime,errors=remount-ro 0 0
";

    #[test]
    fn a_card_that_went_read_only_is_told_from_one_that_did_not() {
        let data = Path::new("/usr/data/mnt/sd_0/.dacos");
        let mount = mount_of(data, PLAYER).unwrap();
        assert_eq!(mount.device, "/dev/mmcblk0p1");
        assert_eq!(mount.folder, Path::new("/usr/data/mnt/sd_0"));
        assert!(!mount.read_only, "errors=remount-ro is not ro");
        let after = PLAYER.replace("exfat rw", "exfat ro");
        assert!(mount_of(data, &after).unwrap().read_only);
        // The player's own memory is another matter, and so is its system.
        let own = mount_of(Path::new("/usr/data/dacos"), &after).unwrap();
        assert!(!own.read_only && own.device == "/dev/ubi0_0");
        assert!(mount_of(Path::new("/usr/bin"), PLAYER).unwrap().read_only);
        let spaced = "/dev/mmcblk0p1 /mnt/my\\040card exfat ro 0 0\n";
        let mount = mount_of(Path::new("/mnt/my card/a"), spaced).unwrap();
        assert_eq!(mount.folder, Path::new("/mnt/my card"));
    }

    #[derive(Default)]
    struct FakeCard {
        writable: Cell<bool>,
        can_be_mended: Cell<bool>,
        mended: Cell<u32>,
    }

    impl Card for FakeCard {
        fn is_writable(&self) -> bool {
            self.writable.get()
        }
        fn mend(&self) -> Result<(), String> {
            self.mended.set(self.mended.get() + 1);
            self.writable.set(self.can_be_mended.get());
            Ok(())
        }
    }

    fn watching(ours: bool) -> Watch {
        Watch {
            ours,
            tries: Vec::new(),
        }
    }

    #[test]
    fn a_card_that_went_read_only_is_made_writable_at_once() {
        let (card, mut watch) = (FakeCard::default(), watching(false));
        card.writable.set(true);
        card.can_be_mended.set(true);
        assert!(!watch.look(&card, Instant::now()));
        assert_eq!(card.mended.get(), 0);
        card.writable.set(false);
        assert!(!watch.look(&card, Instant::now()), "nobody has to know");
        assert_eq!(card.mended.get(), 1);
    }

    #[test]
    fn a_card_that_stays_read_only_is_tried_three_times_a_day() {
        let (card, mut watch) = (FakeCard::default(), watching(true));
        let start = Instant::now();
        let after = |s| start + Duration::from_secs(s);
        let mut tried = Vec::new();
        for s in (0..86_000).step_by(5) {
            let before = card.mended.get();
            assert!(watch.look(&card, after(s)), "the listener is told");
            if card.mended.get() > before {
                tried.push(s);
            }
        }
        assert_eq!(tried, [0, 60, 660]);
        // Mended by somebody else, it is well again.
        card.writable.set(true);
        assert!(!watch.look(&card, after(86_100)));
        // The day after it may be tried again.
        card.writable.set(false);
        card.can_be_mended.set(true);
        assert!(!watch.look(&card, after(200_000)));
        assert_eq!(card.mended.get(), 4);
    }

    #[test]
    fn a_card_somebody_mounted_read_only_is_left_alone() {
        let (card, mut watch) = (FakeCard::default(), watching(false));
        card.can_be_mended.set(true);
        assert!(watch.look(&card, Instant::now()));
        assert_eq!(card.mended.get(), 0);
    }
}
