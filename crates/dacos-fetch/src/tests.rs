//! What can go wrong between a source and the card
//! (docs/add-music-plan.md §10), with real files on a real folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use dacos_library::added::Added;
use dacos_library::{LibIndex, LibTrack, ScanOptions, scan};
use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::Tag;

use crate::card::test::cut_at;
use crate::job::{Config, Job};
use crate::made_up::{MadeUp, NAME, Offered};
use crate::queue::{Fetcher, Hold, Stage, State};
use crate::source::{Song, Trouble, on_the_player};
use crate::{KEEP_FREE, PIECE};

pub(crate) const JPEG: &[u8] = include_bytes!("../../dacos-library/tests/data/baseline.jpg");

/// A progressive JPEG that says it is 3000 pixels each way: more than there
/// is memory for.
fn too_large() -> Vec<u8> {
    let mut picture = include_bytes!("../../dacos-library/tests/data/progressive.jpg").to_vec();
    let start = picture.windows(2).position(|w| w == [0xff, 0xc2]).unwrap();
    for at in [start + 5, start + 7] {
        picture[at..at + 2].copy_from_slice(&3000u16.to_be_bytes());
    }
    assert!(dacos_library::art::shows(&picture).is_err());
    picture
}

/// A folder that stands in for the card.
pub(crate) struct Card(pub PathBuf);

