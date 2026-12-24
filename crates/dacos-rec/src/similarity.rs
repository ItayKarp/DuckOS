//! How alike two tracks or two albums are, on a 0..=1 scale.
//!
//! It comes from tags ([`MetadataSimilarity`]), and in [`BlendedSimilarity`]
//! also from which artists are played together ([`CoPlay`]) and from how the
//! songs sound ([`Sound`]), as far as either is known. Clustering and mix
//! building only see the [`Similarity`] trait.

use crate::coplay::CoPlay;
use crate::library::{Album, GenreId, Library};
use crate::sound::Sound;

pub trait Similarity {
    /// Similarity of two tracks, by track index.
    fn track(&self, a: usize, b: usize) -> f32;
    /// Similarity of two albums, by album index.
    fn album(&self, a: usize, b: usize) -> f32;
    /// Similarity of two tracks by what they are, whoever made them: that two
    /// songs are by one artist, or on one album, does not make them alike.
    /// Where there is nothing else to go by it is [`track`](Self::track).
    fn alike(&self, a: usize, b: usize) -> f32 {
        self.track(a, b)
    }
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

impl MetadataSimilarity<'_> {
    /// From the tags of two tracks alone.
    fn tags(&self, a: usize, b: usize) -> f32 {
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
}

impl Similarity for MetadataSimilarity<'_> {
    fn track(&self, a: usize, b: usize) -> f32 {
        if a == b || self.lib.album_of(a) == self.lib.album_of(b) {
            return self.same_album;
        }
        if self.lib.artist_of(a) == self.lib.artist_of(b) {
            return self.same_artist;
        }
        self.tags(a, b)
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

/// Tags, co-play and sound together (docs/recommendation-engine.md §2.4 and
/// §4.1).
///
/// **Albums** are compared on every kind of evidence there is for the pair,
/// and the weights of the kinds that are missing drop out:
///
/// | Evidence | Weight | There when |
/// |---|---|---|
/// | Same artist | 0.3 | always |
/// | Genre tags (cosine) | 0.6 | both albums are tagged |
/// | Release years | 0.1 | both have a year, and both are tagged or neither is |
/// | Played together | 0.4 × confidence | different artists, both heard in enough sessions |
/// | Sound | 0.8 | songs of both were listened to |
///
/// So in a library without tags two albums by different artists are as alike
/// as their artists are played together, and two albums by one artist are
/// fully alike; in a tagged library co-play refines what the genres say.
///
/// Between a tagged album and an untagged one the release years are left
/// out. With the genres missing they would be most of the evidence, and an
/// untagged album would look like every tagged album of its decade.
///
/// Genre tags are coarse ("Rock") and often missing or wrong, so sound counts
/// for more. Music that has nothing in common with an album but the genre
/// falls behind music that sounds like it without the tag.
///
/// **Tracks** by different artists get the tag score plus up to 0.4 for
/// co-play and up to 0.6 for sound, which also takes away: a song that shares
/// the genre and sounds like something else is no match. They stay below two
/// tracks by one artist (0.8).
#[derive(Debug, Clone)]
pub struct BlendedSimilarity<'a> {
    lib: &'a Library,
    pub meta: MetadataSimilarity<'a>,
    coplay: &'a CoPlay,
    sound: Option<&'a Sound>,
    /// Weight of co-play between albums, at full confidence.
    pub album_coplay: f32,
    /// Most that co-play adds between two tracks.
    pub track_coplay: f32,
    /// Weight of sound between albums.
    pub album_sound: f32,
    /// Most that sound adds between two tracks, or takes away.
    pub track_sound: f32,
}

/// How alike albums are that sound as alike as this (see [`Sound::album`]):
/// music that has nothing in common is a little above 0 by chance, and two
/// albums by one artist are seldom above 0.8.
fn album_likeness(cosine: f32) -> f32 {
    ((cosine - 0.1) / 0.7).clamp(0.0, 1.0)
}

/// The same for two tracks. The bar is higher: a track is compared with every
/// track that defines a mix, and the closest of thirty is far above 0 by
/// chance. Without a tag in common it takes a cosine of 0.5 to get into a mix
/// (`MixParams::min_similarity`). Below 0.35 it counts against them.
///
/// Set on the owner's library (2026-12-23): the mixes are as much of a piece
/// as without sound, and have two thirds more songs. A lower bar put rap
/// into the jazz mix.
fn track_likeness(cosine: f32) -> f32 {
    ((cosine - 0.35) / 0.45).clamp(-1.0, 1.0)
}

impl<'a> BlendedSimilarity<'a> {
    pub fn new(lib: &'a Library, coplay: &'a CoPlay) -> Self {
        BlendedSimilarity {
            lib,
            meta: MetadataSimilarity::new(lib),
            coplay,
            sound: None,
            album_coplay: 0.4,
            track_coplay: 0.4,
            album_sound: 0.8,
            track_sound: 0.6,
        }
    }

