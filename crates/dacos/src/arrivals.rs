//! Songs that come to the card while DACOS runs, taken into the library
//! without a scan and without starting again (docs/add-music-plan.md, step 2).
//!
//! A thread behind the music does all of it: it reads the tags, gives the
//! song its id, writes the index and makes the catalogue anew. The interface
//! is handed the result and swaps it in between two frames.
//!
//! The same thread builds the mixes of a new day, at 04:00 or as soon after it
//! as the player is awake and its clock is right, and those of the same day
//! again when Settings asks for more or less new music in them, or the
//! listener has said what kind of music a song is.
//!
//! It looks through the whole card when Settings asks for it, for songs that
//! were copied there, or taken away.
//!
//! It is told of songs by the queue of downloads, and with `dacos add`, which
//! leaves their names in a file in the player's memory.

// Off the player only the tests use most of this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use dacos_daily::{Ids, SharedSources, Sources, Today, catalog_with, local_day};
use dacos_library::{LibIndex, LibTrack, ScanOptions, scan, take_in};
use dacos_ui_model::catalog::{AlbumId, TrackId};
use dacos_ui_model::{Adventurousness, Arrival, Arrivals, Catalog, Found, Looked, Mixes};

use crate::playlog::{self, CLOCK_FLOOR};
use crate::run::todays_mixes;

/// Where `dacos add` leaves the names, one a line. Not on the card: it is
/// looked for all the time.
pub const LETTER_BOX: &str = "/tmp/dacos-new-songs";
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// After a new day's mixes could not be built.
const TRY_AGAIN: Duration = Duration::from_secs(600);
/// Longer than it takes a DACOS that runs to find them, with a card that is
/// busy.
const PICKED_UP_WITHIN: Duration = Duration::from_secs(15);

/// Where each track's file is, for the player to look up and the library to
/// change.
pub type Paths = Arc<Mutex<HashMap<TrackId, PathBuf>>>;

/// The library as the thread keeps it. The index itself is read from the card
/// each time: of a large one a second copy in memory would be missed.
pub struct Library {
    pub music: PathBuf,
    /// Where the index is kept.
    pub file: PathBuf,
    /// Where DACOS keeps the mixes and the listening log.
    pub data: PathBuf,
    pub today: Today,
    pub ids: Ids,
    /// Seconds local time is ahead of UTC.
    pub ahead: Arc<AtomicI32>,
    /// How new the mixes are to be, as Settings has it now.
    pub asked: Arc<Mutex<Adventurousness>>,
    /// Counted up when the listener has said what a song is, once that is in
    /// the log; and how many of them the mixes have.
    pub corrected: Arc<AtomicU32>,
    pub corrections: u32,
}

/// The library with new songs in it, or a new day's mixes.
pub(crate) struct News {
    arrival: Arrival,
    paths: HashMap<TrackId, PathBuf>,
    sources: Sources,
}

impl Library {
    /// Takes songs in and keeps the index. What cannot be taken in is said
    /// and left out; nothing if that is all of them.
    ///
    /// An index that cannot be kept changes nothing: a new song's id would
    /// be given to another one the next time, and its plays with it.
    fn take_in(&mut self, songs: &[PathBuf], now: u32) -> Result<Option<News>, String> {
        let started = Instant::now();
        let mut index = LibIndex::read(&self.file)?;
        let mut taken: Vec<TrackId> = Vec::new();
        for song in songs {
            match take_in(&self.music, &mut index, song) {
                Ok(track) => taken.push(track),
                Err(why) => println!("  a song was not added: {why}"),
            }
        }
        if taken.is_empty() {
            return Ok(None);
        }
        index.write(&self.file)?;
        let offset = self.ahead.load(Ordering::Relaxed);
        let catalog = catalog_with(&mut self.ids, &index, Some(&self.today), now, offset);
        // By number: the names of what the listener fetches are not for the
        // log.
        println!(
            "  added in {:.0} ms: song {taken:?}",
            started.elapsed().as_secs_f64() * 1000.0
        );
        let on = |&track: &TrackId| catalog.track(track).map(|t| t.album);
        let albums: HashSet<_> = taken.iter().filter_map(on).collect();
        let albums = albums.into_iter().collect();
        Ok(Some(self.news(&index, catalog, albums, Mixes::Same)))
    }