impl Card {
    pub fn new() -> Card {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("dacos-fetch-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join(".dacos")).unwrap();
        Card(path)
    }

    pub fn config(&self) -> Config {
        let index = self.0.join(".dacos/library.tsv");
        let mut config = Config::new(self.0.clone(), index, || 1_766_000_000, || ());
        config.free = |_| Ok(1 << 40);
        config.again = [40, 80, 160].map(Duration::from_millis);
        config
    }

    fn job(&self) -> Job {
        Job::new(self.config())
    }

    /// What a start of DACOS finds.
    pub fn library(&self) -> Vec<LibTrack> {
        let file = self.0.join(".dacos/library.tsv");
        let before = LibIndex::read(&file).unwrap_or_default();
        let (index, report) = scan(&self.0, &before, &ScanOptions::default()).unwrap();
        assert_eq!(report.unreadable, []);
        index.write(&file).unwrap();
        index.tracks
    }

    /// Every file under `folder`, by its path.
    fn files(&self, folder: &str) -> Vec<String> {
        fn walk(folder: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                match entry.path() {
                    path if path.is_dir() => walk(&path, out),
                    path => out.push(path),
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.0.join(folder), &mut found);
        let name = |path: PathBuf| path.strip_prefix(&self.0).unwrap().display().to_string();
        let mut found: Vec<String> = found.into_iter().map(name).collect();
        found.sort();
        found
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A WAV of so many bytes of sound, no two pieces of it alike.
pub(crate) fn wav(bytes: usize, seed: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + bytes as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8_000u32.to_le_bytes());
    b.extend_from_slice(&8_000u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(bytes as u32).to_le_bytes());
    let mut x = seed | 1;
    b.extend((0..bytes).map(|_| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    }));
    b
}

/// A FLAC of 100 seconds that is only its header.
fn flac() -> Vec<u8> {
    let mut b = b"fLaC\x80\0\0\x22\x10\0\x10\0\0\0\0\0\0\0".to_vec();
    let packed: u64 = (44_100 << 44) | (1 << 41) | (15 << 36) | 4_410_000;
    b.extend_from_slice(&packed.to_be_bytes());
    b.extend_from_slice(&[0; 16]);
    b
}

#[derive(Default, Clone, Copy)]
struct Tags<'a> {
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    track: u32,
    cover: Option<&'a [u8]>,
}

const ROADS: Tags = Tags {
    title: "Roads",
    artist: "Portishead",
    album: "Dummy",
    track: 8,
    cover: None,
};

fn tagged(bytes: Vec<u8>, kind: &str, tags: Tags) -> Vec<u8> {
    let card = Card::new();
    let path = card.0.join(format!("song.{kind}"));
    std::fs::write(&path, bytes).unwrap();
    let mut tag = Tag::new(lofty::read_from_path(&path).unwrap().primary_tag_type());
    for (key, value) in [
        (ItemKey::TrackTitle, tags.title),
        (ItemKey::TrackArtist, tags.artist),
        (ItemKey::AlbumTitle, tags.album),
    ] {
        if !value.is_empty() {
            tag.insert_text(key, value.to_string());
        }
    }
    if tags.track > 0 {
        tag.set_track(tags.track);
    }
    if let Some(cover) = tags.cover {
        let picture = Picture::unchecked(cover.to_vec())
            .pic_type(PictureType::CoverFront)
            .mime_type(MimeType::Jpeg);
        tag.push_picture(picture.build());
    }
    tag.save_to_path(&path, WriteOptions::default()).unwrap();
    std::fs::read(&path).unwrap()
}

fn only(bytes: Vec<u8>) -> Offered {
    Offered {
        bytes,
        ..Offered::default()
    }
}

fn run(job: &mut Job, source: &MadeUp, song: &Song) -> Result<PathBuf, Trouble> {
    job.run(&mut source.clone(), song, false, &mut |_| Ok(()))
}

/// Waits for something, but not for ever.
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The queue as DACOS has it, and the songs it says are there.
fn start(config: Config, source: &MadeUp) -> (Fetcher, Receiver<PathBuf>) {
    let (send, finished) = channel();
    let fetcher = Fetcher::start(config, vec![Box::new(source.clone())], move |_, path| {
        let _ = send.send(path);
    });
    (fetcher, finished)
}

fn stages(state: &State) -> Vec<Stage> {
    state.items.iter().map(|item| item.stage.clone()).collect()
}

#[test]
fn the_power_goes_at_any_moment_and_there_is_a_whole_song_or_none() {
    // No tags: its names are only in what is written down of it.
    let bytes = wav(3 * PIECE + 1000, 5);
    let source = MadeUp::default();
    let offered = Offered {
        bytes: bytes.clone(),
        covers: vec![JPEG.to_vec()],
    };
    let song = source.offer("Night Bus", "Some Friend", "wav", offered);
    let place = "Artists/Some Friend/Night Bus/Night Bus.wav";
    let named = |t: &LibTrack| t.title == "Night Bus" && t.artist == "Some Friend";
    source.script().piece = PIECE / 4;
    let mut cuts = 0;
    loop {
        let card = Card::new();
        let whole = cut_at(cuts, || run(&mut card.job(), &source, &song).unwrap()).is_some();
        // DACOS starts again and looks at the card.
        let there = card.library();
        for track in &there {
            assert_eq!(std::fs::read(card.0.join(&track.path)).unwrap(), bytes);
            assert!(named(track), "cut {cuts}: {track:?}");
        }
        let asked = source.script().asked.len();
        run(&mut card.job(), &source, &song).unwrap();
        let again = source.script().asked.len() > asked;
        assert!(there.is_empty() || !again, "cut {cuts}: it was there");
        let library = card.library();
        assert_eq!(library.len(), 1, "cut {cuts}");
        assert_eq!(library[0].path, place);
        assert!(named(&library[0]));
        assert_eq!(std::fs::read(card.0.join(&library[0].path)).unwrap(), bytes);
        let cover = card.0.join("Artists/Some Friend/Night Bus/cover.jpg");
        assert_eq!(std::fs::read(cover).unwrap(), JPEG, "cut {cuts}");
        assert_eq!(card.files("Artists").len(), 2, "cut {cuts}");
        if whole {
            break;
        }
        cuts += 1;
    }
    // Every quarter of a piece, every piece brought onto the card, the
    // cover, what is known of it and the song's name.
    assert!(cuts > 20, "{cuts}");
}

#[test]
fn what_is_left_of_a_song_is_gone_on_with() {
    let card = Card::new();
    let source = MadeUp::default();
    let bytes = tagged(wav(4 * PIECE, 9), "wav", ROADS);
    let song = source.offer("", "", "wav", only(bytes.clone()));
    let mut job = card.job();
    let cut = (2 * PIECE + 77) as u64;
    source.script().fetches.push_back((cut, Trouble::NoAnswer));
    source.script().piece = PIECE / 4;
    assert_eq!(run(&mut job, &source, &song), Err(Trouble::NoAnswer));

    // The power goes, and the end of what is there never reached the card.
    let part = card.0.join(&card.files(".dacos/incoming")[0]);
    let mut left = std::fs::read(&part).unwrap();
    left[PIECE + 5] ^= 0xff;
    std::fs::write(&part, left).unwrap();
    source.script().fetches.push_back((10, Trouble::NoAnswer));
    let mut job = card.job();
    assert_eq!(run(&mut job, &source, &song), Err(Trouble::NoAnswer));
    let path = run(&mut job, &source, &song).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    let from: Vec<u64> = source.script().asked.iter().map(|(_, at)| *at).collect();
    assert_eq!(from, [0, PIECE as u64, PIECE as u64]);
}

#[test]
fn a_file_that_is_not_what_was_said_is_not_kept() {
    let card = Card::new();
    let source = MadeUp::default();
    let good = tagged(flac(), "flac", ROADS);
    let mut shorter = source.offer("", "", "flac", only(good.clone()));
    shorter.size += 1;
    let mut longer = source.offer("", "", "flac", only(good.clone()));
    longer.size -= 1;
    let page = b"<html><body>Not found</body></html>".repeat(100);
    // Sound that an MP3 would have, with something else around it.
    let sound = [&[0xff, 0xfb, 0x90, 0][..], &[0; 413]].concat().repeat(20);
    let film = [&b"\0\0\0\x18ftypmp42\0\0\0\0"[..], &sound].concat();
    let all = [
        shorter,
        longer,
        source.offer("", "", "wav", only(good.clone())),
        source.offer("", "", "mp3", only(good.clone())),
        source.offer("", "", "mp3", only(page)),
        source.offer("", "", "mp3", only(film)),
        source.offer("", "", "flac", only(Vec::new())),
        // Its tags end in the middle.
        source.offer("", "", "flac", only(good[..good.len() - 60].to_vec())),
    ];
    for song in &all {
        assert_eq!(run(&mut card.job(), &source, song), Err(Trouble::Damaged));
    }
    let other = source.offer("", "", "m4a", only(good.clone()));
    let asked = source.script().asked.len();
    let refused = run(&mut card.job(), &source, &other);
    assert_eq!(refused, Err(Trouble::CannotPlay));
    assert_eq!(source.script().asked.len(), asked, "nothing is fetched");
    assert_eq!(card.files(""), Vec::<String>::new());
    // An MP3 may begin with nothing for a while.
    let padded = source.offer("Padded", "x", "mp3", only([vec![0; 300], sound].concat()));
    run(&mut card.job(), &source, &padded).unwrap();
    // The ending may be in capitals.
    let fine = source.offer("", "", "FLAC", only(good));
    let path = run(&mut card.job(), &source, &fine).unwrap();
    assert!(path.ends_with("08 - Roads.flac"));
}

#[test]
fn names_from_strangers_stay_in_the_music_folder() {
    let card = Card::new();
    let source = MadeUp::default();
    let long = "ש".repeat(300);
    for (n, (title, artist)) in [
        ("../../../out", ".."),
        ("a/b", "/etc"),
        (&*long, &*long),
        ("", ""),
        ("CON: <what>?", "."),
        ("שיר", "זמר"),
    ]
    .into_iter()
    .enumerate()
    {
        let song = source.offer(title, artist, "wav", only(wav(100 + n, 1)));
        let path = run(&mut card.job(), &source, &song).unwrap();
        let within = path.strip_prefix(card.0.join("Artists")).unwrap();
        assert_eq!(within.components().count(), 3, "{within:?}");
        assert!(
            path.canonicalize()
                .unwrap()
                .starts_with(card.0.canonicalize().unwrap())
        );
    }
    let library = card.library();
    assert_eq!(library.len(), 6);
    let long_one = library.iter().find(|t| t.title == long).unwrap();
    assert_eq!(long_one.artist, long, "only the file's name is shorter");
    assert!(library.iter().any(|t| t.path == "Artists/זמר/שיר/שיר.wav"));
}

#[test]
fn a_name_that_is_taken_gets_a_number_and_the_same_song_is_kept_once() {
    let card = Card::new();
    let source = MadeUp::default();
    let one = tagged(wav(5000, 1), "wav", ROADS);
    let two = tagged(wav(5000, 2), "wav", ROADS);
    let first = source.offer("", "", "wav", only(one.clone()));
    let path = run(&mut card.job(), &source, &first).unwrap();
    assert_eq!(card.library().len(), 1);

    let other = source.offer("", "", "wav", only(two.clone()));
    let beside = run(&mut card.job(), &source, &other).unwrap();
    assert!(beside.ends_with("08 - Roads (2).wav"));
    assert_eq!(std::fs::read(&path).unwrap(), one);
    assert_eq!(std::fs::read(&beside).unwrap(), two);

    // The first one again, from another chat.
    let mut again = source.offer("Roads", "Portishead", "wav", only(one));
    assert_eq!(run(&mut card.job(), &source, &again).unwrap(), path);
    assert_eq!(card.library().len(), 2);
    assert_eq!(card.files("Artists").len(), 2);
    assert_eq!(card.files(".dacos/incoming"), Vec::<String>::new());

    // Both are known before anything is fetched, and so is one that was on
    // the card all along, by its names and length.
    let index = LibIndex::read(&card.config().index).unwrap();
    let added = Added::of(&card.0);
    assert!(on_the_player(&again, &index, &added));
    again.key.song = "another".into();
    assert!(!on_the_player(&again, &index, &added), "no length is known");
    again.seconds = 3;
    assert!(on_the_player(&again, &index, &added));
    again.seconds = 9;
    assert!(!on_the_player(&again, &index, &added));
}

#[test]
fn a_song_has_the_first_cover_there_is() {
    let own = |cover| tagged(wav(3000, 1), "wav", Tags { cover, ..ROADS });
    let large = too_large();
    let source_has = vec![b"no picture".to_vec(), large.clone(), JPEG.to_vec()];
    let folder = "Artists/Portishead/Dummy";
    // What is inside, what is in the folder, what the source has, and what
    // is in the folder afterwards.
    type Case<'a> = (
        Option<&'a [u8]>,
        Option<&'a [u8]>,
        Vec<Vec<u8>>,
        Option<&'a [u8]>,
    );
    let cases: [Case; 6] = [
        (Some(JPEG), None, source_has.clone(), None),
        (None, None, source_has.clone(), Some(JPEG)),
        (Some(&large), None, source_has.clone(), Some(JPEG)),
        (None, None, Vec::new(), None),
        (None, None, vec![large.clone()], None),
        // Not ours, and not to be written over even if it cannot be shown.
        (None, Some(&large), source_has.clone(), Some(&large)),
    ];
    for (n, (inside, there, covers, after)) in cases.into_iter().enumerate() {
        let card = Card::new();
        std::fs::create_dir_all(card.0.join(folder)).unwrap();
        let cover = card.0.join(folder).join("cover.jpg");
        if let Some(picture) = there {
            std::fs::write(&cover, picture).unwrap();
        }
        let source = MadeUp::default();
        let bytes = own(inside);
        let song = source.offer("", "", "wav", Offered { bytes, covers });
        run(&mut card.job(), &source, &song).unwrap();
        assert_eq!(std::fs::read(cover).ok().as_deref(), after, "case {n}");
    }

