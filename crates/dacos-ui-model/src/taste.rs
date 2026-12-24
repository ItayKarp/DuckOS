//! What the listener has said about songs: the ones they like, the songs
//! and artists they hid, and the songs that are not for a mix.
//!
//! The listening log keeps all of it (docs/recommendation-engine.md §2.2),
//! so that tomorrow's mixes follow it. This is the interface's own copy, for
//! the heart on Now Playing, the greyed rows, and the queues it makes today.

use std::collections::{HashMap, HashSet};

use crate::catalog::{ArtistId, Catalog, TrackId};
use crate::kinds::is_led_by;

/// Something said about a song, or about its artist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Like,
    Unlike,
    HideSong,
    ShowSong,
    /// The song's artist, hidden.
    HideArtist,
    ShowArtist,
    /// The song is not to come up in this mix again.
    NotForMix(u8),
    /// The kind of music it is, by its number in [`crate::kinds`]; `None` is
    /// for DACOS to go by itself again.
    SongIs(Option<u8>),
    /// The same of all songs of its artist.
    ArtistIs(Option<u8>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Taste {
    /// In the order they were liked, the last last.
    liked: Vec<TrackId>,
    hidden: HashSet<TrackId>,
    hidden_artists: HashSet<ArtistId>,
    /// (mix slot, song).
    not_for_mix: HashSet<(u8, TrackId)>,
    /// What songs and artists were said to be.
    songs_are: HashMap<TrackId, u8>,
    artists_are: HashMap<ArtistId, u8>,
}

/// Whose song it is when a kind is said of the artist: the album's, if the
/// song's own begins with that name ("Costa Verde, Mira Lund"), or else the
/// song's. The job that makes the mixes has the same rule
/// (`dacos_daily::corrections`).
pub fn artist_of(catalog: &Catalog, track: TrackId) -> Option<ArtistId> {
    let song = catalog.track(track)?;
    let owner = catalog.album(song.album)?.artist;
    let name = |artist| catalog.artist_name(artist).to_lowercase();
    let led = is_led_by(&name(song.artist), &name(owner));
    Some(if led { owner } else { song.artist })
}

impl Taste {
    pub fn new() -> Taste {
        Taste::default()
    }

    /// Takes in something said about `track`. A song or an artist the catalog
    /// does not have is passed over.
    pub fn apply(&mut self, catalog: &Catalog, track: TrackId, said: Said) {
        match said {
            Said::Like => {
                // Liked again, it is the newest.
                self.liked.retain(|&t| t != track);
                self.liked.push(track);
            }
            Said::Unlike => {
                self.liked.retain(|&t| t != track);
            }
            Said::HideSong => {
                self.hidden.insert(track);
            }
            Said::ShowSong => {
                self.hidden.remove(&track);
            }
            Said::HideArtist | Said::ShowArtist => {
                let Some(artist) = catalog.track(track).map(|t| t.artist) else {
                    return;
                };
                if said == Said::HideArtist {
                    self.hidden_artists.insert(artist);
                } else {
                    self.hidden_artists.remove(&artist);
                }
            }
            Said::NotForMix(slot) => {
                self.not_for_mix.insert((slot, track));
            }
            Said::SongIs(kind) => {
                self.songs_are.remove(&track);
                self.songs_are.extend(kind.map(|kind| (track, kind)));
            }
            Said::ArtistIs(kind) => {
                let Some(artist) = artist_of(catalog, track) else {
                    return;
                };
                self.songs_are.remove(&track);
                self.artists_are.remove(&artist);
                self.artists_are.extend(kind.map(|kind| (artist, kind)));
            }
        }
    }

    /// The kind the song was said to be, by itself or with its artist.
    pub fn kind_of(&self, catalog: &Catalog, track: TrackId) -> Option<u8> {
        let song = self.songs_are.get(&track).copied();
        song.or_else(|| self.kind_of_artist(catalog, track))
    }

    /// The kind all songs of its artist were said to be.
    pub fn kind_of_artist(&self, catalog: &Catalog, track: TrackId) -> Option<u8> {
        let artist = artist_of(catalog, track)?;
        self.artists_are.get(&artist).copied()
    }

    /// Follows a library that has changed: what was said of a song that is a
    /// copy of another one there now holds for that one. What was said of
    /// songs that are not there is kept, as they may come back.
    pub fn follow(&mut self, catalog: &Catalog) {
        let now = |track: TrackId| catalog.track(track).map_or(track, |t| t.id);
        let mut liked: Vec<TrackId> = Vec::with_capacity(self.liked.len());
        // The last time counts, as when a song is liked again.
        for track in self.liked.iter().rev().map(|&t| now(t)) {
            if !liked.contains(&track) {
                liked.push(track);
            }
        }
        liked.reverse();
        self.liked = liked;
        self.hidden = self.hidden.iter().map(|&t| now(t)).collect();
        self.songs_are = self.songs_are.iter().map(|(&t, &k)| (now(t), k)).collect();
        self.not_for_mix = self
            .not_for_mix
            .iter()
            .map(|&(slot, t)| (slot, now(t)))
            .collect();
    }

    /// Another day's mixes have come: what was not for one of the last day's
    /// may well belong in the mix that has its number now.
    pub fn new_day(&mut self) {
        self.not_for_mix.clear();
    }

    pub fn likes(&self, track: TrackId) -> bool {
        self.liked.contains(&track)
    }

    /// The songs liked, in the order they were liked: the newest last.
    pub fn liked(&self) -> &[TrackId] {
        &self.liked
    }

    /// The song itself was hidden.
    pub fn hid_song(&self, track: TrackId) -> bool {
        self.hidden.contains(&track)
    }

    pub fn hid_artist(&self, artist: ArtistId) -> bool {
        self.hidden_artists.contains(&artist)
    }

    /// The song is hidden, by itself or with its artist.
    pub fn hides(&self, catalog: &Catalog, track: TrackId) -> bool {
        self.hid_song(track)
            || catalog
                .track(track)
                .is_some_and(|t| self.hid_artist(t.artist))
    }

    /// The song is not to come up in the mix in `slot`.
    pub fn keeps_out(&self, slot: u8, track: TrackId) -> bool {
        self.not_for_mix.contains(&(slot, track))
    }

    /// The song is not to come up by itself in a queue started from `mix`:
    /// hidden, or not for that mix.
    pub fn bars(&self, catalog: &Catalog, track: TrackId, mix: Option<u8>) -> bool {
        self.hides(catalog, track) || mix.is_some_and(|slot| self.keeps_out(slot, track))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;

    #[test]
    fn what_was_said_last_holds() {
        let c = catalog::demo();
        let song = c.tracks()[0].id;
        let mut taste = Taste::new();
        taste.apply(&c, song, Said::Like);
        assert!(taste.likes(song));
        taste.apply(&c, song, Said::Unlike);
        assert!(!taste.likes(song));
        taste.apply(&c, song, Said::HideSong);
        taste.apply(&c, song, Said::HideSong);
        assert!(taste.hides(&c, song));
        taste.apply(&c, song, Said::ShowSong);
        assert!(!taste.hides(&c, song));
    }

    #[test]
    fn what_was_said_of_a_copy_holds_for_the_song_that_is_kept() {
        let c = catalog::demo();
        let [kept, other] = [0, 1].map(|n| c.tracks()[n].id);
        let (copy, gone) = (900, 901);
        let mut taste = Taste::new();
        for song in [kept, gone, other, copy] {
            taste.apply(&c, song, Said::Like);
        }
        taste.apply(&c, copy, Said::HideSong);
        taste.apply(&c, copy, Said::NotForMix(2));
        taste.follow(&c.with_copies([(copy, kept)]));
        assert_eq!(taste.liked(), [gone, other, kept]);
        assert!(taste.hid_song(kept) && !taste.hid_song(copy));
        assert!(taste.keeps_out(2, kept));
    }

    #[test]
    fn likes_keep_the_order_they_were_made_in() {
        let c = catalog::demo();
        let [a, b, d] = [0, 1, 2].map(|n| c.tracks()[n].id);
        let mut taste = Taste::new();
        for (song, said) in [
            (a, Said::Like),
            (b, Said::Like),
            (d, Said::Like),
            (a, Said::Like),
        ] {
            taste.apply(&c, song, said);
        }
        assert_eq!(taste.liked(), [b, d, a], "liked again, it is the newest");
        taste.apply(&c, d, Said::Unlike);
        assert_eq!(taste.liked(), [b, a]);
    }

    #[test]
    fn a_hidden_artist_hides_every_song_of_theirs_and_no_other() {
        let c = catalog::demo();
        let song = &c.tracks()[0];
        let theirs: Vec<TrackId> = c
            .tracks()
            .iter()
            .filter(|t| t.artist == song.artist)
            .map(|t| t.id)
            .collect();
        let other = c
            .tracks()
            .iter()
            .find(|t| t.artist != song.artist)
            .unwrap()
            .id;
        let mut taste = Taste::new();
        taste.apply(&c, song.id, Said::HideArtist);
        assert!(theirs.len() > 1);
        assert!(theirs.iter().all(|&t| taste.hides(&c, t)));
        assert!(!taste.hides(&c, other));
        assert!(!taste.hid_song(song.id), "the song itself was not hidden");
        // Shown again through any song of theirs.
        taste.apply(&c, *theirs.last().unwrap(), Said::ShowArtist);
        assert!(!taste.hides(&c, song.id));
    }

    #[test]
    fn not_for_a_mix_is_only_that_mix() {
        let c = catalog::demo();
        let song = c.tracks()[0].id;
        let mut taste = Taste::new();
        taste.apply(&c, song, Said::NotForMix(2));
        assert!(taste.bars(&c, song, Some(2)));
        assert!(!taste.bars(&c, song, Some(1)));
        assert!(!taste.bars(&c, song, None));
        assert!(!taste.hides(&c, song));
    }
}
