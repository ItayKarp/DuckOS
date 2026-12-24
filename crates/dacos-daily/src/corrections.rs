//! What the listener said a song is, or all songs of an artist: "Israeli",
//! where DACOS made it Downtempo. It is in the listening log with the likes
//! (docs/recommendation-engine.md §2.4), and goes before all that DACOS knows
//! by itself.

use std::collections::{BTreeMap, HashMap};

use dacos_events::{Event, Kind as Record};
use dacos_library::normalize::strict;
use dacos_library::{LibIndex, LibTrack};
use dacos_rec::Kind;
use dacos_ui_model::kinds::{KINDS, is_led_by};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Corrections {
    songs: BTreeMap<u32, Kind>,
    /// By the name [`artist_of`] gives.
    artists: BTreeMap<String, Kind>,
}

/// Whose song it is: the artist of the album, if the song's own begins with
/// that name ("Costa Verde, Mira Lund"), or else the song's.
fn artist_of(track: &LibTrack) -> String {
    let (artist, owner) = (strict(&track.artist), strict(&track.album_artist));
    if is_led_by(&artist, &owner) {
        owner
    } else {
        artist
    }
}

impl Corrections {
    /// From all that was said, the last word on each holding. The clock does
    /// not matter: the log is in the order it was said in.
    pub fn read(index: &LibIndex, events: &[Event]) -> Corrections {
        let mut all = Corrections::default();
        let said = |e: &&Event| matches!(e.kind, Record::SongIs | Record::ArtistIs);
        let mut said = events.iter().filter(said).peekable();
        if said.peek().is_none() {
            return all;
        }
        let copies = index.copies();
        let by_id: HashMap<u32, &LibTrack> = index.tracks.iter().map(|t| (t.id, t)).collect();
        for event in said.map(|&e| copies.settle(e)) {
            let Some(track) = by_id.get(&event.subject) else {
                continue;
            };
            // One of a later DACOS is not known here.
            let kind = event.context_id;
            if usize::from(kind) > KINDS.len() {
                continue;
            }
            // What is said of an artist is said of the song it was said on.
            all.songs.remove(&track.id);
            if event.kind == Record::SongIs {
                if kind > 0 {
                    all.songs.insert(track.id, kind);
                }
            } else if kind > 0 {
                all.artists.insert(artist_of(track), kind);
            } else {
                all.artists.remove(&artist_of(track));
            }
        }
        all
    }

    /// What was said of the song itself, or else of its artist.
    pub fn of(&self, track: &LibTrack) -> Option<Kind> {
        if self.songs.is_empty() && self.artists.is_empty() {
            return None;
        }
        let song = self.songs.get(&track.id);
        song.or_else(|| self.artists.get(&artist_of(track)))
            .or_else(|| self.artists.get(&strict(&track.artist)))
            .copied()
    }

    /// A number that is another one when anything in it is. 0 for nothing
    /// said.
    pub fn mark(&self) -> u32 {
        let mut mark = 0u32;
        let mut add = |bytes: &[u8]| {
            for &byte in bytes {
                mark = (mark ^ (u32::from(byte) + 1)).wrapping_mul(0x0100_0193);
            }
        };
        for (song, &kind) in &self.songs {
            add(&song.to_le_bytes());
            add(&[kind]);
        }
        for (artist, &kind) in &self.artists {
            add(artist.as_bytes());
            add(&[255, kind]);
        }
        mark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: u32, artist: &str, album_artist: &str) -> LibTrack {
        LibTrack {
            id,
            artist: artist.to_string(),
            album_artist: album_artist.to_string(),
            album: "Album".to_string(),
            title: format!("Song {id}"),
            path: format!("{id}.flac"),
            duration_s: 200,
            ..LibTrack::default()
        }
    }

    fn says(song: u32, record: Record, kind: Kind) -> Event {
        Event {
            context_id: kind,
            ..Event::feedback(song, 1_797_000_000, record)
        }
    }

    #[test]
    fn a_word_on_an_artist_holds_for_all_their_songs_and_one_on_a_song_goes_before_it() {
        let index = LibIndex::new(vec![
            song(1, "Odile", "Odile"),
            song(2, "ODILE, Mira", "Odile"),
            song(3, "Odile", ""),
            song(4, "Mira", "Odile"),
            song(5, "Odilette", ""),
        ]);
        let kinds = |events: &[Event]| {
            let said = Corrections::read(&index, events);
            let of: Vec<Kind> = (index.tracks.iter())
                .map(|t| said.of(t).unwrap_or(0))
                .collect();
            (of, said.mark())
        };
        assert_eq!(kinds(&[]), (vec![0; 5], 0));
        let artist = says(2, Record::ArtistIs, 16);
        let (of, mark) = kinds(&[artist]);
        assert_eq!(of, [16, 16, 16, 0, 0]);
        let song = says(3, Record::SongIs, 1);
        assert_eq!(kinds(&[artist, song]).0, [16, 16, 1, 0, 0]);
        assert_eq!(kinds(&[song, artist]).0, [16, 16, 1, 0, 0]);
        assert_ne!(kinds(&[song, artist]).1, mark);
        // Said on that very song, it is of it too.
        let all = says(3, Record::ArtistIs, 16);
        assert_eq!(kinds(&[song, all]), (of, mark));
        // Taken back.
        let back = [artist, song, says(3, Record::SongIs, 0)];
        assert_eq!(kinds(&back).0, [16, 16, 16, 0, 0]);
        let back = [artist, says(1, Record::ArtistIs, 0)];
        assert_eq!(kinds(&back), (vec![0; 5], 0));
        // A kind that is not known, and a song that is not there.
        assert_eq!(kinds(&[says(1, Record::SongIs, 200)]).0, [0; 5]);
        assert_eq!(kinds(&[says(99, Record::ArtistIs, 3)]).0, [0; 5]);
    }
}
