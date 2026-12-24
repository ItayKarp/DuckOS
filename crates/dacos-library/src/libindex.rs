//! The library index: one line per track, as a tab-separated file.
//!
//! This is the contract between whatever knows the music files (the scanner
//! in [`crate::scan`], or a history export when there are no files yet) and
//! everything that refers to tracks by id. Ids are stable: event logs refer
//! to them, so an id is assigned once and never reused.
//!
//! ```text
//! #dacos-library next_id=1234
//! id  artist  album_artist  album  title  disc  track  duration_s  year  genres  isrc  mb_recording  path  size  mtime  missing
//! ```
//!
//! * `genres` is `;`-separated.
//! * `path` is relative to the scanned folder, with `/` separators.
//! * `size` and `mtime` let a rescan skip files that have not changed.
//! * `missing` is `1` for a track whose file was not found by the last scan.
//!   It keeps its line, and so its id, in case the file comes back.
//! * `next_id` is the next id to hand out. It only grows, so the id of a
//!   forgotten track is not given to another.
//!
//! Only `id`, `artist` and `title` are required; columns may come in any
//! order and unknown columns are ignored.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use dacos_rec::library::MAX_GENRES;
use dacos_rec::{Library, Track};

use crate::copies::Copies;
use crate::normalize::strict;

pub const COLUMNS: [&str; 16] = [
    "id",
    "artist",
    "album_artist",
    "album",
    "title",
    "disc",
    "track",
    "duration_s",
    "year",
    "genres",
    "isrc",
    "mb_recording",
    "path",
    "size",
    "mtime",
    "missing",
];

const META_PREFIX: &str = "#dacos-library";

/// Last words of genre names that do not name a kind of music: Trip Hop is no
/// kind of Hip-Hop.
const NOT_A_FAMILY: [&str; 2] = ["music", "hop"];

