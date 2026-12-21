//! Bringing a library index up to date with a folder of music.
//!
//! The one rule that matters: **a track keeps its id.** Event logs refer to
//! tracks by id, so a rescan must never renumber anything.
//!
//! * A file at a known path keeps its id, whatever happened to its tags.
//! * A file at a new path whose tags match a track that has gone missing is
//!   that track, moved or renamed, and takes over its id.
//! * Anything else is new and gets a fresh id.
//! * A track whose file is no longer there is kept and marked missing, so it
//!   gets its id back if the file returns (a card that was only half copied,
//!   say). `forget_missing` drops such tracks; their ids are still not reused.
//!
//! Files whose size and modification time have not changed are not opened
//! again, which is what makes a rescan of a large card quick.

use std::collections::HashMap;
use std::fs::Metadata;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::added::Added;
use crate::libindex::{LibIndex, LibTrack};
use crate::normalize::strict;
use crate::tags::{self, Tags};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanOptions {
    /// Drop tracks whose files are gone, instead of keeping them as missing.
    pub forget_missing: bool,
}

/// How many present tracks carry each tag.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Coverage {
    pub tracks: usize,
    pub artist: usize,
    pub title: usize,
    pub album: usize,
    pub genre: usize,
    pub year: usize,
    pub isrc: usize,
    pub mb_recording: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    /// Audio files found.
    pub files: usize,
    /// Tracks seen for the first time.
    pub new: usize,
    /// Known files that had not changed and were not opened.
    pub unchanged: usize,
    /// Known files whose tags were read again.
    pub updated: usize,
    /// Files recognised by their tags at a new path.
    pub moved: usize,
    /// Tracks that had been missing and are back.
    pub returned: usize,
    /// Tracks whose files were not found (all of them, not only newly so).
    pub missing: usize,
    /// Missing tracks dropped because `forget_missing` was set.
    pub forgotten: usize,
    /// Files that could not be read, with the reason.
    pub unreadable: Vec<(String, String)>,
    pub coverage: Coverage,
}

struct Found {
    path: PathBuf,
    relative: String,
    size: u64,
    mtime: u64,
}

impl Found {
    fn new(root: &Path, path: PathBuf, meta: &Metadata) -> Found {
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        Found {
            path,
            relative,
            size: meta.len(),
            mtime,
        }
    }
}

/// Collects audio files under `dir`, depth first, in name order. Hidden files
/// and folders (including macOS's `._` companions and `.dacos`) and symbolic
/// links are skipped.
fn walk(root: &Path, dir: &Path, out: &mut Vec<Found>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            walk(root, &path, out)?;
        } else if kind.is_file() && tags::is_audio(&path) {
            let meta = entry.metadata()?;
            out.push(Found::new(root, path, &meta));
        }
    }
    Ok(())
}

/// Fills a track from a file's tags, falling back to what the source of a
/// fetched song said of it, and then to the file name and "Unknown Artist".
fn apply(track: &mut LibTrack, mut tags: Tags, found: &Found, added: &Added) {
    if let Some(said) = added.about(&found.relative, found.size) {
        if tags.artist.is_empty() && tags.album_artist.is_empty() {
            tags.artist.clone_from(&said.artist);
        }
        for (tag, said) in [
            (&mut tags.title, &said.title),
            (&mut tags.album, &said.album),
        ] {
            if tag.is_empty() {
                tag.clone_from(said);
            }
        }
    }
    let stem = Path::new(&found.relative)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned());
    track.title = if tags.title.is_empty() {
        stem.unwrap_or_default()
    } else {
        tags.title
    };
    track.artist = match (tags.artist.is_empty(), tags.album_artist.is_empty()) {
        (false, _) => tags.artist,
        (true, false) => tags.album_artist.clone(),
        (true, true) => "Unknown Artist".to_string(),
    };
    track.album_artist = tags.album_artist;
    track.album = tags.album;
    track.disc = tags.disc;
    track.track = tags.track;
    track.duration_s = tags.duration_s;
    track.year = tags.year;
    track.genres = tags.genres;
    track.isrc = tags.isrc;
    track.mb_recording = tags.mb_recording;
    track.path = found.relative.clone();
    track.size = found.size;
    track.mtime = found.mtime;
    track.missing = false;
}

/// What identifies a recording apart from where its file is.
fn identity(t: &LibTrack) -> (String, String, String, u16, u16) {
    (
        strict(&t.artist),
        strict(&t.album),
        strict(&t.title),
        t.disc,
        t.track,
    )
}

