//! The music the interface shows.
//!
//! On the device this is backed by the library database. For the simulator,
//! [`demo`] builds a small invented collection: every artist, album and track
//! name is made up. The simulator's default is the larger invented library in
//! `dacos-daily`, run through the real recommender; this one stays as a small
//! fixed catalogue for the interface tests.

use std::collections::{HashMap, HashSet};

pub type ArtistId = u32;
pub type AlbumId = u32;
pub type TrackId = u32;

/// An RGB colour standing in for album art until real artwork is loaded.
pub type Tint = [u8; 3];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artist {
    pub id: ArtistId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Album {
    pub id: AlbumId,
    pub artist: ArtistId,
    pub title: String,
    pub year: u16,
    pub tint: Tint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: TrackId,
    pub album: AlbumId,
    pub artist: ArtistId,
    pub title: String,
    pub duration_s: u16,
    /// Position on the album: disc × 1000 + track number. 0 if unknown.
    pub number: u32,
}

/// One Daily Mix as shown on the home screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixInfo {
    pub slot: u8,
    /// Style-based name, e.g. "Hard Bop · Modal".
    pub title: String,
    /// "Artist A, Artist B and more".
    pub subtitle: String,
    pub tint: Tint,
    pub tracks: Vec<TrackId>,
    /// Why each track is in the mix ("New to you", "Not played since March"),
    /// in the order of `tracks`. May be shorter than `tracks`, or empty.
    pub reasons: Vec<String>,
}

impl MixInfo {
    /// Why `track` is in this mix; empty if no reason is recorded.
    pub fn reason_for(&self, track: TrackId) -> &str {
        self.tracks
            .iter()
            .position(|&t| t == track)
            .and_then(|i| self.reasons.get(i))
            .map_or("", String::as_str)
    }
}

/// Everything the interface can show, in display order, with lookups by id
/// that stay fast for a library of tens of thousands of tracks.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    artists: Vec<Artist>,
    albums: Vec<Album>,
    tracks: Vec<Track>,
    mixes: Vec<MixInfo>,
    artist_at: HashMap<ArtistId, u32>,
    album_at: HashMap<AlbumId, u32>,
    track_at: HashMap<TrackId, u32>,
    /// Positions in `albums`: the artist's own albums first, then albums by
    /// someone else that they have a track on.
    albums_of: HashMap<ArtistId, Vec<u32>>,
    /// Positions in `tracks`, in the order given.
    tracks_of: HashMap<AlbumId, Vec<u32>>,
}

impl Catalog {
    /// Each list is shown in the order given here.
    pub fn new(
        artists: Vec<Artist>,
        albums: Vec<Album>,
        tracks: Vec<Track>,
        mixes: Vec<MixInfo>,
    ) -> Catalog {
        let artist_at = artists
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id, i as u32))
            .collect();
        let album_at: HashMap<AlbumId, u32> = albums
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id, i as u32))
            .collect();
        let track_at = tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id, i as u32))
            .collect();

        let mut albums_of: HashMap<ArtistId, Vec<u32>> = HashMap::new();
        for (i, album) in albums.iter().enumerate() {
            albums_of.entry(album.artist).or_default().push(i as u32);
        }
        let mut tracks_of: HashMap<AlbumId, Vec<u32>> = HashMap::new();
        let mut guest: HashSet<(ArtistId, AlbumId)> = HashSet::new();
        for (i, track) in tracks.iter().enumerate() {
            tracks_of.entry(track.album).or_default().push(i as u32);
            let Some(&at) = album_at.get(&track.album) else {
                continue;
            };
            if albums[at as usize].artist != track.artist
                && guest.insert((track.artist, track.album))
            {
                albums_of.entry(track.artist).or_default().push(at);
            }
        }
        // Album pages run in disc and track order, whatever order Songs is in.
        for positions in tracks_of.values_mut() {
            positions.sort_by_key(|&i| tracks[i as usize].number);
        }
        Catalog {
            artists,
            albums,
            tracks,
            mixes,
            artist_at,
            album_at,
            track_at,
            albums_of,
            tracks_of,
        }
    }

    /// Has [`track`](Self::track) give the kept one of a song that is stored
    /// twice for its copy as well: (copy, kept). It is listed once, but a
    /// queue made while the other file was missing may hold the copy.
    pub fn with_copies(mut self, copies: impl IntoIterator<Item = (TrackId, TrackId)>) -> Catalog {
        for (copy, kept) in copies {
            if let Some(&at) = self.track_at.get(&kept) {
                self.track_at.entry(copy).or_insert(at);
            }
        }
        self
    }

    pub fn artists(&self) -> &[Artist] {
        &self.artists
    }

    pub fn albums(&self) -> &[Album] {
        &self.albums
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn mixes(&self) -> &[MixInfo] {
        &self.mixes
    }

    pub fn mix(&self, slot: u8) -> Option<&MixInfo> {
        self.mixes.iter().find(|m| m.slot == slot)
    }

    pub fn artist(&self, id: ArtistId) -> Option<&Artist> {
        self.artist_at.get(&id).map(|&i| &self.artists[i as usize])
    }

    pub fn album(&self, id: AlbumId) -> Option<&Album> {
        self.album_at.get(&id).map(|&i| &self.albums[i as usize])
    }

    pub fn track(&self, id: TrackId) -> Option<&Track> {
        self.track_at.get(&id).map(|&i| &self.tracks[i as usize])
    }

    /// The artist's own albums, then albums by others that they appear on.
    pub fn albums_by(&self, artist: ArtistId) -> impl Iterator<Item = &Album> {
        self.albums_of
            .get(&artist)
            .into_iter()
            .flatten()
            .map(|&i| &self.albums[i as usize])
    }

    pub fn tracks_on(&self, album: AlbumId) -> impl Iterator<Item = &Track> {
        self.tracks_of
            .get(&album)
            .into_iter()
            .flatten()
            .map(|&i| &self.tracks[i as usize])
    }

    /// The album to go on with after this one: the next by the same artist, as
    /// on the artist's page, then the first by the next artist who has one.
    pub fn album_after(&self, album: AlbumId) -> Option<AlbumId> {
        let artist = self.album(album)?.artist;
        let own = |artist| self.albums_by(artist).filter(move |a| a.artist == artist);
        let next = own(artist).skip_while(|a| a.id != album).nth(1);
        let at = *self.artist_at.get(&artist)? as usize;
        let others = self.artists[at + 1..].iter();
        next.or_else(|| others.flat_map(|a| own(a.id)).next())
            .map(|a| a.id)
    }

    pub fn artist_name(&self, id: ArtistId) -> &str {
        self.artist(id).map_or("", |a| a.name.as_str())
    }

    /// (track id, duration in ms) pairs, as the player wants them.
    pub fn queue_of(&self, tracks: &[TrackId]) -> Vec<(TrackId, u32)> {
        tracks
            .iter()
            .filter_map(|&id| self.track(id))
            .map(|t| (t.id, u32::from(t.duration_s) * 1000))
            .collect()
    }
}

