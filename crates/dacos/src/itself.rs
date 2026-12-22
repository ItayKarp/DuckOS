//! Whether the DACOS that runs is still the one on the card.
//!
//! The player can read a piece of a file wrong and not say so
//! (docs/hardware.md, 2026-12-22): 2 KiB of the program were wrong in memory,
//! and a thread that came there used the whole processor for a day. A
//! program's pages stay in memory as they were read for as long as it runs.
//! So now and then they are compared with the card, read past that memory. If
//! they differ, DACOS starts itself again once nobody would notice
//! ([`dacos_ui_model::Ending::Again`]).
//!
//! What is not in memory is left alone: it is not in use, and to read it in
//! would push out something that is. On the player a look takes 0.6 s, of
//! which the processor has 40 ms to do.

// Off the player only the tests use this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::io;

pub const PAGE: usize = 4096;
/// Read from the card in pieces of so many pages.
const PIECE: usize = 64;

/// A file as it is in memory and as it is on the card.
pub trait Copies {
    /// Which of its pages are in memory now.
    fn held(&mut self) -> io::Result<Vec<bool>>;
    /// Reads pages from `first` on as programs see them. Returns how many
    /// bytes there were, which is fewer than asked for at the end only.
    fn in_memory(&mut self, first: usize, into: &mut [u8]) -> io::Result<usize>;
    /// The same from the card itself.
    fn on_card(&mut self, first: usize, into: &mut [u8]) -> io::Result<usize>;
}

/// Room for pages that begins where a page does: reading past the memory
/// asks for that.
struct Room {
    bytes: Vec<u8>,
    begin: usize,
}

impl Room {
    fn new() -> Room {
        let bytes = vec![0; (PIECE + 1) * PAGE];
        let begin = bytes.as_ptr().align_offset(PAGE);
        Room { bytes, begin }
    }

    fn pages(&mut self, count: usize) -> &mut [u8] {
        &mut self.bytes[self.begin..][..count * PAGE]
    }
}

/// The first page that is wrong in memory, if any is.
///
/// It may as well be the reading from the card that went wrong this time. So
/// a page counts only if the card says the same three times over, and the
/// memory still says something else.
pub fn wrong_page(copies: &mut dyn Copies) -> io::Result<Option<usize>> {
    let held = copies.held()?;
    let (mut memory, mut card) = (Room::new(), Room::new());
    for (piece, held) in held.chunks(PIECE).enumerate() {
        if !held.contains(&true) {
            continue;
        }
        let first = piece * PIECE;
        let there = copies.on_card(first, card.pages(held.len()))?;
        for (n, _) in held.iter().enumerate().filter(|(_, held)| **held) {
            let got = copies.in_memory(first + n, memory.pages(1))?;
            let card = &card.pages(PIECE)[n * PAGE..there.max(n * PAGE)];
            let same = card.get(..got) == Some(&memory.pages(1)[..got]);
            if !same && is_wrong(copies, first + n, card)? {
                return Ok(Some(first + n));
            }
        }
    }
    Ok(None)
}

/// Looks again at a page that was not the same: `before` begins with what the
/// card said of it.
fn is_wrong(copies: &mut dyn Copies, page: usize, before: &[u8]) -> io::Result<bool> {
    let mut room = Room::new();
    for _ in 0..2 {
        let there = copies.on_card(page, room.pages(1))?;
        if before.get(..there) != Some(&room.pages(1)[..there]) {
            return Ok(false);
        }
    }
    let there = copies.in_memory(page, room.pages(1))?;
    Ok(before.get(..there) != Some(&room.pages(1)[..there]))
}

/// How often DACOS has already started itself again for this, in a row.
const AGAIN: &str = "DACOS_AGAIN";
/// So often and no more: if it is wrong each time, starting again is no cure.
#[cfg(target_os = "linux")]
const MOST: u32 = 3;

