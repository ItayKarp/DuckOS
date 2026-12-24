//! What a mix is called.
//!
//! A name has to be true of the songs (docs/recommendation-engine.md §4.1):
//! at least [`MIN_SHARE`] of them are what it says. The title is the genre
//! that is on so many of the day's songs in their tags, the one that sets the
//! mix apart most; or else the kind of music the mix is of
//! ([`crate::kinds`]): "Metal" where the tags say "Progressive Metal" for a
//! half and "Alternative Metal" for the rest. The subtitle names the artists
//! most present in today's picks.
//!
//! A mix of which neither can be said is "Daily Mix N" ("Library Mix N"
//! before there is a listening history), numbered by its slot so the name
//! stays put.

use std::collections::HashMap;

use dacos_rec::{GenreId, Kind, Library};

use crate::kinds;

/// A name must be true of at least this share of the songs of a mix.
const MIN_SHARE: f32 = 0.8;
/// Two genres together are no longer than this. A title has to fit a row
/// of the 240-pixel screen, where about 18 characters of the title font fit;
/// one genre shown whole reads better than two cut short.
const MAX_TITLE_CHARS: usize = 18;

/// The mix of what was added lately ([`dacos_rec::NEW_MUSIC_SLOT`]).
pub const NEW_MUSIC: &str = "New Music";

pub fn fallback(slot: u8, cold: bool) -> String {
    if slot == dacos_rec::NEW_MUSIC_SLOT {
        return NEW_MUSIC.to_string();
    }
    let kind = if cold { "Library" } else { "Daily" };
    format!("{kind} Mix {}", u32::from(slot) + 1)
}

/// A mix to be named.
#[derive(Debug, Clone)]
pub struct ToName {
    pub slot: u8,
    /// The kind of music it is of, if that is known.
    pub kind: Kind,
    /// Its songs, as track indices.
    pub songs: Vec<usize>,
}

/// How many of the songs carry the tag.
fn tagged(lib: &Library, songs: &[usize], genre: GenreId) -> usize {
    let has = |&&ix: &&usize| lib.tracks()[ix].genres().any(|g| g == genre);
    songs.iter().filter(has).count()
}

fn most_of(some: usize, all: usize) -> bool {
    all > 0 && some as f32 >= MIN_SHARE * all as f32
}

/// Whether a tag can be the name of a mix of this kind. "Rock" on a mix that
/// is known to be metal would be less than what is known.
fn says_the_kind(tag: &str, kind: Kind) -> bool {
    kinds::name(kind).is_none() || kinds::of_tag(tag) == Some((kind, true))
}