/// A tiny deterministic generator, so the demo collection is the same on every run.
struct Lcg(u32);

impl Lcg {
    fn next(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % n
    }
}

const ARTISTS: [(&str, usize); 12] = [
    ("Odile Hartmann Trio", 0),
    ("The Lantern Quartet", 0),
    ("Halvard Lindqvist", 0),
    ("Marrow Lake", 1),
    ("The Paper Suns", 1),
    ("Juniper Static", 1),
    ("Night Ferry", 2),
    ("Sable & Rook", 2),
    ("Costa Verde", 2),
    ("Glasshouse Radio", 3),
    ("Mono Harbor", 3),
    ("Low Tide Choir", 3),
];

const STYLES: [(&str, Tint); 4] = [
    ("Hard Bop · Modal", [0xd9, 0x8a, 0x2b]),
    ("Dream Pop · Shoegaze", [0xc2, 0x4f, 0x86]),
    ("Trip Hop · Downtempo", [0x3c, 0x7d, 0xc4]),
    ("Ambient · Drone", [0x3f, 0xa3, 0x8f]),
];

const ALBUM_WORDS: [&str; 16] = [
    "Blue Hours",
    "Salt and Wire",
    "Slow Weather",
    "Northern Rooms",
    "Paper Lanterns",
    "After the Flood",
    "Quiet Machines",
    "Half Light",
    "Glass Season",
    "Night Garden",
    "Small Rivers",
    "The Long Field",
    "Low Sun",
    "Other Mornings",
    "Copper Sky",
    "Still Water",
];

const TRACK_A: [&str; 16] = [
    "Amber", "Hollow", "Silver", "Winter", "Paper", "Distant", "Velvet", "Empty", "Golden",
    "Borrowed", "Second", "Northern", "Slow", "Electric", "Last", "Open",
];

const TRACK_B: [&str; 16] = [
    "Lines",
    "Harbour",
    "Signal",
    "Rooms",
    "Tide",
    "Letters",
    "Orchard",
    "Station",
    "Windows",
    "Parade",
    "Weather",
    "Engine",
    "Shoreline",
    "Machines",
    "Hours",
    "Ghosts",
];