    /// With how the songs sound.
    pub fn with_sound(mut self, sound: &'a Sound) -> Self {
        self.sound = Some(sound);
        self
    }
}

impl Similarity for BlendedSimilarity<'_> {
    fn track(&self, a: usize, b: usize) -> f32 {
        let tags = self.meta.track(a, b);
        let (artist_a, artist_b) = (self.lib.artist_of(a), self.lib.artist_of(b));
        if artist_a == artist_b {
            return tags;
        }
        let coplay = match self.coplay.artists(artist_a, artist_b) {
            Some((together, confidence)) => self.track_coplay * confidence * together,
            None => 0.0,
        };
        let sound = self.sound.and_then(|s| s.track(a, b));
        let sound = sound.map_or(0.0, |cosine| self.track_sound * track_likeness(cosine));
        // Stays just under two tracks by one artist.
        (tags + coplay + sound).clamp(0.0, self.meta.same_artist - 0.01)
    }

    fn alike(&self, a: usize, b: usize) -> f32 {
        if a == b || self.lib.artist_of(a) != self.lib.artist_of(b) {
            return self.track(a, b);
        }
        match self.sound.and_then(|s| s.track(a, b)) {
            Some(cosine) => {
                let sound = self.track_sound * track_likeness(cosine);
                (self.meta.tags(a, b) + sound).clamp(0.0, 1.0)
            }
            None => self.track(a, b),
        }
    }