/// One entry of the genre table.
struct Genre {
    /// As shown: the tag as first written in a file.
    name: String,
    /// The normalised name of the family it belongs to, if any.
    family: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibTrack {
    pub id: u32,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub title: String,
    /// Disc number, 0 if unknown.
    pub disc: u16,
    /// Track number on its disc, 0 if unknown.
    pub track: u16,
    /// 0 if unknown.
    pub duration_s: u16,
    /// 0 if unknown.
    pub year: u16,
    pub genres: Vec<String>,
    pub isrc: String,
    pub mb_recording: String,
    /// Relative to the scanned folder. Empty for tracks that do not come from
    /// a file (a stand-in library built from history).
    pub path: String,
    /// File size in bytes, 0 if unknown.
    pub size: u64,
    /// File modification time, Unix seconds, 0 if unknown.
    pub mtime: u64,
    /// The file was not found by the last scan.
    pub missing: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibIndex {
    pub tracks: Vec<LibTrack>,
    next_id: u32,
}

fn clean(field: &str) -> String {
    field.replace(['\t', '\n', '\r'], " ")
}

impl LibIndex {
    /// An index of these tracks. The next id is one past the highest in use.
    pub fn new(tracks: Vec<LibTrack>) -> LibIndex {
        let mut index = LibIndex { tracks, next_id: 0 };
        index.next_id = index.next_id();
        index
    }

    /// The next id to hand out: past every id in use, and never lower than
    /// before, so that the id of a forgotten track is not reused.
    pub fn next_id(&self) -> u32 {
        let in_use = self
            .tracks
            .iter()
            .map(|t| t.id)
            .max()
            .map_or(1, |max| max.saturating_add(1));
        self.next_id.max(in_use)
    }

    /// Hands out a fresh id.
    pub fn allocate_id(&mut self) -> u32 {
        let id = self.next_id();
        self.next_id = id.saturating_add(1);
        id
    }

    pub fn parse(text: &str) -> Result<LibIndex, String> {
        let mut stored_next_id = 0u32;
        let mut lines = text.lines().enumerate().peekable();
        // Comment lines before the header carry file-level settings.
        while let Some((_, line)) = lines.next_if(|(_, l)| l.starts_with('#')) {
            if let Some(rest) = line.strip_prefix(META_PREFIX) {
                for word in rest.split_whitespace() {
                    if let Some(value) = word.strip_prefix("next_id=") {
                        stored_next_id = value
                            .parse()
                            .map_err(|_| format!("`{value}` is not a valid next_id"))?;
                    }
                }
            }
        }
        let (_, header) = lines.next().ok_or("the library index is empty")?;
        let names: Vec<&str> = header.split('\t').map(str::trim).collect();
        let column = |name: &str| names.iter().position(|n| n.eq_ignore_ascii_case(name));
        let need =
            |name: &str| column(name).ok_or(format!("the library index has no `{name}` column"));
        let (id, artist, title) = (need("id")?, need("artist")?, need("title")?);
        let cols: Vec<Option<usize>> = COLUMNS.iter().map(|name| column(name)).collect();
        let col = |name: &str| {
            cols[COLUMNS
                .iter()
                .position(|c| *c == name)
                .expect("a known column")]
        };

        let mut tracks = Vec::new();
        for (n, line) in lines {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let get = |ix: Option<usize>| ix.and_then(|i| fields.get(i)).map_or("", |s| s.trim());
            let number = |name: &str| get(col(name)).parse().unwrap_or(0u64);
            let id: u32 = get(Some(id))
                .parse()
                .map_err(|_| format!("line {}: `{}` is not a track id", n + 1, get(Some(id))))?;
            tracks.push(LibTrack {
                id,
                artist: get(Some(artist)).to_string(),
                album_artist: get(col("album_artist")).to_string(),
                album: get(col("album")).to_string(),
                title: get(Some(title)).to_string(),
                disc: number("disc") as u16,
                track: number("track") as u16,
                duration_s: number("duration_s").min(u64::from(u16::MAX)) as u16,
                year: number("year") as u16,
                genres: get(col("genres"))
                    .split(';')
                    .map(str::trim)
                    .filter(|g| !g.is_empty())
                    .map(str::to_string)
                    .collect(),
                isrc: get(col("isrc")).to_string(),
                mb_recording: get(col("mb_recording")).to_string(),
                path: get(col("path")).to_string(),
                size: number("size"),
                mtime: number("mtime"),
                missing: matches!(get(col("missing")), "1" | "true"),
            });
        }
        let mut ids: Vec<u32> = tracks.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        if let Some(pair) = ids.windows(2).find(|w| w[0] == w[1]) {
            return Err(format!("track id {} appears more than once", pair[0]));
        }
        Ok(LibIndex {
            tracks,
            next_id: stored_next_id,
        })
    }

    pub fn to_tsv(&self) -> String {
        let mut out = format!("{META_PREFIX} next_id={}\n", self.next_id());
        out.push_str(&COLUMNS.join("\t"));
        out.push('\n');
        for t in &self.tracks {
            let number = |n: u64| if n == 0 { String::new() } else { n.to_string() };
            let fields = [
                t.id.to_string(),
                clean(&t.artist),
                clean(&t.album_artist),
                clean(&t.album),
                clean(&t.title),
                number(u64::from(t.disc)),
                number(u64::from(t.track)),
                number(u64::from(t.duration_s)),
                number(u64::from(t.year)),
                clean(&t.genres.join(";")),
                clean(&t.isrc),
                clean(&t.mb_recording),
                clean(&t.path),
                number(t.size),
                number(t.mtime),
                if t.missing {
                    "1".to_string()
                } else {
                    String::new()
                },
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

    /// Writes the index, replacing any file at `path` in one step so that an
    /// interrupted write cannot leave half an index behind.
    pub fn write(&self, path: &Path) -> Result<(), String> {
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".tmp");
        let temporary = Path::new(&temporary);
        // Brought onto the card before it takes the old one's place: this is
        // written while music plays, and the power can go at any moment.
        std::fs::File::create(temporary)
            .and_then(|mut file| {
                file.write_all(self.to_tsv().as_bytes())?;
                file.sync_all()
            })
            .map_err(|e| format!("{}: {e}", temporary.display()))?;
        std::fs::rename(temporary, path).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn track(&self, id: u32) -> Option<&LibTrack> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// Every genre the recommender knows, by normalised name: the tags as
    /// written in the files, and the families they belong to.
    ///
    /// Tags are compared as whole names, so on their own "Vocal Jazz" and
    /// "Jazz" have nothing in common, nor "Nu Metal" and "Progressive
    /// Metal". The last word of a genre name is nearly always the kind of
    /// music and the words before it the variety, so a genre of several
    /// words belongs to the **family** named by its last word, when that
    /// word is a genre of this library itself or ends another of its genres.
    /// A word that ends only one genre ("Hop" in a library whose only such
    /// genre is "Trip Hop") relates it to nothing and is not a family.
    fn genre_table(&self) -> BTreeMap<String, Genre> {
        let mut table: BTreeMap<String, Genre> = BTreeMap::new();
        for t in &self.tracks {
            for g in &t.genres {
                table.entry(strict(g)).or_insert_with(|| Genre {
                    name: g.clone(),
                    family: None,
                });
            }
        }

        // The last word of a genre of several words.
        let head_of = |key: &str| -> Option<String> {
            let (_, head) = key.rsplit_once(' ')?;
            (head.chars().count() >= 3 && !NOT_A_FAMILY.contains(&head)).then(|| head.to_string())
        };
        let mut ending_in: BTreeMap<String, usize> = BTreeMap::new();
        for head in table.keys().filter_map(|key| head_of(key)) {
            *ending_in.entry(head).or_default() += 1;
        }
        // It is a family if it relates the genre to something.
        let families: Vec<String> = ending_in
            .iter()
            .filter(|&(head, &genres)| genres >= 2 || table.contains_key(head))
            .map(|(head, _)| head.clone())
            .collect();

        let mut unnamed: Vec<(String, String)> = Vec::new();
        for (key, genre) in &mut table {
            if let Some(head) = head_of(key).filter(|head| families.contains(head)) {
                unnamed.push((head.clone(), genre.name.clone()));
                genre.family = Some(head);
            }
        }
        // A family that is not a tag in any file takes its name from the
        // last word of the first genre that belongs to it, as written there.
        for (head, written) in unnamed {
            table.entry(head).or_insert_with(|| Genre {
                name: written
                    .rsplit(|c: char| !c.is_alphanumeric())
                    .find(|word| !word.is_empty())
                    .unwrap_or(&written)
                    .to_string(),
                family: None,
            });
        }
        table
    }

    /// The genres, indexed by the genre ids that [`to_rec`](Self::to_rec)
    /// hands out: the tags as written in the files, and the families some of
    /// them belong to ("Metal" for "Nu Metal" and "Progressive Metal"; see
    /// [`to_rec`](Self::to_rec)). Entry 0 is empty ("no genre"). Where one
    /// genre is spelled several ways, the first spelling wins.
    pub fn genre_names(&self) -> Vec<String> {
        std::iter::once(String::new())
            .chain(self.genre_table().into_values().map(|g| g.name))
            .collect()
    }

    /// Which tracks are the same song stored twice; see [`crate::copies`].
    pub fn copies(&self) -> Copies {
        Copies::find(self)
    }

    /// The recommender's view of this library.
    ///
    /// Artists, albums and genres get dense numeric ids from their normalised
    /// names, so two spellings of one artist count as one. An album is
    /// identified by its album artist (or track artist) and title. A track
    /// whose file is missing is hidden: it keeps its history but cannot be
    /// put in a mix.
    ///
    /// A track tagged with a genre of a family carries the family as a
    /// further tag where it has room for one (see
    /// [`genre_names`](Self::genre_names)), so "Vocal Jazz" has something in
    /// common with "Jazz".
    ///
    /// A song stored twice appears once, as the track that is kept (see
    /// [`copies`](Self::copies)). Pass every event through
    /// [`Copies::settle`] before scoring, so that a play of either file
    /// counts for it.
    pub fn to_rec(&self) -> Library {
        let copies = self.copies();
        let mut artists: BTreeMap<String, u32> = BTreeMap::new();
        let mut albums: BTreeMap<(String, String), u32> = BTreeMap::new();
        let table = self.genre_table();
        // 0 means "no genre".
        let genres: BTreeMap<&str, u16> = table
            .keys()
            .enumerate()
            .map(|(n, key)| (key.as_str(), n as u16 + 1))
            .collect();
        for t in &self.tracks {
            artists.entry(strict(&t.artist)).or_default();
            albums.entry(album_key(t)).or_default();
        }
        for (n, id) in artists.values_mut().enumerate() {
            *id = n as u32;
        }
        for (n, id) in albums.values_mut().enumerate() {
            *id = n as u32;
        }
        Library::new(
            self.tracks
                .iter()
                .filter(|t| !copies.is_copy(t.id))
                .map(|t| {
                    // The file's own genres first, then their families.
                    let own: Vec<String> = t.genres.iter().map(|g| strict(g)).collect();
                    let families = own.iter().filter_map(|key| table[key].family.as_ref());
                    let mut tags = [0u16; MAX_GENRES];
                    let mut used = 0;
                    for key in own.iter().chain(families) {
                        let id = genres[key.as_str()];
                        if used < MAX_GENRES && !tags[..used].contains(&id) {
                            tags[used] = id;
                            used += 1;
                        }
                    }
                    Track {
                        id: t.id,
                        artist: artists[&strict(&t.artist)],
                        album: albums[&album_key(t)],
                        genres: tags,
                        year: t.year,
                        duration_s: t.duration_s,
                        // The file's own date: when it was downloaded, for
                        // a song DACOS fetched.
                        added: u32::try_from(t.mtime).unwrap_or(0),
                        hidden: t.missing,
                    }
                })
                .collect(),
        )
    }
}

fn album_key(t: &LibTrack) -> (String, String) {
    t.album_key()
}

impl LibTrack {
    /// Who the album belongs to: the album artist, or the track artist when
    /// the file names none.
    pub fn album_owner(&self) -> &str {
        if self.album_artist.is_empty() {
            &self.artist
        } else {
            &self.album_artist
        }
    }

    /// What identifies this track's album: its owner and title, normalised.
    /// Two tracks are on the same album exactly when these are equal.
    pub fn album_key(&self) -> (String, String) {
        (strict(self.album_owner()), strict(&self.album))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LibIndex {
        LibIndex::new(vec![
            LibTrack {
                id: 7,
                artist: "Björk".into(),
                album: "Homogenic".into(),
                title: "Jóga".into(),
                disc: 1,
                track: 5,
                duration_s: 305,
                year: 1997,
                genres: vec!["Electronic".into(), "Art Pop".into()],
                isrc: "GBAAA9700001".into(),
                path: "Björk/Homogenic/05 Jóga.flac".into(),
                size: 31_234_567,
                mtime: 1_700_000_000,
                ..LibTrack::default()
            },
            LibTrack {
                id: 9,
                artist: "Bjork".into(),
                album: "Homogenic".into(),
                title: "Bachelorette".into(),
                genres: vec!["electronic".into()],
                missing: true,
                ..LibTrack::default()
            },
            LibTrack {
                id: 12,
                artist: "Portishead".into(),
                album: "Dummy".into(),
                title: "Roads\twith a tab".into(),
                ..LibTrack::default()
            },
        ])
    }

    #[test]
    fn tsv_round_trips() {
        let index = sample();
        let text = index.to_tsv();
        assert!(text.starts_with("#dacos-library next_id=13\nid\tartist\t"));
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
        assert!(!index.tracks[1].missing);
        assert_eq!(
            index.next_id(),
            5,
            "without a stored value, one past the highest id"
        );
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
        assert!(LibIndex::parse("#dacos-library next_id=x\nid\tartist\ttitle\n").is_err());
    }

    #[test]
    fn ids_are_never_reused() {
        let mut index = sample();
        assert_eq!(index.allocate_id(), 13);
        assert_eq!(index.allocate_id(), 14);
        // Forget the highest-numbered track: its id must stay retired.
        index.tracks.retain(|t| t.id != 12);
        assert_eq!(index.next_id(), 15);
        let reloaded = LibIndex::parse(&index.to_tsv()).unwrap();
        assert_eq!(
            reloaded.next_id(),
            15,
            "the high-water mark survives a save"
        );
        assert_eq!(LibIndex::new(Vec::new()).next_id(), 1);
    }

    #[test]
    fn two_spellings_of_an_artist_or_genre_are_one_and_missing_tracks_are_hidden() {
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
        assert!(!a.hidden);
        assert!(b.hidden, "its file is missing");
    }

    #[test]
    fn genre_names_line_up_with_the_ids_the_recommender_gets() {
        let index = sample();
        let names = index.genre_names();
        assert_eq!(names, ["", "Art Pop", "Electronic"]);
        let lib = index.to_rec();
        let joga = &lib.tracks()[lib.track_ix(7).unwrap()];
        let tags: Vec<&str> = joga.genres().map(|g| names[g as usize].as_str()).collect();
        assert_eq!(tags, ["Electronic", "Art Pop"]);
        assert_eq!(index.tracks[0].album_key(), index.tracks[1].album_key());
        assert_eq!(index.tracks[0].album_owner(), "Björk");
    }

    fn tagged(genres: &[&[&str]]) -> LibIndex {
        LibIndex::new(
            genres
                .iter()
                .enumerate()
                .map(|(n, tags)| LibTrack {
                    id: n as u32 + 1,
                    artist: format!("Artist {n}"),
                    album: format!("Album {n}"),
                    title: format!("Track {n}"),
                    genres: tags.iter().map(|g| g.to_string()).collect(),
                    ..LibTrack::default()
                })
                .collect(),
        )
    }

    fn tags_of(index: &LibIndex, id: u32) -> Vec<String> {
        let names = index.genre_names();
        let lib = index.to_rec();
        lib.tracks()[lib.track_ix(id).unwrap()]
            .genres()
            .map(|g| names[g as usize].clone())
            .collect()
    }

    #[test]
    fn a_genre_belongs_to_the_family_its_last_word_names() {
        let index = tagged(&[
            &["Jazz"],
            &["Vocal Jazz"],
            &["Nu Metal"],
            &["Progressive Metal"],
            &["Trip Hop"],
            &["World Music"],
            &["Film Music"],
            &["R&B"],
            &["Alternative"],
        ]);
        // "Metal" is in no file; it is a family because two genres end in it.
        assert_eq!(
            index.genre_names(),
            [
                "",
                "Alternative",
                "Film Music",
                "Jazz",
                "Metal",
                "Nu Metal",
                "Progressive Metal",
                "R&B",
                "Trip Hop",
                "Vocal Jazz",
                "World Music"
            ]
        );
        assert_eq!(tags_of(&index, 1), ["Jazz"]);
        assert_eq!(
            tags_of(&index, 2),
            ["Vocal Jazz", "Jazz"],
            "its own tag first"
        );
        assert_eq!(tags_of(&index, 3), ["Nu Metal", "Metal"]);
        assert_eq!(tags_of(&index, 4), ["Progressive Metal", "Metal"]);
        // The only genre ending in "Hop": the word relates it to nothing.
        assert_eq!(tags_of(&index, 5), ["Trip Hop"]);
        // "Music" says nothing about the kind of music.
        assert_eq!(tags_of(&index, 6), ["World Music"]);
        assert_eq!(tags_of(&index, 7), ["Film Music"]);
        assert_eq!(tags_of(&index, 8), ["R&B"]);
    }

    #[test]
    fn families_take_only_the_room_the_files_own_tags_leave() {
        let index = tagged(&[
            &["Rock"],
            &["Israeli Rock", "Folk Rock", "Indie"],
            &["Israeli Rock", "Folk Rock"],
            &["Hard Rock", "rock"],
        ]);
        assert_eq!(tags_of(&index, 2), ["Israeli Rock", "Folk Rock", "Indie"]);
        assert_eq!(
            tags_of(&index, 3),
            ["Israeli Rock", "Folk Rock", "Rock"],
            "the shared family once"
        );
        assert_eq!(tags_of(&index, 4), ["Hard Rock", "Rock"], "not twice");
    }
}
