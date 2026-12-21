//! One song, from its source to its place on the card.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use dacos_library::added::{self, Added, Entry};
use dacos_library::{LibIndex, art, tags};

use crate::card;
use crate::place;
use crate::source::{Key, Song, Source, Trouble};

/// The most of a song that is in memory at a time, and how often what came
/// is brought onto the card.
pub const PIECE: usize = 512 * 1024;
/// This much stays free on the card.
pub const KEEP_FREE: u64 = 64 << 20;
/// The kinds of file DACOS plays.
pub const PLAYED: [&str; 3] = ["flac", "mp3", "wav"];

pub struct Config {
    /// The folder the music is in. `.dacos` is in it.
    pub music: PathBuf,
    /// The library index.
    pub index: PathBuf,
    /// How long after no answer it is tried again: the first time, the
    /// second, and from then on.
    pub again: [Duration; 3],
    /// How many bytes are free there.
    pub free: fn(&Path) -> io::Result<u64>,
    /// Unix seconds.
    pub now: fn() -> u32,
    /// Called first on the thread: to have it give way to the music.
    pub begin: fn(),
}

impl Config {
    pub fn new(music: PathBuf, index: PathBuf, now: fn() -> u32, begin: fn()) -> Config {
        Config {
            music,
            index,
            again: [1, 5, 30].map(|minutes| Duration::from_secs(minutes * 60)),
            free: card::free_on,
            now,
            begin,
        }
    }

    pub(crate) fn queue(&self) -> PathBuf {
        self.music.join(".dacos/downloads")
    }

    fn incoming(&self) -> PathBuf {
        self.music.join(".dacos/incoming")
    }
}

pub(crate) struct Job {
    pub config: Config,
    /// The unfinished songs that were written since DACOS started. What is
    /// left of one from before may end in something that never reached the
    /// card.
    begun: HashSet<PathBuf>,
}

/// The name of an unfinished song: the same at every start.
fn part_name(song: &Song) -> String {
    let Key { source, song: name } = &song.key;
    let bytes = source.bytes().chain([0]).chain(name.bytes());
    // FNV-1a.
    let hash = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}.{}", place::safe(&song.kind, "song"))
}

/// The file begins as one of its kind does. The tags are read by the ending
/// of its name, and an MP3 is looked for anywhere in a file, as some begin
/// with other things: a film may pass for one.
fn is_kind(path: &Path, kind: &str) -> io::Result<bool> {
    let mut start = Vec::new();
    File::open(path)?.take(12).read_to_end(&mut start)?;
    let tagged = start.starts_with(b"ID3");
    Ok(match kind {
        "flac" => tagged || start.starts_with(b"fLaC"),
        "wav" => start.starts_with(b"RIFF") && start.ends_with(b"WAVE"),
        "mp3" => {
            let others: [&[u8]; 4] = [b"fLaC", b"RIFF", b"OggS", b"<"];
            let other = others.iter().any(|other| start.starts_with(other));
            !other && start.get(4..8) != Some(b"ftyp")
        }
        _ => false,
    })
}

impl Job {
    pub fn new(config: Config) -> Job {
        Job {
            config,
            begun: HashSet::new(),
        }
    }

    /// Fetches a song, checks it and gives it its place, which is returned.
    /// `so_far` is told how many bytes there are, and may end it. With `bare`
    /// it does without a cover that the source does not answer for.
    ///
    /// Whatever ends it, also the power: the song is whole in its place or
    /// not there at all, and begun again it goes on.
    pub fn run(
        &mut self,
        source: &mut dyn Source,
        song: &Song,
        bare: bool,
        so_far: &mut dyn FnMut(u64) -> Result<(), Trouble>,
    ) -> Result<PathBuf, Trouble> {
        let kind = song.kind.to_ascii_lowercase();
        if !PLAYED.contains(&kind.as_str()) {
            return Err(Trouble::CannotPlay);
        }
        let music = self.config.music.clone();
        let part = self.config.incoming().join(part_name(song));
        // It was given its place, and the power went before the queue was
        // told.
        let added = Added::of(&music);
        if let Some(entry) = added.fetched(&song.key.source, &song.key.song) {
            let path = music.join(&entry.path);
            if std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == entry.size) {
                return Ok(path);
            }
        }

