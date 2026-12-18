//! Runs the `dacos-sync` binary on synthetic exports in all four formats.
//!
//! A made-up listener plays three genres out of six for 300 days. The first
//! hundred days are written as a Last.fm CSV, the next hundred as a
//! ListenBrainz export and the last hundred as Spotify extended history, plus
//! a small Music.app library file. A "real" library index with music the
//! listener never played stands beside them.
//!
//! Set `DACOS_KEEP=<folder>` to write the files there and keep them.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use dacos_rec::rng::Rng;
use dacos_sync::libindex::{LibIndex, LibTrack};
use dacos_sync::timeutil::civil_from_days;

const NOW: i64 = 1_780_000_000;
const DAY: i64 = 86_400;
const GENRES: [&str; 6] = ["Jazz", "Dream Pop", "Trip Hop", "Ambient", "Folk", "Techno"];
const ARTISTS_PER_GENRE: u32 = 6;
const ALBUMS_PER_ARTIST: u32 = 3;
const TRACKS_PER_ALBUM: u32 = 10;
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn library() -> LibIndex {
    let mut tracks = Vec::new();
    let mut id = 0;
    for (g, genre) in GENRES.iter().enumerate() {
        for a in 0..ARTISTS_PER_GENRE {
            for b in 0..ALBUMS_PER_ARTIST {
                for t in 0..TRACKS_PER_ALBUM {
                    id += 1;
                    tracks.push(LibTrack {
                        id,
                        artist: format!("{genre} Artist {a}"),
                        album: format!("{genre} Record {a}.{b}"),
                        title: format!("Song {a}{b}{t} of {genre}"),
                        duration_s: 200 + (id % 90) as u16,
                        year: 1960 + 10 * g as u16 + b as u16,
                        genres: vec![genre.to_string()],
                        ..LibTrack::default()
                    });
                }
            }
        }
    }
    LibIndex::new(tracks)
}

struct Listen {
    /// Start, Unix seconds.
    start: i64,
    artist: String,
    album: String,
    title: String,
    duration_s: u32,
    finished: bool,
}

/// Twelve plays a day for 300 days. The listener knows four artists in each
/// of the first three genres and two albums by each, strongly prefers some
/// tracks, skips one play in five, and sometimes plays an artist that is not
/// in the library at all.
fn listening(lib: &LibIndex) -> Vec<Listen> {
    let mut rng = Rng::new(2026);
    let per_artist = (ALBUMS_PER_ARTIST * TRACKS_PER_ALBUM) as usize;
    let per_genre = ARTISTS_PER_GENRE as usize * per_artist;
    let mut out = Vec::new();
    for day in (0..300).rev() {
        for n in 0..12 {
            let start = NOW - day * DAY - (12 - n) * 1_500;
            let finished = rng.below(5) != 0;
            if rng.below(25) == 0 {
                out.push(Listen {
                    start,
                    artist: "Not In The Library".into(),
                    album: "Elsewhere".into(),
                    title: format!("Stray {}", rng.below(8)),
                    duration_s: 240,
                    finished,
                });
                continue;
            }
            let genre = match rng.below(10) {
                0..=4 => 0,
                5..=7 => 1,
                _ => 2,
            };
            let artist = rng.below(4);
            // Squaring the draw concentrates plays on the first tracks.
            let u = rng.unit();
            let track = ((u * u) * 20.0) as usize;
            let t = &lib.tracks[genre * per_genre + artist * per_artist + track];
            out.push(Listen {
                start,
                artist: t.artist.clone(),
                album: t.album.clone(),
                title: t.title.clone(),
                duration_s: u32::from(t.duration_s),
                finished,
            });
        }
    }
    out
}

fn iso(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(DAY));
    let s = unix.rem_euclid(DAY);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
}

fn lastfm_date(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(DAY));
    let s = unix.rem_euclid(DAY);
    format!(
        "{d:02} {} {y} {:02}:{:02}",
        MONTHS[m as usize - 1],
        s / 3600,
        s % 3600 / 60
    )
}