/// An invented collection: 12 artists, about 36 albums and 350 tracks, with
/// four mixes named after the style of the artists in them.
pub fn demo() -> Catalog {
    let mut rng = Lcg(0x000d_ac05);
    let (mut artists, mut albums, mut tracks, mut mixes) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut by_style: Vec<Vec<TrackId>> = vec![Vec::new(); STYLES.len()];
    let (mut album_id, mut track_id) = (0, 0);

    for (i, &(name, style)) in ARTISTS.iter().enumerate() {
        let artist = i as ArtistId + 1;
        artists.push(Artist {
            id: artist,
            name: name.to_string(),
        });
        let base = STYLES[style].1;
        for n in 0..2 + rng.next(3) {
            album_id += 1;
            // Vary the style's colour a little per album.
            let mut shift = |c: u8| (i32::from(c) + rng_shift(&mut rng)).clamp(24, 232) as u8;
            let tint = [shift(base[0]), shift(base[1]), shift(base[2])];
            albums.push(Album {
                id: album_id,
                artist,
                title: ALBUM_WORDS[(i * 3 + n as usize * 5) % ALBUM_WORDS.len()].to_string(),
                year: 1958 + (style as u16) * 14 + rng.next(12) as u16,
                tint,
            });
            for number in 1..=8 + rng.next(4) {
                track_id += 1;
                let a = TRACK_A[rng.next(16) as usize];
                let b = TRACK_B[rng.next(16) as usize];
                tracks.push(Track {
                    id: track_id,
                    album: album_id,
                    artist,
                    title: format!("{a} {b}"),
                    duration_s: 150 + rng.next(240) as u16,
                    number,
                });
                by_style[style].push(track_id);
            }
        }
    }

    for (slot, &(title, tint)) in STYLES.iter().enumerate() {
        // Every other track of the style, so a mix draws on all its artists.
        let picks: Vec<TrackId> = by_style[slot].iter().copied().step_by(2).take(30).collect();
        let names: Vec<&str> = ARTISTS
            .iter()
            .filter(|a| a.1 == slot)
            .map(|a| a.0)
            .take(2)
            .collect();
        mixes.push(MixInfo {
            slot: slot as u8,
            title: title.to_string(),
            subtitle: format!("{} and more", names.join(", ")),
            tint,
            tracks: picks,
            reasons: Vec::new(),
        });
    }
    Catalog::new(artists, albums, tracks, mixes)
}

fn rng_shift(rng: &mut Lcg) -> i32 {
    rng.next(49) as i32 - 24
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_is_deterministic_and_consistent() {
        let a = demo();
        let b = demo();
        assert_eq!(a.tracks(), b.tracks());
        assert_eq!(a.artists().len(), 12);
        assert_eq!(a.mixes().len(), 4);
        assert!(a.tracks().len() > 200);
        for t in a.tracks() {
            let album = a.album(t.album).expect("every track has an album");
            assert_eq!(album.artist, t.artist);
            assert!(a.artist(t.artist).is_some());
        }
        for mix in a.mixes() {
            assert!(mix.tracks.len() >= 20);
            assert!(mix.tracks.iter().all(|&t| a.track(t).is_some()));
        }
    }

    #[test]
    fn queue_of_converts_durations_to_milliseconds() {
        let c = demo();
        let first = &c.tracks()[0];
        assert_eq!(
            c.queue_of(&[first.id]),
            vec![(first.id, u32::from(first.duration_s) * 1000)]
        );
        assert!(c.queue_of(&[999_999]).is_empty());
    }

    #[test]
    fn an_artist_page_lists_own_albums_then_albums_they_appear_on() {
        let artist = |id, name: &str| Artist {
            id,
            name: name.to_string(),
        };
        let album = |id, artist, title: &str| Album {
            id,
            artist,
            title: title.to_string(),
            year: 2000,
            tint: [0; 3],
        };
        let track = |id, album, artist| Track {
            id,
            album,
            artist,
            title: format!("Track {id}"),
            duration_s: 200,
            number: 0,
        };
        let c = Catalog::new(
            vec![artist(1, "Various"), artist(2, "Guest"), artist(3, "Host")],
            vec![
                album(10, 1, "Compilation"),
                album(11, 2, "Guest Album"),
                album(12, 3, "Host Album"),
            ],
            vec![
                track(100, 10, 2),
                track(101, 10, 2),
                track(102, 10, 3),
                track(103, 11, 2),
                track(104, 12, 3),
            ],
            Vec::new(),
        );
        let titles = |id| -> Vec<&str> { c.albums_by(id).map(|a| a.title.as_str()).collect() };
        assert_eq!(titles(2), ["Guest Album", "Compilation"]);
        assert_eq!(titles(3), ["Host Album", "Compilation"]);
        assert_eq!(titles(1), ["Compilation"]);
        // Each owner's own, and then the next owner's.
        assert_eq!(c.album_after(10), Some(11));
        assert_eq!(c.album_after(11), Some(12));
        assert_eq!((c.album_after(12), c.album_after(99)), (None, None));
        assert_eq!(c.tracks_on(10).count(), 3);
        assert!(c.albums_by(99).next().is_none());
    }

    #[test]
    fn a_mix_gives_the_reason_for_a_track() {
        let mix = MixInfo {
            slot: 0,
            title: "Mix".into(),
            subtitle: String::new(),
            tint: [0; 3],
            tracks: vec![5, 6, 7],
            reasons: vec!["On repeat lately".into(), "New to you".into()],
        };
        assert_eq!(mix.reason_for(6), "New to you");
        assert_eq!(mix.reason_for(7), "", "a shorter reasons list is fine");
        assert_eq!(mix.reason_for(8), "");
    }
}
