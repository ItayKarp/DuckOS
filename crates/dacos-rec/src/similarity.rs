//! How alike two tracks or two albums are, on a 0..=1 scale.
//!
//! v0 has no audio analysis, so similarity comes from tags alone. v1 adds a
//! second implementation backed by the 64-d int8 vectors the Mac companion
//! writes; clustering and mix building only see the [`Similarity`] trait.

use crate::library::{Album, GenreId, Library};

pub trait Similarity {
    /// Similarity of two tracks, by track index.
    fn track(&self, a: usize, b: usize) -> f32;
    /// Similarity of two albums, by album index.
    fn album(&self, a: usize, b: usize) -> f32;
}

/// Tag-only similarity (docs/recommendation-engine.md §2.4, starting values).
#[derive(Debug, Clone)]
pub struct MetadataSimilarity<'a> {
    lib: &'a Library,
    pub same_album: f32,
    pub same_artist: f32,
    pub shared_genre: f32,
    pub same_decade: f32,
    /// Album similarity weights: genre-vector cosine, same artist, closeness in years.
    pub album_genre: f32,
    pub album_artist: f32,
    pub album_era: f32,
    /// Years apart at which two albums stop counting as the same era.
    pub era_span_years: f32,
}

impl<'a> MetadataSimilarity<'a> {
    pub fn new(lib: &'a Library) -> Self {
        MetadataSimilarity {
            lib,
            same_album: 1.0,
            same_artist: 0.8,
            shared_genre: 0.3,
            same_decade: 0.1,
            album_genre: 0.6,
            album_artist: 0.3,
            album_era: 0.1,
            era_span_years: 20.0,
        }
    }
}

/// Cosine of two unit-length sparse vectors sorted by tag.
fn sparse_cosine(a: &[(GenreId, f32)], b: &[(GenreId, f32)]) -> f32 {
    let (mut i, mut j, mut dot) = (0, 0, 0.0f32);
    while i < a.len() && j < b.len() {
        match a[i].0.cmp(&b[j].0) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                dot += a[i].1 * b[j].1;
                i += 1;
                j += 1;
            }
        }
    }
    dot
}

fn era_closeness(a: &Album, b: &Album, span: f32) -> f32 {
    if a.year == 0 || b.year == 0 {
        return 0.0;
    }
    (1.0 - f32::from(a.year.abs_diff(b.year)) / span).max(0.0)
}

impl Similarity for MetadataSimilarity<'_> {
    fn track(&self, a: usize, b: usize) -> f32 {
        if a == b || self.lib.album_of(a) == self.lib.album_of(b) {
            return self.same_album;
        }
        if self.lib.artist_of(a) == self.lib.artist_of(b) {
            return self.same_artist;
        }
        let (ta, tb) = (&self.lib.tracks()[a], &self.lib.tracks()[b]);
        let mut s = 0.0;
        if ta.genres().any(|g| tb.genres().any(|h| h == g)) {
            s += self.shared_genre;
        }
        if ta.decade().is_some() && ta.decade() == tb.decade() {
            s += self.same_decade;
        }
        s
    }

    fn album(&self, a: usize, b: usize) -> f32 {
        if a == b {
            return 1.0;
        }
        let (x, y) = (&self.lib.albums()[a], &self.lib.albums()[b]);
        let artist = if x.artist_ix == y.artist_ix { 1.0 } else { 0.0 };
        self.album_genre * sparse_cosine(&x.genres, &y.genres)
            + self.album_artist * artist
            + self.album_era * era_closeness(x, y, self.era_span_years)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Track;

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

    fn lib() -> Library {
        Library::new(vec![
            track(1, 1, 10, [5, 0, 0], 1994), // ix 0
            track(2, 1, 10, [5, 0, 0], 1994), // ix 1: same album as 0
            track(3, 1, 11, [5, 0, 0], 1999), // ix 2: same artist
            track(4, 2, 20, [5, 6, 0], 1996), // ix 3: shared genre + decade
            track(5, 3, 30, [7, 0, 0], 1991), // ix 4: decade only
            track(6, 4, 40, [8, 0, 0], 2015), // ix 5: nothing
        ])
    }

    #[test]
    fn track_similarity_ladder() {
        let l = lib();
        let s = MetadataSimilarity::new(&l);
        assert_eq!(s.track(0, 0), 1.0);
        assert_eq!(s.track(0, 1), 1.0);
        assert_eq!(s.track(0, 2), 0.8);
        assert!((s.track(0, 3) - 0.4).abs() < 1e-6);
        assert!((s.track(0, 4) - 0.1).abs() < 1e-6);
        assert_eq!(s.track(0, 5), 0.0);
        assert_eq!(s.track(3, 0), s.track(0, 3), "symmetric");
    }

    #[test]
    fn album_similarity_orders_sensibly() {
        let l = lib();
        let s = MetadataSimilarity::new(&l);
        let (a10, a11, a20, a30, a40) = (0, 1, 2, 3, 4);
        assert_eq!(s.album(a10, a10), 1.0);
        let same_artist_same_genre = s.album(a10, a11);
        let other_artist_shared_genre = s.album(a10, a20);
        let other_genre_same_era = s.album(a10, a30);
        let unrelated = s.album(a10, a40);
        assert!(same_artist_same_genre > other_artist_shared_genre);
        assert!(other_artist_shared_genre > other_genre_same_era);
        assert!(other_genre_same_era > unrelated);
        assert!((0.0..=1.0).contains(&same_artist_same_genre));
        assert_eq!(s.album(a20, a10), s.album(a10, a20), "symmetric");
    }
}
