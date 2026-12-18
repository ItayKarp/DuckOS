//! The library index: one line per track, as a tab-separated file.
//!
//! This is the contract between whatever knows the music files (the library
//! scanner, once it exists; a history export in the meantime) and the tools
//! here. Track ids are stable: event logs refer to them.
//!
//! ```text
//! id  artist  album_artist  album  title  duration_s  year  genres  isrc  mb_recording  path
//! ```
//!
//! `genres` is `;`-separated. Only `id`, `artist` and `title` are required;
//! columns may come in any order and unknown columns are ignored.

use std::collections::BTreeMap;
use std::path::Path;

use dacos_rec::library::MAX_GENRES;
use dacos_rec::{Library, Track};

use crate::normalize::strict;

pub const COLUMNS: [&str; 11] = [
    "id",
    "artist",
    "album_artist",
    "album",
    "title",
    "duration_s",
    "year",
    "genres",
    "isrc",
    "mb_recording",
    "path",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibTrack {
    pub id: u32,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub title: String,
    /// 0 if unknown.
    pub duration_s: u16,
    /// 0 if unknown.
    pub year: u16,
    pub genres: Vec<String>,
    pub isrc: String,
    pub mb_recording: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibIndex {
    pub tracks: Vec<LibTrack>,
}

fn clean(field: &str) -> String {
    field.replace(['\t', '\n', '\r'], " ")
}

impl LibIndex {
    pub fn parse(text: &str) -> Result<LibIndex, String> {
        let mut lines = text.lines();
        let header = lines.next().ok_or("the library index is empty")?;
        let names: Vec<&str> = header.split('\t').map(str::trim).collect();
        let column = |name: &str| names.iter().position(|n| n.eq_ignore_ascii_case(name));
        let need =
            |name: &str| column(name).ok_or(format!("the library index has no `{name}` column"));
        let (id, artist, title) = (need("id")?, need("artist")?, need("title")?);
        let optional = |name: &str| column(name);
        let cols = (
            optional("album_artist"),
            optional("album"),
            optional("duration_s"),
            optional("year"),
            optional("genres"),
            optional("isrc"),
            optional("mb_recording"),
            optional("path"),
        );

        let mut tracks = Vec::new();
        for (n, line) in lines.enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let get = |ix: Option<usize>| ix.and_then(|i| fields.get(i)).map_or("", |s| s.trim());
            let id: u32 = get(Some(id))
                .parse()
                .map_err(|_| format!("line {}: `{}` is not a track id", n + 2, get(Some(id))))?;
            tracks.push(LibTrack {
                id,
                artist: get(Some(artist)).to_string(),
                album_artist: get(cols.0).to_string(),
                album: get(cols.1).to_string(),
                title: get(Some(title)).to_string(),
                duration_s: get(cols.2).parse().unwrap_or(0),
                year: get(cols.3).parse().unwrap_or(0),
                genres: get(cols.4)
                    .split(';')
                    .map(str::trim)
                    .filter(|g| !g.is_empty())
                    .map(str::to_string)
                    .collect(),
                isrc: get(cols.5).to_string(),
                mb_recording: get(cols.6).to_string(),
                path: get(cols.7).to_string(),
            });
        }
        let mut ids: Vec<u32> = tracks.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        if let Some(pair) = ids.windows(2).find(|w| w[0] == w[1]) {
            return Err(format!("track id {} appears more than once", pair[0]));
        }
        Ok(LibIndex { tracks })
    }

    pub fn to_tsv(&self) -> String {
        let mut out = COLUMNS.join("\t");
        out.push('\n');
        for t in &self.tracks {
            let number = |n: u16| if n == 0 { String::new() } else { n.to_string() };
            let fields = [
                t.id.to_string(),
                clean(&t.artist),
                clean(&t.album_artist),
                clean(&t.album),
                clean(&t.title),
                number(t.duration_s),
                number(t.year),
                clean(&t.genres.join(";")),
                clean(&t.isrc),
                clean(&t.mb_recording),
                clean(&t.path),
            ];
            out.push_str(&fields.join("\t"));
            out.push('\n');
        }
        out
    }

    pub fn read(path: &Path) -> Result<LibIndex, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        LibIndex::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.to_tsv()).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn track(&self, id: u32) -> Option<&LibTrack> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// The recommender's view of this library.
    ///
    /// Artists, albums and genres get dense numeric ids from their normalised
    /// names, so two spellings of one artist count as one. An album is
    /// identified by its album artist (or track artist) and title.
    pub fn to_rec(&self) -> Library {
        let mut artists: BTreeMap<String, u32> = BTreeMap::new();
        let mut albums: BTreeMap<(String, String), u32> = BTreeMap::new();
        let mut genres: BTreeMap<String, u16> = BTreeMap::new();
        for t in &self.tracks {
            artists.entry(strict(&t.artist)).or_default();
            albums.entry(album_key(t)).or_default();
            for g in &t.genres {
                genres.entry(strict(g)).or_default();
            }
        }
        for (n, id) in artists.values_mut().enumerate() {
            *id = n as u32;
        }
        for (n, id) in albums.values_mut().enumerate() {
            *id = n as u32;
        }
        for (n, id) in genres.values_mut().enumerate() {
            *id = n as u16 + 1; // 0 means "no genre"
        }
        Library::new(
            self.tracks
                .iter()
                .map(|t| {
                    let mut tags = [0u16; MAX_GENRES];
                    for (slot, g) in tags.iter_mut().zip(&t.genres) {
                        *slot = genres[&strict(g)];
                    }
                    Track {
                        id: t.id,
                        artist: artists[&strict(&t.artist)],
                        album: albums[&album_key(t)],
                        genres: tags,
                        year: t.year,
                        duration_s: t.duration_s,
                        added: 0,
                        hidden: false,
                    }
                })
                .collect(),
        )
    }
}