    // The folder's own picture, of another name, is not pushed out.
    let card = Card::new();
    std::fs::create_dir_all(card.0.join(folder)).unwrap();
    std::fs::write(card.0.join(folder).join("Folder.jpg"), JPEG).unwrap();
    let source = MadeUp::default();
    let (bytes, covers) = (own(None), source_has);
    let song = source.offer("", "", "wav", Offered { bytes, covers });
    run(&mut card.job(), &source, &song).unwrap();
    assert!(!card.0.join(folder).join("cover.jpg").exists());
}

#[test]
fn a_song_without_names_is_a_single_by_what_its_source_says() {
    let card = Card::new();
    let source = MadeUp::default();
    let offered = Offered {
        bytes: wav(3000, 4),
        covers: vec![JPEG.to_vec()],
    };
    let song = source.offer("Night Bus", "Some Friend", "wav", offered);
    run(&mut card.job(), &source, &song).unwrap();
    let track = &card.library()[0];
    let names = (&*track.title, &*track.artist, &*track.album);
    assert_eq!(names, ("Night Bus", "Some Friend", "Night Bus"));
    assert_eq!(
        card.files("Artists"),
        [
            "Artists/Some Friend/Night Bus/Night Bus.wav",
            "Artists/Some Friend/Night Bus/cover.jpg"
        ]
    );
}