/// Writes the four exports and the library index into `dir`.
fn write_exports(dir: &Path) {
    let lib = library();
    lib.write(&dir.join("real-library.tsv")).unwrap();
    let listens = listening(&lib);
    let part = |from_days: i64, to_days: i64| {
        listens
            .iter()
            .filter(move |l| l.start >= NOW - from_days * DAY && l.start < NOW - to_days * DAY)
    };

    // Last.fm: scrobbles only, so skipped plays never appear. Some titles are
    // quoted because they contain a comma.
    let mut csv = String::new();
    for l in part(300, 200).filter(|l| l.finished) {
        let _ = writeln!(
            csv,
            "\"{}\",\"{}\",\"{}\",{}",
            l.artist,
            l.album,
            l.title,
            lastfm_date(l.start)
        );
    }
    std::fs::create_dir_all(dir.join("lastfm")).unwrap();
    std::fs::write(dir.join("lastfm/scrobbles.csv"), csv).unwrap();

    // ListenBrainz: one listen per line, in monthly files like the real export.
    let mut jsonl = String::new();
    for l in part(200, 100).filter(|l| l.finished) {
        let listen = serde_json::json!({
            "listened_at": l.start,
            "track_metadata": {
                "artist_name": l.artist, "track_name": l.title, "release_name": l.album,
                "additional_info": { "duration_ms": l.duration_s * 1000, "media_player": "test" }
            }
        });
        let _ = writeln!(jsonl, "{listen}");
    }
    std::fs::create_dir_all(dir.join("listenbrainz/listens/2025")).unwrap();
    std::fs::write(dir.join("listenbrainz/listens/2025/11.jsonl"), jsonl).unwrap();
    std::fs::write(
        dir.join("listenbrainz/user.json"),
        "{\"user_name\": \"someone\"}",
    )
    .unwrap_or(());

    // Spotify: extended history in two files, with skips, a podcast row, and
    // "Remastered" suffixes on some titles.
    let rows: Vec<serde_json::Value> = part(100, 0)
        .enumerate()
        .map(|(i, l)| {
            let ms = if l.finished { l.duration_s * 1000 } else { 4_000 + (i as u32 % 20) * 1_000 };
            let title = if i % 7 == 0 { format!("{} - Remastered 2011", l.title) } else { l.title.clone() };
            serde_json::json!({
                "ts": iso(l.start + i64::from(ms / 1000)),
                "platform": "ios", "ms_played": ms, "conn_country": "ZZ",
                "master_metadata_track_name": title,
                "master_metadata_album_artist_name": l.artist,
                "master_metadata_album_album_name": l.album,
                "spotify_track_uri": format!("spotify:track:{i}"),
                "episode_name": null,
                "reason_start": if i % 5 == 0 { "clickrow" } else { "trackdone" },
                "reason_end": if l.finished { "trackdone" } else { "fwdbtn" },
                "shuffle": i % 3 == 0, "skipped": !l.finished, "offline": false, "incognito_mode": false
            })
        })
        .chain(std::iter::once(serde_json::json!({
            "ts": iso(NOW - 50 * DAY), "ms_played": 1_800_000,
            "master_metadata_track_name": null, "master_metadata_album_artist_name": null,
            "episode_name": "A podcast episode", "reason_end": "endplay"
        })))
        .collect();
    std::fs::create_dir_all(dir.join("spotify")).unwrap();
    let (first, second) = rows.split_at(rows.len() / 2);
    for (name, part) in [
        ("Streaming_History_Audio_2025_0.json", first),
        ("Streaming_History_Audio_2026_1.json", second),
    ] {
        std::fs::write(
            dir.join("spotify").join(name),
            serde_json::to_string(part).unwrap(),
        )
        .unwrap();
    }
    // A file the Spotify importer must leave alone.
    std::fs::write(
        dir.join("spotify/Userdata.json"),
        "{\"username\": \"someone\"}",
    )
    .unwrap();

    // Music.app: totals for two tracks.
    let entry = |n: u32, t: &LibTrack, plays: u32| {
        format!(
            "<key>{n}</key><dict><key>Name</key><string>{}</string><key>Artist</key><string>{}</string>\
             <key>Album</key><string>{}</string><key>Genre</key><string>{}</string>\
             <key>Total Time</key><integer>{}</integer><key>Play Count</key><integer>{plays}</integer>\
             <key>Play Date UTC</key><date>{}</date><key>Date Added</key><date>{}</date></dict>",
            t.title,
            t.artist,
            t.album,
            t.genres[0],
            u32::from(t.duration_s) * 1000,
            iso(NOW - 30 * DAY),
            iso(NOW - 400 * DAY)
        )
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>Tracks</key><dict>{}{}</dict></dict></plist>\n",
        entry(1, &lib.tracks[0], 40),
        entry(2, &lib.tracks[700], 3)
    );
    std::fs::write(dir.join("Library.xml"), xml).unwrap();
}

