//! What is remembered of songs that DACOS fetched itself: where each came
//! from, and the names its own tags lack (docs/add-music-plan.md §6).
//!
//! `.dacos/added.tsv`, a line a song, only ever added to:
//!
//! ```text
//! #dacos-added
//! path  size  source  song  title  artist  album  time
//! ```
//!
//! The scanner reads it beside the tags, which always win. The music itself
//! is never changed. Unlike most of what is in `.dacos`, this cannot be made
//! again.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Where it is, from the music folder on.
pub const FILE: &str = ".dacos/added.tsv";
const HEAD: &str = "#dacos-added\npath\tsize\tsource\tsong\ttitle\tartist\talbum\ttime\n";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the music folder, with `/` between.
    pub path: String,
    pub size: u64,
    /// The source, and the song's name there. Nothing else reads them.
    pub source: String,
    pub song: String,
    /// Only what the file's own tags lack; empty otherwise.
    pub title: String,
    pub artist: String,
    pub album: String,
    /// When it was added, Unix seconds.
    pub time: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Added {
    pub entries: Vec<Entry>,
}

/// One field on its line.
fn clean(field: &str) -> String {
    field.replace(['\t', '\n', '\r'], " ")
}

impl Added {
    /// Of the music folder `root`. Without the file, or where a line of it
    /// was cut off, there is that much less in it.
    pub fn of(root: &Path) -> Added {
        let bytes = std::fs::read(root.join(FILE)).unwrap_or_default();
        Added::parse(&String::from_utf8_lossy(&bytes))
    }

    fn parse(text: &str) -> Added {
        let entries = text.lines().filter_map(|line| {
            let mut fields = line.split('\t');
            let mut next = || fields.next().map(str::to_string);
            let (path, size) = (next()?, next()?.parse().ok()?);
            Some(Entry {
                path,
                size,
                source: next()?,
                song: next()?,
                title: next()?,
                artist: next()?,
                album: next()?,
                time: next()?.parse().ok()?,
            })
        });
        Added {
            entries: entries.collect(),
        }
    }

    /// What there is of the file at `path`. One that was moved since is told
    /// by its size, if only one song has that.
    pub fn about(&self, path: &str, size: u64) -> Option<&Entry> {
        let here = self.entries.iter().rev().find(|e| e.path == path);
        here.or_else(|| {
            let mut same = self.entries.iter().filter(|e| e.size == size);
            let first = same.next()?;
            same.all(|e| e.path == first.path).then_some(first)
        })
    }

    /// The song was fetched from there before; the last time counts.
    pub fn fetched(&self, source: &str, song: &str) -> Option<&Entry> {
        let mut entries = self.entries.iter().rev();
        entries.find(|e| e.source == source && e.song == song)
    }
}

/// Adds a line for a song, and has it on the card when it returns.
pub fn add(root: &Path, entry: &Entry) -> io::Result<()> {
    let path = root.join(FILE);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut file: File = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    let mut line = String::new();
    if file.metadata()?.len() == 0 {
        line.push_str(HEAD);
    } else {
        // A line that the power cut off must not take this one with it.
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            line.push('\n');
        }
    }
    let (size, time) = (entry.size.to_string(), entry.time.to_string());
    let fields = [
        &entry.path,
        &size,
        &entry.source,
        &entry.song,
        &entry.title,
        &entry.artist,
        &entry.album,
        &time,
    ];
    line.push_str(&fields.map(|field| clean(field)).join("\t"));
    line.push('\n');
    file.write_all(line.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, size: u64, song: &str) -> Entry {
        Entry {
            path: path.into(),
            size,
            source: "made-up".into(),
            song: song.into(),
            title: "A\tTitle".into(),
            time: 7,
            ..Entry::default()
        }
    }

    #[test]
    fn a_line_that_was_cut_off_costs_only_itself() {
        let root = std::env::temp_dir().join(format!("dacos-added-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(Added::of(&root), Added::default());
        add(&root, &entry("a.flac", 10, "1")).unwrap();
        let mut file = OpenOptions::new()
            .append(true)
            .open(root.join(FILE))
            .unwrap();
        file.write_all(b"b.flac\t20\tmade-\xd7").unwrap();
        add(&root, &entry("c.flac", 30, "3")).unwrap();
        let added = Added::of(&root);
        let paths: Vec<&str> = added.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["a.flac", "c.flac"]);
        assert_eq!(added.entries[1].title, "A Title");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_song_is_found_by_its_path_then_by_its_size_alone() {
        let added = Added {
            entries: vec![
                entry("a", 10, "1"),
                entry("b", 20, "2"),
                entry("c", 20, "3"),
            ],
        };
        let song = |path, size| added.about(path, size).map(|e| e.song.as_str());
        assert_eq!(song("c", 1), Some("3"));
        assert_eq!(song("moved", 10), Some("1"));
        assert_eq!(song("moved", 20), None, "it could be either");
        assert_eq!(song("other", 30), None);
        assert_eq!(added.fetched("made-up", "2").map(|e| e.size), Some(20));
        assert_eq!(added.fetched("other", "2"), None);
    }
}
