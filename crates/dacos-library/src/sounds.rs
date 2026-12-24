//! How the songs sound: the numbers `dacos-listen` made of each, kept on the
//! card.
//!
//! ```text
//! "DACSND1\0"  u32 the network that made them  u32 numbers for a song (n)
//! then for each song:
//! u32 track id   n x i16   u32 checksum of the two
//! ```
//!
//! All numbers are little-endian. A song is added at the end as soon as it
//! has been listened to, so that no more than one is lost when the power
//! goes; a line that is cut off or damaged is left out, and listened to
//! again. A song in which nothing could be heard has only zeros.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"DACSND1\0";
const HEAD: usize = 16;
/// More numbers than this for a song is no file of ours.
const MOST: usize = 4096;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sounds {
    /// The network that listened. The numbers of two cannot be compared.
    pub network: u32,
    /// Numbers for each song.
    pub numbers: usize,
    at: HashMap<u32, usize>,
    all: Vec<i16>,
}

/// FNV-1a: enough to tell half a line from a whole one.
pub(crate) fn checksum(bytes: &[u8]) -> u32 {
    let mix = |sum: u32, &b: &u8| (sum ^ u32::from(b)).wrapping_mul(0x0100_0193);
    bytes.iter().fold(0x811c_9dc5, mix)
}

fn head(network: u32, numbers: usize) -> Vec<u8> {
    let mut head = MAGIC.to_vec();
    head.extend(network.to_le_bytes());
    head.extend((numbers as u32).to_le_bytes());
    head
}

fn line(track: u32, sound: &[i16]) -> Vec<u8> {
    let mut line = track.to_le_bytes().to_vec();
    line.extend(sound.iter().flat_map(|n| n.to_le_bytes()));
    let sum = checksum(&line);
    line.extend(sum.to_le_bytes());
    line
}

impl Sounds {
    /// None yet, of a network that gives so many numbers for a song.
    pub fn new(network: u32, numbers: usize) -> Sounds {
        Sounds {
            network,
            numbers,
            ..Sounds::default()
        }
    }

