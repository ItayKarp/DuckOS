//! Scans folders of generated audio files.
//!
//! The files are tiny but real: a WAV with a few seconds of silence, and a
//! FLAC that is only its header. Tags are written with the same library the
//! scanner reads them with, so these tests cover the scanner's logic (ids,
//! moves, missing files) and its use of that library. They do not prove that
//! every tagging program's output is read correctly.

use std::path::{Path, PathBuf};

use dacos_library::{LibIndex, ScanOptions, scan, take_in};
use lofty::config::WriteOptions;
use lofty::prelude::*;
use lofty::tag::Tag;

/// A mono 8-bit 8 kHz WAV of silence.
fn wav(seconds: u32) -> Vec<u8> {
    let data_len = seconds * 8_000;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&8_000u32.to_le_bytes()); // sample rate
    b.extend_from_slice(&8_000u32.to_le_bytes()); // byte rate
    b.extend_from_slice(&1u16.to_le_bytes()); // block align
    b.extend_from_slice(&8u16.to_le_bytes()); // bits per sample
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(b.len() + data_len as usize, 0x80);
    b
}

/// A FLAC stream that is only its STREAMINFO block: 44.1 kHz, stereo, 16-bit,
/// with the given length and no audio frames.
fn flac(seconds: u64) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"fLaC");
    b.push(0x80); // last metadata block, type 0 (STREAMINFO)
    b.extend_from_slice(&[0, 0, 34]);
    b.extend_from_slice(&4096u16.to_be_bytes()); // min block size
    b.extend_from_slice(&4096u16.to_be_bytes()); // max block size
    b.extend_from_slice(&[0; 6]); // min and max frame size: unknown
    let samples = seconds * 44_100;
    let packed: u64 = (44_100u64 << 44) | (1 << 41) | (15 << 36) | samples;
    b.extend_from_slice(&packed.to_be_bytes());
    b.extend_from_slice(&[0; 16]); // MD5: unknown
    b
}

#[derive(Default, Clone)]
struct Meta<'a> {
    artist: &'a str,
    album_artist: &'a str,
    album: &'a str,
    title: &'a str,
    genre: &'a str,
    date: &'a str,
    disc: u32,
    track: u32,
    isrc: &'a str,
    mbid: &'a str,
}

fn write(root: &Path, relative: &str, bytes: Vec<u8>, meta: &Meta) -> PathBuf {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    tag(&path, meta);
    path
}

fn tag(path: &Path, meta: &Meta) {
    let tag_type = lofty::read_from_path(path).unwrap().primary_tag_type();
    let mut tag = Tag::new(tag_type);
    let mut text = |key: ItemKey, value: &str| {
        if !value.is_empty() {
            tag.insert_text(key, value.to_string());
        }
    };
    text(ItemKey::TrackArtist, meta.artist);
    text(ItemKey::AlbumArtist, meta.album_artist);
    text(ItemKey::AlbumTitle, meta.album);
    text(ItemKey::TrackTitle, meta.title);
    text(ItemKey::Genre, meta.genre);
    text(ItemKey::RecordingDate, meta.date);
    text(ItemKey::Isrc, meta.isrc);
    text(ItemKey::MusicBrainzRecordingId, meta.mbid);
    if meta.track > 0 {
        tag.set_track(meta.track);
    }
    if meta.disc > 0 {
        tag.set_disk(meta.disc);
    }
    tag.save_to_path(path, WriteOptions::default()).unwrap();
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let path = std::env::temp_dir().join(format!("dacos-scan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Dir(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const ROADS: Meta = Meta {
    artist: "Portishead",
    album_artist: "Portishead",
    album: "Dummy",
    title: "Roads",
    genre: "Trip Hop; Electronic",
    date: "1994-08-22",
    disc: 1,
    track: 8,
    isrc: "GBAAA9400008",
    mbid: "11111111-2222-3333-4444-555555555555",
};

fn simple<'a>(artist: &'a str, album: &'a str, title: &'a str, track: u32) -> Meta<'a> {
    Meta {
        artist,
        album,
        title,
        track,
        ..Meta::default()
    }
}