    fn album(&self, a: usize, b: usize) -> f32 {
        if a == b {
            return 1.0;
        }
        let m = &self.meta;
        let (x, y) = (&self.lib.albums()[a], &self.lib.albums()[b]);
        let same_artist = x.artist_ix == y.artist_ix;
        let mut weight = m.album_artist;
        let mut sum = if same_artist { m.album_artist } else { 0.0 };
        if !x.genres.is_empty() && !y.genres.is_empty() {
            weight += m.album_genre;
            sum += m.album_genre * sparse_cosine(&x.genres, &y.genres);
        }
        if x.year != 0 && y.year != 0 && x.genres.is_empty() == y.genres.is_empty() {
            weight += m.album_era;
            sum += m.album_era * era_closeness(x, y, m.era_span_years);
        }
        if !same_artist
            && let Some((together, confidence)) = self
                .coplay
                .artists(x.artist_ix as usize, y.artist_ix as usize)
        {
            weight += self.album_coplay * confidence;
            sum += self.album_coplay * confidence * together;
        }
        if let Some(cosine) = self.sound.and_then(|s| s.album(a, b)) {
            weight += self.album_sound;
            sum += self.album_sound * album_likeness(cosine);
        }
        if weight > 0.0 { sum / weight } else { 0.0 }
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

    mod blended {
        use super::*;
        use crate::coplay::CoPlayParams;
        use crate::scores::{ScoreParams, Scores};
        use dacos_events::{Event, Kind};

        const NOW: u32 = 1_800_000_000;

        /// Six artists, two albums each (album = artist × 2 + 0..2), five
        /// tracks an album. `tags(artist)` gives the genre and year.
        fn lib(tags: impl Fn(u32) -> (u16, u16)) -> Library {
            Library::new(
                (0..60u32)
                    .map(|i| {
                        let artist = i / 10;
                        let (genre, year) = tags(artist);
                        track(i + 1, artist, i / 5, [genre, 0, 0], year)
                    })
                    .collect(),
            )
        }

        /// Twenty days: artists 0, 1, 2 in the morning, artists 3 and 4 in the
        /// evening. Artist 5 is never played.
        fn listening() -> Vec<Event> {
            let mut events = Vec::new();
            for day in (1..=20u32).rev() {
                let morning = NOW - day * 86_400;
                for (k, artist) in [0u32, 1, 2, 0, 1, 2].into_iter().enumerate() {
                    let id = artist * 10 + 1 + (day + k as u32) % 10;
                    events.push(Event::play(
                        id,
                        morning + k as u32 * 210,
                        200,
                        200,
                        Kind::Finished,
                    ));
                }
                for (k, artist) in [3u32, 4, 3, 4].into_iter().enumerate() {
                    let id = artist * 10 + 1 + (day + k as u32) % 10;
                    let time = morning + 36_000 + k as u32 * 210;
                    events.push(Event::play(id, time, 200, 200, Kind::Finished));
                }
            }
            events
        }

        fn coplay(l: &Library) -> CoPlay {
            let events = listening();
            let scores = Scores::compute(l, events.iter().copied(), NOW, &ScoreParams::default());
            CoPlay::compute(l, &scores, events, &CoPlayParams::default())
        }

        /// The first album and the first track of an artist.
        fn album(artist: usize) -> usize {
            artist * 2
        }
        fn first(artist: usize) -> usize {
            artist * 10
        }

        #[test]
        fn without_tags_albums_are_as_alike_as_their_artists_are_played_together() {
            let l = lib(|_| (0, 0));
            let (c, plain) = (coplay(&l), MetadataSimilarity::new(&l));
            let s = BlendedSimilarity::new(&l, &c);

            assert_eq!(
                plain.album(album(0), album(1)),
                0.0,
                "tags alone see nothing"
            );
            let together = s.album(album(0), album(1));
            assert!(together > 0.15, "{together}");
            assert_eq!(
                s.album(album(0), album(3)),
                0.0,
                "never in the same sitting"
            );
            assert_eq!(
                s.album(album(0), album(5)),
                0.0,
                "never played: nothing known"
            );
            assert_eq!(
                s.album(album(0), album(0) + 1),
                1.0,
                "two albums by one artist"
            );
            assert_eq!(s.album(album(1), album(0)), together, "symmetric");
            assert!(s.album(album(3), album(4)) > 0.15);

            // Tracks follow: a co-played artist's track is closer than a stranger's,
            // and never as close as the artist's own.
            let near = s.track(first(0), first(1));
            assert!(
                near > 0.1 && near < s.track(first(0), first(0) + 5),
                "{near}"
            );
            assert_eq!(s.track(first(0), first(3)), 0.0);
            assert_eq!(
                s.track(first(0), first(0) + 5),
                0.8,
                "same artist, other album"
            );
            assert_eq!(s.track(first(0), first(0) + 1), 1.0, "same album");
        }

        #[test]
        fn with_tags_co_play_refines_what_the_genres_say() {
            // Artists 0–3 share a genre and an era; 4 and 5 have another.
            let l = lib(|artist| if artist < 4 { (7, 1990) } else { (9, 1990) });
            let c = coplay(&l);
            let s = BlendedSimilarity::new(&l, &c);

            let same_genre_together = s.album(album(0), album(1));
            let same_genre_apart = s.album(album(0), album(3));
            let other_genre_together = s.album(album(3), album(4));
            let other_genre_unknown = s.album(album(0), album(5));
            assert!(same_genre_together > same_genre_apart);
            assert!(
                same_genre_apart > other_genre_together,
                "genre still counts for more"
            );
            assert!(other_genre_together > other_genre_unknown);
            for value in [same_genre_together, same_genre_apart, other_genre_together] {
                assert!((0.0..=1.0).contains(&value));
            }
        }

        #[test]
        fn sound_brings_untagged_music_together_and_keeps_strangers_apart() {
            let l = crate::sound::tests::library();
            let (none, sound) = (CoPlay::none(&l), crate::sound::tests::sound(&l));
            let deaf = BlendedSimilarity::new(&l, &none);
            let s = BlendedSimilarity::new(&l, &none).with_sound(&sound);
            // Without tags and listening nothing was known of two artists.
            assert_eq!((deaf.album(0, 1), deaf.track(0, 5)), (0.0, 0.0));
            assert!(s.album(0, 1) > 0.6, "{}", s.album(0, 1));
            assert!(s.track(0, 5) > 0.4 && s.track(0, 5) < 0.8);
            assert_eq!((s.album(0, 5), s.track(0, 27)), (0.0, 0.0));
            // The last artist was not listened to: as before.
            for other in [0, 5] {
                assert_eq!(s.album(7, other), deaf.album(7, other));
            }
            assert_eq!(s.track(36, 0), deaf.track(36, 0));
            assert_eq!((s.track(0, 1), s.album(2, 2)), (1.0, 1.0));

            // One genre for all of them: sound tells them apart.
            let tagged: Vec<Track> = l
                .tracks()
                .iter()
                .map(|t| Track {
                    genres: [3, 0, 0],
                    ..*t
                })
                .collect();
            let l = Library::new(tagged);
            let (none, sound) = (CoPlay::none(&l), crate::sound::tests::sound(&l));
            let s = BlendedSimilarity::new(&l, &none).with_sound(&sound);
            assert!(s.album(0, 1) > s.album(0, 7) && s.album(0, 7) > s.album(0, 5));
            assert!(s.track(0, 5) > s.track(0, 36) && s.track(0, 36) > s.track(0, 27));
        }

        #[test]
        fn with_no_listening_it_is_the_tag_similarity_rescaled() {
            let l = super::lib();
            let none = CoPlay::none(&l);
            let (s, plain) = (
                BlendedSimilarity::new(&l, &none),
                MetadataSimilarity::new(&l),
            );
            // Every album there has genres and a year, so nothing drops out.
            for a in 0..l.albums().len() {
                for b in 0..l.albums().len() {
                    assert!((s.album(a, b) - plain.album(a, b)).abs() < 1e-6);
                }
            }
            for a in 0..l.len() {
                for b in 0..l.len() {
                    assert_eq!(s.track(a, b), plain.track(a, b));
                }
            }
        }
    }
}