        self.fetch(source, song, &part, so_far)?;
        let damaged = || {
            let _ = std::fs::remove_file(&part);
            Trouble::Damaged
        };
        if !is_kind(&part, &kind).map_err(|why| self.trouble(&why, 0))? {
            return Err(damaged());
        }
        let mut tags = tags::read(&part).map_err(|_| damaged())?;

        // What the source says stands in for what the file does not.
        let mut entry = Entry {
            size: song.size,
            source: song.key.source.clone(),
            song: song.key.song.clone(),
            time: (self.config.now)(),
            ..Entry::default()
        };
        if tags.title.is_empty() {
            entry.title.clone_from(&song.title);
            tags.title.clone_from(&song.title);
        }
        if tags.artist.is_empty() && tags.album_artist.is_empty() {
            entry.artist.clone_from(&song.artist);
            tags.artist.clone_from(&song.artist);
        }
        if tags.album.is_empty() {
            // A single: an album by the song's name, so that its cover is its
            // own.
            entry.album.clone_from(&tags.title);
            tags.album.clone_from(&tags.title);
        }

        if let Some(twin) = self.twin(&part, song.size) {
            entry.path = twin;
            self.remember(&entry)?;
            let _ = std::fs::remove_file(&part);
            return Ok(music.join(&entry.path));
        }

        let (folder, name) = place::of(&tags, &kind);
        let folder = music.join(folder);
        self.card_is_there()?;
        std::fs::create_dir_all(&folder).map_err(|why| self.trouble(&why, 0))?;
        if !art::has_picture(&part, &folder) {
            match self.cover(source, song, &folder) {
                Err(why) if !bare || !why.passes() => return Err(why),
                _ => {}
            }
        }