    /// Looks through the card, as at a start, and keeps the index. Nothing to
    /// be shown if all is as it was.
    ///
    /// Whatever goes wrong, the library stays as it is.
    fn look(&mut self, now: u32) -> (Looked, Option<News>) {
        let started = Instant::now();
        let unreadable = |why: String| {
            println!("  the card was not looked through: {why}");
            (Looked::Unreadable, None)
        };
        let before = match LibIndex::read(&self.file) {
            Ok(before) => before,
            Err(why) => return unreadable(why),
        };
        let (index, report) = match scan(&self.music, &before, &ScanOptions::default()) {
            Ok(scanned) => scanned,
            Err(why) => return unreadable(why.to_string()),
        };
        if report.files == 0 && before.tracks.iter().any(|t| !t.missing) {
            // The card is not there, rather than every song deleted.
            return unreadable("there is no music on it".to_string());
        }
        let broken = report.unreadable.len();
        if index == before {
            println!("  looked through the card: nothing new");
            let nothing = Found {
                broken,
                ..Found::default()
            };
            return (Looked::Found(nothing), None);
        }
        if let Err(why) = index.write(&self.file) {
            println!("  the library could not be kept: {why}");
            return (Looked::Locked, None);
        }
        // A song that is there twice is listed once, and counts once.
        let copies = index.copies();
        let known: HashMap<TrackId, &LibTrack> = before.tracks.iter().map(|t| (t.id, t)).collect();
        let mut found = Found {
            broken,
            ..Found::default()
        };
        let mut other: Vec<TrackId> = Vec::new();
        for track in &index.tracks {
            let was = known.get(&track.id).filter(|was| !was.missing);
            match (was, track.missing) {
                (None, true) => continue,
                (None, false) => found.new += usize::from(!copies.is_copy(track.id)),
                (Some(_), true) => found.gone += 1,
                (Some(was), false) if **was != *track => found.changed += 1,
                (Some(_), false) => continue,
            }
            other.push(track.id);
        }
        println!(
            "  looked through the card in {:.1} s: {} new, {} gone, {} changed, {broken} could not be read",
            started.elapsed().as_secs_f64(),
            found.new,
            found.gone,
            found.changed,
        );
        let offset = self.ahead.load(Ordering::Relaxed);
        let catalog = catalog_with(&mut self.ids, &index, Some(&self.today), now, offset);
        let on = |&track: &TrackId| catalog.track(track).map(|t| t.album);
        let albums: HashSet<_> = other.iter().filter_map(on).collect();
        let albums = albums.into_iter().collect();
        let news = self.news(&index, catalog, albums, Mixes::Same);
        (Looked::Found(found), Some(news))
    }

    fn news(&self, index: &LibIndex, catalog: Catalog, albums: Vec<AlbumId>, mixes: Mixes) -> News {
        News {
            sources: Sources::new(&catalog, index, &self.music),
            paths: crate::run::paths_of(index, &self.music),
            arrival: Arrival {
                catalog,
                albums,
                mixes,
            },
        }
    }

    /// The mixes are not those of the day it is. A clock that was never set
    /// does not know what day it is.
    pub(crate) fn is_new_day(&self, now: u32) -> bool {
        let day = local_day(now, self.ahead.load(Ordering::Relaxed));
        now >= CLOCK_FLOOR && day != self.today.day
    }

