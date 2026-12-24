//! What kind of music each song is: "Metal", "Jazz", "Israeli".
//!
//! Three witnesses are heard. How the song **sounds**, by the styles the
//! network that listened to it knows ([`dacos_library::Styles`]). Its genre
//! **tag**: an exact one ("Progressive Metal") counts for as much as the
//! sound, a broad one ("Rock", "Pop") for next to nothing beside it, since
//! everything from soft rock to grunge carries it. And the **company**
//! it is in, the rest of the album and of the artist, so that a quiet song
//! between loud ones is not torn out.
//!
//! Israeli music is a kind by its **language** and not by its sound, which
//! the network cannot tell (the owner, 2026-12-24: a mix of its own). Hebrew
//! rap is Hip-Hop.
//!
//! What the listener says a song or an artist is ([`Corrections`]) goes
//! before all of it.
//! See docs/recommendation-engine.md §4.1.

use std::collections::{BTreeSet, HashMap};

use dacos_library::normalize::strict;
use dacos_library::{LibIndex, LibTrack, Sounds, Styles};
use dacos_rec::{Kind, Kinds, Library, OfSong};

use crate::corrections::Corrections;

/// By number, from 1 (0 is "not known").
pub use dacos_ui_model::kinds::KINDS as NAMES;
pub const ISRAELI: &str = "Israeli";
const HIP_HOP: &str = "Hip-Hop";
const MANY: usize = NAMES.len();

/// What a tag adds, where the sound of a song adds 1 over all kinds.
const EXACT_TAG: f32 = 0.5;
const BROAD_TAG: f32 = 0.05;
/// A broad tag on a song that was not listened to: it is all there is.
const BROAD_TAG_ALONE: f32 = 0.3;
/// How much the song itself counts, and its album and artist.
const OF_ITSELF: f32 = 0.5;
const OF_ALBUM: f32 = 0.25;
const OF_ARTIST: f32 = 0.25;
/// With less than this for its first kind nothing is known of a song.
const LEAST: f32 = 0.05;
/// A song passes for every kind that has this share of what its first has.
const ALSO: f32 = 0.6;
/// This share of an artist's songs in Hebrew make them an Israeli artist.
const ISRAELI_ARTIST: f32 = 1.0 / 3.0;

/// The name of a kind, or nothing for one that is not known.
pub fn name(kind: Kind) -> Option<&'static str> {
    NAMES.get(usize::from(kind).checked_sub(1)?).copied()
}

fn number(name: &str) -> Kind {
    let at = NAMES.iter().position(|n| *n == name);
    at.map_or(dacos_rec::NO_KIND, |at| at as Kind + 1)
}