/// Brings `index` up to date with one file, `path` in the music folder
/// `root`, without looking at any other: for a song that arrives while DACOS
/// runs. Returns the track's id. The rules are those of [`scan`], which finds
/// nothing left to do for this file afterwards.
///
/// What a scan would not have found is refused, and `index` is then as it was.
pub fn take_in(root: &Path, index: &mut LibIndex, path: &Path) -> Result<u32, String> {
    let within = path
        .strip_prefix(root)
        .map_err(|_| "it is not in the music folder")?;
    let plain = |c: Component| matches!(c, Component::Normal(name) if !name.to_string_lossy().starts_with('.'));
    if !within.components().all(plain) {
        return Err("hidden files and folders are left out".to_string());
    }
    if !tags::is_audio(path) {
        return Err("it is not a kind of music file DACOS knows".to_string());
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("it is not a file".to_string());
    }
    let found = Found::new(root, path.to_path_buf(), &meta);
    let mut track = LibTrack::default();
    apply(&mut track, tags::read(path)?, &found, &Added::of(root));

    let known = index.tracks.iter().position(|t| t.path == found.relative);
    let moved = || {
        let key = identity(&track);
        index.tracks.iter().position(|t| {
            t.duration_s.abs_diff(track.duration_s) <= 1
                && identity(t) == key
                // It may have gone since the last scan.
                && (t.missing || !(t.path.is_empty() || root.join(&t.path).exists()))
        })
    };
    match known.or_else(moved) {
        Some(at) => {
            track.id = index.tracks[at].id;
            index.tracks[at] = track;
            Ok(index.tracks[at].id)
        }
        None => {
            track.id = index.allocate_id();
            let id = track.id;
            index.tracks.push(track);
            Ok(id)
        }
    }
}

/// Scans `root` and returns `previous` brought up to date.
///
/// Fails only if a folder cannot be listed. A file that cannot be read is
/// reported and otherwise left as it was.
pub fn scan(
    root: &Path,
    previous: &LibIndex,
    options: &ScanOptions,
) -> std::io::Result<(LibIndex, ScanReport)> {
    let mut found = Vec::new();
    walk(root, root, &mut found)?;

    let added = Added::of(root);
    let mut index = previous.clone();
    let mut report = ScanReport {
        files: found.len(),
        ..ScanReport::default()
    };
    let by_path: HashMap<String, usize> = index
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.path.is_empty())
        .map(|(i, t)| (t.path.clone(), i))
        .collect();
    let mut seen = vec![false; index.tracks.len()];
    let mut pending: Vec<(Found, Tags)> = Vec::new();

    for file in found {
        match by_path.get(&file.relative) {
            Some(&pos) => {
                seen[pos] = true;
                let track = &mut index.tracks[pos];
                let was_missing = std::mem::replace(&mut track.missing, false);
                report.returned += usize::from(was_missing);
                if track.size == file.size && track.mtime == file.mtime {
                    report.unchanged += 1;
                    continue;
                }
                match tags::read(&file.path) {
                    Ok(tags) => {
                        apply(track, tags, &file, &added);
                        report.updated += 1;
                    }
                    // Keep what was known about it; it is still there.
                    Err(e) => report.unreadable.push((file.relative, e)),
                }
            }
            None => match tags::read(&file.path) {
                Ok(tags) => pending.push((file, tags)),
                Err(e) => report.unreadable.push((file.relative, e)),
            },
        }
    }

    // Tracks whose path was not found, by what identifies the recording. A
    // file at a new path that matches one of them has moved.
    let mut orphans: HashMap<(String, String, String, u16, u16), Vec<usize>> = HashMap::new();
    for (pos, track) in index.tracks.iter().enumerate() {
        if !seen[pos] {
            orphans.entry(identity(track)).or_default().push(pos);
        }
    }
    for (file, tags) in pending {
        let mut track = LibTrack::default();
        apply(&mut track, tags, &file, &added);
        let moved_from = orphans.get_mut(&identity(&track)).and_then(|candidates| {
            let close = |&pos: &usize| index.tracks[pos].duration_s.abs_diff(track.duration_s) <= 1;
            let at = candidates.iter().position(close)?;
            Some(candidates.remove(at))
        });
        match moved_from {
            Some(pos) => {
                track.id = index.tracks[pos].id;
                index.tracks[pos] = track;
                seen[pos] = true;
                report.moved += 1;
            }
            None => {
                track.id = index.allocate_id();
                index.tracks.push(track);
                seen.push(true);
                report.new += 1;
            }
        }
    }

    // Whatever is left was not found.
    let before = index.tracks.len();
    let mut pos = 0;
    index.tracks.retain_mut(|track| {
        let present = seen[pos];
        pos += 1;
        if !present {
            track.missing = true;
        }
        present || !options.forget_missing
    });
    report.forgotten = before - index.tracks.len();
    report.missing = index.tracks.iter().filter(|t| t.missing).count();

    for t in index.tracks.iter().filter(|t| !t.missing) {
        let c = &mut report.coverage;
        c.tracks += 1;
        c.artist += usize::from(t.artist != "Unknown Artist");
        c.title += usize::from(!t.title.is_empty());
        c.album += usize::from(!t.album.is_empty());
        c.genre += usize::from(!t.genres.is_empty());
        c.year += usize::from(t.year != 0);
        c.isrc += usize::from(!t.isrc.is_empty());
        c.mb_recording += usize::from(!t.mb_recording.is_empty());
    }
    Ok((index, report))
}