        let path = place::free(&folder, &name);
        let within = path.strip_prefix(&music).expect("it is in the folder");
        entry.path = within.to_string_lossy().into_owned();
        // First what is known of it and then the song: without its names it
        // would be in the library as someone else's.
        self.remember(&entry)?;
        card::name(&part, &path).map_err(|why| self.trouble(&why, 0))?;
        self.begun.remove(&part);
        Ok(path)
    }

    /// Has the whole song in `part`, on the card.
    fn fetch(
        &mut self,
        source: &mut dyn Source,
        song: &Song,
        part: &Path,
        so_far: &mut dyn FnMut(u64) -> Result<(), Trouble>,
    ) -> Result<(), Trouble> {
        const STEP: u64 = PIECE as u64;
        self.card_is_there()?;
        match std::fs::create_dir(self.config.incoming()) {
            Err(why) if why.kind() != ErrorKind::AlreadyExists => {
                return Err(self.trouble(&why, 0));
            }
            _ => {}
        }
        let there = std::fs::metadata(part).map_or(0, |m| m.len());
        let mut have = match self.begun.contains(part) {
            _ if there > song.size => 0,
            true if there == song.size => there,
            true => there / STEP * STEP,
            false => (there / STEP).saturating_sub(1) * STEP,
        };
        let left = song.size - have;
        let free =
            (self.config.free)(&self.config.music).map_err(|why| self.trouble(&why, left))?;
        let short = (left + KEEP_FREE).saturating_sub(free);
        if left > 0 && short > 0 {
            return Err(Trouble::NoRoom(short.div_ceil(1_000_000)));
        }
        so_far(have)?;

        let open = || -> io::Result<File> {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(part)?;
            file.set_len(have)?;
            file.seek(SeekFrom::Start(have))?;
            Ok(file)
        };
        let mut file = open().map_err(|why| self.trouble(&why, left))?;
        self.begun.insert(part.to_path_buf());
        if left > 0 {
            let from = have;
            let mut more = |piece: &[u8]| {
                let now = have + piece.len() as u64;
                if now > song.size {
                    return Err(Trouble::Damaged);
                }
                let write = |file: &mut File| -> io::Result<()> {
                    file.write_all(piece)?;
                    card::moment();
                    if have / STEP != now / STEP {
                        file.sync_data()?;
                        card::forget(file);
                        card::moment();
                    }
                    Ok(())
                };
                write(&mut file).map_err(|why| self.trouble(&why, song.size - have))?;
                have = now;
                so_far(have)
            };
            let fetched = source.fetch(song, from, &mut more);
            let fetched = match fetched {
                Ok(()) if have < song.size => Err(Trouble::Damaged),
                other => other,
            };
            if fetched == Err(Trouble::Damaged) {
                let _ = std::fs::remove_file(part);
            }
            fetched?;
        }
        file.sync_all().map_err(|why| self.trouble(&why, 0))?;
        card::forget(&file);
        card::moment();
        Ok(())
    }

    /// The same song to the byte, if it is on the card: its path in the music
    /// folder.
    fn twin(&self, part: &Path, size: u64) -> Option<String> {
        let index = LibIndex::read(&self.config.index).ok()?;
        let mut candidates = index
            .tracks
            .into_iter()
            .filter(|t| !t.missing && !t.path.is_empty() && t.size == size);
        let same = |path: &str| card::same(part, &self.config.music.join(path)).unwrap_or(false);
        candidates.find(|t| same(&t.path)).map(|t| t.path)
    }

    /// Puts the first of the source's pictures that DACOS can show into the
    /// album's folder. That there is none is no trouble.
    fn cover(&self, source: &mut dyn Source, song: &Song, folder: &Path) -> Result<(), Trouble> {
        /// No source has so many.
        const MOST: usize = 8;
        for nth in 0..MOST {
            let Some(picture) = source.cover(song, nth)? else {
                break;
            };
            if art::shows(&picture).is_err() {
                continue;
            }
            let png = picture.starts_with(b"\x89PNG");
            let path = folder.join(if png { "cover.png" } else { "cover.jpg" });
            if std::fs::symlink_metadata(&path).is_ok() {
                // One that cannot be shown, and is not ours to replace.
                break;
            }
            let unfinished = self.config.incoming().join("cover");
            card::write(&unfinished, &picture)
                .and_then(|()| card::name(&unfinished, &path))
                .map_err(|why| self.trouble(&why, 0))?;
            break;
        }
        Ok(())
    }

    /// Without the card there is an empty folder where it was, in the
    /// player's own memory. Nothing must be put there, so `.dacos` is never
    /// made here: whoever keeps the library has made it.
    fn card_is_there(&self) -> Result<(), Trouble> {
        let there = self.config.music.join(".dacos").is_dir();
        there.then_some(()).ok_or(Trouble::Card)
    }

    fn remember(&self, entry: &Entry) -> Result<(), Trouble> {
        self.card_is_there()?;
        card::moment();
        added::add(&self.config.music, entry).map_err(|why| self.trouble(&why, 0))?;
        card::moment();
        Ok(())
    }

    /// What it means that the card said this, with `left` bytes to come.
    fn trouble(&self, why: &io::Error, left: u64) -> Trouble {
        match why.kind() {
            ErrorKind::StorageFull => {
                let free = (self.config.free)(&self.config.music).unwrap_or(0);
                let short = (left + KEEP_FREE).saturating_sub(free).max(1);
                Trouble::NoRoom(short.div_ceil(1_000_000))
            }
            _ => {
                println!("  the card, for a song that is fetched: {why}");
                Trouble::Card
            }
        }
    }

    /// Deletes what is left of songs that are not in the queue any more.
    pub fn tidy<'a>(&mut self, songs: impl Iterator<Item = &'a Song>) {
        let wanted: HashSet<String> = songs.map(part_name).collect();
        let Ok(entries) = std::fs::read_dir(self.config.incoming()) else {
            return;
        };
        for entry in entries.flatten() {
            if !wanted.contains(&*entry.file_name().to_string_lossy()) {
                let _ = std::fs::remove_file(entry.path());
                self.begun.remove(&entry.path());
            }
        }
    }
}
