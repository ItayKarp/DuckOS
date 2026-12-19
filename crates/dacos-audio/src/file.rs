//! A music file, read past the system's cache.
//!
//! The player has 57 MB of memory, and DACOS runs from the card. Read the
//! usual way, every song also goes through the system's cache, which makes
//! room for it by dropping parts of the program; they have to be read from
//! the card again when they are next needed, in the middle of a slide. On
//! the player (2026-12-19), with music being read beside it, opening screens
//! waited for the card 30 to 98 times and up to 0.3 s for one frame; with
//! the same music read past the cache, once at the most.
//!
//! Nothing is lost by it: a song is read once, from the start to the end.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;

use symphonia::core::io::MediaSource;

/// Where a read past the cache may start, in the file and in memory, and
/// what its length is a multiple of. The card asks for 512 bytes, the file
/// system at most for this.
const ALIGN: usize = 4096;
/// What is read at a time: about half a second of a FLAC file, 10 ms of the
/// card.
const BLOCK: usize = 64 * 1024;

pub struct MusicFile {
    file: File,
    len: u64,
    /// Room for a block, wherever in it the aligned part begins.
    room: Vec<u8>,
    /// Where in the file the block in `room` begins, and how much it holds.
    start: u64,
    held: usize,
    /// Where the next read is from.
    at: u64,
    /// Whether the cache is gone past. Not every file system lets it be.
    past_cache: bool,
}

impl MusicFile {
    pub fn open(path: &Path) -> io::Result<MusicFile> {
        let past = File::options()
            .read(true)
            .custom_flags(PAST_CACHE)
            .open(path);
        let (file, past_cache) = match past {
            Ok(file) => (file, PAST_CACHE != 0),
            Err(e) if e.kind() == ErrorKind::InvalidInput => (File::open(path)?, false),
            Err(e) => return Err(e),
        };
        Ok(MusicFile {
            len: file.metadata()?.len(),
            file,
            room: vec![0; BLOCK + ALIGN],
            start: 0,
            held: 0,
            at: 0,
            past_cache,
        })
    }

    /// Where in `room` the aligned part is.
    fn block(&self) -> Range<usize> {
        let skip = self.room.as_ptr().align_offset(ALIGN);
        skip..skip + BLOCK
    }

    /// Reads the block that `at` is in.
    fn fill(&mut self) -> io::Result<()> {
        let start = self.at - self.at % ALIGN as u64;
        self.held = 0;
        self.start = start;
        let block = self.block();
        loop {
            match self.file.read_at(&mut self.room[block.clone()], start) {
                Ok(held) => {
                    self.held = held;
                    return Ok(());
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::InvalidInput && self.past_cache => {
                    through_cache(&self.file)?;
                    self.past_cache = false;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl Read for MusicFile {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.at >= self.len {
            return Ok(0);
        }
        let held = self.start..self.start + self.held as u64;
        if !held.contains(&self.at) {
            self.fill()?;
        }
        let from = (self.at - self.start) as usize;
        let n = out.len().min(self.held.saturating_sub(from));
        out[..n].copy_from_slice(&self.room[self.block()][from..from + n]);
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for MusicFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
        };
        self.at = at.ok_or(ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

impl MediaSource for MusicFile {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

#[cfg(target_os = "linux")]
const PAST_CACHE: i32 = libc::O_DIRECT;
#[cfg(not(target_os = "linux"))]
const PAST_CACHE: i32 = 0;

/// Has `file` read the usual way from here on.
#[cfg(target_os = "linux")]
fn through_cache(file: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY: an open file, and a plain number.
    match unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, 0) } {
        -1 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}
#[cfg(not(target_os = "linux"))]
fn through_cache(_: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read in odd pieces and from odd places, it is the file it should be,
    /// to the last byte.
    #[test]
    fn it_reads_what_the_file_holds() {
        let path = std::env::temp_dir().join(format!("dacos-file-{}", std::process::id()));
        for len in [0, 1, ALIGN, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK + 777] {
            let want: Vec<u8> = (0..len).map(|i| (i * 31 + i / 251) as u8).collect();
            std::fs::write(&path, &want).unwrap();
            let mut file = MusicFile::open(&path).unwrap();
            assert_eq!(file.byte_len(), Some(len as u64));
            let mut got = Vec::new();
            let mut piece = [0; 1013];
            loop {
                match file.read(&mut piece).unwrap() {
                    0 => break,
                    n => got.extend_from_slice(&piece[..n]),
                }
            }
            assert!(got == want, "{len} bytes");

            for from in [0, len / 3, len / 2, len.saturating_sub(5), len] {
                assert_eq!(
                    file.seek(SeekFrom::Start(from as u64)).unwrap(),
                    from as u64
                );
                got.clear();
                file.read_to_end(&mut got).unwrap();
                assert!(got == want[from..], "{len} bytes from {from}");
            }
            let end = file.seek(SeekFrom::End(0)).unwrap();
            assert_eq!(end, len as u64);
            assert!(file.seek(SeekFrom::Current(-(len as i64) - 1)).is_err());
            file.seek(SeekFrom::Start(len as u64 + 9)).unwrap();
            assert_eq!(file.read(&mut piece).unwrap(), 0, "past the end");
        }
        std::fs::remove_file(&path).unwrap();
        assert!(MusicFile::open(&path).is_err());
    }
}