/// A title for every mix, in the same order.
///
/// `genre_names[id]` is the display name of genre `id`
/// ([`dacos_library::LibIndex::genre_names`]).
pub fn titles(lib: &Library, genre_names: &[String], cold: bool, mixes: &[ToName]) -> Vec<String> {
    let all: usize = mixes.iter().map(|m| m.songs.len()).sum();
    let title = |mix: &ToName| -> Option<String> {
        // Lift: how much more common the tag is here than in all the mixes.
        let mut ranked: Vec<(f32, &str)> = genre_names
            .iter()
            .enumerate()
            .filter(|(_, name)| !name.is_empty() && says_the_kind(name, mix.kind))
            .filter_map(|(genre, name)| {
                let genre = genre as GenreId;
                let here = tagged(lib, &mix.songs, genre);
                let there: usize = mixes.iter().map(|m| tagged(lib, &m.songs, genre)).sum();
                let share = here as f32 / mix.songs.len() as f32;
                most_of(here, mix.songs.len())
                    .then(|| (share * share / (there as f32 / all as f32), name.as_str()))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        match ranked.as_slice() {
            [] => kinds::name(mix.kind).map(str::to_string),
            [(_, first), (_, second), ..]
                if first.chars().count() + second.chars().count() + 3 <= MAX_TITLE_CHARS =>
            {
                Some(format!("{first} · {second}"))
            }
            [(_, first), ..] => Some(first.to_string()),
        }
    };
    let named: Vec<Option<String>> = mixes.iter().map(title).collect();
    let eras: Vec<Option<u16>> = mixes.iter().map(|m| median_decade(lib, &m.songs)).collect();

    let mut sharing: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, title) in named.iter().enumerate() {
        if let Some(title) = title {
            sharing.entry(title).or_default().push(i);
        }
    }
    mixes
        .iter()
        .enumerate()
        .map(|(i, mix)| {
            let plain = || fallback(mix.slot, cold);
            let Some(title) = &named[i] else {
                return plain();
            };
            let group = &sharing[title.as_str()];
            if group.len() == 1 {
                return title.clone();
            }
            // Two mixes of one genre: tell them apart by era if their eras
            // differ, otherwise only the first keeps the name.
            let mut decades: Vec<Option<u16>> = group.iter().map(|&j| eras[j]).collect();
            decades.sort_unstable();
            decades.dedup();
            let distinct = decades.len() == group.len() && decades.iter().all(Option::is_some);
            let first = title.split(" · ").next().unwrap_or(title);
            match eras[i] {
                Some(decade) if distinct => format!("{first} · {}", decade_label(decade)),
                _ if group[0] == i => title.clone(),
                _ => plain(),
            }
        })
        .collect()
}

/// Whether the title a mix had is still true of its songs of today. A mix
/// keeps its name between weekly clusterings as long as it is.
pub fn is_true(title: &str, lib: &Library, genre_names: &[String], mix: &ToName) -> bool {
    let decade = |part: &str| {
        let digits = part.strip_suffix('s');
        digits.is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
    };
    let numbered = [false, true]
        .iter()
        .any(|&cold| title == fallback(mix.slot, cold));
    numbered
        || title.split(" · ").filter(|part| !decade(part)).all(|part| {
            kinds::name(mix.kind) == Some(part)
                || genre_names.iter().enumerate().any(|(genre, name)| {
                    name == part
                        && says_the_kind(name, mix.kind)
                        && most_of(tagged(lib, &mix.songs, genre as GenreId), mix.songs.len())
                })
        })
}

/// The decade in the middle of the songs, e.g. 1970.
fn median_decade(lib: &Library, songs: &[usize]) -> Option<u16> {
    let mut years: Vec<u16> = songs.iter().map(|&ix| lib.tracks()[ix].year).collect();
    years.retain(|&year| year > 0);
    years.sort_unstable();
    years.get(years.len() / 2).map(|year| year / 10 * 10)
}

fn decade_label(decade: u16) -> String {
    if (1900..2000).contains(&decade) {
        format!("{:02}s", decade % 100)
    } else {
        format!("{decade}s")
    }
}

/// "A, B, C and more" from the artists of a mix's picks, in play order.
/// Each entry is (any number that identifies the artist, the name to show).
/// The artists with the most picks come first; ties keep play order.
pub fn subtitle(pick_artists: &[(u32, &str)]) -> String {
    let mut counts: Vec<(u32, &str, usize)> = Vec::new();
    for &(id, name) in pick_artists {
        match counts.iter_mut().find(|c| c.0 == id) {
            Some(c) => c.2 += 1,
            None => counts.push((id, name, 1)),
        }
    }
    // Stable: equal counts stay in order of first appearance.
    counts.sort_by_key(|c| std::cmp::Reverse(c.2));
    let names: Vec<&str> = counts
        .iter()
        .map(|c| c.1)
        .filter(|n| !n.is_empty())
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [a] => a.to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, c, ..] => format!("{a}, {b}, {c} and more"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dacos_rec::Track;

    /// One album per entry: (genres, year). Album n holds tracks 10n+1..=10n+10.
    fn library(albums: &[(&[u16], u16)]) -> Library {
        let mut tracks = Vec::new();
        for (n, &(genres, year)) in albums.iter().enumerate() {
            let mut tags = [0u16; 3];
            for (slot, &g) in tags.iter_mut().zip(genres) {
                *slot = g;
            }
            for k in 0..10u32 {
                tracks.push(Track {
                    id: n as u32 * 10 + k + 1,
                    artist: n as u32,
                    album: n as u32,
                    genres: tags,
                    year,
                    duration_s: 200,
                    added: 0,
                    hidden: false,
                });
            }
        }
        Library::new(tracks)
    }

    fn name_slots(lib: &Library, names: &[&str], slots: &[&[u32]]) -> Vec<String> {
        titles(lib, &owned(names), true, &to_name(lib, slots, 0))
    }

    fn owned(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// Mixes of all songs of these albums.
    fn to_name(lib: &Library, slots: &[&[u32]], kind: Kind) -> Vec<ToName> {
        let songs = |albums: &[u32]| {
            let on = |ix: &usize| albums.contains(&lib.tracks()[*ix].album);
            (0..lib.len()).filter(on).collect()
        };
        let slots = slots.iter().enumerate();
        slots
            .map(|(i, albums)| ToName {
                slot: i as u8,
                kind,
                songs: songs(albums),
            })
            .collect()
    }

    const NAMES: [&str; 5] = ["", "Jazz", "Hard Bop", "Rock", "Shoegaze"];

    #[test]
    fn a_cluster_is_named_for_what_sets_it_apart() {
        // "Jazz" is on every album of the first mix; "Rock" on every album of
        // the second. Each also has a sub-genre, on all of it in the second.
        let lib = library(&[
            (&[1, 2], 1960),
            (&[1, 2], 1962),
            (&[1], 1964),
            (&[3, 4], 1991),
            (&[3, 4], 1992),
            (&[3, 4], 1993),
        ]);
        let got = name_slots(&lib, &NAMES, &[&[0, 1, 2], &[3, 4, 5]]);
        assert_eq!(got, ["Jazz", "Rock · Shoegaze"]);
    }

    #[test]
    fn a_genre_everything_shares_gives_way_to_the_one_that_differs() {
        // Everything is tagged Rock; only the second cluster is also Shoegaze.
        let lib = library(&[(&[3], 1975), (&[3], 1976), (&[3, 4], 1991), (&[3, 4], 1992)]);
        let got = name_slots(&lib, &NAMES, &[&[0, 1], &[2, 3]]);
        assert_eq!(got[0], "Rock");
        assert!(got[1].starts_with("Shoegaze"), "{got:?}");
    }

    #[test]
    fn two_clusters_of_one_genre_are_told_apart_by_era() {
        let lib = library(&[(&[3], 1974), (&[3], 1976), (&[3], 2011), (&[3], 2013)]);
        let got = name_slots(&lib, &NAMES, &[&[0, 1], &[2, 3]]);
        assert_eq!(got, ["Rock · 70s", "Rock · 2010s"]);
    }

    #[test]
    fn same_genre_and_era_leaves_one_name_and_one_number() {
        let lib = library(&[(&[3], 1974), (&[3], 1976), (&[3], 1975), (&[3], 1977)]);
        let got = name_slots(&lib, &NAMES, &[&[0, 1], &[2, 3]]);
        assert_eq!(got, ["Rock", "Library Mix 2"]);
    }

    #[test]
    fn two_genres_too_long_for_the_screen_leave_the_first_alone() {
        let names = ["", "Folk", "Singer-Songwriter", "Soul", "Funk"];
        let lib = library(&[
            (&[1, 2], 1970),
            (&[1, 2], 1971),
            (&[3, 4], 1972),
            (&[3, 4], 1973),
        ]);
        let got = name_slots(&lib, &names, &[&[0, 1], &[2, 3]]);
        assert_eq!(got, ["Folk", "Funk · Soul"]);
    }

    #[test]
    fn a_mix_is_named_for_what_most_of_it_is() {
        let four_of_five = library(&[
            (&[3], 1990),
            (&[3], 1990),
            (&[3], 1991),
            (&[3], 1992),
            (&[], 1993),
        ]);
        let all: &[&[u32]] = &[&[0, 1, 2, 3, 4]];
        assert_eq!(name_slots(&four_of_five, &NAMES, all), ["Rock"]);
        // Three in five is not enough to speak for the rest.
        let three = library(&[
            (&[3], 1990),
            (&[3], 1990),
            (&[3], 1991),
            (&[], 1992),
            (&[1], 1993),
        ]);
        assert_eq!(name_slots(&three, &NAMES, all), ["Library Mix 1"]);

        // Where the kind is known it is the name, and a broad tag is not.
        let names = owned(&NAMES);
        let (jazz, _) = kinds::of_tag("Jazz").unwrap();
        let mixes = to_name(&three, all, jazz);
        assert_eq!(titles(&three, &names, true, &mixes), ["Jazz"]);
        let mixes = to_name(&four_of_five, all, kinds::of_tag("Metal").unwrap().0);
        assert_eq!(titles(&four_of_five, &names, true, &mixes), ["Metal"]);
    }

    #[test]
    fn a_name_is_kept_while_it_is_true() {
        let lib = library(&[(&[1, 2], 1960), (&[1], 1962)]);
        let names = owned(&NAMES);
        let jazz = kinds::of_tag("Jazz").unwrap().0;
        let still = |title: &str, albums: &[u32], kind: Kind| {
            is_true(title, &lib, &names, &to_name(&lib, &[albums], kind)[0])
        };
        assert!(still("Hard Bop", &[0], jazz));
        assert!(!still("Hard Bop", &[0, 1], jazz), "on half of it now");
        assert!(still("Jazz · 60s", &[0, 1], jazz));
        assert!(still("Daily Mix 1", &[0, 1], jazz) && still("Library Mix 1", &[1], 0));
        assert!(!still("Rock", &[0, 1], 0));
    }

    #[test]
    fn no_tags_means_numbered_mixes() {
        let lib = library(&[(&[], 0), (&[], 0)]);
        assert_eq!(
            name_slots(&lib, &NAMES, &[&[0], &[1]]),
            ["Library Mix 1", "Library Mix 2"]
        );
        assert_eq!(fallback(2, false), "Daily Mix 3");
    }

    #[test]
    fn subtitles_lead_with_the_artists_most_present() {
        let picks = [
            (7, "A"),
            (3, "B"),
            (3, "B"),
            (9, "C"),
            (7, "A"),
            (3, "B"),
            (5, "D"),
        ];
        assert_eq!(subtitle(&picks), "B, A, C and more");
        assert_eq!(subtitle(&picks[..3]), "B and A");
        assert_eq!(subtitle(&[(1, "A"), (2, "B"), (3, "C")]), "A, B and C");
        assert_eq!(subtitle(&[(1, "Solo")]), "Solo");
        assert_eq!(subtitle(&[]), "");
    }
}
