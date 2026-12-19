//! The recommender's view of the music library: just the numbers it needs.
//!
//! Titles, paths and artwork stay in the library database. The recommender
//! works on dense indices so that per-track state is a flat array.

pub type TrackId = u32;
pub type ArtistId = u32;
pub type AlbumId = u32;
/// A genre or style tag. Zero means "no tag".
pub type GenreId = u16;

pub const NO_GENRE: GenreId = 0;
/// Genre tags kept per track.
pub const MAX_GENRES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// Stable id: assigned once by the library, never reused. Event-log
    /// records refer to it.
    pub id: TrackId,
    pub artist: ArtistId,
    pub album: AlbumId,
    /// Up to three tags, unused entries are [`NO_GENRE`].
    pub genres: [GenreId; MAX_GENRES],
    /// Release year, 0 if unknown.
    pub year: u16,
    pub duration_s: u16,
    /// Unix seconds when the file first appeared in the library.
    pub added: u32,
    /// Hidden by the user in the library itself.
    pub hidden: bool,
}

impl Track {
    pub fn genres(&self) -> impl Iterator<Item = GenreId> + '_ {
        self.genres.iter().copied().filter(|&g| g != NO_GENRE)
    }

    /// Decade index (e.g. 199 for 1994), or `None` if the year is unknown.
    pub fn decade(&self) -> Option<u16> {
        (self.year != 0).then_some(self.year / 10)
    }
}

/// Per-album facts derived from its tracks.
#[derive(Debug, Clone)]
pub struct Album {
    pub id: AlbumId,
    /// Index (into [`Library::artists`]) of the artist with the most tracks on the album.
    pub artist_ix: u32,
    /// That artist has more than half of the tracks: it is their album, and
    /// not a compilation.
    pub by_one_artist: bool,
    /// Median release year of the album's tracks, 0 if unknown.
    pub year: u16,
    pub track_count: u32,
    /// Normalised genre vector: (tag, weight), sorted by tag, unit length.
    pub genres: Vec<(GenreId, f32)>,
}

/// An immutable snapshot of the library, indexed densely.
///
/// Tracks are sorted by id. "Index" (`ix`) always means a position in
/// [`Library::tracks`], [`Library::albums`] or [`Library::artists`].
#[derive(Debug, Clone)]
pub struct Library {
    tracks: Vec<Track>,
    album_of: Vec<u32>,
    artist_of: Vec<u32>,
    albums: Vec<Album>,
    artists: Vec<ArtistId>,
}