#[test]
fn a_full_card_says_how_much_is_missing() {
    let card = Card::new();
    let source = MadeUp::default();
    let song = source.offer("a", "b", "wav", only(wav(2_000_000, 1)));
    let mut config = card.config();
    config.free = |_| Ok(KEEP_FREE);
    let short = run(&mut Job::new(config), &source, &song);
    assert_eq!(short, Err(Trouble::NoRoom(3)));
    assert_eq!(source.script().asked.len(), 0);
    // What is there already is not asked for twice.
    let mut job = card.job();
    let cut = (2 * PIECE) as u64;
    source.script().fetches.push_back((cut, Trouble::NoAnswer));
    assert_eq!(run(&mut job, &source, &song), Err(Trouble::NoAnswer));
    job.config.free = |_| Ok(KEEP_FREE + 1_000_000);
    run(&mut job, &source, &song).unwrap();
}

#[test]
fn a_card_that_is_gone_fails_the_song_and_ends_nothing() {
    let card = Card::new();
    let source = MadeUp::default();
    let songs = [1, 2].map(|n| source.offer("a", "b", "wav", only(wav(4 * PIECE, n))));
    source.script().takes = Duration::from_millis(15);
    source.script().piece = PIECE / 8;
    let mut config = card.config();
    config.music = card.0.join("mounted");
    std::fs::create_dir_all(config.music.join(".dacos")).unwrap();
    let music = config.music.clone();
    let (fetcher, finished) = start(config, &source);
    fetcher.add(songs.to_vec());
    until("it begins", || !source.script().asked.is_empty());
    std::fs::rename(&music, card.0.join("pulled")).unwrap();
    // Where the card was there is an empty folder now.
    std::fs::create_dir(&music).unwrap();
    until("both fail", || {
        stages(&fetcher.state()) == [Stage::Failed(Trouble::Card), Stage::Failed(Trouble::Card)]
    });
    assert!(finished.try_recv().is_err());

    // It is back. Nothing was put where it was: only an empty folder can be
    // removed.
    std::fs::remove_dir(&music).unwrap();
    std::fs::rename(card.0.join("pulled"), &music).unwrap();
    fetcher.retry(&songs[0].key);
    fetcher.add(vec![songs[1].clone()]);
    until("both are there", || fetcher.state().fetched == 2);
    fetcher.end();
}

