//! How alike two songs, or two albums, sound.
//!
//! Every song has a few numbers, which say in which direction it lies from
//! the origin of the network that listened to it (docs/recommendation-engine.md
//! §2.3). All music lies in roughly one direction from there, so what counts
//! is the direction from the middle of this library: two songs sound alike
//! when they differ from the listener's other music in the same way.

use crate::library::{Library, TrackId};

/// With fewer songs than this there is no middle to speak of.
const FEWEST: usize = 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sound {
    /// Numbers for each song.
    numbers: usize,
    /// By track index, then by album index: unit vectors times 127, and all
    /// zeros where nothing is known.
    tracks: Vec<i8>,
    albums: Vec<i8>,
    /// Songs whose sound is known.
    known: usize,
}

/// Its direction in 8 bits.
fn direction(v: &[f32], to: &mut [i8]) {
    let length = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if length > 1e-6 {
        for (to, x) in to.iter_mut().zip(v) {
            *to = (x / length * 127.0).round() as i8;
        }
    }
}

/// The cosine of two of them, or nothing if one is not known.
fn cosine(a: &[i8], b: &[i8]) -> Option<f32> {
    let (mut dot, mut aa, mut bb) = (0i32, 0i32, 0i32);
    for (&a, &b) in a.iter().zip(b) {
        let (a, b) = (i32::from(a), i32::from(b));
        dot += a * b;
        aa += a * a;
        bb += b * b;
    }
    (aa > 0 && bb > 0).then(|| (dot as f32 / (127.0 * 127.0)).clamp(-1.0, 1.0))
}

impl Sound {
    /// Nothing is known of any song.
    pub fn none() -> Sound {
        Sound::default()
    }

    /// `of` gives the numbers of a song, `numbers` of them, if it was
    /// listened to.
    pub fn compute<'a>(
        lib: &Library,
        numbers: usize,
        of: impl Fn(TrackId) -> Option<&'a [i16]>,
    ) -> Sound {
        let mut middle = vec![0.0f64; numbers];
        let mut known = 0;
        for sound in lib.tracks().iter().filter_map(|t| of(t.id)) {
            known += 1;
            middle
                .iter_mut()
                .zip(sound)
                .for_each(|(m, &n)| *m += f64::from(n));
        }
        if known < FEWEST {
            return Sound::none();
        }
        middle.iter_mut().for_each(|m| *m /= known as f64);
        let mut tracks = vec![0; lib.len() * numbers];
        let mut albums = vec![0.0f32; lib.albums().len() * numbers];
        let mut from_middle = vec![0.0f32; numbers];
        for (ix, to) in tracks.chunks_exact_mut(numbers).enumerate() {
            let Some(sound) = of(lib.tracks()[ix].id) else {
                continue;
            };
            for ((to, &n), m) in from_middle.iter_mut().zip(sound).zip(&middle) {
                *to = (f64::from(n) - m) as f32;
            }
            direction(&from_middle, to);
            let album = &mut albums[lib.album_of(ix) * numbers..][..numbers];
            album
                .iter_mut()
                .zip(to.iter())
                .for_each(|(a, &n)| *a += f32::from(n));
        }
        let mut whole = vec![0; albums.len()];
        for (sum, to) in albums
            .chunks_exact(numbers)
            .zip(whole.chunks_exact_mut(numbers))
        {
            direction(sum, to);
        }
        Sound {
            numbers,
            tracks,
            albums: whole,
            known,
        }
    }

    /// Songs whose sound is known.
    pub fn known(&self) -> usize {
        self.known
    }

    fn pair(&self, all: &[i8], a: usize, b: usize) -> Option<f32> {
        let one = |ix: usize| all.get(ix * self.numbers..(ix + 1) * self.numbers);
        cosine(one(a)?, one(b)?)
    }

    /// From -1 (as different as can be) over 0 (nothing in common) to 1, by
    /// track index. Nothing if one of them was not listened to.
    pub fn track(&self, a: usize, b: usize) -> Option<f32> {
        self.pair(&self.tracks, a, b)
    }

    /// The same for two albums, each by the songs of it that are known.
    pub fn album(&self, a: usize, b: usize) -> Option<f32> {
        self.pair(&self.albums, a, b)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::library::Track;

    /// 40 songs by 8 artists with an album each and no tags. Artists 0 to 3
    /// sound one way and 4 to 7 another; artist 7 was not listened to.
    pub fn library() -> Library {
        let track = |i: u32| Track {
            id: i + 1,
            artist: i / 5,
            album: i / 5,
            genres: [0; 3],
            year: 0,
            duration_s: 200,
            added: 0,
            hidden: false,
        };
        Library::new((0..40).map(track).collect())
    }

    pub fn numbers(id: TrackId) -> Option<[i16; 4]> {
        let i = id as i16 - 1;
        let side = if i < 20 { 3000 } else { -3000 };
        (i < 35).then_some([20_000, side, i % 5 * 200 - 400, i * 7 % 11 * 100 - 500])
    }

    pub fn sound(lib: &Library) -> Sound {
        let all: Vec<_> = (0..=40)
            .map(|id| if id == 0 { None } else { numbers(id) })
            .collect();
        Sound::compute(lib, 4, |id| all[id as usize].as_ref().map(|n| &n[..]))
    }

    #[test]
    fn songs_that_differ_from_the_rest_in_the_same_way_are_alike() {
        let lib = library();
        let s = sound(&lib);
        assert_eq!(s.known(), 35);
        // Measured from the origin they would all be alike.
        assert!(s.track(0, 7).unwrap() > 0.8);
        assert!(s.track(0, 27).unwrap() < -0.8);
        assert!((s.track(3, 3).unwrap() - 1.0).abs() < 0.03);
        assert_eq!(s.track(0, 7), s.track(7, 0));
        assert_eq!(s.track(0, 36), None, "not listened to");
        assert!(s.album(0, 3).unwrap() > 0.9);
        assert!(s.album(0, 5).unwrap() < -0.9);
        assert_eq!(s.album(0, 7), None);
    }

    #[test]
    fn a_handful_of_songs_says_nothing() {
        let lib = library();
        let all: Vec<_> = (0..=40)
            .map(|id| if id == 0 { None } else { numbers(id) })
            .collect();
        let few = |id: TrackId| {
            all[id as usize]
                .as_ref()
                .filter(|_| id < 15)
                .map(|n| &n[..])
        };
        assert_eq!(Sound::compute(&lib, 4, few), Sound::none());
        assert_eq!(Sound::none().track(0, 1), None);
        assert_eq!(Sound::none().album(0, 1), None);
    }
}