fn album_key(t: &LibTrack) -> (String, String) {
    let owner = if t.album_artist.is_empty() {
        &t.artist
    } else {
        &t.album_artist
    };
    (strict(owner), strict(&t.album))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LibIndex {
        LibIndex {
            tracks: vec![
                LibTrack {
                    id: 7,
                    artist: "Björk".into(),
                    album: "Homogenic".into(),
                    title: "Jóga".into(),
                    duration_s: 305,
                    year: 1997,
                    genres: vec!["Electronic".into(), "Art Pop".into()],
                    isrc: "GBAAA9700001".into(),
                    ..LibTrack::default()
                },
                LibTrack {
                    id: 9,
                    artist: "Bjork".into(),
                    album: "Homogenic".into(),
                    title: "Bachelorette".into(),
                    genres: vec!["electronic".into()],
                    ..LibTrack::default()
                },
                LibTrack {
                    id: 12,
                    artist: "Portishead".into(),
                    album: "Dummy".into(),
                    title: "Roads\twith a tab".into(),
                    ..LibTrack::default()
                },
            ],
        }
    }

    #[test]
    fn tsv_round_trips() {
        let index = sample();
        let text = index.to_tsv();
        assert!(text.starts_with("id\tartist\t"));
        let mut expected = index.clone();
        expected.tracks[2].title = "Roads with a tab".into();
        assert_eq!(LibIndex::parse(&text).unwrap(), expected);
    }

    #[test]
    fn columns_may_be_reordered_or_missing() {
        let text =
            "title\tid\tartist\textra\nRoads\t3\tPortishead\tx\n\nGlory Box\t4\tPortishead\ty\n";
        let index = LibIndex::parse(text).unwrap();
        assert_eq!(index.tracks.len(), 2);
        assert_eq!(index.tracks[1].title, "Glory Box");
        assert_eq!(index.tracks[1].duration_s, 0);
    }

    #[test]
    fn bad_indexes_are_rejected_with_a_reason() {
        assert!(LibIndex::parse("").unwrap_err().contains("empty"));
        assert!(
            LibIndex::parse("id\ttitle\n")
                .unwrap_err()
                .contains("artist")
        );
        assert!(
            LibIndex::parse("id\tartist\ttitle\nx\ta\tb\n")
                .unwrap_err()
                .contains("line 2")
        );
        let dup = "id\tartist\ttitle\n1\ta\tb\n1\tc\td\n";
        assert!(LibIndex::parse(dup).unwrap_err().contains("more than once"));
    }

    #[test]
    fn two_spellings_of_an_artist_or_genre_are_one() {
        let lib = sample().to_rec();
        assert_eq!(lib.len(), 3);
        assert_eq!(
            lib.artists().len(),
            2,
            "Björk and Bjork are the same artist"
        );
        assert_eq!(lib.albums().len(), 2);
        let joga = lib.track_ix(7).unwrap();
        let bachelorette = lib.track_ix(9).unwrap();
        assert_eq!(lib.album_of(joga), lib.album_of(bachelorette));
        let (a, b) = (&lib.tracks()[joga], &lib.tracks()[bachelorette]);
        assert!(
            a.genres().any(|g| b.genres().any(|h| h == g)),
            "Electronic = electronic"
        );
    }
}