#[test]
fn one_song_after_another_and_the_queue_is_kept() {
    let card = Card::new();
    let source = MadeUp::default();
    let songs: Vec<Song> = (0..4)
        .map(|n| source.offer(&format!("Song {n}"), "x", "wav", only(wav(9000 + n, 1))))
        .collect();
    let mut strange = songs[3].clone();
    strange.key.source = "not in this version".into();
    let mut gone = songs[3].clone();
    gone.key.song = "77".into();
    let (fetcher, _) = start(card.config(), &source);
    fetcher.hold(Some(Hold::Battery));
    let mut all = songs.clone();
    all.extend([strange.clone(), gone.clone(), songs[0].clone()]);
    fetcher.add(all);
    fetcher.remove(&songs[1].key);
    std::thread::sleep(Duration::from_millis(30));
    let state = fetcher.state();
    assert_eq!((state.hold, state.fetched), (Some(Hold::Battery), 0));
    assert_eq!(state.items.len(), 5);
    fetcher.end();

    // At the next start the cable is in.
    let (fetcher, finished) = start(card.config(), &source);
    until("three are fetched", || fetcher.state().fetched == 3);
    until("the last one fails", || {
        stages(&fetcher.state()) == [Stage::Waiting, Stage::Failed(Trouble::Gone)]
    });
    assert_eq!(fetcher.state().items[0].song, strange);
    let paths: Vec<PathBuf> = finished.try_iter().collect();
    let names: Vec<_> = paths.iter().map(|p| p.file_name().unwrap()).collect();
    assert_eq!(names, ["Song 0.wav", "Song 2.wav", "Song 3.wav"]);
    fetcher.end();

    let (fetcher, _) = start(card.config(), &source);
    assert_eq!(fetcher.state().items.len(), 2, "what failed is there still");
    fetcher.end();
}

#[test]
fn without_an_answer_it_waits_longer_each_time_and_goes_on() {
    let card = Card::new();
    let source = MadeUp::default();
    let bytes = tagged(wav(3 * PIECE, 3), "wav", ROADS);
    let song = source.offer("", "", "wav", only(bytes.clone()));
    let after = |pieces: usize| ((pieces * PIECE) as u64, Trouble::NoAnswer);
    source
        .script()
        .fetches
        .extend([after(1), after(1), after(0)]);
    let (fetcher, finished) = start(card.config(), &source);
    let started = Instant::now();
    fetcher.add(vec![song]);
    let resting = [(NAME.to_string(), Trouble::NoAnswer)];
    until("it says so", || fetcher.state().resting == resting);
    assert_eq!(stages(&fetcher.state()), [Stage::Waiting]);
    let path = finished.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(started.elapsed() >= Duration::from_millis(40 + 80 + 160));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    let from: Vec<usize> = source
        .script()
        .asked
        .iter()
        .map(|(_, at)| *at as usize)
        .collect();
    assert_eq!(from, [0, PIECE, 2 * PIECE, 2 * PIECE]);
    until("nothing rests", || fetcher.state().resting.is_empty());
    fetcher.end();
}