    fn asked(&self) -> Adventurousness {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Settings has asked for other mixes than there are, or a song was said
    /// to be of another kind. With a clock that
    /// has lost the time the last ones stay, and this waits for it.
    pub(crate) fn is_asked_otherwise(&self, now: u32) -> bool {
        let kept = now < CLOCK_FLOOR && self.today.built_at >= CLOCK_FLOOR;
        let corrected = self.corrected.load(Ordering::Relaxed) != self.corrections;
        !kept && (corrected || self.asked() != self.today.inputs.adventurousness)
    }

    /// Builds the mixes of the day it is, from all that was heard before it.
    /// Without the library or the log, those there are stay. Nothing if they
    /// come out as they were.
    pub(crate) fn mixes_again(&mut self, now: u32) -> Result<Option<News>, String> {
        // Before the log is read: what is said from here on is for the next time.
        let corrected = self.corrected.load(Ordering::Relaxed);
        let index = LibIndex::read(&self.file)?;
        let events = playlog::read(&self.data.join("events.log"))?;
        let offset = self.ahead.load(Ordering::Relaxed);
        let asked = self.asked();
        println!("  the mixes again, {}", asked.word());
        let today = todays_mixes(&index, &events, &self.data, now, offset, asked);
        drop(events);
        self.corrections = corrected;
        let before = std::mem::replace(&mut self.today, today);
        let mixes = if before.day != self.today.day {
            Mixes::NewDay
        } else if before.mixes != self.today.mixes {
            Mixes::Remade
        } else {
            return Ok(None);
        };
        let catalog = catalog_with(&mut self.ids, &index, Some(&self.today), now, offset);
        Ok(Some(self.news(&index, catalog, Vec::new(), mixes)))
    }
}

/// What the interface asks for new music.
pub struct NewSongs {
    news: Receiver<News>,
    paths: Paths,
    covers: SharedSources,
    /// The card is to be looked through.
    look: Arc<AtomicBool>,
    looked: Receiver<Looked>,
}

impl NewSongs {
    /// Starts the thread, which is told of songs by `fetched` and looks for
    /// names in `letter_box`. `begin` is run first on it.
    pub fn start(
        mut library: Library,
        letter_box: PathBuf,
        fetched: Receiver<PathBuf>,
        paths: Paths,
        covers: SharedSources,
        begin: impl FnOnce() + Send + 'static,
    ) -> NewSongs {
        // What was left there before has been found by the scan.
        let _ = std::fs::remove_file(&letter_box);
        let (send, news) = channel();
        let (tell, looked) = channel();
        let look = Arc::new(AtomicBool::new(false));
        let to_look = look.clone();
        std::thread::spawn(move || {
            begin();
            let mut failed: Option<Instant> = None;
            loop {
                let mut songs = Vec::new();
                match fetched.recv_timeout(LOOK_EVERY) {
                    Ok(song) => songs.push(song),
                    Err(RecvTimeoutError::Timeout) => {}
                    // Nothing is downloaded by this DACOS.
                    Err(RecvTimeoutError::Disconnected) => std::thread::sleep(LOOK_EVERY),
                }
                songs.extend(fetched.try_iter());
                if let Ok(names) = std::fs::read_to_string(&letter_box) {
                    // Gone, it says that they have been picked up.
                    if let Err(why) = std::fs::remove_file(&letter_box) {
                        println!("  new songs cannot be looked for any more: {why}");
                        return;
                    }
                    songs.extend(names.lines().map(PathBuf::from));
                }
                let now = crate::run::now_s();
                let due = library.is_new_day(now) || library.is_asked_otherwise(now);
                if due && failed.is_none_or(|at| at.elapsed() >= TRY_AGAIN) {
                    match library.mixes_again(now) {
                        Ok(None) => failed = None,
                        Ok(Some(news)) => {
                            failed = None;
                            if send.send(news).is_err() {
                                return;
                            }
                        }
                        Err(why) => {
                            println!("  the mixes were not built: {why}");
                            failed = Some(Instant::now());
                        }
                    }
                }
                if to_look.swap(false, Ordering::Relaxed) {
                    let (looked, news) = library.look(now);
                    // The songs first: they are there when it is said.
                    if news.is_some_and(|news| send.send(news).is_err())
                        || tell.send(looked).is_err()
                    {
                        return;
                    }
                }
                if songs.is_empty() {
                    continue;
                }
                match library.take_in(&songs, crate::run::now_s()) {
                    Ok(Some(news)) => {
                        if send.send(news).is_err() {
                            // The interface has gone.
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(why) => println!("  no song was added: {why}"),
                }
            }
        });
        NewSongs {
            news,
            paths,
            covers,
            look,
            looked,
        }
    }
}

impl Arrivals for NewSongs {
    fn take(&mut self) -> Option<Arrival> {
        let news = self.news.try_recv().ok()?;
        // First where the files are, and then what can be chosen.
        *self.paths.lock().unwrap_or_else(PoisonError::into_inner) = news.paths;
        self.covers.replace(news.sources);
        Some(news.arrival)
    }

    fn can_look(&self) -> bool {
        true
    }

    fn look(&mut self) {
        self.look.store(true, Ordering::Relaxed);
    }

    fn looked(&mut self) -> Option<Looked> {
        match self.looked.try_recv() {
            Ok(looked) => Some(looked),
            Err(TryRecvError::Empty) => None,
            // The thread has ended, and answers no more.
            Err(TryRecvError::Disconnected) => {
                let asked = self.look.swap(false, Ordering::Relaxed);
                asked.then_some(Looked::Unreadable)
            }
        }
    }
}

/// `dacos add`: tells the DACOS that runs of songs that were copied into the
/// music folder.
pub fn add(songs: &[String], letter_box: &Path) -> Result<String, String> {
    add_within(songs, letter_box, PICKED_UP_WITHIN)
}

fn add_within(songs: &[String], letter_box: &Path, within: Duration) -> Result<String, String> {
    let mut names = String::new();
    for song in songs {
        let path = std::path::absolute(song).map_err(|e| format!("{song}: {e}"))?;
        if !path.is_file() {
            return Err(format!("{song}: there is no such file"));
        }
        match path.to_str() {
            Some(name) if !name.contains('\n') => names += &format!("{name}\n"),
            _ => return Err(format!("{song}: its name cannot be read")),
        }
    }
    if letter_box.exists() {
        return Err("DACOS has not picked up the songs before these: is it running?".to_string());
    }
    // Under another name first, so that half a list is never read.
    let unfinished = letter_box.with_extension("tmp");
    std::fs::write(&unfinished, names)
        .and_then(|()| std::fs::rename(&unfinished, letter_box))
        .map_err(|e| format!("{}: {e}", letter_box.display()))?;
    let started = Instant::now();
    while letter_box.exists() {
        if started.elapsed() > within {
            let _ = std::fs::remove_file(letter_box);
            return Err("no DACOS picked them up. They will be there when it is started".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok("DACOS has picked them up; its log says what came of it".to_string())
}

/// The catalogue DACOS starts with, and the library to go on from it.
pub fn begin(library: &mut Library, index: &LibIndex, now: u32) -> Catalog {
    let offset = library.ahead.load(Ordering::Relaxed);
    catalog_with(&mut library.ids, index, Some(&library.today), now, offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dacos_daily::CardCovers;
    use dacos_ui_model::covers::Sides;

    /// A second of silence at `path`, with no tags.
    fn song(music: &Path, path: &str) -> PathBuf {
        let mut file: Vec<u8> = Vec::new();
        file.extend(b"RIFF");
        file.extend((36 + 8_000u32).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(8_000u32.to_le_bytes());
        file.extend(8_000u32.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(8u16.to_le_bytes());
        file.extend(b"data");
        file.extend(8_000u32.to_le_bytes());
        file.resize(file.len() + 8_000, 0x80);
        let path = music.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, file).unwrap();
        path
    }

    /// A music folder with one song, scanned.
    fn card(name: &str) -> (PathBuf, LibIndex, Library) {
        let name = format!("dacos-arrivals-{name}-{}", std::process::id());
        let music = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&music);
        song(&music, "Artists/First.wav");
        let (index, _) = scan(&music, &LibIndex::default(), &ScanOptions::default()).unwrap();
        let file = music.join(".dacos/library.tsv");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        index.write(&file).unwrap();
        let library = Library {
            music: music.clone(),
            file,
            data: music.join(".dacos"),
            today: Today {
                day: local_day(crate::run::now_s(), 0),
                ..Today::default()
            },
            ids: Ids::default(),
            ahead: Arc::default(),
            asked: Arc::default(),
            corrected: Arc::default(),
            corrections: 0,
        };
        (music, index, library)
    }

    fn titles(catalog: &Catalog) -> Vec<&str> {
        catalog.tracks().iter().map(|t| t.title.as_str()).collect()
    }

    #[test]
    fn a_song_that_was_added_can_be_chosen_and_found_and_is_kept() {
        let (music, index, mut library) = card("added");
        let file = library.file.clone();
        let shown = begin(&mut library, &index, 0);
        assert_eq!(titles(&shown), ["First"]);
        let sides = Sides { thumb: 4, full: 8 };
        let covers = CardCovers::start(Sources::new(&shown, &index, &music), sides, None, || ());
        let paths = Paths::default();
        let letter_box = music.join(".dacos/new-songs");
        let mut news = NewSongs::start(
            library,
            letter_box.clone(),
            channel().1,
            paths.clone(),
            covers.sources(),
            || (),
        );
        assert!(news.take().is_none(), "nothing has come");

        let second = song(&music, "Artists/Second.wav");
        let broken = music.join("Artists/Broken.wav");
        std::fs::write(&broken, "no music").unwrap();
        let names = [&broken, &second].map(|p| p.to_str().unwrap().to_string());
        add(&names, &letter_box).unwrap();
        let started = Instant::now();
        let arrival = loop {
            if let Some(arrival) = news.take() {
                break arrival;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "it never came");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(titles(&arrival.catalog), ["First", "Second"]);
        let new = &arrival.catalog.tracks()[1];
        assert_eq!(arrival.albums, [new.album]);
        assert_eq!(paths.lock().unwrap()[&new.id], second);
        // The next start finds it there, under the same id.
        let kept = LibIndex::read(&file).unwrap();
        assert_eq!(kept.track(new.id).unwrap().title, "Second");
        let (again, report) = scan(&music, &kept, &ScanOptions::default()).unwrap();
        assert_eq!((again, report.new), (kept, 0));
        std::fs::remove_dir_all(&music).unwrap();
    }

    #[test]
    fn the_card_is_looked_through_when_it_is_asked_for() {
        let (music, index, mut library) = card("looked");
        let file = library.file.clone();
        let shown = begin(&mut library, &index, 0);
        let sides = Sides { thumb: 4, full: 8 };
        let covers = CardCovers::start(Sources::new(&shown, &index, &music), sides, None, || ());
        let paths = Paths::default();
        let mut news = NewSongs::start(
            library,
            music.join(".dacos/new-songs"),
            channel().1,
            paths.clone(),
            covers.sources(),
            || (),
        );
        assert!(news.can_look());
        let look = |news: &mut NewSongs| {
            news.look();
            let started = Instant::now();
            loop {
                if let Some(looked) = news.looked() {
                    return (looked, news.take());
                }
                assert!(started.elapsed() < Duration::from_secs(20), "no answer");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let found = |new, gone, broken| {
            Looked::Found(Found {
                new,
                gone,
                changed: 0,
                broken,
            })
        };
        let (looked, arrival) = look(&mut news);
        assert_eq!(looked, found(0, 0, 0));
        assert!(arrival.is_none(), "nothing is different");

        // Two copied to the card, and a file that is no music.
        let second = song(&music, "Artists/Second.wav");
        song(&music, "Artists/Third.wav");
        std::fs::write(music.join("Artists/Broken.wav"), "no music").unwrap();
        let (looked, arrival) = look(&mut news);
        assert_eq!(looked, found(2, 0, 1));
        let arrival = arrival.expect("the songs come before it is said");
        assert_eq!(titles(&arrival.catalog), ["First", "Second", "Third"]);
        assert!(paths.lock().unwrap().values().any(|path| *path == second));

        // One taken away. It keeps its place in the index, for its plays.
        std::fs::remove_file(&second).unwrap();
        let (looked, arrival) = look(&mut news);
        assert_eq!(looked, found(0, 1, 1));
        assert_eq!(titles(&arrival.unwrap().catalog), ["First", "Third"]);
        assert_eq!(LibIndex::read(&file).unwrap().tracks.len(), 3);
        // And back again.
        song(&music, "Artists/Second.wav");
        assert_eq!(look(&mut news).0, found(1, 0, 1));

        // With no card there, nothing is lost.
        let kept = std::fs::read(&file).unwrap();
        let aside = music.join(".aside");
        std::fs::rename(music.join("Artists"), &aside).unwrap();
        let (looked, arrival) = look(&mut news);
        assert_eq!(looked, Looked::Unreadable);
        assert!(arrival.is_none());
        assert_eq!(std::fs::read(&file).unwrap(), kept);
        std::fs::remove_dir_all(&music).unwrap();
    }

    #[test]
    fn a_song_that_is_fetched_comes_into_the_library_of_a_dacos_that_runs() {
        use dacos_fetch::made_up::{MadeUp, Offered};
        let (music, index, mut library) = card("fetched");
        let file = library.file.clone();
        let shown = begin(&mut library, &index, 0);
        let sides = Sides { thumb: 4, full: 8 };
        let covers = CardCovers::start(Sources::new(&shown, &index, &music), sides, None, || ());
        let paths = Paths::default();
        let letter_box = music.join(".dacos/new-songs");
        let (songs, sources) = (paths.clone(), covers.sources());
        let (send, fetched) = channel();
        let mut news = NewSongs::start(library, letter_box, fetched, songs, sources, || ());

        // A file with nothing in it but sound, as its source has it.
        let bare = song(&music, "Artists/Bare.wav");
        let bytes = std::fs::read(&bare).unwrap();
        std::fs::remove_file(bare).unwrap();
        let source = MadeUp::default();
        let offered = Offered {
            bytes: [bytes, vec![0; 7]].concat(),
            covers: Vec::new(),
        };
        let chosen = source.offer("Night Bus", "Some Friend", "wav", offered);
        let config = dacos_fetch::Config::new(music.clone(), file.clone(), || 0, || ());
        let there = move |_: &dacos_fetch::Song, path: PathBuf| {
            send.send(path).unwrap();
        };
        let queue = dacos_fetch::Fetcher::start(config, vec![Box::new(source)], there);
        queue.add(vec![chosen]);
        let started = Instant::now();
        let arrival = loop {
            if let Some(arrival) = news.take() {
                break arrival;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "it never came");
            std::thread::sleep(Duration::from_millis(5));
        };
        queue.end();
        assert_eq!(titles(&arrival.catalog), ["First", "Night Bus"]);
        let new = &arrival.catalog.tracks()[1];
        let album = arrival.catalog.album(new.album).unwrap();
        assert_eq!(album.title, "Night Bus");
        assert!(paths.lock().unwrap()[&new.id].ends_with("Some Friend/Night Bus/Night Bus.wav"));
        let kept = LibIndex::read(&file).unwrap();
        let (again, report) = scan(&music, &kept, &ScanOptions::default()).unwrap();
        assert_eq!((again, report.new), (kept, 0));
        std::fs::remove_dir_all(&music).unwrap();
    }

    /// 2026-12-23, 04:00 UTC.
    const FOUR: u32 = 1_797_998_400;

    #[test]
    fn the_day_turns_at_four_by_a_clock_that_is_right() {
        let (music, _, mut library) = card("four");
        library.today.day = local_day(FOUR - 1, 0);
        assert!(!library.is_new_day(FOUR - 1));
        assert!(library.is_new_day(FOUR));
        // Two hours ahead of UTC it is four at two.
        library.ahead.store(7_200, Ordering::Relaxed);
        assert!(!library.is_new_day(FOUR - 7_201));
        assert!(library.is_new_day(FOUR - 7_200));
        // The player's clock before anything has set it.
        assert!(!library.is_new_day(CLOCK_FLOOR - 1));
        std::fs::remove_dir_all(&music).unwrap();
    }

    #[test]
    fn a_new_days_mixes_are_built_from_what_was_heard_and_kept() {
        let (music, _, mut library) = card("day");
        let index = dacos_daily::demo::library();
        index.write(&library.file).unwrap();
        let before = todays_mixes(
            &index,
            &[],
            &library.data,
            FOUR - 60,
            0,
            Adventurousness::Balanced,
        );
        library.today = before.clone();

        let mut log = playlog::PlayLog::open(&library.data.join("events.log")).unwrap();
        for event in &dacos_daily::demo::history(&index, FOUR - 60) {
            log.write(event).unwrap();
        }
        let news = library.mixes_again(FOUR).unwrap().unwrap();
        assert_eq!(news.arrival.mixes, Mixes::NewDay);
        assert!(
            before.cold && !library.today.cold,
            "it knows what was heard"
        );
        assert_eq!(library.today.day, before.day + 1);
        assert!(!library.is_new_day(FOUR + 1), "once a day");
        let shown: Vec<_> = news
            .arrival
            .catalog
            .mixes()
            .iter()
            .map(|m| &m.tracks)
            .collect();
        assert_eq!(shown.len(), library.today.mixes.len());
        assert!(!shown.is_empty());
        // The next start has the same.
        let kept = Today::read(&library.data.join("today.tsv")).unwrap();
        assert_eq!(kept, library.today);

        // A library that cannot be read leaves what there is.
        let (today, file) = (library.today.clone(), library.file.clone());
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(library.mixes_again(FOUR + 86_400).is_err());
        assert_eq!(library.today, today);
        std::fs::remove_dir_all(&music).unwrap();
    }

    #[test]
    fn a_dacos_that_runs_is_handed_the_new_day_by_itself() {
        let (music, index, mut library) = card("running");
        library.today.day -= 1;
        let shown = begin(&mut library, &index, 0);
        let sides = Sides { thumb: 4, full: 8 };
        let covers = CardCovers::start(Sources::new(&shown, &index, &music), sides, None, || ());
        let paths = Paths::default();
        let (_downloads, fetched) = channel();
        let letter_box = music.join(".dacos/new-songs");
        let (songs, sources) = (paths.clone(), covers.sources());
        let mut news = NewSongs::start(library, letter_box, fetched, songs, sources, || ());
        let started = Instant::now();
        let arrival = loop {
            if let Some(arrival) = news.take() {
                break arrival;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "it never came");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(arrival.mixes == Mixes::NewDay && arrival.albums.is_empty());
        assert_eq!(titles(&arrival.catalog), ["First"]);
        assert_eq!(paths.lock().unwrap().len(), 1);
        assert!(music.join(".dacos/today.tsv").exists());
        std::thread::sleep(LOOK_EVERY * 2);
        assert!(news.take().is_none(), "once a day");
        std::fs::remove_dir_all(&music).unwrap();
    }

    #[test]
    fn a_song_whose_id_cannot_be_kept_is_not_added() {
        let (music, _, mut library) = card("unkept");
        let second = song(&music, "Artists/Second.wav");
        // The index can be read and its new version not be written.
        let kept = std::fs::read(&library.file).unwrap();
        let mut unfinished = library.file.clone().into_os_string();
        unfinished.push(".tmp");
        std::fs::create_dir(&unfinished).unwrap();
        assert!(library.take_in(std::slice::from_ref(&second), 0).is_err());
        assert_eq!(std::fs::read(&library.file).unwrap(), kept);
        std::fs::remove_dir(&unfinished).unwrap();
        assert!(library.take_in(&[second], 0).unwrap().is_some());
        std::fs::remove_dir_all(&music).unwrap();
    }

    #[test]
    fn with_no_dacos_running_adding_says_so() {
        let (music, ..) = card("alone");
        let letter_box = music.join("new-songs");
        let name = |path: &str| [music.join(path).to_str().unwrap().to_string()];
        let within = Duration::from_millis(150);
        let why = add_within(&name("Artists/First.wav"), &letter_box, within).unwrap_err();
        assert!(why.contains("no DACOS"), "{why}");
        assert!(!letter_box.exists(), "nothing is left for later");
        assert!(add_within(&name("Artists/None.wav"), &letter_box, within).is_err());
        std::fs::remove_dir_all(&music).unwrap();
    }

    /// What taking in a song costs with a real library, of which only the
    /// index's copy is written:
    /// `DACOS_MUSIC=<card> DACOS_INDEX=<library.tsv> <test program> --ignored --nocapture cost_of`
    #[test]
    #[ignore = "a timing run over real songs"]
    fn cost_of_taking_in_a_song() {
        let from = |name| PathBuf::from(std::env::var_os(name).expect(name));
        let (music, index) = (from("DACOS_MUSIC"), from("DACOS_INDEX"));
        let file = std::env::temp_dir().join(format!("dacos-cost-{}.tsv", std::process::id()));
        std::fs::copy(index, &file).unwrap();
        let memory = |when: &str| {
            let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            let of = |name: &str| {
                status
                    .lines()
                    .find(|l| l.starts_with(name))
                    .map(str::to_string)
            };
            println!("{when}: {:?} {:?}", of("VmRSS"), of("VmHWM"));
        };
        let index = LibIndex::read(&file).unwrap();
        let there = |t: &&dacos_library::LibTrack| !t.missing;
        let songs: Vec<PathBuf> = index
            .tracks
            .iter()
            .filter(there)
            .step_by(40)
            .map(|t| music.join(&t.path))
            .collect();
        println!("{} songs in the library", index.tracks.len());
        let mut library = Library {
            music,
            file: file.clone(),
            data: std::env::temp_dir(),
            today: Today::default(),
            ids: Ids::default(),
            ahead: Arc::default(),
            asked: Arc::default(),
            corrected: Arc::default(),
            corrections: 0,
        };
        let shown = begin(&mut library, &index, 0);
        drop(index);
        memory("with one catalogue");
        for song in songs {
            let started = Instant::now();
            let news = library.take_in(&[song], 0).unwrap().unwrap();
            println!("{:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
            memory("with both");
            drop(news);
        }
        drop(shown);
        std::fs::remove_file(&file).unwrap();
    }
}