/// A small collection: one fully tagged FLAC, two WAVs, and things that must
/// be ignored.
fn collection(root: &Path) {
    write(root, "Portishead/Dummy/08 Roads.flac", flac(305), &ROADS);
    write(
        root,
        "Portishead/Dummy/11 Glory Box.wav",
        wav(3),
        &simple("Portishead", "Dummy", "Glory Box", 11),
    );
    write(
        root,
        "Massive Attack/Mezzanine/03 Teardrop.wav",
        wav(5),
        &simple("Massive Attack", "Mezzanine", "Teardrop", 3),
    );
    std::fs::write(root.join("Portishead/Dummy/cover.jpg"), b"not audio").unwrap();
    std::fs::write(
        root.join("Portishead/Dummy/._08 Roads.flac"),
        b"macOS companion file",
    )
    .unwrap();
    std::fs::create_dir_all(root.join(".dacos/rec")).unwrap();
    std::fs::write(root.join(".dacos/rec/hidden.wav"), wav(1)).unwrap();
}

fn rescan(root: &Path, index: &LibIndex) -> (LibIndex, dacos_library::ScanReport) {
    scan(root, index, &ScanOptions::default()).unwrap()
}

fn by_title<'a>(index: &'a LibIndex, title: &str) -> &'a dacos_library::LibTrack {
    index
        .tracks
        .iter()
        .find(|t| t.title == title)
        .unwrap_or_else(|| panic!("no track titled {title}"))
}

#[test]
fn a_first_scan_reads_tags_and_numbers_tracks_in_path_order() {
    let dir = Dir::new("first");
    collection(&dir.0);
    let (index, report) = rescan(&dir.0, &LibIndex::default());

    assert_eq!(
        report.files, 3,
        "the picture, the hidden folder and the ._ file are not audio files"
    );
    assert_eq!(
        (
            report.new,
            report.unchanged,
            report.updated,
            report.moved,
            report.missing
        ),
        (3, 0, 0, 0, 0)
    );
    assert!(report.unreadable.is_empty(), "{:?}", report.unreadable);
    let paths: Vec<&str> = index.tracks.iter().map(|t| t.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "Massive Attack/Mezzanine/03 Teardrop.wav",
            "Portishead/Dummy/08 Roads.flac",
            "Portishead/Dummy/11 Glory Box.wav"
        ]
    );
    assert_eq!(
        index.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
        [1, 2, 3]
    );

    let roads = by_title(&index, "Roads");
    assert_eq!(
        (
            roads.artist.as_str(),
            roads.album_artist.as_str(),
            roads.album.as_str()
        ),
        ("Portishead", "Portishead", "Dummy")
    );
    assert_eq!(
        (roads.disc, roads.track, roads.year, roads.duration_s),
        (1, 8, 1994, 305)
    );
    assert_eq!(roads.genres, ["Trip Hop", "Electronic"]);
    assert_eq!(roads.isrc, "GBAAA9400008");
    assert_eq!(roads.mb_recording, "11111111-2222-3333-4444-555555555555");
    assert!(roads.size > 0 && roads.mtime > 0 && !roads.missing);

    let teardrop = by_title(&index, "Teardrop");
    assert_eq!((teardrop.duration_s, teardrop.track), (5, 3));
    assert_eq!(report.coverage.tracks, 3);
    assert_eq!(
        (
            report.coverage.genre,
            report.coverage.isrc,
            report.coverage.album
        ),
        (1, 1, 3)
    );
}

#[test]
fn a_rescan_of_an_unchanged_folder_opens_nothing_and_changes_nothing() {
    let dir = Dir::new("unchanged");
    collection(&dir.0);
    let (first, _) = rescan(&dir.0, &LibIndex::default());
    let (second, report) = rescan(&dir.0, &first);
    assert_eq!(second, first);
    assert_eq!((report.unchanged, report.new, report.updated), (3, 0, 0));

    // The index survives being written and read back.
    let file = dir.0.join("library.tsv");
    first.write(&file).unwrap();
    assert_eq!(LibIndex::read(&file).unwrap(), first);
}