#[test]
fn it_waits_for_a_sign_in_and_as_long_as_a_source_asks() {
    let card = Card::new();
    let source = MadeUp::default();
    let song = source.offer("a", "b", "wav", only(wav(2 * PIECE, 3)));
    source
        .script()
        .fetches
        .push_back((PIECE as u64, Trouble::SignedOut));
    let (fetcher, finished) = start(card.config(), &source);
    fetcher.add(vec![song]);
    until("signed out", || !fetcher.state().resting.is_empty());
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(source.script().asked.len(), 1, "it does not ask by itself");
    source.script().fetches.push_back((0, Trouble::Wait(1)));
    fetcher.go_on(NAME);
    until("it asks", || source.script().asked.len() == 2);
    let asked = Instant::now();
    until("it waits", || {
        fetcher.state().resting == [(NAME.to_string(), Trouble::Wait(1))]
    });
    // Neither the listener nor another network makes that shorter.
    fetcher.go_on(NAME);
    fetcher.hold(Some(Hold::WifiOff));
    fetcher.hold(None);
    finished.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(asked.elapsed() >= Duration::from_millis(950));
    fetcher.end();
}

#[test]
fn wifi_that_is_switched_off_ends_a_song_and_it_goes_on_later() {
    let card = Card::new();
    let source = MadeUp::default();
    let bytes = wav(8 * PIECE, 3);
    let song = source.offer("a", "b", "wav", only(bytes.clone()));
    source.script().takes = Duration::from_millis(15);
    let (fetcher, finished) = start(card.config(), &source);
    fetcher.add(vec![song]);
    let begun =
        |state: State| matches!(stages(&state)[..], [Stage::Fetching(percent)] if percent > 20);
    until("some of it is there", || begun(fetcher.state()));
    fetcher.hold(Some(Hold::WifiOff));
    until("it ends", || stages(&fetcher.state()) == [Stage::Waiting]);
    assert_eq!(fetcher.state().resting, [], "it is not the source's fault");
    fetcher.hold(None);
    let path = finished.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    let from = source.script().asked[1].1;
    assert!(from >= PIECE as u64, "{from}");
    fetcher.end();
}

#[test]
fn a_song_that_is_taken_away_on_its_way_leaves_nothing() {
    let card = Card::new();
    let source = MadeUp::default();
    let songs = [1, 2].map(|n| source.offer(&n.to_string(), "b", "wav", only(wav(6 * PIECE, n))));
    source.script().takes = Duration::from_millis(15);
    let (fetcher, finished) = start(card.config(), &source);
    fetcher.add(vec![songs[0].clone()]);
    until("it begins", || !card.files(".dacos/incoming").is_empty());
    // Chosen while another is on its way, and kept at once.
    fetcher.add(vec![songs[1].clone()]);
    let queue = card.config().queue();
    until("both are kept", || {
        std::fs::read_to_string(&queue).is_ok_and(|text| text.lines().count() == 4)
    });
    fetcher.remove(&songs[0].key);
    let path = finished.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(path.ends_with("2/2.wav"));
    until("the queue is empty", || fetcher.state().items.is_empty());
    fetcher.end();
    assert_eq!(card.files(".dacos/incoming"), Vec::<String>::new());
    assert_eq!(card.files("Artists"), ["Artists/b/2/2.wav"]);
}

#[test]
fn a_cover_without_an_answer_does_not_keep_a_song_away_for_ever() {
    let card = Card::new();
    let source = MadeUp::default();
    let songs = [1, 2].map(|n| {
        let offered = Offered {
            bytes: wav(3000, n),
            covers: vec![JPEG.to_vec()],
        };
        source.offer(&n.to_string(), "b", "wav", offered)
    });
    source
        .script()
        .covers
        .extend([Trouble::NoAnswer, Trouble::NoAnswer]);
    let (fetcher, finished) = start(card.config(), &source);
    fetcher.add(songs.to_vec());
    for _ in &songs {
        finished.recv_timeout(Duration::from_secs(10)).unwrap();
    }
    fetcher.end();
    // The song itself was asked for once: all of it was there.
    assert_eq!(source.script().asked.len(), 2);
    let files = card.files("Artists");
    assert_eq!(
        files,
        [
            "Artists/b/1/1.wav",
            "Artists/b/2/2.wav",
            "Artists/b/2/cover.jpg"
        ]
    );
}
