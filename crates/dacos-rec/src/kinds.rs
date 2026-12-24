//! What kind of music each song is, as far as that is known.
//!
//! A kind is a number: this crate only asks whether two are the same. Where
//! they come from (how a song sounds, its tags, its language) and what they
//! are called is `dacos-daily`'s business. A mix is of one kind, and a song
//! that is not of it does not get in, however like some song of the mix it is.
//! See docs/recommendation-engine.md §4.1.

use crate::library::Library;

/// 1 to [`MOST_KINDS`], or [`NO_KIND`].
pub type Kind = u8;
/// Nothing is known of the kind.
pub const NO_KIND: Kind = 0;
pub const MOST_KINDS: Kind = 31;

/// The kinds of one song.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OfSong {
    /// What it is most of all.
    pub main: Kind,
    /// A bit for every kind it could pass for, `main` among them.
    pub all: u32,
    /// The listener said so. It is in no other mix, and in this one it need
    /// not be like the rest.
    pub said: bool,
}

impl OfSong {
    pub fn new(main: Kind, others: impl IntoIterator<Item = Kind>) -> OfSong {
        let bit = |kind: Kind| {
            assert!(kind <= MOST_KINDS);
            if kind == NO_KIND { 0 } else { 1 << kind }
        };
        OfSong {
            main,
            all: others.into_iter().map(bit).fold(bit(main), |a, b| a | b),
            said: false,
        }
    }

    /// What the listener said it is.
    pub fn said(kind: Kind) -> OfSong {
        OfSong {
            said: true,
            ..OfSong::new(kind, [])
        }
    }

    pub fn is(self, kind: Kind) -> bool {
        kind != NO_KIND && self.all & (1 << kind) != 0
    }
}

/// The kinds of all songs and albums, by index.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kinds {
    songs: Vec<OfSong>,
    albums: Vec<Kind>,
}

impl Kinds {
    /// Nothing is known of any song: music is told apart by likeness alone.
    pub fn none() -> Kinds {
        Kinds::default()
    }

    /// `songs` is by track index. An album is what most of its songs are
    /// whose kind is known; at a tie, the lower number.
    pub fn new(lib: &Library, songs: Vec<OfSong>) -> Kinds {
        assert_eq!(songs.len(), lib.len());
        let mut counts = vec![[0u32; MOST_KINDS as usize + 1]; lib.albums().len()];
        for (ix, song) in songs.iter().enumerate() {
            counts[lib.album_of(ix)][usize::from(song.main)] += 1;
        }
        let most = |of: &[u32; MOST_KINDS as usize + 1]| {
            let known = (1..of.len()).filter(|&k| of[k] > 0);
            known.fold(0, |best, k| {
                if best == 0 || of[k] > of[best] {
                    k
                } else {
                    best
                }
            }) as Kind
        };
        Kinds {
            albums: counts.iter().map(most).collect(),
            songs,
        }
    }

    pub fn song(&self, track_ix: usize) -> OfSong {
        self.songs.get(track_ix).copied().unwrap_or_default()
    }

    pub fn album(&self, album_ix: usize) -> Kind {
        self.albums.get(album_ix).copied().unwrap_or(NO_KIND)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Track;

    #[test]
    fn an_album_is_what_most_of_its_songs_are() {
        let track = |id: u32, album: u32| Track {
            id,
            artist: 1,
            album,
            genres: [0; 3],
            year: 0,
            duration_s: 200,
            added: 0,
            hidden: false,
        };
        let lib = Library::new((0..9).map(|i| track(i, i / 3)).collect());
        let of = [3, 3, 1, 0, 0, 2, 0, 0, 0];
        let kinds = Kinds::new(&lib, of.map(|k| OfSong::new(k, [])).to_vec());
        assert_eq!([0, 1, 2].map(|a| kinds.album(a)), [3, 2, NO_KIND]);
        assert_eq!(Kinds::none().album(0), NO_KIND);
        assert_eq!(Kinds::none().song(5), OfSong::default());
    }

    #[test]
    fn a_song_can_pass_for_several_kinds() {
        let song = OfSong::new(4, [7, NO_KIND]);
        assert!(song.is(4) && song.is(7));
        assert!(!song.is(1) && !song.is(NO_KIND));
        assert!(!OfSong::default().is(NO_KIND));
    }
}