#[test]
fn retagging_keeps_the_id_and_updates_the_tags() {
    let dir = Dir::new("retag");
    collection(&dir.0);
    let (first, _) = rescan(&dir.0, &LibIndex::default());
    let id = by_title(&first, "Teardrop").id;

    let path = dir.0.join("Massive Attack/Mezzanine/03 Teardrop.wav");
    tag(
        &path,
        &Meta {
            genre: "Trip Hop",
            ..simple(
                "Massive Attack",
                "Mezzanine",
                "Teardrop (with a longer title)",
                3,
            )
        },
    );
    let (second, report) = rescan(&dir.0, &first);
    assert_eq!((report.updated, report.unchanged, report.new), (1, 2, 0));
    let track = second.tracks.iter().find(|t| t.id == id).unwrap();
    assert_eq!(track.title, "Teardrop (with a longer title)");
    assert_eq!(track.genres, ["Trip Hop"]);
}

#[test]
fn a_moved_or_renamed_file_keeps_its_id() {
    let dir = Dir::new("move");
    collection(&dir.0);
    let (first, _) = rescan(&dir.0, &LibIndex::default());
    let id = by_title(&first, "Roads").id;

    std::fs::create_dir_all(dir.0.join("Trip Hop/Portishead - Dummy")).unwrap();
    std::fs::rename(
        dir.0.join("Portishead/Dummy/08 Roads.flac"),
        dir.0.join("Trip Hop/Portishead - Dummy/Roads.flac"),
    )
    .unwrap();
    let (second, report) = rescan(&dir.0, &first);
    assert_eq!((report.moved, report.new, report.missing), (1, 0, 0));
    let roads = by_title(&second, "Roads");
    assert_eq!(roads.id, id);
    assert_eq!(roads.path, "Trip Hop/Portishead - Dummy/Roads.flac");
    assert_eq!(second.tracks.len(), 3, "it is not listed twice");
}

#[test]
fn a_missing_file_keeps_its_id_and_gets_it_back() {
    let dir = Dir::new("missing");
    collection(&dir.0);
    let (first, _) = rescan(&dir.0, &LibIndex::default());
    let glory = by_title(&first, "Glory Box").clone();
    assert_eq!(glory.id, 3, "the highest id in the library");

    // Take the file away (a half-copied card, say) and add a new one.
    let path = dir.0.join("Portishead/Dummy/11 Glory Box.wav");
    let parked = dir.0.join("parked.bin");
    std::fs::rename(&path, &parked).unwrap();
    write(
        &dir.0,
        "Massive Attack/Mezzanine/01 Angel.wav",
        wav(4),
        &simple("Massive Attack", "Mezzanine", "Angel", 1),
    );
    let (second, report) = rescan(&dir.0, &first);
    assert_eq!((report.missing, report.new), (1, 1));
    let gone = second.tracks.iter().find(|t| t.id == glory.id).unwrap();
    assert!(gone.missing);
    assert_eq!(gone.title, "Glory Box", "what was known about it is kept");
    assert_eq!(
        by_title(&second, "Angel").id,
        4,
        "the new track does not take the missing one's id"
    );
    assert!(
        second
            .to_rec()
            .tracks()
            .iter()
            .find(|t| t.id == glory.id)
            .unwrap()
            .hidden,
        "it cannot be put in a mix"
    );

    // The file comes back.
    std::fs::rename(&parked, &path).unwrap();
    let (third, report) = rescan(&dir.0, &second);
    assert_eq!((report.returned, report.missing, report.new), (1, 0, 0));
    let back = third.tracks.iter().find(|t| t.id == glory.id).unwrap();
    assert!(!back.missing);
    assert_eq!(back.path, glory.path);
}

#[test]
fn forgotten_tracks_do_not_have_their_ids_reused() {
    let dir = Dir::new("forget");
    collection(&dir.0);
    let (first, _) = rescan(&dir.0, &LibIndex::default());
    std::fs::remove_file(dir.0.join("Portishead/Dummy/11 Glory Box.wav")).unwrap();

    let options = ScanOptions {
        forget_missing: true,
    };
    let (second, report) = scan(&dir.0, &first, &options).unwrap();
    assert_eq!((report.forgotten, report.missing), (1, 0));
    assert_eq!(second.tracks.len(), 2);

    // Save, reload, add a file: the id of the forgotten track (3) stays retired.
    let file = dir.0.join("library.tsv");
    second.write(&file).unwrap();
    let reloaded = LibIndex::read(&file).unwrap();
    write(
        &dir.0,
        "New/Thing.wav",
        wav(2),
        &simple("Someone", "Something", "New Thing", 1),
    );
    let (third, _) = rescan(&dir.0, &reloaded);
    assert_eq!(by_title(&third, "New Thing").id, 4);
}