    /// Songs that were listened to, whatever came of it.
    pub fn len(&self) -> usize {
        self.at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    /// It was listened to, whatever came of it.
    pub fn knows(&self, track: u32) -> bool {
        self.at.contains_key(&track)
    }

    /// How a song sounds, if that is known.
    pub fn of(&self, track: u32) -> Option<&[i16]> {
        let sound = &self.all[*self.at.get(&track)?..][..self.numbers];
        sound.iter().any(|&n| n != 0).then_some(sound)
    }

    pub fn insert(&mut self, track: u32, sound: &[i16]) {
        assert_eq!(sound.len(), self.numbers);
        match self.at.get(&track) {
            Some(&at) => self.all[at..at + self.numbers].copy_from_slice(sound),
            None => {
                self.at.insert(track, self.all.len());
                self.all.extend(sound);
            }
        }
    }

    /// Reads what is kept. No file is no songs.
    pub fn read(path: &Path) -> Result<Sounds, String> {
        let said = |why: String| format!("{}: {why}", path.display());
        let mut file = match std::fs::File::open(path) {
            Ok(file) => std::io::BufReader::new(file),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Sounds::default()),
            Err(e) => return Err(said(e.to_string())),
        };
        let mut head = [0; HEAD];
        file.read_exact(&mut head)
            .map_err(|_| said("cut off at its beginning".into()))?;
        let number = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap());
        let numbers = number(12) as usize;
        if &head[..8] != MAGIC || numbers == 0 || numbers > MOST {
            return Err(said("not how songs sound".into()));
        }
        let mut sounds = Sounds::new(number(8), numbers);
        let mut line = vec![0; numbers * 2 + 8];
        let mut sound = vec![0; numbers];
        loop {
            match file.read_exact(&mut line) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(sounds),
                Err(e) => return Err(said(e.to_string())),
            }
            let (body, sum) = line.split_at(line.len() - 4);
            if sum != checksum(body).to_le_bytes() {
                continue;
            }
            for (to, two) in sound.iter_mut().zip(body[4..].as_chunks::<2>().0) {
                *to = i16::from_le_bytes(*two);
            }
            sounds.insert(u32::from_le_bytes(body[..4].try_into().unwrap()), &sound);
        }
    }

    /// Adds a song, here and in the file. A file of another network, or that
    /// cannot be understood, is begun anew.
    pub fn keep(&mut self, path: &Path, track: u32, sound: &[i16]) -> Result<(), String> {
        let said = |e: std::io::Error| format!("{}: {e}", path.display());
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(said)?;
        let head = head(self.network, self.numbers);
        let mut there = vec![0; HEAD];
        let ours = file.read_exact(&mut there).is_ok() && there == head;
        let each = (self.numbers * 2 + 8) as u64;
        let length = file.metadata().map_err(said)?.len();
        // After the last whole line, over what may be left of a torn one.
        let end = if ours {
            HEAD as u64 + (length - HEAD as u64) / each * each
        } else {
            file.rewind().map_err(said)?;
            file.write_all(&head).map_err(said)?;
            HEAD as u64
        };
        if end < length {
            file.set_len(end).map_err(said)?;
        }
        file.seek(SeekFrom::Start(end)).map_err(said)?;
        file.write_all(&line(track, sound)).map_err(said)?;
        file.sync_data().map_err(said)?;
        self.insert(track, sound);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn file(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("dacos-sounds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn songs_are_kept_one_by_one_and_found_again() {
        let path = file("kept");
        assert_eq!(Sounds::read(&path).unwrap(), Sounds::default());
        let mut sounds = Sounds::new(7, 3);
        sounds.keep(&path, 40, &[1, -2, 3]).unwrap();
        sounds.keep(&path, 2, &[0, 0, 0]).unwrap();
        sounds.keep(&path, 9, &[-4, 5, i16::MIN]).unwrap();
        // Listened to again.
        sounds.keep(&path, 40, &[8, 8, 8]).unwrap();
        let read = Sounds::read(&path).unwrap();
        assert_eq!((read.network, read.numbers, read.len()), (7, 3, 3));
        assert_eq!(read.of(40), Some(&[8, 8, 8][..]));
        assert_eq!(read.of(9), Some(&[-4, 5, i16::MIN][..]));
        assert_eq!(read.of(2), None, "nothing was heard in it");
        assert!(read.knows(2) && !read.knows(3));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_torn_or_damaged_line_costs_one_song() {
        let path = file("torn");
        let mut sounds = Sounds::new(7, 3);
        for track in 1..=3 {
            sounds.keep(&path, track, &[track as i16, 1, 1]).unwrap();
        }
        let whole = std::fs::read(&path).unwrap();
        // The power went in the middle of the third.
        std::fs::write(&path, &whole[..whole.len() - 5]).unwrap();
        let mut read = Sounds::read(&path).unwrap();
        assert_eq!(read.len(), 2);
        read.keep(&path, 3, &[3, 1, 1]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), whole);
        // One was read or written wrong.
        let mut wrong = whole.clone();
        wrong[HEAD + 5] ^= 1;
        std::fs::write(&path, wrong).unwrap();
        let read = Sounds::read(&path).unwrap();
        assert!(!read.knows(1) && read.knows(2) && read.knows(3));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn another_network_begins_anew() {
        let path = file("anew");
        Sounds::new(7, 3).keep(&path, 1, &[1, 1, 1]).unwrap();
        Sounds::new(8, 2).keep(&path, 5, &[2, 2]).unwrap();
        let read = Sounds::read(&path).unwrap();
        assert_eq!((read.network, read.len()), (8, 1));
        std::fs::write(&path, "something else, and longer than its head").unwrap();
        assert!(Sounds::read(&path).is_err());
        Sounds::new(8, 2).keep(&path, 5, &[2, 2]).unwrap();
        assert_eq!(Sounds::read(&path).unwrap().len(), 1);
        std::fs::remove_file(path).unwrap();
    }
}