/// What a genre tag says, and whether it is exact. "Rock", "Pop" and
/// "Alternative" are written on nearly anything.
pub fn of_tag(tag: &str) -> Option<(Kind, bool)> {
    // The first that fits: "Jazz Rap" is rap, "Trip Hop" no hip-hop. Words
    // are looked for whole, or as the beginning or end of the tag's.
    const EXACT: [(&str, &[&str]); 13] = [
        (
            "Metal",
            &[
                "metal",
                "metalcore",
                "deathcore",
                "thrash",
                "djent",
                "grindcore",
            ],
        ),
        (
            "Brazilian",
            &[
                "bossa",
                "bossanova",
                "samba",
                "mpb",
                "brazilian",
                "tropicalia",
            ],
        ),
        (
            "Downtempo",
            &[
                "trip hop",
                "downtempo",
                "lounge",
                "ambient",
                "chillout",
                "chill out",
                "drone",
                "new age",
            ],
        ),
        ("Hip-Hop", &["hip hop", "hiphop", "rap", "trap"]),
        (
            "Jazz",
            &["jazz", "bebop", "bop", "bestofjazz", "swing", "big band"],
        ),
        ("Blues", &["blues"]),
        ("Reggae", &["reggae", "ska", "dancehall", "rocksteady"]),
        (
            "Soul",
            &[
                "soul", "funk", "r and b", "rnb", "disco", "motown", "gospel",
            ],
        ),
        (
            "Electronic",
            &[
                "electronic",
                "electronica",
                "edm",
                "techno",
                "house",
                "trance",
                "dubstep",
                "drum and bass",
                "electro",
                "idm",
            ],
        ),
        (
            "Indie",
            &[
                "indie",
                "dream pop",
                "shoegaze",
                "post rock",
                "britpop",
                "chillwave",
            ],
        ),
        (
            "Folk",
            &[
                "folk",
                "singer songwriter",
                "country",
                "bluegrass",
                "americana",
                "acoustic",
            ],
        ),
        (
            "Classical",
            &["classical", "baroque", "opera", "orchestral"],
        ),
        (
            "Rock",
            &[
                "punk",
                "post punk",
                "grunge",
                "new wave",
                "progressive rock",
                "hard rock",
                "classic rock",
                "psychedelic rock",
                "prog rock",
            ],
        ),
    ];
    const BROAD: [(&str, &[&str]); 3] = [
        ("Rock", &["rock", "alternative"]),
        ("Pop", &["pop"]),
        (
            "World",
            &["world", "latin", "african", "arabic", "mediterranean"],
        ),
    ];
    let tag = format!(" {} ", strict(tag));
    let first = |kinds: &[(&str, &[&str])]| {
        let has = |words: &[&str]| words.iter().any(|w| tag.contains(&format!(" {w} ")));
        kinds
            .iter()
            .find(|(_, words)| has(words))
            .map(|(kind, _)| number(kind))
    };
    let exact = first(&EXACT).map(|kind| (kind, true));
    exact.or_else(|| first(&BROAD).map(|kind| (kind, false)))
}

/// In Hebrew letters, or tagged so.
fn is_israeli(track: &LibTrack) -> bool {
    let hebrew = |text: &str| text.chars().any(|c| ('\u{5d0}'..='\u{5ea}').contains(&c));
    let said = |tag: &String| {
        let tag = strict(tag);
        let mut words = tag.split(' ');
        words.any(|w| ["israeli", "israel", "hebrew", "mizrahi", "mizrachi"].contains(&w))
    };
    [&track.artist, &track.album, &track.title]
        .iter()
        .any(|text| hebrew(text))
        || track.genres.iter().any(said)
}

type Shares = [f32; MANY];

/// The mean of what is known of the songs of one album, or artist.
#[derive(Default, Clone, Copy)]
struct Mean {
    sum: Shares,
    songs: f32,
}

impl Mean {
    fn add(&mut self, shares: &Shares) {
        self.sum.iter_mut().zip(shares).for_each(|(a, b)| *a += b);
        self.songs += 1.0;
    }

    fn of(&self, kind: usize) -> f32 {
        if self.songs > 0.0 {
            self.sum[kind] / self.songs
        } else {
            0.0
        }
    }
}