#[test]
fn untagged_and_broken_files_are_handled() {
    let dir = Dir::new("odd");
    std::fs::create_dir_all(dir.0.join("Loose")).unwrap();
    std::fs::write(dir.0.join("Loose/Field Recording 7.wav"), wav(2)).unwrap();
    std::fs::write(dir.0.join("Loose/broken.flac"), b"this is not a FLAC file").unwrap();

    let (index, report) = rescan(&dir.0, &LibIndex::default());
    assert_eq!(report.files, 2);
    assert_eq!(
        index.tracks.len(),
        1,
        "the broken file is reported, not indexed"
    );
    assert_eq!(report.unreadable.len(), 1);
    assert_eq!(report.unreadable[0].0, "Loose/broken.flac");

    let track = &index.tracks[0];
    assert_eq!(
        track.title, "Field Recording 7",
        "the file name stands in for a missing title"
    );
    assert_eq!(track.artist, "Unknown Artist");
    assert_eq!(track.duration_s, 2);
    assert_eq!(report.coverage.artist, 0);

    // A file that was readable and then becomes unreadable keeps its entry.
    std::fs::write(
        dir.0.join("Loose/Field Recording 7.wav"),
        b"corrupted now, and a different size",
    )
    .unwrap();
    let (after, report) = rescan(&dir.0, &index);
    assert_eq!(after.tracks.len(), 1);
    assert_eq!(after.tracks[0].title, "Field Recording 7");
    assert_eq!(report.unreadable.len(), 2);
}

#[test]
fn two_copies_of_one_recording_are_two_tracks() {
    let dir = Dir::new("copies");
    write(&dir.0, "a/Roads.flac", flac(305), &ROADS);
    write(&dir.0, "b/Roads.flac", flac(305), &ROADS);
    let (index, _) = rescan(&dir.0, &LibIndex::default());
    assert_eq!(index.tracks.len(), 2);

    // Remove one and move the other: one move, one missing, never two ids on one file.
    std::fs::remove_file(dir.0.join("a/Roads.flac")).unwrap();
    std::fs::create_dir_all(dir.0.join("c")).unwrap();
    std::fs::rename(dir.0.join("b/Roads.flac"), dir.0.join("c/Roads.flac")).unwrap();
    let (after, report) = rescan(&dir.0, &index);
    assert_eq!((report.moved, report.missing, report.new), (1, 1, 0));
    assert_eq!(after.tracks.iter().filter(|t| !t.missing).count(), 1);
}

#[test]
fn an_empty_or_absent_folder() {
    let dir = Dir::new("empty");
    let (index, report) = rescan(&dir.0, &LibIndex::default());
    assert!(index.tracks.is_empty());
    assert_eq!(report.files, 0);
    assert!(
        scan(
            &dir.0.join("does-not-exist"),
            &LibIndex::default(),
            &ScanOptions::default()
        )
        .is_err()
    );
}

