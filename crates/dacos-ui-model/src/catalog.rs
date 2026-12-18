//! The music the interface shows.
//!
//! On the device this is backed by the library database. For the simulator,
//! [`demo`] builds a small invented collection: every artist, album and track
//! name is made up.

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
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
    pub mixes: Vec<MixInfo>,
}

impl Catalog {
    pub fn artist(&self, id: ArtistId) -> Option<&Artist> {
        self.artists.iter().find(|a| a.id == id)
    }

    pub fn album(&self, id: AlbumId) -> Option<&Album> {
        self.albums.iter().find(|a| a.id == id)
    }

    pub fn track(&self, id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn albums_by(&self, artist: ArtistId) -> impl Iterator<Item = &Album> {
        self.albums.iter().filter(move |a| a.artist == artist)
    }

    pub fn tracks_on(&self, album: AlbumId) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| t.album == album)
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
    let mut catalog = Catalog::default();
    let mut by_style: Vec<Vec<TrackId>> = vec![Vec::new(); STYLES.len()];
    let (mut album_id, mut track_id) = (0, 0);

    for (i, &(name, style)) in ARTISTS.iter().enumerate() {
        let artist = i as ArtistId + 1;
        catalog.artists.push(Artist {
            id: artist,
            name: name.to_string(),
        });
        let base = STYLES[style].1;
        for n in 0..2 + rng.next(3) {
            album_id += 1;
            // Vary the style's colour a little per album.
            let mut shift = |c: u8| (i32::from(c) + rng_shift(&mut rng)).clamp(24, 232) as u8;
            let tint = [shift(base[0]), shift(base[1]), shift(base[2])];
            catalog.albums.push(Album {
                id: album_id,
                artist,
                title: ALBUM_WORDS[(i * 3 + n as usize * 5) % ALBUM_WORDS.len()].to_string(),
                year: 1958 + (style as u16) * 14 + rng.next(12) as u16,
                tint,
            });
            for _ in 0..8 + rng.next(4) {
                track_id += 1;
                let a = TRACK_A[rng.next(16) as usize];
                let b = TRACK_B[rng.next(16) as usize];
                catalog.tracks.push(Track {
                    id: track_id,
                    album: album_id,
                    artist,
                    title: format!("{a} {b}"),
                    duration_s: 150 + rng.next(240) as u16,
                });
                by_style[style].push(track_id);
            }
        }
    }

    for (slot, &(title, tint)) in STYLES.iter().enumerate() {
        // Every other track of the style, so a mix draws on all its artists.
        let tracks: Vec<TrackId> = by_style[slot].iter().copied().step_by(2).take(30).collect();
        let names: Vec<&str> = ARTISTS
            .iter()
            .filter(|a| a.1 == slot)
            .map(|a| a.0)
            .take(2)
            .collect();
        catalog.mixes.push(MixInfo {
            slot: slot as u8,
            title: title.to_string(),
            subtitle: format!("{} and more", names.join(", ")),
            tint,
            tracks,
        });
    }
    catalog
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
        assert_eq!(a.tracks, b.tracks);
        assert_eq!(a.artists.len(), 12);
        assert_eq!(a.mixes.len(), 4);
        assert!(a.tracks.len() > 200);
        for t in &a.tracks {
            let album = a.album(t.album).expect("every track has an album");
            assert_eq!(album.artist, t.artist);
            assert!(a.artist(t.artist).is_some());
        }
        for mix in &a.mixes {
            assert!(mix.tracks.len() >= 20);
            assert!(mix.tracks.iter().all(|&t| a.track(t).is_some()));
        }
    }

    #[test]
    fn queue_of_converts_durations_to_milliseconds() {
        let c = demo();
        let first = &c.tracks[0];
        assert_eq!(
            c.queue_of(&[first.id]),
            vec![(first.id, u32::from(first.duration_s) * 1000)]
        );
        assert!(c.queue_of(&[999_999]).is_empty());
    }
}