struct Run {
    ok: bool,
    stdout: String,
    stderr: String,
}

fn sync(args: &[&str], dir: &Path) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_dacos-sync"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    Run {
        ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

const SOURCES: [&str; 8] = [
    "--spotify",
    "spotify",
    "--listenbrainz",
    "listenbrainz/listens",
    "--lastfm",
    "lastfm",
    "--apple-music",
    "Library.xml",
];

#[test]
fn history_in_four_formats_is_imported_and_replayed() {
    let keep = std::env::var_os("DACOS_KEEP").map(PathBuf::from);
    let dir = keep.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("dacos-sync-e2e-{}", std::process::id()))
    });
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_exports(&dir);

    // 1. A stand-in library from the history alone.
    let mut args = vec!["library-from-history", "--out", "standin.tsv"];
    args.extend(SOURCES);
    let run = sync(&args, &dir);
    assert!(run.ok, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("Spotify:") && run.stdout.contains("in 2 file(s)"),
        "{}",
        run.stdout
    );
    let standin = LibIndex::read(&dir.join("standin.tsv")).unwrap();
    assert!(
        standin.tracks.len() > 200 && standin.tracks.len() < 260,
        "{} tracks",
        standin.tracks.len()
    );
    assert!(
        standin
            .tracks
            .iter()
            .any(|t| t.artist == "Not In The Library")
    );

    // Every play matches the library that was built from it.
    let mut args = vec!["import", "--library", "standin.tsv", "--out", "standin.log"];
    args.extend(SOURCES);
    let run = sync(&args, &dir);
    assert!(run.ok, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.contains("100.0%"), "{}", run.stdout);
    assert!(!run.stdout.contains("no match in the library"));

    // 2. The same history against the real library: strays become ghosts.
    let mut args = vec![
        "import",
        "--library",
        "real-library.tsv",
        "--out",
        "history.log",
        "--ghosts",
        "ghosts.tsv",
    ];
    args.extend(SOURCES);
    let run = sync(&args, &dir);
    assert!(run.ok, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.contains("Not In The Library"), "{}", run.stdout);
    assert!(
        run.stdout.contains("Last.fm")
            && run.stdout.contains("ListenBrainz")
            && run.stdout.contains("Music.app")
    );
    let ghosts = std::fs::read_to_string(dir.join("ghosts.tsv")).unwrap();
    assert!(
        ghosts.lines().count() > 50,
        "about one play in 25 is a stray"
    );
    assert!(
        ghosts
            .lines()
            .skip(1)
            .all(|l| l.contains("Not In The Library"))
    );

    // Output files are never overwritten silently.
    let run = sync(&args, &dir);
    assert!(!run.ok);
    assert!(run.stderr.contains("already exists"), "{}", run.stderr);

    // 3. Replay.
    let run = sync(
        &[
            "replay",
            "--library",
            "real-library.tsv",
            "--events",
            "history.log",
            "--weeks",
            "24",
            "--json",
            "replay.json",
        ],
        &dir,
    );
    assert!(run.ok, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("DACOS mixes") && run.stdout.contains("Random"),
        "{}",
        run.stdout
    );
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("replay.json")).unwrap()).unwrap();
    assert!(json["steps"].as_u64().unwrap() >= 20, "{}", json["steps"]);
    let method = |name: &str| {
        json["methods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == name)
            .unwrap_or_else(|| panic!("{name}"))
            .clone()
    };
    let (mixes, activation, random) = (
        method("DACOS mixes"),
        method("Activation only"),
        method("Random"),
    );
    let recall = |m: &serde_json::Value| m["recall"].as_f64().unwrap();
    // This listener replays a small set of favourites, so ranking by activation
    // alone is hard to beat on recall; the mixes trade some of it for variety.
    // What must hold is that both are far better than chance.
    assert!(
        recall(&mixes) > 2.0 * recall(&random),
        "mixes {} vs random {}",
        recall(&mixes),
        recall(&random)
    );
    assert!(
        recall(&activation) > 4.0 * recall(&random),
        "activation {} vs random {}",
        recall(&activation),
        recall(&random)
    );
    assert!(
        mixes["artist_recall"].as_f64().unwrap() > 0.8,
        "{}",
        mixes["artist_recall"]
    );
    let structure = &json["structure"];
    let mix_count = structure["mixes"].as_f64().unwrap();
    assert!((3.0..=6.0).contains(&mix_count), "{mix_count}");
    assert!(
        structure["unheard"].as_f64().unwrap() >= 0.15,
        "the unheard floor holds: {}",
        structure["unheard"]
    );
    assert!(json["calibration"]["samples"].as_u64().unwrap() > 500);

    // 4. Report.
    let run = sync(&["report", "--events", "history.log"], &dir);
    assert!(run.ok, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("imported from other services"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("shuffle"),
        "shuffled Spotify streams are grouped: {}",
        run.stdout
    );

    if keep.is_none() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// A mono 8-bit 8 kHz WAV of silence, with no tags.
fn wav(seconds: u32) -> Vec<u8> {
    let data_len = seconds * 8_000;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    for field in [1u16, 1] {
        b.extend_from_slice(&field.to_le_bytes()); // PCM, mono
    }
    b.extend_from_slice(&8_000u32.to_le_bytes()); // sample rate
    b.extend_from_slice(&8_000u32.to_le_bytes()); // byte rate
    for field in [1u16, 8] {
        b.extend_from_slice(&field.to_le_bytes()); // block align, bits per sample
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(b.len() + data_len as usize, 0x80);
    b
}

#[test]
fn scan_creates_then_updates_a_library_index() {
    let dir = std::env::temp_dir().join(format!("dacos-sync-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("music/Some Artist/An Album")).unwrap();
    std::fs::write(dir.join("music/Some Artist/An Album/01 First.wav"), wav(3)).unwrap();
    std::fs::write(dir.join("music/Some Artist/An Album/02 Second.wav"), wav(4)).unwrap();
    std::fs::write(
        dir.join("music/Some Artist/An Album/cover.jpg"),
        b"not audio",
    )
    .unwrap();

    let run = sync(
        &["scan", "--music", "music", "--library", "library.tsv"],
        &dir,
    );
    assert!(run.ok, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("2 audio files") && run.stdout.contains("2 new"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("Fewer than half the tracks have a genre"),
        "{}",
        run.stdout
    );
    let first = LibIndex::read(&dir.join("library.tsv")).unwrap();
    assert_eq!(
        first
            .tracks
            .iter()
            .map(|t| (t.id, t.title.as_str(), t.duration_s))
            .collect::<Vec<_>>(),
        [(1, "01 First", 3), (2, "02 Second", 4)]
    );

    // A rescan updates the same file in place and keeps the ids.
    std::fs::write(dir.join("music/Some Artist/An Album/03 Third.wav"), wav(2)).unwrap();
    std::fs::remove_file(dir.join("music/Some Artist/An Album/01 First.wav")).unwrap();
    let run = sync(
        &["scan", "--music", "music", "--library", "library.tsv"],
        &dir,
    );
    assert!(run.ok, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("1 new, 1 unchanged") && run.stdout.contains("1 tracks are missing"),
        "{}",
        run.stdout
    );
    let second = LibIndex::read(&dir.join("library.tsv")).unwrap();
    assert_eq!(
        second
            .tracks
            .iter()
            .map(|t| (t.id, t.missing))
            .collect::<Vec<_>>(),
        [(1, true), (2, false), (3, false)]
    );

    // A stand-in library built from history is never scanned over.
    std::fs::write(
        dir.join("standin.tsv"),
        "id\tartist\ttitle\n1\tSomeone\tSomething\n",
    )
    .unwrap();
    let run = sync(
        &["scan", "--music", "music", "--library", "standin.tsv"],
        &dir,
    );
    assert!(!run.ok);
    assert!(run.stderr.contains("stand-in library"), "{}", run.stderr);

    let run = sync(
        &["scan", "--music", "no-such-folder", "--library", "x.tsv"],
        &dir,
    );
    assert!(!run.ok);
    assert!(run.stderr.contains("is not a folder"), "{}", run.stderr);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bad_invocations_fail_with_a_message() {
    let dir = std::env::temp_dir();
    let run = sync(
        &[
            "replay",
            "--library",
            "/nonexistent/library.tsv",
            "--events",
            "x.log",
        ],
        &dir,
    );
    assert!(!run.ok);
    assert!(
        run.stderr.contains("/nonexistent/library.tsv"),
        "{}",
        run.stderr
    );

    let run = sync(&["import", "--bogus"], &dir);
    assert!(!run.ok);
    assert!(run.stderr.contains("unknown argument"), "{}", run.stderr);

    let run = sync(&["frobnicate"], &dir);
    assert!(!run.ok);
    assert!(run.stderr.contains("unknown command"), "{}", run.stderr);

    assert!(sync(&["--help"], &dir).ok);
}