#[test]
fn one_song_is_taken_in_as_a_scan_would_have() {
    let dir = Dir::new("take-in");
    collection(&dir.0);
    let (mut index, _) = rescan(&dir.0, &LibIndex::default());

    // New: the next id, and nothing left for a scan to do.
    let angel = simple("Massive Attack", "Mezzanine", "Angel", 1);
    let path = write(
        &dir.0,
        "Massive Attack/Mezzanine/01 Angel.wav",
        wav(4),
        &angel,
    );
    assert_eq!(take_in(&dir.0, &mut index, &path), Ok(4));
    let (scanned, report) = rescan(&dir.0, &index);
    assert_eq!((&scanned, report.unchanged), (&index, 4));

    // The same file with other tags is the same track.
    let retitled = simple("Massive Attack", "Mezzanine", "Angel (Again)", 1);
    write(
        &dir.0,
        "Massive Attack/Mezzanine/01 Angel.wav",
        wav(4),
        &retitled,
    );
    assert_eq!(take_in(&dir.0, &mut index, &path), Ok(4));
    assert_eq!(by_title(&index, "Angel (Again)").id, 4);

    // So is a file that was moved, though no scan has missed it yet, and one
    // that comes back.
    let moved = dir.0.join("Angel.wav");
    std::fs::rename(&path, &moved).unwrap();
    assert_eq!(take_in(&dir.0, &mut index, &moved), Ok(4));
    assert_eq!(index.track(4).unwrap().path, "Angel.wav");
    std::fs::remove_file(&moved).unwrap();
    (index, _) = rescan(&dir.0, &index);
    assert!(index.track(4).unwrap().missing);
    write(&dir.0, "Angel.wav", wav(4), &retitled);
    assert_eq!(take_in(&dir.0, &mut index, &moved), Ok(4));
    assert!(!index.track(4).unwrap().missing);

    // A second copy of a song that is there is a track of its own.
    let copy = write(&dir.0, "Copy.wav", wav(4), &retitled);
    assert_eq!(take_in(&dir.0, &mut index, &copy), Ok(5));
}

#[test]
fn what_a_scan_leaves_out_is_not_taken_in() {
    let dir = Dir::new("refused");
    collection(&dir.0);
    let (mut index, _) = rescan(&dir.0, &LibIndex::default());
    let before = index.clone();
    std::fs::write(dir.0.join("Broken.flac"), b"no music").unwrap();
    std::fs::create_dir(dir.0.join("Folder.wav")).unwrap();
    let elsewhere = Dir::new("elsewhere");
    let outside = write(&elsewhere.0, "Song.wav", wav(1), &ROADS);
    let up = dir.0.join("..").join(elsewhere.0.file_name().unwrap());
    for path in [
        dir.0.join("Portishead/Dummy/cover.jpg"),
        dir.0.join("Portishead/Dummy/._08 Roads.flac"),
        dir.0.join(".dacos/rec/hidden.wav"),
        dir.0.join("Broken.flac"),
        dir.0.join("Folder.wav"),
        dir.0.join("Not There.wav"),
        outside,
        up.join("Song.wav"),
    ] {
        assert!(take_in(&dir.0, &mut index, &path).is_err(), "{path:?}");
        assert_eq!(index, before, "{path:?}");
    }
}

#[test]
fn a_fetched_song_without_tags_has_the_names_its_source_gave() {
    let dir = Dir::new("named");
    let bare = write(
        &dir.0,
        "Artists/Someone/Alone/Alone.wav",
        wav(4),
        &Meta::default(),
    );
    let half = Meta {
        artist: "Its Own Artist",
        ..Meta::default()
    };
    let tagged = write(&dir.0, "Artists/Other/Half.wav", wav(6), &half);
    for path in [&bare, &tagged] {
        let entry = dacos_library::added::Entry {
            path: path.strip_prefix(&dir.0).unwrap().to_str().unwrap().into(),
            size: std::fs::metadata(path).unwrap().len(),
            title: "Said Title".into(),
            artist: "Said Artist".into(),
            album: "Said Album".into(),
            ..Default::default()
        };
        dacos_library::added::add(&dir.0, &entry).unwrap();
    }
    let mut index = LibIndex::default();
    take_in(&dir.0, &mut index, &bare).unwrap();
    take_in(&dir.0, &mut index, &tagged).unwrap();
    let names = |i: usize| {
        let t = &index.tracks[i];
        (t.artist.clone(), t.album.clone(), t.title.clone())
    };
    let said = |artist: &str| (artist.into(), "Said Album".into(), "Said Title".into());
    assert_eq!(names(0), said("Said Artist"));
    assert_eq!(names(1), said("Its Own Artist"), "the tags win");

    // A scan agrees, also after the listener has moved the file.
    let (scanned, report) = rescan(&dir.0, &index);
    assert_eq!((&scanned, report.unchanged), (&index, 2));
    std::fs::rename(&bare, dir.0.join("Moved.wav")).unwrap();
    let (moved, report) = rescan(&dir.0, &index);
    assert_eq!((report.moved, report.new), (1, 0));
    assert_eq!(moved.track(1).unwrap().title, "Said Title");
}