pub fn times_again() -> u32 {
    let times = std::env::var(AGAIN).ok();
    times.and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Lets go of what the system remembers of files that nobody uses, and then
/// starts what is given. By then the program that ran is one of those.
const AFRESH: &str = "sync; echo 3 > /proc/sys/vm/drop_caches; exec \"$0\" \"$@\"";

/// The shell that starts this program with the same words again. It takes
/// this one's place, so that whoever started DACOS sees no end of it.
fn afresh(words: impl IntoIterator<Item = std::ffi::OsString>) -> std::process::Command {
    let mut shell = std::process::Command::new("/bin/sh");
    shell.args(["-c", AFRESH]).args(words);
    shell.env(AGAIN, (times_again() + 1).to_string());
    shell
}

/// Starts DACOS again in its own place. Returns only if that failed.
pub fn start_again() -> String {
    use std::os::unix::process::CommandExt;
    let why = afresh(std::env::args_os()).exec();
    format!("starting again: {why}")
}

#[cfg(target_os = "linux")]
pub use player::watch;

#[cfg(target_os = "linux")]
mod player {
    use super::*;

    use std::fs::File;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{FileExt, OpenOptionsExt};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    /// A thread stuck in a wrong place costs battery for this long at most,
    /// and until the player is left alone.
    const EVERY: Duration = Duration::from_secs(15 * 60);

    struct Program {
        usual: File,
        direct: File,
        length: usize,
    }

    impl Program {
        fn open() -> io::Result<Program> {
            // The file that runs, also if it has another name by now.
            let path = "/proc/self/exe";
            let usual = File::open(path)?;
            let direct = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECT)
                .open(path)?;
            let length = usual.metadata()?.len() as usize;
            Ok(Program {
                usual,
                direct,
                length,
            })
        }
    }

    /// Reads until `into` is full or the file is at its end.
    fn read(file: &File, first: usize, into: &mut [u8]) -> io::Result<usize> {
        let mut got = 0;
        while got < into.len() {
            match file.read_at(&mut into[got..], (first * PAGE + got) as u64) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
            // The end, and what is not a whole sector cannot be gone on from.
            if got % 512 != 0 {
                break;
            }
        }
        Ok(got)
    }

    impl Copies for Program {
        fn held(&mut self) -> io::Result<Vec<bool>> {
            let mut held = vec![0u8; self.length.div_ceil(PAGE)];
            // SAFETY: a new mapping of the whole file, only asked about and
            // never read, and taken down again before this returns. `held`
            // has a byte for each of its pages.
            let went = unsafe {
                let map = libc::mmap(
                    std::ptr::null_mut(),
                    self.length,
                    libc::PROT_READ,
                    libc::MAP_SHARED,
                    self.usual.as_raw_fd(),
                    0,
                );
                if map == libc::MAP_FAILED {
                    return Err(io::Error::last_os_error());
                }
                let went = libc::mincore(map, self.length, held.as_mut_ptr().cast());
                let why = io::Error::last_os_error();
                libc::munmap(map, self.length);
                if went < 0 { Err(why) } else { Ok(()) }
            };
            went.map(|()| held.iter().map(|page| page & 1 == 1).collect())
        }

        fn in_memory(&mut self, first: usize, into: &mut [u8]) -> io::Result<usize> {
            read(&self.usual, first, into)
        }

        fn on_card(&mut self, first: usize, into: &mut [u8]) -> io::Result<usize> {
            read(&self.direct, first, into)
        }
    }

    /// Looks now, for `dacos itself`.
    pub fn look() -> io::Result<(usize, usize, Option<usize>)> {
        let mut program = Program::open()?;
        let held = program.held()?;
        let count = held.iter().filter(|held| **held).count();
        Ok((held.len(), count, wrong_page(&mut program)?))
    }

    /// Looks every quarter of an hour, on a thread of its own, and says so in
    /// what it returns when DACOS is to be started again.
    pub fn watch(begin: fn()) -> io::Result<Arc<AtomicBool>> {
        let wrong = Arc::new(AtomicBool::new(false));
        let tell = wrong.clone();
        let mut program = Program::open()?;
        std::thread::Builder::new()
            .name("itself".into())
            .spawn(move || {
                begin();
                loop {
                    std::thread::sleep(EVERY);
                    match wrong_page(&mut program) {
                        Ok(None) => continue,
                        Ok(Some(page)) if times_again() < MOST => {
                            println!(
                                "  the program is wrong in memory at {:#x}: it starts again when the player is left alone",
                                page * PAGE
                            );
                            tell.store(true, Ordering::Relaxed);
                        }
                        Ok(Some(page)) => println!(
                            "  the program is wrong in memory at {:#x}, again; it is left so",
                            page * PAGE
                        ),
                        Err(why) => println!("  the program cannot be compared: {why}"),
                    }
                    break;
                }
            })?;
        Ok(wrong)
    }
}

#[cfg(target_os = "linux")]
pub use player::look;