impl Library {
    /// Builds the snapshot. Duplicate track ids keep the first occurrence.
    pub fn new(mut tracks: Vec<Track>) -> Library {
        tracks.sort_by_key(|t| t.id);
        tracks.dedup_by_key(|t| t.id);

        let mut artists: Vec<ArtistId> = tracks.iter().map(|t| t.artist).collect();
        artists.sort_unstable();
        artists.dedup();
        let mut album_ids: Vec<AlbumId> = tracks.iter().map(|t| t.album).collect();
        album_ids.sort_unstable();
        album_ids.dedup();

        let artist_of: Vec<u32> = tracks
            .iter()
            .map(|t| {
                artists
                    .binary_search(&t.artist)
                    .expect("artist was collected") as u32
            })
            .collect();
        let album_of: Vec<u32> = tracks
            .iter()
            .map(|t| {
                album_ids
                    .binary_search(&t.album)
                    .expect("album was collected") as u32
            })
            .collect();

        // Group track indices by album without a hash map, so nothing here
        // depends on iteration order.
        let mut by_album: Vec<u32> = (0..tracks.len() as u32).collect();
        by_album.sort_by_key(|&ix| (album_of[ix as usize], ix));

        let mut albums = Vec::with_capacity(album_ids.len());
        let mut start = 0;
        for (album_ix, &id) in album_ids.iter().enumerate() {
            let mut end = start;
            while end < by_album.len() && album_of[by_album[end] as usize] as usize == album_ix {
                end += 1;
            }
            let members = &by_album[start..end];
            albums.push(summarise_album(id, members, &tracks, &artist_of));
            start = end;
        }

        Library {
            tracks,
            album_of,
            artist_of,
            albums,
            artists,
        }
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn albums(&self) -> &[Album] {
        &self.albums
    }

    pub fn artists(&self) -> &[ArtistId] {
        &self.artists
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    /// Index of a track id, if the track is (still) in the library.
    pub fn track_ix(&self, id: TrackId) -> Option<usize> {
        self.tracks.binary_search_by_key(&id, |t| t.id).ok()
    }

    /// Index of the artist a track counts towards when a mix is kept varied:
    /// the one whose album it is on, so that a duet with a guest is not by
    /// somebody else. On a compilation, the track's own.
    pub fn credited_artist_of(&self, ix: usize) -> usize {
        let album = &self.albums[self.album_of(ix)];
        if album.by_one_artist {
            album.artist_ix as usize
        } else {
            self.artist_of(ix)
        }
    }

    pub fn artist_ix(&self, id: ArtistId) -> Option<usize> {
        self.artists.binary_search(&id).ok()
    }

    pub fn album_ix(&self, id: AlbumId) -> Option<usize> {
        self.albums.binary_search_by_key(&id, |a| a.id).ok()
    }

    /// Album index of the track at `track_ix`.
    pub fn album_of(&self, track_ix: usize) -> usize {
        self.album_of[track_ix] as usize
    }

    /// Artist index of the track at `track_ix`.
    pub fn artist_of(&self, track_ix: usize) -> usize {
        self.artist_of[track_ix] as usize
    }
}

fn summarise_album(id: AlbumId, members: &[u32], tracks: &[Track], artist_of: &[u32]) -> Album {
    // Majority artist; ties go to the lower index.
    let mut artist_ixs: Vec<u32> = members.iter().map(|&ix| artist_of[ix as usize]).collect();
    artist_ixs.sort_unstable();
    let mut best = (0usize, 0u32);
    let mut i = 0;
    while i < artist_ixs.len() {
        let mut j = i;
        while j < artist_ixs.len() && artist_ixs[j] == artist_ixs[i] {
            j += 1;
        }
        if j - i > best.0 {
            best = (j - i, artist_ixs[i]);
        }
        i = j;
    }

    let mut years: Vec<u16> = members
        .iter()
        .map(|&ix| tracks[ix as usize].year)
        .filter(|&y| y != 0)
        .collect();
    years.sort_unstable();
    let year = years.get(years.len() / 2).copied().unwrap_or(0);

    let mut tags: Vec<GenreId> = members
        .iter()
        .flat_map(|&ix| tracks[ix as usize].genres())
        .collect();
    tags.sort_unstable();
    let mut genres: Vec<(GenreId, f32)> = Vec::new();
    for tag in tags {
        match genres.last_mut() {
            Some((last, count)) if *last == tag => *count += 1.0,
            _ => genres.push((tag, 1.0)),
        }
    }
    let norm = genres.iter().map(|(_, w)| w * w).sum::<f32>().sqrt();
    if norm > 0.0 {
        for (_, w) in &mut genres {
            *w /= norm;
        }
    }

    Album {
        id,
        artist_ix: best.1,
        by_one_artist: 2 * best.0 > members.len(),
        year,
        track_count: members.len() as u32,
        genres,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: u32, artist: u32, album: u32, genres: [u16; 3], year: u16) -> Track {
        Track {
            id,
            artist,
            album,
            genres,
            year,
            duration_s: 200,
            added: 0,
            hidden: false,
        }
    }

    #[test]
    fn indices_are_dense_and_sorted() {
        let lib = Library::new(vec![
            track(30, 7, 100, [1, 0, 0], 1994),
            track(10, 9, 200, [2, 0, 0], 2001),
            track(20, 7, 100, [1, 3, 0], 1994),
            track(20, 7, 100, [1, 3, 0], 1994), // duplicate id
        ]);
        assert_eq!(lib.len(), 3);
        assert_eq!(
            lib.tracks().iter().map(|t| t.id).collect::<Vec<_>>(),
            [10, 20, 30]
        );
        assert_eq!(lib.artists(), [7, 9]);
        assert_eq!(lib.track_ix(20), Some(1));
        assert_eq!(lib.track_ix(21), None);
        assert_eq!(lib.album_of(1), lib.album_ix(100).unwrap());
        assert_eq!(lib.artist_of(0), lib.artist_ix(9).unwrap());
    }

    #[test]
    fn album_summary_uses_majority_artist_median_year_and_unit_genres() {
        let lib = Library::new(vec![
            track(1, 5, 1, [10, 20, 0], 1990),
            track(2, 5, 1, [10, 0, 0], 1992),
            track(3, 6, 1, [10, 0, 0], 0),
        ]);
        let album = &lib.albums()[0];
        assert_eq!(album.track_count, 3);
        assert_eq!(lib.artists()[album.artist_ix as usize], 5);
        assert_eq!(album.year, 1992);
        assert_eq!(album.genres.len(), 2);
        let norm: f32 = album.genres.iter().map(|(_, w)| w * w).sum();
        assert!((norm - 1.0).abs() < 1e-5);
        assert!(
            album.genres[0].1 > album.genres[1].1,
            "tag 10 appears three times, tag 20 once"
        );
    }

    #[test]
    fn decade_and_genres_skip_unknowns() {
        let t = track(1, 1, 1, [0, 4, 0], 0);
        assert_eq!(t.decade(), None);
        assert_eq!(t.genres().collect::<Vec<_>>(), [4]);
        assert_eq!(track(1, 1, 1, [0, 0, 0], 1987).decade(), Some(198));
    }

    #[test]
    fn a_duet_counts_towards_the_artist_whose_album_it_is_on() {
        let lib = Library::new(vec![
            track(1, 5, 1, [10, 0, 0], 1990),
            track(2, 5, 1, [10, 0, 0], 1990),
            track(3, 6, 1, [10, 0, 0], 1990), // 5 with a guest
            track(4, 7, 2, [10, 0, 0], 1990), // a compilation
            track(5, 8, 2, [10, 0, 0], 1990),
        ]);
        let credited = |ix| lib.artists()[lib.credited_artist_of(ix)];
        assert_eq!([0, 1, 2, 3, 4].map(credited), [5, 5, 5, 7, 8]);
    }
}