/// The kinds of the songs of `lib`, which is the recommender's view of
/// `index`. `enough` says of the songs of a kind (as track indices) whether
/// they could fill a mix: too few Israeli songs go by their sound like all
/// others, or they would be in no mix at all.
pub fn of_library(
    index: &LibIndex,
    lib: &Library,
    sounds: &Sounds,
    styles: &Styles,
    corrections: &Corrections,
    enough: impl Fn(&[usize]) -> bool,
) -> Kinds {
    let by_id: HashMap<u32, &LibTrack> = index.tracks.iter().map(|t| (t.id, t)).collect();
    let tracks: Vec<Option<&LibTrack>> = lib
        .tracks()
        .iter()
        .map(|t| by_id.get(&t.id).copied())
        .collect();
    let heard = !styles.is_empty() && styles.network == sounds.network;
    let places: Vec<Kind> = styles.kinds().iter().map(|name| number(name)).collect();

    // What is known of each song by itself.
    let own: Vec<Option<Shares>> = tracks
        .iter()
        .map(|track| {
            let track = (*track)?;
            let mut shares = [0.0; MANY];
            let sound = heard.then(|| sounds.of(track.id)).flatten();
            if let Some(sound) = sound {
                for (&kind, share) in places.iter().zip(styles.shares(sound)) {
                    if kind != dacos_rec::NO_KIND {
                        shares[usize::from(kind) - 1] += share;
                    }
                }
            }
            // Two tags that say the same are one witness.
            let said: BTreeSet<(Kind, bool)> =
                track.genres.iter().filter_map(|tag| of_tag(tag)).collect();
            let any_exact = said.iter().any(|&(_, exact)| exact);
            for (kind, exact) in said {
                shares[usize::from(kind) - 1] += match (exact, sound) {
                    (true, _) => EXACT_TAG,
                    (false, Some(_)) => BROAD_TAG,
                    (false, None) if any_exact => BROAD_TAG,
                    (false, None) => BROAD_TAG_ALONE,
                };
            }
            shares.iter().any(|&s| s > 0.0).then_some(shares)
        })
        .collect();

    // With the company it is in.
    let mut albums = vec![Mean::default(); lib.albums().len()];
    let mut artists = vec![Mean::default(); lib.artists().len()];
    for (ix, shares) in own.iter().enumerate() {
        if let Some(shares) = shares {
            albums[lib.album_of(ix)].add(shares);
            artists[lib.credited_artist_of(ix)].add(shares);
        }
    }
    let mut songs: Vec<OfSong> = (0..lib.len())
        .map(|ix| {
            let (album, artist) = (
                &albums[lib.album_of(ix)],
                &artists[lib.credited_artist_of(ix)],
            );
            let mut all = [0.0; MANY];
            for (kind, all) in all.iter_mut().enumerate() {
                let itself = own[ix]
                    .as_ref()
                    .map_or_else(|| album.of(kind), |own| own[kind]);
                *all = OF_ITSELF * itself + OF_ALBUM * album.of(kind) + OF_ARTIST * artist.of(kind);
            }
            let best = (0..MANY).fold(0, |best, k| if all[k] > all[best] { k } else { best });
            if all[best] < LEAST {
                return OfSong::default();
            }
            let also = (0..MANY).filter(|&k| all[k] >= ALSO * all[best]);
            OfSong::new(best as Kind + 1, also.map(|k| k as Kind + 1))
        })
        .collect();

    // Israeli artists, and who of them raps.
    let mut of_artist = vec![[0u32; 3]; lib.artists().len()];
    for (ix, track) in tracks.iter().enumerate() {
        let counts = &mut of_artist[lib.credited_artist_of(ix)];
        counts[0] += 1;
        counts[1] += u32::from(track.is_some_and(is_israeli));
        counts[2] += u32::from(songs[ix].main == number(HIP_HOP));
    }
    let mut israeli = Vec::new();
    let mut raps = Vec::new();
    let said: Vec<Option<Kind>> = tracks
        .iter()
        .map(|track| corrections.of(track.as_ref()?))
        .collect();
    let mut as_said = Vec::new();
    for ix in 0..lib.len() {
        if let Some(kind) = said[ix] {
            songs[ix] = OfSong::said(kind);
            if kind == number(ISRAELI) {
                as_said.push(ix);
            }
            continue;
        }
        let [all, hebrew, rap] = of_artist[lib.credited_artist_of(ix)].map(|n| n as f32);
        if hebrew >= ISRAELI_ARTIST * all {
            let to = if 2.0 * rap >= all {
                &mut raps
            } else {
                &mut israeli
            };
            to.push(ix);
        }
    }
    as_said.extend(&israeli);
    if enough(&as_said) {
        for ix in israeli {
            songs[ix] = OfSong::new(number(ISRAELI), []);
        }
        for ix in raps {
            songs[ix] = OfSong::new(number(HIP_HOP), []);
        }
    }
    Kinds::new(lib, songs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: u32, artist: &str, title: &str, tag: &str) -> LibTrack {
        LibTrack {
            id,
            artist: artist.to_string(),
            album: format!("{artist} {}", id % 2),
            title: title.to_string(),
            genres: (!tag.is_empty())
                .then(|| tag.to_string())
                .into_iter()
                .collect(),
            path: format!("{id}.flac"),
            size: u64::from(id),
            duration_s: 200,
            ..LibTrack::default()
        }
    }

    /// The name of the first kind of each song.
    fn kinds(tracks: Vec<LibTrack>, sounds: &Sounds, styles: &Styles) -> Vec<&'static str> {
        let index = LibIndex::new(tracks);
        let lib = index.to_rec();
        let kinds = {
            let none = Corrections::default();
            of_library(&index, &lib, sounds, styles, &none, |songs| {
                songs.len() >= 4
            })
        };
        (0..lib.len())
            .map(|ix| name(kinds.song(ix).main).unwrap_or(""))
            .collect()
    }

    fn by_tags(tracks: Vec<LibTrack>) -> Vec<&'static str> {
        kinds(tracks, &Sounds::default(), &Styles::default())
    }

    #[test]
    fn a_tag_tells_the_kind_and_a_broad_one_is_known_as_such() {
        let of = |tag: &str| of_tag(tag).map(|(kind, exact)| (name(kind).unwrap(), exact));
        for (tag, kind) in [
            ("Progressive Metal", "Metal"),
            ("Metalcore", "Metal"),
            ("Hip-Hop/Rap", "Hip-Hop"),
            ("Trip Hop", "Downtempo"),
            ("Hard Bop", "Jazz"),
            ("R&B", "Soul"),
            ("Bossa Nova", "Brazilian"),
            ("Progressive Rock", "Rock"),
            ("Dream Pop", "Indie"),
        ] {
            assert_eq!(of(tag), Some((kind, true)), "{tag}");
        }
        for (tag, kind) in [
            ("Rock", "Rock"),
            ("Alternative", "Rock"),
            ("Israeli Pop", "Pop"),
        ] {
            assert_eq!(of(tag), Some((kind, false)), "{tag}");
        }
        assert_eq!(of("Unknown"), None);
        assert_eq!(of("Scrapbook"), None, "no rap in it");
    }

    #[test]
    fn a_song_without_a_tag_goes_with_its_artist() {
        let tracks = vec![
            song(1, "A", "one", "Metal"),
            song(2, "A", "two", "Metal"),
            song(3, "A", "three", ""),
            song(4, "B", "four", ""),
        ];
        assert_eq!(by_tags(tracks), ["Metal", "Metal", "Metal", ""]);
    }

    #[test]
    fn the_sound_overrules_a_broad_tag_and_not_an_exact_one() {
        // The numbers of a song stand for metal, electronic music and pop. The
        // third song sounds of all three, and a little more of the second.
        let styles = Styles::one_each(9, &["Metal", "Electronic", "Pop"], &[0, 1, 2]);
        let mut sounds = Sounds::new(9, 3);
        for id in 1..=2 {
            sounds.insert(id, &[20_000, 0, 0]);
        }
        sounds.insert(3, &[9_000, 10_000, 9_000]);
        let tracks = || {
            vec![
                song(1, "Loud", "one", "Rock"),
                song(2, "Loud", "two", "Pop"),
                song(3, "Late", "three", "Jazz"),
            ]
        };
        assert_eq!(by_tags(tracks()), ["Rock", "Pop", "Jazz"]);
        assert_eq!(
            kinds(tracks(), &sounds, &styles),
            ["Metal", "Metal", "Jazz"]
        );
        // The numbers of another network are not read.
        let mut other = styles;
        other.network = 8;
        assert_eq!(kinds(tracks(), &sounds, &other), ["Rock", "Pop", "Jazz"]);
    }

    #[test]
    fn israeli_music_is_a_kind_of_its_own_if_there_is_enough_of_it() {
        let some = |many: u32| {
            let mut tracks: Vec<LibTrack> = (1..=many)
                .map(|n| song(n, "זמר", &format!("שיר {n}"), "Rock"))
                .collect();
            tracks.push(song(20, "Singer", "Live in Tel Aviv", "Israeli Pop"));
            tracks.push(song(21, "ראפר", "ביט", "Hip-Hop"));
            tracks.push(song(22, "Band", "Song", "Rock"));
            tracks
        };
        let got = by_tags(some(4));
        assert_eq!(got[..4], [ISRAELI; 4]);
        assert_eq!(got[4..], [ISRAELI, HIP_HOP, "Rock"]);
        assert_eq!(by_tags(some(2)), ["Rock", "Rock", "Pop", HIP_HOP, "Rock"]);
    }
}