#[cfg(test)]
mod tests {
    use super::*;

    /// A file on a card that sometimes reads wrong.
    struct Pretend {
        card: Vec<u8>,
        memory: Vec<u8>,
        held: Vec<bool>,
        /// Which readings from the card go wrong, counted from 0.
        slips: Vec<usize>,
        read: usize,
        asked: Vec<usize>,
    }

    impl Pretend {
        fn new(length: usize) -> Pretend {
            let card: Vec<u8> = (0..length).map(|i| (i / 7 + i / PAGE) as u8).collect();
            Pretend {
                memory: card.clone(),
                card,
                held: vec![true; length.div_ceil(PAGE)],
                slips: Vec::new(),
                read: 0,
                asked: Vec::new(),
            }
        }

        /// As it was on the player: the second half of a page is what comes
        /// 2 KiB later.
        fn spoil(&mut self, page: usize) {
            let half = page * PAGE + PAGE / 2;
            let later = self.card[half + PAGE / 2..][..PAGE / 2].to_vec();
            self.memory[half..][..PAGE / 2].copy_from_slice(&later);
        }
    }

    fn part(of: &[u8], first: usize, into: &mut [u8]) -> usize {
        let from = &of[(first * PAGE).min(of.len())..];
        let length = from.len().min(into.len());
        into[..length].copy_from_slice(&from[..length]);
        length
    }

    impl Copies for Pretend {
        fn held(&mut self) -> io::Result<Vec<bool>> {
            Ok(self.held.clone())
        }
        fn in_memory(&mut self, first: usize, into: &mut [u8]) -> io::Result<usize> {
            assert!(self.held[first], "it would be read in");
            Ok(part(&self.memory, first, into))
        }
        fn on_card(&mut self, first: usize, into: &mut [u8]) -> io::Result<usize> {
            assert_eq!(into.as_ptr().align_offset(PAGE), 0);
            self.asked.push(first);
            let length = part(&self.card, first, into);
            if self.slips.contains(&self.read) {
                into[100] ^= 0x40;
            }
            self.read += 1;
            Ok(length)
        }
    }

    #[test]
    fn a_page_that_is_wrong_in_memory_is_found() {
        // Not a whole number of pages, nor of pieces.
        let length = 150 * PAGE + 1234;
        assert_eq!(wrong_page(&mut Pretend::new(length)).unwrap(), None);
        for page in [0, 63, 64, 149] {
            let mut file = Pretend::new(length);
            file.spoil(page.min(148));
            assert_eq!(wrong_page(&mut file).unwrap(), Some(page.min(148)));
        }
        // The very last byte.
        let mut file = Pretend::new(length);
        *file.memory.last_mut().unwrap() ^= 1;
        assert_eq!(wrong_page(&mut file).unwrap(), Some(150));
    }

    #[test]
    fn a_reading_that_goes_wrong_now_is_not_taken_for_it() {
        for slips in [vec![0], vec![1], vec![2], vec![0, 1], vec![0, 2]] {
            let mut file = Pretend::new(200 * PAGE);
            file.slips = slips.clone();
            assert_eq!(wrong_page(&mut file).unwrap(), None, "{slips:?}");
        }
        // The page behind it is found all the same.
        let mut file = Pretend::new(200 * PAGE);
        file.slips = vec![0];
        file.spoil(9);
        assert_eq!(wrong_page(&mut file).unwrap(), Some(9));
    }

    #[test]
    fn what_is_not_in_memory_is_left_alone() {
        let mut file = Pretend::new(200 * PAGE);
        file.held = (0..200).map(|page| page == 70).collect();
        file.spoil(20);
        assert_eq!(wrong_page(&mut file).unwrap(), None);
        assert_eq!(file.asked, [64], "one piece of the card");
        file.spoil(70);
        assert_eq!(wrong_page(&mut file).unwrap(), Some(70));
    }

    #[test]
    fn it_is_started_again_with_the_same_words_and_counted() {
        let words = ["/bin/echo", "run", "--music", "/a card/it's"];
        let said = afresh(words.map(Into::into)).output().unwrap();
        assert!(said.status.success());
        let said = String::from_utf8(said.stdout).unwrap();
        assert_eq!(said, "run --music /a card/it's\n");
        let said = afresh(["/bin/sh", "-c", "echo $DACOS_AGAIN"].map(Into::into));
        let said = { said }.output().unwrap();
        assert_eq!(said.stdout, b"1\n");
    }
}
